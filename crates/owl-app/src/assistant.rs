//! 所有交互、模型测试、后台分析均从这里派发。权限和本地能力只取交集。
//! @author Andersen
use crate::ai::{Backend, Kind, Outcome, Request, ResponseFuture};
use crate::capabilities::{AiFeature, AiPolicy};
use crate::store::diagnostics::Event as LogEvent;
use crate::{ai::Settings, store::Store, vault};
use anyhow::{Result, anyhow};
use owl_workflow::{EnterpriseProtection, RuleGuard};
use std::sync::Arc;

/// 汇合用户设置、能力判断和模型适配器的统一派发入口。
#[derive(Clone)]
pub struct AssistantService {
    /// 实际处理模型请求的适配器，测试时可注入离线实现。
    backend: Arc<dyn Backend>,
    /// 可选的本机运行记录，用于定位调用失败。
    pub(crate) diagnostics: Option<Store>,
    /// 决定可用能力的上限，不授予额外邮箱访问权。
    policy: Arc<dyn AiPolicy>,
    /// 按注册顺序共同限制规则及调用来源。
    guards: Vec<Arc<dyn RuleGuard>>,
    /// 可选的组织风险检查，只能追加限制。
    protection: Option<Arc<dyn EnterpriseProtection>>,
    /// 按调用记录用量的接口，打开应用存储后绑定。
    pub(crate) meter: Option<Arc<dyn crate::ai::Meter>>,
}

impl AssistantService {
    /// 创建未绑定数据库的服务，扩展限制在模块启动时注入。
    pub fn new(backend: Arc<dyn Backend>, policy: Arc<dyn AiPolicy>) -> Self {
        Self {
            backend,
            diagnostics: None,
            policy,
            guards: vec![],
            protection: None,
            meter: None,
        }
    }

    /// 添加一项必须通过的规则检查，保留已有约束。
    pub fn add_guard(&mut self, guard: Arc<dyn RuleGuard>) {
        self.guards.push(guard);
    }

    /// 配置组织风险判定，调用时仍需检查对应能力。
    pub fn set_protection(&mut self, protection: Arc<dyn EnterpriseProtection>) {
        self.protection = Some(protection);
    }

    /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
    pub fn allows(&self, kind: Kind) -> bool {
        if kind == Kind::ClientReply
            && !(self.policy.allows(AiFeature::ReadCurrentMail)
                && self.policy.allows(AiFeature::DraftReply))
        {
            return false;
        }
        self.policy.allows(match kind {
            Kind::Translate | Kind::TranslateMail => AiFeature::Translate,
            Kind::Meeting => AiFeature::Meeting,
            Kind::ClientReply => AiFeature::ClientReply,
            Kind::Daily => AiFeature::Daily,
            Kind::Weekly => AiFeature::Weekly,
            Kind::Test => return true,
            Kind::Chat => AiFeature::Conversation,
            Kind::Summary => AiFeature::Summary,
            Kind::Reply => AiFeature::DraftReply,
            Kind::Tasks => AiFeature::ExtractTasks,
            Kind::Threat => AiFeature::ThreatDetection,
            Kind::Spam => AiFeature::SpamFilter,
            Kind::Prioritize => AiFeature::Quadrant,
            Kind::AutoTasks => AiFeature::AutoTasks,
        })
    }

    /// 通过已配置的适配器查询可供选择的模型目录。
    pub fn models(
        &self,
        config: crate::ai::Config,
        key: Option<String>,
    ) -> crate::ai::ModelsFuture {
        let task = self.backend.models(config, key);
        let db = self.diagnostics.clone();
        Box::pin(async move {
            task.await.inspect_err(|e| {
                if let Some(db) = db {
                    db.error(LogEvent::Models, e)
                }
            })
        })
    }
    /// 在提交模型请求前检查能力，将调用结果交给统一记录流程。
    pub fn call(&self, request: Request, key: Option<String>) -> ResponseFuture {
        if !self.allows(request.kind())
            || (request.reads_current_mail() && !self.policy.allows(AiFeature::ReadCurrentMail))
        {
            return Box::pin(async {
                Outcome {
                    result: Err(anyhow!("当前 AI 服务未开放此能力")),
                    logs: Vec::new(),
                }
            });
        }
        let mut input = request.into_input();
        input.meter = self.meter.clone();
        if input.kind == Kind::TranslateMail {
            input.log.trace.sync_active = Some(crate::sync::active());
        }
        let event = if input.kind == Kind::Test {
            LogEvent::Test
        } else {
            LogEvent::Inference
        };
        let task = self.backend.execute(input, key);
        let db = self.diagnostics.clone();
        Box::pin(async move {
            let out = task.await;
            if let Some(db) = db
                && let Err(e) = &out.result
            {
                db.error(event, e);
            }
            out
        })
    }
}

/// 持久化设置失败时只撤销本次新建的凭据。第二个返回值表示清理凭据失败。
pub async fn save_keys(
    db: &Store,
    rt: &tokio::runtime::Runtime,
    before: &Settings,
    next: &mut Settings,
    replace: Option<(String, String)>,
) -> (Result<()>, bool) {
    let mut created = None;
    let saved: Result<()> = async {
        if let Some((id, key)) = replace
            && !key.is_empty()
        {
            let config = next
                .keys
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or_else(|| anyhow!("未找到 API Key"))?;
            vault::retry_ai();
            let url = config.url()?.to_string();
            let new_id = rt
                .spawn_blocking(move || vault::ai_save(url, key))
                .await??;
            created = Some(new_id.clone());
            config.secret = Some(new_id);
        }
        db.save_preference("ai_config", next.clone()).await??;
        Ok(())
    }
    .await;
    let cleanup = if saved.is_err() {
        created
    } else {
        before
            .keys
            .iter()
            .filter_map(|c| c.secret.as_ref())
            .find(|id| !next.keys.iter().any(|c| c.secret.as_ref() == Some(*id)))
            .cloned()
    };
    let failed = if let Some(id) = cleanup {
        !matches!(
            rt.spawn_blocking(move || vault::ai_remove(&id)).await,
            Ok(Ok(()))
        )
    } else {
        false
    };

    if let Err(e) = &saved {
        db.error(LogEvent::Preferences, e);
    }
    if failed {
        db.note(LogEvent::Vault);
    }
    (saved, failed)
}

impl owl_workflow::Dispatcher for AssistantService {
    /// 只有全部已注册的限制器允许该来源时才放行。
    fn permits_rule(&self, rule: crate::ai::RuleId, source: crate::ai::Source) -> bool {
        self.guards.iter().all(|guard| guard.permits(rule, source))
    }

    /// 仅向已启用组织防护能力的流程提供检查器。
    fn enterprise_protection(&self) -> Option<&dyn EnterpriseProtection> {
        let policy = self.protection.as_deref()?;
        self.policy
            .allows(AiFeature::EnterpriseSecurity)
            .then_some(policy)
    }

    /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
    fn allows(&self, kind: Kind) -> bool {
        self.allows(kind)
    }
    /// 让工作流请求经过与手动调用一致的能力检查。
    fn dispatch(&self, request: Request) -> ResponseFuture {
        self.call(request, None)
    }
}
