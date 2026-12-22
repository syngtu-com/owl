//! 收件技能注册表。声明触发范围、顺序和幂等条件，不持有数据库或模型客户端。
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Received,
    Backfill,
    SpamScan,
}

#[derive(Clone, Copy)]
pub struct Skill {
    pub id: &'static str,
    pub kind: Kind,
    pub priority: u8,
    ready: fn(&Mail, Analysis) -> bool,
    decode: fn(&Mail, &str) -> Result<Effect>,
}
pub enum Effect {
    Verdict(bool),
    Priority(Quadrant),
    Suggestions(Vec<Todo>),
}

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

pub fn steps(trigger: Trigger, permissions: ai::Permissions) -> impl Iterator<Item = Skill> {
    REGISTRY.iter().copied().filter(move |skill| {
        (trigger != Trigger::SpamScan || skill.kind == Kind::Spam)
            && permissions.permits(skill.kind)
    })
}

impl Skill {
    pub fn ready(self, mail: &Mail, state: Analysis) -> bool {
        mail.folder == Folder::Inbox && (self.ready)(mail, state)
    }
    pub fn decode(self, mail: &Mail, reply: &str) -> Result<Effect> {
        (self.decode)(mail, reply)
    }
}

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
