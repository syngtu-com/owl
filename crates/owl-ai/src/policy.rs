//! 权限目录。能力是受支持的资源和操作组合，模型数据出口按用途单独授权。
//! @author Andersen
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 操作来源，决定额外的权限限制。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// 用户在助手中发起的请求。
    Assistant,
    /// 收件事件触发的规则。
    Incoming,
    /// 用户主动生成的报告。
    ManualReport,
    /// 定时调度的任务。
    Scheduled,
}

impl Source {
    /// 供权限设置枚举全部来源。
    pub const ALL: [Self; 4] = [
        Self::Assistant,
        Self::Incoming,
        Self::ManualReport,
        Self::Scheduled,
    ];
    /// 显示授权所针对的触发入口。
    pub fn label(self) -> &'static str {
        match self {
            Self::Assistant => "助手对话",
            Self::Incoming => "收件规则",
            Self::ManualReport => "手动报告",
            Self::Scheduled => "定时报告",
        }
    }
}
/// 各操作可施加的限制集合。
pub type Limits = BTreeMap<Capability, Decision>;

/// 按受保护对象划分的授权组。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// 邮箱服务商联动。
    Provider,
    /// 邮件内容及本地状态。
    Mail,
    /// 邮件所附文件。
    Attachment,
    /// 本地任务数据。
    Todo,
    /// 外部或本地模型。
    Model,
}

/// 可独立授权的最小操作。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// 同步星标到服务商。
    ProviderStar,
    /// 同步垃圾邮件判定。
    ProviderJunk,
    /// 读取邮件数据。
    MailRead,
    /// 准备邮件回复。
    Reply,
    /// 整理邮件状态。
    Organize,
    /// 移动邮件到指定文件夹。
    Move,
    /// 归档邮件。
    Archive,
    /// 向外部地址发信。
    Send,
    /// 删除邮件。
    Delete,
    /// 永久清理内容。
    Purge,
    /// 读取附件内容。
    Attachments,
    /// 将文件保存到本机。
    SaveFile,
    /// 管理待办事项。
    Tasks,
    /// 向模型提供可读内容。
    Read,
    /// 使用模型进行分析。
    Analyze,
}
use Capability::*;

