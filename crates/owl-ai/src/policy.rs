//! 权限目录。能力是受支持的资源和操作组合，模型数据出口按用途单独授权。
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Assistant,
    Incoming,
    ManualReport,
    Scheduled,
}

impl Source {
    pub const ALL: [Self; 4] = [
        Self::Assistant,
        Self::Incoming,
        Self::ManualReport,
        Self::Scheduled,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Assistant => "助手对话",
            Self::Incoming => "收件规则",
            Self::ManualReport => "手动报告",
            Self::Scheduled => "定时报告",
        }
    }
}
pub type Limits = BTreeMap<Capability, Decision>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Provider,
    Mail,
    Attachment,
    Todo,
    Model,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    ProviderStar,
    ProviderJunk,
    MailRead,
    Reply,
    Organize,
    Move,
    Archive,
    Send,
    Delete,
    Purge,
    Attachments,
    SaveFile,
    Tasks,
    Read,
    Analyze,
}
use Capability::*;

impl Capability {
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
    pub fn fixed(self) -> Option<Decision> {
        match self {
            Send => Some(Decision::Ask),
            Delete | Purge => Some(Decision::Deny),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Deny,
    Ask,
    Allow,
}
impl Decision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Deny => "禁止",
            Self::Ask => "每次询问",
            Self::Allow => "允许",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Off,
    View,
    Assist,
    Auto,
}
impl Preset {
    pub const ALL: [Self; 4] = [Self::Off, Self::View, Self::Assist, Self::Auto];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "全部关闭",
            Self::View => "仅查看",
            Self::Assist => "辅助办公",
            Self::Auto => "自动处理",
        }
    }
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

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "SavedAccess")]
pub struct Access {
    pub controls: super::Controls,
    pub allowed: BTreeSet<Capability>,
    pub ask: BTreeSet<Capability>,
    pub on_demand: bool,
    pub mailboxes: BTreeMap<String, Limits>,
    pub sources: BTreeMap<Source, Limits>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedAccess {
    controls: super::Controls,
    allowed: BTreeSet<Capability>,
    ask: Option<BTreeSet<Capability>>,
    on_demand: bool,
    mailboxes: BTreeMap<String, Limits>,
    sources: BTreeMap<Source, Limits>,
}
impl From<SavedAccess> for Access {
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
    pub fn allows(&self, c: Capability) -> bool {
        self.decision(c) == Decision::Allow
    }
    pub fn can_request(&self, c: Capability) -> bool {
        self.decision(c) != Decision::Deny
    }
    pub fn check(&self, needs: &[Capability]) -> Decision {
        needs
            .iter()
            .map(|&c| self.decision(c))
            .min()
            .unwrap_or(Decision::Allow)
    }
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
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|&p| {
            let mut copy = self.clone();
            copy.apply(p);
            &copy == self
        })
    }
    pub fn requested(&self, needs: &[Capability]) -> String {
        needs
            .iter()
            .filter(|&&c| self.decision(c) == Decision::Ask)
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join("、")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEntry {
    pub time: i64,
    pub action: String,
    pub result: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, RuleId, Settings};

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
