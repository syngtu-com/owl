//! 收件技能注册表。声明触发范围、顺序和幂等条件，不持有数据库或模型客户端。
//! @author Andersen
pub mod flows;
pub mod vision;

/// 本地收件前置技能。仅检查已授权读取的文本、附件名称和 MIME 解析特征。
pub fn security(mail: &Mail) -> owl_core::safety::Findings {
    use owl_core::safety::{Risk, executable};
    let mut result = mail.html_signals.clone().unwrap_or_default();
    result.local = true;
    result.text(&mail.subject);
    result.text(&mail.body);
    if mail.files.iter().any(|f| executable(&f.name)) {
        result.risks.insert(Risk::Attachment);
    }
    result
}
use anyhow::Result;
use owl_ai::{self as ai, Kind};
use owl_core::model::{Folder, Mail};
use owl_tasks::{Analysis, Change, PlannerData, Quadrant, Source, Todo};

/// 触发收件技能的入口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// 正常接收新邮件。
    Received,
    /// 用户指定的历史补处理。
    Backfill,
    /// 单独检查垃圾邮件。
    SpamScan,
}

/// 内置处理步骤的注册信息。
#[derive(Clone, Copy)]
pub struct Skill {
    /// 稳定的技能编号。
    pub id: &'static str,
    /// 对应的模型任务类型。
    pub kind: Kind,
    /// 收件流程中的执行顺序。
    pub priority: u8,
    /// 执行前需要满足的条件。
    ready: fn(&Mail, Analysis) -> bool,
    /// 将模型响应转为受限的业务结果。
    decode: fn(&Mail, &str) -> Result<Effect>,
}
/// 允许提交给宿主的候选变化。
pub enum Effect {
    /// 垃圾邮件判定结果。
    Verdict(bool),
    /// 待办优先级建议。
    Priority(Quadrant),
    /// 待用户确认的候选事项。
    Suggestions(Vec<Todo>),
}

/// 内置收件技能与顺序表。
pub const REGISTRY: &[Skill] = &[
    Skill {
        id: "mail.spam",
        kind: Kind::Spam,
        priority: 10,
        ready: |m, _| m.can_scan(),
        decode: |_, s| Ok(Effect::Verdict(ai::classify(s)?)),
    },
    Skill {
        id: "mail.quadrant",
        kind: Kind::Prioritize,
        priority: 20,
        ready: |_, a| a.quadrant.is_none(),
        decode: |_, s| Ok(Effect::Priority(owl_tasks::quadrant(s)?)),
    },
    Skill {
        id: "mail.todos",
        kind: Kind::AutoTasks,
        priority: 30,
        ready: |_, a| !a.extracted,
        decode: |m, s| {
            Ok(Effect::Suggestions(owl_tasks::proposals(
                s,
                &Source::of(m),
            )?))
        },
    },
];

/// 按触发入口选择适用步骤。
pub fn steps(trigger: Trigger, permissions: ai::Permissions) -> impl Iterator<Item = Skill> {
    REGISTRY.iter().copied().filter(move |skill| {
        (trigger != Trigger::SpamScan || skill.kind == Kind::Spam)
            && permissions.permits(skill.kind)
    })
}

impl Skill {
    /// 判断邮件是否仍满足处理条件。
    pub fn ready(self, mail: &Mail, state: Analysis) -> bool {
        mail.folder == Folder::Inbox && (self.ready)(mail, state)
    }
    /// 按技能约定解析响应。
    pub fn decode(self, mail: &Mail, reply: &str) -> Result<Effect> {
        (self.decode)(mail, reply)
    }
}

/// 根据目录和已有结果筛选候选邮件。
pub fn eligible(mail: &Mail, state: Analysis, permissions: ai::Permissions) -> bool {
    steps(Trigger::Backfill, permissions).any(|skill| skill.ready(mail, state))
}

/// 应用返回值之前再次检查手动分类和待办变更，避免覆盖在途用户操作。
pub fn change(data: &PlannerData, mail: &Mail, effect: Effect) -> Option<Change> {
    let mut flags = data.analysis(mail);
    let mut change = Change::default();
    match effect {
        Effect::Priority(q) if flags.quadrant.is_none() => flags.quadrant = Some(q),
        Effect::Suggestions(items) if !flags.extracted => {
            change.put = data.candidates(items, false);
            flags.extracted = true;
        }
        _ => return None,
    }
    change.label = Some((mail.owner.clone(), mail.id.clone(), flags));
    Some(change)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 注册标识唯一且优先级严格有序。
    #[test]
    fn registry_has_unique_ids_and_strict_priority_order() {
        let mut ids = std::collections::HashSet::new();
        assert!(
            REGISTRY
                .iter()
                .all(|skill| !skill.id.is_empty() && ids.insert(skill.id))
        );
        assert!(
            REGISTRY
                .windows(2)
                .all(|pair| pair[0].priority < pair[1].priority)
        );
        let p = ai::Permissions {
            spam: true,
            prioritize: true,
            extract: true,
            ..Default::default()
        };
        assert_eq!(
            steps(Trigger::SpamScan, p)
                .map(|s| s.kind)
                .collect::<Vec<_>>(),
            [Kind::Spam]
        );
    }

    /// 补处理跳过已完成步骤和不适用目录。
    #[test]
    fn backfill_skips_completed_skills_and_other_folders() {
        let mut m = owl_core::sample::letters().remove(0);
        let mut p = ai::Permissions::default();
        let mut a = Analysis::default();
        assert!(!eligible(&m, a, p));
        p.prioritize = true;
        assert!(eligible(&m, a, p));
        a.quadrant = Some(Quadrant::Q4);
        assert!(!eligible(&m, a, p));
        p.extract = true;
        assert!(eligible(&m, a, p));
        a.extracted = true;
        assert!(!eligible(&m, a, p));
        p.spam = true;
        assert!(eligible(&m, a, p));
        m.apply_verdict(true);
        assert!(!eligible(&m, Analysis::default(), p));
    }
}