impl Capability {
    /// 列出资源包含的授权项。
    pub fn group(r: Resource) -> &'static [Self] {
        match r {
            Resource::Mail => &[
                MailRead, Reply, Organize, Move, Archive, Delete, Send, Purge,
            ],
            Resource::Attachment => &[Attachments, SaveFile],
            Resource::Todo => &[Tasks],
            Resource::Provider => &[ProviderStar, ProviderJunk],
            Resource::Model => &[Read, Analyze],
        }
    }
    /// 授权设置中的操作名称。
    pub fn label(self) -> &'static str {
        match self {
            ProviderStar => "同步星标",
            ProviderJunk => "移至服务商垃圾邮件",
            MailRead => "读取邮件",
            Reply => "创建草稿",
            Organize => "整理邮件",
            Move => "移动邮件",
            Archive => "保存 AI 结果",
            Send => "发送邮件",
            Delete => "删除邮件",
            Purge => "永久删除",
            Attachments => "读取附件",
            SaveFile => "保存附件",
            Tasks => "创建待办与提醒",
            Read => "对话邮件数据",
            Analyze => "自动化与报告数据",
        }
    }
    /// 说明授权产生的具体影响。
    pub fn detail(self) -> &'static str {
        match self {
            ProviderStar => "重要客户规则在本机加星后，同步到邮箱服务商。",
            ProviderJunk => "垃圾邮件过滤命中后移动服务器原信。服务商可能定期清空垃圾邮件。",
            MailRead => "允许助手和规则在选定范围内读取邮件。提供给模型还需数据访问授权。",
            Reply => "根据单封邮件起草回复，或为重要客户创建回复草稿。",
            Organize => "在本机添加星标、设置邮件四象限。",
            Move => "允许垃圾邮件过滤规则将命中的邮件移入本地垃圾箱。",
            Archive => "将译文和摘要关联到原邮件，将报告存入智能报告。",
            Send => "AI 只能准备草稿。必须由你在写信窗口核对并发送。",
            Delete => "未向 AI 开放移至已删除的工具。",
            Purge => "AI 无法永久删除邮件。",
            Attachments => "仅在本机解析发票、ICS 会议邀请及图片中的文字和二维码，不上传文件。",
            SaveFile => "将识别出的发票附件副本保存到本机归档。",
            Tasks => "从邮件生成待确认事项或创建会议提醒。手动添加不受影响。",
            Read => "向当前模型提供所选邮件的发件地址、主题、时间和正文，正文合计最多 12,000 字。",
            Analyze => {
                "收件规则和报告可向当前模型提供联系人、时间、主题和正文片段。每封正文或每份报告最多 3,000 字。"
            }
        }
    }
    /// 返回不可由用户配置放宽的判定。
    pub fn fixed(self) -> Option<Decision> {
        match self {
            Send => Some(Decision::Ask),
            Delete | Purge => Some(Decision::Deny),
            _ => None,
        }
    }
}
/// 单次权限检查的结论。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// 无条件拒绝。
    Deny,
    /// 需要用户明确确认。
    Ask,
    /// 允许进入下一层检查。
    Allow,
}
impl Decision {
    /// 展示当前权限等级。
    pub fn label(self) -> &'static str {
        match self {
            Self::Deny => "禁止",
            Self::Ask => "每次询问",
            Self::Allow => "允许",
        }
    }
}
/// 一组可直接套用的授权范围。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// 关闭可选权限。
    Off,
    /// 只开放查看能力。
    View,
    /// 辅助用户交互操作。
    Assist,
    /// 允许部分自动化处理。
    Auto,
}
impl Preset {
    /// 权限模板的显示顺序。
    pub const ALL: [Self; 4] = [Self::Off, Self::View, Self::Assist, Self::Auto];
    /// 显示预设名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "全部关闭",
            Self::View => "仅查看",
            Self::Assist => "辅助办公",
            Self::Auto => "自动处理",
        }
    }
    /// 查询模板为指定操作分配的等级。
    fn level(self, c: Capability) -> Decision {
        use Decision::*;
        match self {
            Self::Off => Deny,
            Self::View => {
                if c == MailRead {
                    Allow
                } else {
                    Deny
                }
            }
            Self::Assist => {
                if matches!(c, MailRead | Reply) {
                    Allow
                } else {
                    Ask
                }
            }
            Self::Auto => Allow,
        }
    }
}

