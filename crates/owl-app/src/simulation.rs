//! 只读演算。共用正式版的来源、模型、预算和联动检查，不读取邮件或登录凭据。
//! @author Andersen
use crate::{
    ai::{self, Capability as C, Decision, Kind, RuleId, Source},
    assistant::AssistantService,
    model::Profiles,
};
use std::time::{SystemTime, UNIX_EPOCH};

/// 可选动作、当前序号、所需能力与预计结果。
pub struct Preview {
    /// 当前来源可选的动作名。
    pub actions: Vec<&'static str>,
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
    let scope = next.scoped([owner.as_str()], src);
    let actions = match src {
        Source::Assistant => vec![
            "总结邮件",
            "起草回复",
            "提取待办",
            "发送邮件",
            "删除邮件",
            "永久删除",
        ],
        Source::Incoming => vec![
            "垃圾邮件过滤",
            "邮件四象限分类",
            "自动提取待办",
            "英文邮件翻译与总结",
            "发票附件归档",
            "会议提醒 · ICS",
            "会议提醒 · 正文",
            "重要客户加星并起草回复",
            "同步星标",
            "同步垃圾邮件",
            "邮件安全检测",
            "图片与二维码检测",
            "AI 增强防护",
        ],
        _ => vec!["昨日重要邮件汇总", "本周工作报告"],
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
        result.restrict(Decision::Deny, "请先启用此邮箱");
    }
    if src == Source::Incoming && matches!(i, 8 | 9) {
        let (op, c) = if i == 8 {
            (crate::link::Operation::Star(true), C::ProviderStar)
        } else {
            (crate::link::Operation::Junk(true), C::ProviderJunk)
        };
        let extra = scope.evaluate(&[c]);
        result.restrict(extra.decision, extra.reasons.join("，"));
        if !profiles.links.get(&owner).is_some_and(|l| l.allows(op))
            || !profiles.vault.contains_key(&owner)
        {
            result.restrict(Decision::Deny, "请在邮箱管理保存授权码并开启对应联动");
        }
    }
    if let Some(k) = kind {
        if !assistant.allows(k) {
            result.restrict(Decision::Deny, "当前产品权益未开放该能力");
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
                result.restrict(
                    if status.paused {
                        Decision::Deny
                    } else {
                        Decision::Allow
                    },
                    status.message,
                );
            }
        }
    }
    for &cap in needs {
        for (name, limits) in [
            ("邮箱", next.access.mailboxes.get(&owner)),
            ("来源", next.access.sources.get(&src)),
        ] {
            if let Some(v) = limits.and_then(|l| l.get(&cap)) {
                result.reasons.push(format!(
                    "{name}限制 · {} {}（全局{}）",
                    cap.label(),
                    v.label(),
                    next.access.decision(cap).label()
                ));
            }
        }
    }

    Preview {
        actions,
        index: i,
        needs,
        result,
    }
}
