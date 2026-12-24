//! Built-in tools are closed over this list. An untrusted identifier never becomes a callable.
//! @author Andersen
use super::*;
use Capability::*;

/// 权限判断规则的版本。
pub const POLICY_VERSION: u16 = 3;
/// 数据处理约定的版本。
pub const DATA_VERSION: u16 = 1;
/// 流程执行语义版本。
pub const WORKFLOW_VERSION: u16 = 1;
/// 技能处理语义版本。
pub const SKILL_VERSION: u16 = 1;

/// 计算可比较的授权上下文标识。
pub fn revision(value: impl Serialize) -> String {
    let bytes = serde_json::to_vec(&(
        POLICY_VERSION,
        DATA_VERSION,
        WORKFLOW_VERSION,
        SKILL_VERSION,
        TOOL_VERSION,
        Tool::ALL.map(|tool| {
            let m = describe(tool);
            (m.id, m.version, m.permission)
        }),
        value,
    ))
    .expect("serializable policy");
    use sha2::Digest;
    use std::fmt::Write;
    let mut stamp = String::with_capacity(64);
    for b in sha2::Sha256::digest(bytes) {
        write!(&mut stamp, "{b:02x}").unwrap();
    }
    stamp
}

pub use owl_tools::{Destination, Effect, TOOL_VERSION, Tool};
/// 工具的执行契约。
#[derive(Clone, Copy, Debug)]
pub struct Manifest {
    /// 供调用方引用的稳定名称。
    pub id: &'static str,
    /// 校验调用是否兼容的版本。
    pub version: u16,
    /// 执行所需的授权。
    pub permission: Capability,
    /// 数据允许流向的位置。
    pub destination: Destination,
    /// 执行产生的可见影响。
    pub effect: Effect,
    /// 失败后能否安全重试。
    pub retryable: bool,
    /// 用户设置不能放宽的限制。
    pub fixed: Option<Decision>,
}

impl Capability {
    /// 按工具类型查找执行约定。
    pub fn manifest(self) -> Manifest {
        describe(match self {
            Self::MailRead => Tool::MailRead,
            Self::Reply => Tool::Reply,
            Self::Organize => Tool::Organize,
            Self::Move => Tool::Move,
            Self::Archive => Tool::Archive,
            Self::Attachments => Tool::Attachments,
            Self::SaveFile => Tool::SaveFile,
            Self::Tasks => Tool::Tasks,
            Self::Read => Tool::Read,
            Self::Analyze => Tool::Analyze,
            Self::ProviderStar => Tool::ProviderStar,
            Self::ProviderJunk => Tool::ProviderJunk,
            Self::Send => Tool::Send,
            Self::Delete => Tool::Delete,
            Self::Purge => Tool::Purge,
        })
    }
}
/// 描述工具的权限与数据去向。
fn describe(tool: Tool) -> Manifest {
    let permission = match tool {
        Tool::MailRead => Capability::MailRead,
        Tool::Reply => Capability::Reply,
        Tool::Organize => Capability::Organize,
        Tool::Move => Capability::Move,
        Tool::Archive => Capability::Archive,
        Tool::Attachments => Capability::Attachments,
        Tool::SaveFile => Capability::SaveFile,
        Tool::Tasks => Capability::Tasks,
        Tool::Read => Capability::Read,
        Tool::Analyze => Capability::Analyze,
        Tool::ProviderStar => Capability::ProviderStar,
        Tool::ProviderJunk => Capability::ProviderJunk,
        Tool::Send => Capability::Send,
        Tool::Delete => Capability::Delete,
        Tool::Purge => Capability::Purge,
        Tool::Star | Tool::Quadrant => Organize,
        Tool::Reminder => Tasks,
        Tool::CurrentMail => MailRead,
    };
    let (id, version, destination, effect) = tool.descriptor();
    Manifest {
        id,
        version,
        destination,
        effect,
        permission,
        retryable: permission == Analyze,
        fixed: permission.fixed(),
    }
}
/// 按名称和版本定位可用工具。
pub fn resolve_tool(id: &str, version: u16) -> Option<Manifest> {
    Tool::ALL
        .into_iter()
        .map(describe)
        .find(|m| m.id == id && m.version == version)
}
/// 供模拟与正式执行使用的检查结论。
#[derive(Clone, Debug)]
pub struct Evaluation {
    /// 最终授权等级。
    pub decision: Decision,
    /// 形成结论的限制条件。
    pub reasons: Vec<String>,
}
impl Evaluation {
    /// 合并限制时取更严格的结论。
    pub fn restrict(&mut self, d: Decision, reason: impl Into<String>) {
        self.decision = self.decision.min(d);
        self.reasons.push(reason.into());
    }
}
impl Settings {
    /// Receives a resolved access scope. Caller supplies live account, rule and entitlement state.
    pub fn evaluate(&self, needs: &[Capability]) -> Evaluation {
        let mut result = Evaluation {
            decision: Decision::Allow,
            reasons: vec![],
        };
        let mut model = false;
        for &cap in needs {
            let spec = cap.manifest();
            if resolve_tool(spec.id, spec.version).is_none() {
                result.restrict(Decision::Deny, "工具未注册或版本不兼容");
                continue;
            }
            let d = self.access.decision(cap);
            result.restrict(
                d,
                format!(
                    "{} · {}{}",
                    cap.label(),
                    d.label(),
                    if spec.fixed.is_some() {
                        "（固定限制）"
                    } else {
                        ""
                    }
                ),
            );
            model |= spec.destination == Destination::Model;
        }
        if model {
            match self.current() {
                None => result.restrict(Decision::Deny, "请先在 AI 助手中启用 API Key"),
                Some(c) if !self.access.controls.privacy.permits(c) => result.restrict(
                    Decision::Deny,
                    "数据保护限制了此模型，请检查全局和邮箱的模型范围",
                ),
                Some(c) => result
                    .reasons
                    .push(format!("允许提供给 {} · {}", c.name, c.model)),
            }
        }
        result
    }
    /// 在执行前评估规则的授权范围。
    pub fn evaluate_rule(&self, owner: &str, rule: RuleId, calendar: bool) -> Evaluation {
        let mut r = self.evaluate(rule.needs(calendar));
        if !self.automation.enabled.contains(&rule) {
            r.restrict(Decision::Deny, "请先在邮件自动化中启用该规则");
        }
        if !self.automation.includes(rule, owner) {
            r.restrict(Decision::Deny, "该邮箱不在规则的适用范围");
        }
        r
    }