/// 全局授权及来源和邮箱限制。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "SavedAccess")]
pub struct Access {
    /// 隐私与用量控制项。
    pub controls: super::Controls,
    /// 可以直接请求的操作。
    pub allowed: BTreeSet<Capability>,
    /// 需逐次确认的操作。
    pub ask: BTreeSet<Capability>,
    /// 是否按需提供邮件内容。
    pub on_demand: bool,
    /// 按邮箱键追加的限制。
    pub mailboxes: BTreeMap<String, Limits>,
    /// 按触发途径追加的限制。
    pub sources: BTreeMap<Source, Limits>,
}
/// 用于旧设置兼容的存储格式。
#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedAccess {
    /// 已保存的隐私与预算规则。
    controls: super::Controls,
    /// 明确放行的操作。
    allowed: BTreeSet<Capability>,
    /// 明确要求确认的操作。
    ask: Option<BTreeSet<Capability>>,
    /// 持久化的按需读取选项。
    on_demand: bool,
    /// 按邮箱保存的附加限制。
    mailboxes: BTreeMap<String, Limits>,
    /// 按调用来源保存的附加限制。
    sources: BTreeMap<Source, Limits>,
}
impl From<SavedAccess> for Access {
    /// 将持久化配置恢复为有效授权。
    fn from(old: SavedAccess) -> Self {
        let mut allowed = old.allowed;
        // 旧版七项权限没有 ask 字段。拆分时保留模型用途，禁止在后续读档时复活被撤销的权限。
        if old.ask.is_none() {
            if allowed.contains(&Read)
                || allowed.contains(&Analyze)
                || allowed.contains(&Attachments)
            {
                allowed.insert(MailRead);
            }
            if allowed.contains(&Organize) {
                allowed.insert(Move);
            }
            if allowed.contains(&Archive) {
                allowed.insert(SaveFile);
            }
        }
        let ask = old.ask.unwrap_or_default();
        allowed.retain(|c| !ask.contains(c) && c.fixed().is_none());
        Self {
            controls: old.controls,
            allowed,
            ask,
            on_demand: old.on_demand,
            mailboxes: old.mailboxes,
            sources: old.sources,
        }
    }
}
impl Access {
    /// 只解析一次。结果不含其他账号或来源的配置，不写回偏好。
    pub fn scoped<'a>(&self, owners: impl IntoIterator<Item = &'a str>, source: Source) -> Self {
        let owners: Vec<_> = owners.into_iter().collect();
        let mut controls = self.controls.clone();
        for owner in &owners {
            if let Some(extra) = self.controls.owners.get(*owner) {
                controls.privacy.restrict(extra);
            }
        }
        controls.owners.clear();
        let mut access = Self {
            controls,
            allowed: self.allowed.clone(),
            ask: self.ask.clone(),
            on_demand: self.on_demand,
            ..Default::default()
        };
        for limits in self.sources.get(&source).into_iter().chain(
            owners
                .into_iter()
                .filter_map(|owner| self.mailboxes.get(owner)),
        ) {
            for (&cap, &d) in limits {
                access.set(cap, access.decision(cap).min(d));
            }
        }
        access
    }

    /// 结合固定限制确定操作等级。
    pub fn decision(&self, c: Capability) -> Decision {
        c.fixed().unwrap_or_else(|| {
            if self.ask.contains(&c) {
                Decision::Ask
            } else if self.allowed.contains(&c) {
                Decision::Allow
            } else {
                Decision::Deny
            }
        })
    }
    /// 改变指定权限并移除冲突配置。
    pub fn set(&mut self, c: Capability, d: Decision) {
        if c.fixed().is_some() {
            return;
        }
        self.allowed.remove(&c);
        self.ask.remove(&c);
        match d {
            Decision::Allow => {
                self.allowed.insert(c);
            }
            Decision::Ask => {
                self.ask.insert(c);
            }
            Decision::Deny => {}
        }
    }
    /// 是否无需确认即可继续。
    pub fn allows(&self, c: Capability) -> bool {
        self.decision(c) == Decision::Allow
    }
    /// 是否可以向用户申请授权。
    pub fn can_request(&self, c: Capability) -> bool {
        self.decision(c) != Decision::Deny
    }
    /// 合并所需操作并取最严格结论。
    pub fn check(&self, needs: &[Capability]) -> Decision {
        needs
            .iter()
            .map(|&c| self.decision(c))
            .min()
            .unwrap_or(Decision::Allow)
    }
    /// 将预设权限应用到当前设置。
    pub fn apply(&mut self, preset: Preset) {
        for r in [Resource::Mail, Resource::Attachment, Resource::Todo] {
            for &c in Capability::group(r) {
                self.set(c, preset.level(c));
            }
        }
        if preset == Preset::Off {
            for &c in Capability::group(Resource::Model)
                .iter()
                .chain(Capability::group(Resource::Provider))
            {
                self.set(c, Decision::Deny);
            }
        }
    }
    /// 识别当前配置对应的模板。
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|&p| {
            let mut copy = self.clone();
            copy.apply(p);
            &copy == self
        })
    }
    /// 生成待确认操作的说明。
    pub fn requested(&self, needs: &[Capability]) -> String {
        needs
            .iter()
            .filter(|&&c| self.decision(c) == Decision::Ask)
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join("、")
    }
}

