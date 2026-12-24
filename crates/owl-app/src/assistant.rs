//! 所有交互、模型测试、后台分析均从这里派发。权限和产品权益只取交集。
use crate::ai::{Backend, Kind, Outcome, Request, ResponseFuture};
use crate::store::diagnostics::Event as LogEvent;
use crate::{ai::Settings, store::Store, vault};
use anyhow::{Result, anyhow};
use owl_license::{AiFeature, AiPolicy};
use owl_workflow::{EnterpriseProtection, RuleGuard};
use std::sync::Arc;

#[derive(Clone)]
pub struct AssistantService {
    backend: Arc<dyn Backend>,
    pub(crate) diagnostics: Option<Store>,
    policy: Arc<dyn AiPolicy>,
    guards: Vec<Arc<dyn RuleGuard>>,
    protection: Option<Arc<dyn EnterpriseProtection>>,
    pub(crate) meter: Option<Arc<dyn crate::ai::Meter>>,
}

impl AssistantService {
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

    pub fn add_guard(&mut self, guard: Arc<dyn RuleGuard>) {
        self.guards.push(guard);
    }

    pub fn set_protection(&mut self, protection: Arc<dyn EnterpriseProtection>) {
        self.protection = Some(protection);
    }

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
    fn permits_rule(&self, rule: crate::ai::RuleId, source: crate::ai::Source) -> bool {
        self.guards.iter().all(|guard| guard.permits(rule, source))
    }

    fn enterprise_protection(&self) -> Option<&dyn EnterpriseProtection> {
        let policy = self.protection.as_deref()?;
        self.policy
            .allows(AiFeature::EnterpriseSecurity)
            .then_some(policy)
    }

    fn allows(&self, kind: Kind) -> bool {
        self.allows(kind)
    }
    fn dispatch(&self, request: Request) -> ResponseFuture {
        self.call(request, None)
    }
}
