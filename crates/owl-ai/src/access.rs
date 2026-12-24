//! 全局能力、规则开关和邮箱范围分别存储。进入任务队列和模型前解析出有效权限。
//! @author Andersen
use super::{Access, Automation, Capability, Decision, Kind, Permissions, RuleId, Settings};
impl Kind {
    // A conversation may still summarize when local persistence is forbidden.
    pub fn assistant_needs(self, count: usize, access: &Access) -> &'static [Capability] {
        use Capability::*;
        if count == 0 {
            &[]
        } else if count == 1
            && matches!(self, Self::Summary | Self::TranslateMail)
            && access.check(&[Archive]) != Decision::Deny
        {
            &[MailRead, Read, Archive]
        } else {
            self.conversation_needs()
        }
    }
    /// 会话请求依赖的最小授权集。
    pub fn conversation_needs(self) -> &'static [Capability] {
        use Capability::*;
        match self {
            Self::Reply => &[MailRead, Read, Reply],
            Self::Chat | Self::Tasks | Self::Summary | Self::TranslateMail => &[MailRead, Read],
            _ => &[],
        }
    }
}
impl RuleId {
    /// 设置页中规则的排列顺序。
    pub const ALL: [Self; 14] = [
        Self::Security,
        Self::ImageSafety,
        Self::Threat,
        Self::Spam,
        Self::Quadrant,
        Self::Extract,
        Self::Translate,
        Self::Invoice,
        Self::Meeting,
        Self::Client,
        Self::Daily,
        Self::Weekly,
        Self::Retry,
        Self::Confirm,
    ];
    /// 运行规则的基础权限。
    pub fn required(self) -> &'static [Capability] {
        use Capability::*;
        match self {
            Self::Security => &[MailRead],
            Self::ImageSafety => &[MailRead, Attachments],
            Self::Threat => &[MailRead, Analyze],
            Self::Spam => &[MailRead, Analyze, Move],
            Self::Quadrant => &[MailRead, Analyze, Organize],
            Self::Extract => &[MailRead, Analyze, Tasks],
            Self::Invoice => &[MailRead, Attachments, SaveFile],
            Self::Translate | Self::Daily | Self::Weekly => &[MailRead, Analyze, Archive],
            Self::Client => &[MailRead, Analyze, Read, Reply, Organize],
            Self::Meeting => &[MailRead, Tasks], // ICS 与模型分支分别检查附件和分析权限。
            Self::Retry | Self::Confirm => &[],
        }
    }
    /// 按日历处理方式补充所需权限。
    pub fn needs(self, calendar: bool) -> &'static [Capability] {
        use Capability::*;
        match self {
            Self::Meeting if calendar => &[MailRead, Tasks, Attachments],
            Self::Meeting => &[MailRead, Tasks, Analyze],
            _ => self.required(),
        }
    }
    /// 用户可见的规则名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Security => "邮件安全检测",
            Self::ImageSafety => "图片与二维码检测",
            Self::Threat => "AI 增强防护",
            Self::Spam => "垃圾邮件过滤",
            Self::Quadrant => "邮件四象限分类",
            Self::Extract => "自动提取待办",
            Self::Translate => "英文邮件翻译与总结",
            Self::Invoice => "发票附件归档",
            Self::Meeting => "会议提醒",
            Self::Client => "重要客户加星并起草回复",
            Self::Daily => "昨日重要邮件汇总",
            Self::Weekly => "本周工作报告",
            Self::Retry => "临时失败重试",
            Self::Confirm => "发送确认",
        }
    }
    /// 汇总尚未获准的操作名。
    pub fn missing(self, access: &Access) -> Vec<&'static str> {
        let mut missing: Vec<_> = self
            .required()
            .iter()
            .filter(|&&c| !access.can_request(c))
            .map(|c| c.label())
            .collect();
        if self == Self::Meeting
            && !access.can_request(Capability::Attachments)
            && !access.can_request(Capability::Analyze)
        {
            missing.push("读取附件或自动化与报告数据");
        }
        missing
    }
    /// 判断是否涉及模型调用。
    pub fn uses_model(self) -> bool {
        self.required().contains(&Capability::Analyze)
    }
}

impl Automation {
    /// 只切换规则开关，保留授权范围。
    pub fn toggle(&mut self, id: RuleId) {
        if !self.enabled.remove(&id) {
            self.enabled.insert(id);
        }
    }
}