/// 桌面权限记录的固定语义。仅用于展示，不参与权限决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditEvent {
    /// 草稿翻译 · 仅本次允许。
    Translate,
    /// 更新设置 · 安全防护与全局权限。
    Security,
    /// 更新设置 · 邮件自动化与全局权限。
    Automation,
    /// 更新设置 · 用量限额。
    Budget,
    /// 更新设置 · 数据保护。
    Privacy,
    /// 更新设置 · 日志保留。
    Retention,
    /// 更新设置 · 按需读取。
    Demand,
    /// 更新设置 · 操作权限。
    Permissions,
}
impl AuditEvent {
    /// 稳定动作与结果码，保留旧客户端能直接阅读的原文。
    fn fields(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Translate => ("draft.allow_once", "草稿翻译", "仅本次允许"),
            Self::Security => ("settings.security", "更新设置", "安全防护与全局权限"),
            Self::Automation => ("settings.automation", "更新设置", "邮件自动化与全局权限"),
            Self::Budget => ("settings.budget", "更新设置", "用量限额"),
            Self::Privacy => ("settings.privacy", "更新设置", "数据保护"),
            Self::Retention => ("settings.retention", "更新设置", "日志保留"),
            Self::Demand => ("settings.demand", "更新设置", "按需读取"),
            Self::Permissions => ("settings.permissions", "更新设置", "操作权限"),
        }
    }
    /// 只在产生记录时写入标识，不回填历史记录。
    pub fn entry(self, time: i64) -> AuditEntry {
        let (code, action, result) = self.fields();
        AuditEntry {
            time,
            code: Some(code.into()),
            action: action.into(),
            result: result.into(),
        }
    }
}
impl AuditEntry {
    /// 旧记录须精确匹配动作与结果。未知代码不按旧文案降级。
    pub fn event(&self) -> Option<AuditEvent> {
        use AuditEvent::*;
        [
            Translate,
            Security,
            Automation,
            Budget,
            Privacy,
            Retention,
            Demand,
            Permissions,
        ]
        .into_iter()
        .find(|v| {
            let (code, action, result) = v.fields();
            self.code
                .as_deref()
                .map_or(self.action == action && self.result == result, |value| {
                    value == code
                })
        })
    }
}
/// 供用户复核的权限变更记录。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEntry {
    /// 可扩展的动作与结果码。未知值随原件保留。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// 发生时间戳。
    pub time: i64,
    /// 本次授权操作的摘要。
    pub action: String,
    /// 处理后的可见结论。
    pub result: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, RuleId, Settings};

    /// 应用模板不得开启共享或高风险操作。
    #[test]
    fn templates_never_enable_sharing_or_high_risk_tools() {
        let mut a = Access::default();
        for p in Preset::ALL {
            a.apply(p);
            assert_eq!(a.preset(), Some(p));
            assert!(!a.can_request(Read) && !a.can_request(Analyze));
            for c in [Delete, Send, Purge] {
                a.set(c, Decision::Allow);
                assert!(!a.allows(c));
            }
        }
        a.set(Read, Decision::Ask);
        a.apply(Preset::Assist);
        assert_eq!(a.decision(Read), Decision::Ask);
        assert_eq!(a.decision(Move), Decision::Ask);
        a.set(Move, Decision::Allow);
        assert!(a.preset().is_none());
        a.apply(Preset::Off);
        assert_eq!(a, Access::default());
    }
    /// 兼容迁移不得恢复已撤回权限。
    #[test]
    fn migration_keeps_old_purposes_and_never_restores_a_revoked_grant() {
        let mut s = Settings::decode(
            r#"{"keys":[],"access":{"on_demand":true,"allowed":["read","reply","organize"]}}"#,
        )
        .unwrap();
        assert!(s.effective().read && s.effective().reply && s.effective().on_demand);
        assert!(s.access.allows(Move) && !s.access.can_request(Analyze));
        s.access.set(Move, Decision::Deny);
        s.access.set(MailRead, Decision::Deny);
        let restored = Settings::decode(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!restored.effective().read && !restored.access.can_request(Move));
        let local=Settings::decode(r#"{"keys":[],"access":{"allowed":["attachments","archive"]},"automation":{"enabled":["invoice"]}}"#).unwrap();
        assert!(
            local.effective().invoice
                && !local.effective().read
                && !local.access.can_request(Analyze)
        );
    }

    /// 待确认不等于允许，拒绝优先。
    #[test]
    fn ask_does_not_grant_and_deny_wins() {
        let mut s = Settings::default();
        s.access.apply(Preset::Assist);
        s.access.set(Read, Decision::Ask);
        let needs = Kind::Summary.conversation_needs();
        assert!(!s.effective().read && s.candidates(None).read);
        let approved = s.for_approved_operation(needs).unwrap();
        assert!(approved.effective().read && !s.effective().read);
        assert!(!approved.access.allows(Organize));
        assert_eq!(s.access.check(RuleId::Spam.required()), Decision::Deny);
        assert!(s.for_approved_operation(RuleId::Spam.required()).is_none());
        assert!(s.for_approved_operation(&[Send]).is_none());
    }
}
