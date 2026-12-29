//! 只读演算。共用正式版的来源、模型、预算和联动检查，不读取邮件或登录凭据。
//! @author Andersen
use crate::{
    ai::{self, Capability as C, Decision, Kind, RuleId, Source},
    assistant::AssistantService,
    model::Profiles,
};
use std::time::{SystemTime, UNIX_EPOCH};

/// 预演操作的固定标识。顺序与现有选择及权限判定保持一致。
#[derive(Clone, Copy)]
pub enum PreviewAction {
    /// 总结邮件。
    Summary,
    /// 起草回复。
    Reply,
    /// 提取待办。
    Tasks,
    /// 发送邮件。
    Send,
    /// 删除邮件。
    Delete,
    /// 永久删除。
    Purge,
    /// 垃圾邮件过滤。
    Spam,
    /// 邮件四象限分类。
    Quadrant,
    /// 自动提取待办。
    Extract,
    /// 英文邮件翻译与总结。
    Translate,
    /// 发票附件归档。
    Invoice,
    /// 会议提醒 · ICS。
    Ics,
    /// 会议提醒 · 正文。
    Body,
    /// 重要客户加星并起草回复。
    Client,
    /// 同步星标。
    Star,
    /// 同步垃圾邮件。
    Junk,
    /// 邮件安全检测。
    Security,
    /// 图片与二维码检测。
    ImageSafety,
    /// AI 增强防护。
    Threat,
    /// 昨日重要邮件汇总。
    Daily,
    /// 本周工作报告。
    Weekly,
}
impl PreviewAction {
    /// 旧界面使用的中文名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Summary => "总结邮件",
            Self::Reply => "起草回复",
            Self::Tasks => "提取待办",
            Self::Send => "发送邮件",
            Self::Delete => "删除邮件",
            Self::Purge => "永久删除",
            Self::Spam => "垃圾邮件过滤",
            Self::Quadrant => "邮件四象限分类",
            Self::Extract => "自动提取待办",
            Self::Translate => "英文邮件翻译与总结",
            Self::Invoice => "发票附件归档",
            Self::Ics => "会议提醒 · ICS",
            Self::Body => "会议提醒 · 正文",
            Self::Client => "重要客户加星并起草回复",
            Self::Star => "同步星标",
            Self::Junk => "同步垃圾邮件",
            Self::Security => "邮件安全检测",
            Self::ImageSafety => "图片与二维码检测",
            Self::Threat => "AI 增强防护",
            Self::Daily => "昨日重要邮件汇总",
            Self::Weekly => "本周工作报告",
        }
    }
}
/// 可选动作、当前序号、所需能力与预计结果。
pub struct Preview {
    /// 当前来源可选的动作名。
    pub actions: Vec<PreviewAction>,
    /// 来源变化后使用校正的操作下标。
    pub index: usize,
    /// 预演涉及的权限。
    pub needs: &'static [C],
    /// 含限制原因的授权判断。
    pub result: ai::Evaluation,
}
/// 使用传入的预览配置，既不更改生效模型，也不扣减预算。
pub fn preview(
    profiles: &Profiles,
    next: &ai::Settings,
    assistant: &AssistantService,
    ledger: &ai::Ledger,
    owner: String,
    src: Source,
    index: usize,
) -> Preview {
    preview_with_notice(profiles, next, assistant, ledger, owner, src, index).0
}
/// 同一轮演算附带可本地化的预算说明和原有位置，不重新查账或检查策略。
pub fn preview_with_notice(
    profiles: &Profiles,
    next: &ai::Settings,
    assistant: &AssistantService,
    ledger: &ai::Ledger,
    owner: String,
    src: Source,
    index: usize,
) -> (Preview, Option<(usize, ai::BudgetNotice)>) {
    let mut notice = None;
    let scope = next.scoped([owner.as_str()], src);
    let actions = match src {
        Source::Assistant => vec![
            PreviewAction::Summary,
            PreviewAction::Reply,
            PreviewAction::Tasks,
            PreviewAction::Send,
            PreviewAction::Delete,
            PreviewAction::Purge,
        ],
        Source::Incoming => vec![
            PreviewAction::Spam,
            PreviewAction::Quadrant,
            PreviewAction::Extract,
            PreviewAction::Translate,
            PreviewAction::Invoice,
            PreviewAction::Ics,
            PreviewAction::Body,
            PreviewAction::Client,
            PreviewAction::Star,
            PreviewAction::Junk,
            PreviewAction::Security,
            PreviewAction::ImageSafety,
            PreviewAction::Threat,
        ],
        _ => vec![PreviewAction::Daily, PreviewAction::Weekly],
    };
    let i = if index < actions.len() { index } else { 0 };
    let automatic = matches!(src, Source::Scheduled | Source::Incoming);
    let (rule, kind, needs): (Option<RuleId>, Option<Kind>, &'static [C]) = match src {
        Source::Assistant => match i {
            0 => (
                None,
                Some(Kind::Summary),
                Kind::Summary.conversation_needs(),
            ),
            1 => (None, Some(Kind::Reply), Kind::Reply.conversation_needs()),
            2 => (None, Some(Kind::Tasks), Kind::Tasks.conversation_needs()),
            3 => (None, None, &[C::Send]),
            4 => (None, None, &[C::Delete]),
            _ => (None, None, &[C::Purge]),
        },
        Source::Incoming => {
            let r = [
                RuleId::Spam,
                RuleId::Quadrant,
                RuleId::Extract,
                RuleId::Translate,
                RuleId::Invoice,
                RuleId::Meeting,
                RuleId::Meeting,
                RuleId::Client,
                RuleId::Client,
                RuleId::Spam,
                RuleId::Security,
                RuleId::ImageSafety,
                RuleId::Threat,
            ][i];
            let k = [
                Some(Kind::Spam),
                Some(Kind::Prioritize),
                Some(Kind::AutoTasks),
                Some(Kind::Translate),
                None,
                None,
                Some(Kind::Meeting),
                Some(Kind::ClientReply),
                None,
                None,
                None,
                None,
                Some(Kind::Threat),
            ][i];
            (Some(r), k, r.needs(i == 5))
        }
        _ => {
            let (r, k) = if i == 0 {
                (RuleId::Daily, Kind::Daily)
            } else {
                (RuleId::Weekly, Kind::Weekly)
            };
            (Some(r), Some(k), r.required())
        }
    };
    let mut result = if let Some(r) = rule {
        let mut simulated = scope.clone();
        if src == Source::ManualReport {
            simulated.automation.enabled.insert(r);
        }
        simulated.evaluate_rule(&owner, r, i == 5)
    } else {
        scope.evaluate(needs)
    };
    if !profiles.can_process(&owner) {
        result.restrict(Decision::Deny, ai::CheckReason::DisabledAccount);
    }
    if src == Source::Incoming && matches!(i, 8 | 9) {
        let (op, c) = if i == 8 {
            (crate::link::Operation::Star(true), C::ProviderStar)
        } else {
            (crate::link::Operation::Junk(true), C::ProviderJunk)
        };
        let extra = scope.evaluate(&[c]);
        for reason in extra.reasons {
            result.restrict(extra.decision, reason);
        }
        if !profiles.links.get(&owner).is_some_and(|l| l.allows(op))
            || !profiles.vault.contains_key(&owner)
        {
            result.restrict(Decision::Deny, ai::CheckReason::Link);
        }
    }
    if let Some(k) = kind {
        if !assistant.allows(k) {
            result.restrict(Decision::Deny, ai::CheckReason::Product);
        }
        if let Some(key) = next.current() {
            let status = ledger.status(
                &next.access.controls,
                key.usage_id(),
                automatic,
                &ai::day(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs() as i64,
                ),
            );
            if !status.message.is_empty() {
                notice = status.notice.map(|facts| (result.reasons.len(), facts));
                result.restrict(
                    if status.paused {
                        Decision::Deny
                    } else {
                        Decision::Allow
                    },
                    ai::CheckReason::Budget(status.message),
                );
            }
        }
    }
    for &cap in needs {
        for (account, limits) in [
            (true, next.access.mailboxes.get(&owner)),
            (false, next.access.sources.get(&src)),
        ] {
            if let Some(v) = limits.and_then(|l| l.get(&cap)) {
                result.reasons.push(ai::CheckReason::Limit(
                    account,
                    cap,
                    *v,
                    next.access.decision(cap),
                ));
            }
        }
    }

    (
        Preview {
            actions,
            index: i,
            needs,
            result,
        },
        notice,
    )
}