impl Settings {
    /// 限制到指定邮箱和调用来源。
    pub fn scoped<'a>(
        &self,
        owners: impl IntoIterator<Item = &'a str>,
        source: super::Source,
    ) -> Self {
        Self {
            access: self.access.scoped(owners, source),
            ..self.clone()
        }
    }

    // 迁移时只为旧版已启用的规则恢复所需能力，绝不隐式启用对话读取、回复或新规则。
    pub(super) fn migrate_access(&mut self, p: Permissions) {
        use Capability::*;
        use RuleId::*;
        if p.read {
            self.access.allowed.extend([MailRead, Read]);
        }
        if p.reply && p.read {
            self.access.allowed.insert(Reply);
        }
        self.access.on_demand = p.read && p.on_demand;
        for (id, enabled) in [
            (Spam, p.spam),
            (Quadrant, p.prioritize),
            (Extract, p.extract),
            (Translate, p.translate),
            (Invoice, p.invoice),
            (Meeting, p.meeting),
            (Client, p.client),
            (Daily, p.daily),
            (Weekly, p.weekly),
            (Retry, p.retry),
            (Confirm, p.confirm_send),
        ] {
            if !enabled {
                continue;
            }
            self.automation.enabled.insert(id);
            if id == Client && !(p.read && p.reply) {
                continue;
            }
            self.access.allowed.extend(id.required());
            if id == Meeting {
                self.access.allowed.extend([Attachments, Analyze]);
            }
        }
    }
    /// 解析当前有效的用途权限。
    pub fn effective(&self) -> Permissions {
        self.resolve_grants(None, false)
    }
    /// 按邮箱排除未启用的规则。
    pub fn grants_for(&self, owner: &str) -> Permissions {
        self.resolve_grants(Some(owner), false)
    }
    // 仅供界面和调度筛选候选。模型请求及落库使用严格授权。
    pub fn candidates(&self, owner: Option<&str>) -> Permissions {
        self.resolve_grants(owner, true)
    }
    /// 判断请求能否直接执行。
    pub fn available(&self, k: Kind) -> bool {
        self.current().is_some() && self.candidates(None).permits(k)
    }
    /// 操作调用方必须先取得本次确认。只应用到该次调用的副本，禁止保存。
    pub fn for_approved_operation(&self, needs: &[Capability]) -> Option<Self> {
        if self.access.check(needs) == Decision::Deny || needs.iter().any(|c| c.fixed().is_some()) {
            return None;
        }
        let mut copy = self.clone();
        copy.access.controls.approval_context = Some(self.context_revision());
        for &c in needs {
            copy.access.set(c, Decision::Allow);
        }
        Some(copy)
    }
    /// 区分规划阶段的候选权限和执行授权。
    fn resolve_grants(&self, owner: Option<&str>, planning: bool) -> Permissions {
        let scoped = owner.map(|key| self.access.scoped([key], super::Source::Incoming));
        let access = scoped.as_ref().unwrap_or(&self.access);
        let ok = |c| access.allows(c) || (planning && access.can_request(c));
        use Capability::*;
        use RuleId::*;
        let on = |id: RuleId| {
            self.automation.enabled.contains(&id)
                && owner.is_none_or(|key| self.automation.includes(id, key))
                && id.required().iter().all(|&c| ok(c))
        };
        let read = ok(MailRead) && ok(Read);
        Permissions {
            read,
            on_demand: read && self.access.on_demand,
            reply: read && ok(Reply),
            security: on(Security),
            images: on(ImageSafety) && cfg!(target_os = "macos"),
            threat: on(Threat),
            spam: on(Spam),
            prioritize: on(Quadrant),
            extract: on(Extract),
            translate: on(Translate),
            invoice: on(Invoice),
            meeting: on(Meeting) && ok(Analyze),
            calendar: on(Meeting) && ok(Attachments),
            client: on(Client),
            daily: on(Daily),
            weekly: on(Weekly),
            retry: on(Retry),
            confirm_send: on(Confirm),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 验证保存单封邮件还需写入授权。
    #[test]
    fn single_message_saving_respects_the_separate_write_decision() {
        use Capability::*;
        let mut access = Access::default();
        for decision in [Decision::Deny, Decision::Ask, Decision::Allow] {
            access.set(Archive, decision);
            for k in [Kind::Summary, Kind::TranslateMail] {
                assert_eq!(
                    k.assistant_needs(1, &access).contains(&Archive),
                    decision != Decision::Deny
                );
                assert_eq!(k.assistant_needs(2, &access), &[MailRead, Read]);
            }
            assert_eq!(Kind::Chat.assistant_needs(1, &access), &[MailRead, Read]);
            assert!(Kind::Chat.assistant_needs(0, &access).is_empty());
        }
    }
    /// 旧规则迁移不得扩大会话读取范围。
    #[test]
    fn legacy_rules_migrate_without_turning_on_conversation_access() {
        let mut s = Settings::decode(
            r#"{"keys":[],"permissions":{"invoice":true,"spam":true,"read":false}}"#,
        )
        .unwrap();
        assert!(s.effective().invoice && s.effective().spam && !s.effective().read);
        assert!(!s.effective().translate && !s.effective().reply);
        s.access.allowed.remove(&Capability::Move);
        let roundtrip = Settings::decode(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(roundtrip.automation.enabled.contains(&RuleId::Spam));
        assert!(!roundtrip.effective().spam && roundtrip.effective().invoice);
        assert_eq!(RuleId::Spam.missing(&roundtrip.access), vec!["移动邮件"]);
    }

    /// 同时检查规则开关和用户授权。
    #[test]
    fn every_rule_needs_both_its_switch_and_access() {
        let mut s = Settings::default();
        s.automation.enabled.extend(RuleId::ALL);
        assert_eq!(
            s.effective(),
            Permissions {
                retry: true,
                confirm_send: true,
                ..Default::default()
            }
        );
        s.access.allowed.extend([
            Capability::MailRead,
            Capability::Move,
            Capability::SaveFile,
            Capability::Read,
            Capability::Reply,
            Capability::Analyze,
            Capability::Organize,
            Capability::Archive,
            Capability::Tasks,
            Capability::Attachments,
        ]);
        assert!(
            RuleId::ALL
                .into_iter()
                .all(|id| id.missing(&s.access).is_empty())
        );
        assert!(s.effective().client && s.effective().calendar && s.effective().meeting);
        s.automation.enabled.clear();
        assert_eq!(
            s.effective(),
            Permissions {
                read: true,
                reply: true,
                ..Default::default()
            }
        );
    }
}