    /// Only host code supplies an implementation. Approval is already scoped to this operation.
    pub fn execute<T>(&self, cap: Capability, run: impl FnOnce() -> T) -> Result<T> {
        let spec = cap.manifest();
        self.execute_versioned(spec.id, spec.version, run)
    }
    /// 从受控入口调用单个工具。
    pub fn run_tool<T>(&self, tool: Tool, run: impl FnOnce() -> T) -> Result<T> {
        let (id, v, _, _) = tool.descriptor();
        self.execute_versioned(id, v, run)
    }
    /// 版本不符时拒绝执行。
    pub fn execute_versioned<T>(
        &self,
        id: &str,
        version: u16,
        run: impl FnOnce() -> T,
    ) -> Result<T> {
        let m = resolve_tool(id, version).ok_or_else(|| anyhow!("未知工具或不兼容版本"))?;
        let check = self.evaluate(&[m.permission]);
        ensure!(
            m.fixed.is_none() && check.decision == Decision::Allow,
            "{}",
            check.reasons.join("，")
        );
        Ok(run())
    }
}
impl RuleId {
    /// 关联工作流步骤的稳定标识。
    pub fn step_id(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::ImageSafety => "security.images",
            Self::Threat => "security.ai",
            Self::Spam => "spam",
            Self::Quadrant => "quadrant",
            Self::Extract => "extract",
            Self::Translate => "translate",
            Self::Invoice => "invoice",
            Self::Meeting => "meeting",
            Self::Client => "client",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Retry => "retry",
            Self::Confirm => "confirm",
        }
    }
    /// 枚举宿主支持的操作声明。
    pub fn declarations(self, calendar: bool) -> impl Iterator<Item = Manifest> {
        self.needs(calendar).iter().map(move |c| match (self, c) {
            (Self::Client, Capability::Organize) => describe(Tool::Star),
            (Self::Quadrant, Capability::Organize) => describe(Tool::Quadrant),
            (Self::Meeting, Capability::Tasks) => describe(Tool::Reminder),
            _ => c.manifest(),
        })
    }
}
