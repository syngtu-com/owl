//! 请求在当前轮询中得到决定或持久化。等待用户期间不占用执行队列。
//! @author Andersen
use super::*;
use owl_ai::{Decision, RuleId};
use std::borrow::Cow;

/// 只能消费一次的审批答复通道。
pub struct Reply(oneshot::Sender<Option<bool>>);
impl Reply {
    /// 传回用户的同意或拒绝。
    pub fn send(self, allow: bool) -> Result<(), bool> {
        self.0.send(Some(allow)).map_err(|_| allow)
    }
    /// 暂不作出结论并保留处理现场。
    pub fn defer(self) {
        let _ = self.0.send(None);
    }
}
/// 向宿主展示的操作确认请求。
pub struct Review {
    /// 操作所属邮箱。
    pub owner: String,
    /// 即将访问或修改的目标。
    pub target: String,
    /// 原始规则标识。
    pub rule: Option<RuleId>,
    /// 需要用户核对的操作说明。
    pub requested: String,
    /// 本次是否涉及模型传输。
    pub uses_model: bool,
    /// 可延后或提交的答复入口。
    pub reply: Option<Reply>,
}
impl Review {
    /// 当前确认请求的用户可见名称。
    pub fn label(&self) -> &'static str {
        self.rule.map_or("读取收件并匹配规则", RuleId::label)
    }
}
/// 工作流中正在核验的单个步骤。
pub(super) struct Step<'a> {
    /// 保存或恢复审批的本地存储。
    pub db: &'a Store,
    /// 绑定当前目标及授权范围的票据。
    pub ticket: Ticket,
    /// 从已保存审批恢复的用户选择。
    pub answer: Option<bool>,
}
/// 当前步骤的授权去向。
pub(super) enum Gate<'a> {
    /// 使用本次核准的设置继续。
    Approved(Box<Cow<'a, Settings>>),
    /// 用户拒绝或策略阻止执行。
    Denied,
    /// 等待后续明确答复。
    Waiting,
}
impl Step<'_> {
    /// 执行顺序与 skills::steps 和 plan 一致。恢复后不重跑已经拒绝或完成的前序步骤。
    pub fn skip(&self, rule: RuleId) -> bool {
        let order = [
            RuleId::Security,
            RuleId::ImageSafety,
            RuleId::Threat,
            RuleId::Spam,
            RuleId::Quadrant,
            RuleId::Extract,
            RuleId::Invoice,
            RuleId::Meeting,
            RuleId::Client,
            RuleId::Translate,
        ];
        let rank = |r| order.iter().position(|&v| v == r);
        self.answer.is_some()
            && self
                .ticket
                .rule
                .is_some_and(|cursor| rank(rule) < rank(cursor))
    }
    /// 综合固定约束、现有权限和单次审批决定是否继续。
    pub async fn authorize<'a>(
        &self,
        service: &impl Dispatcher,
        settings: &'a Settings,
        rule: Option<RuleId>,
        calendar: bool,
        target: &str,
        emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<Gate<'a>> {
        use owl_ai::Capability::{Analyze, MailRead};
        let owner = &self.ticket.owner;
        if rule.is_some_and(|id| self.skip(id)) {
            return Ok(Gate::Denied);
        }
        if let Some(id) = rule
            && !service.permits_rule(id, self.ticket.origin())
        {
            self.db
                .trace(
                    &self.ticket.run,
                    "running",
                    format!("{} · 扩展策略限制", id.label()),
                )
                .await??;
            return Ok(Gate::Denied);
        }
        let needs = rule.map_or(&[MailRead][..], |r| r.needs(calendar));
        let check = rule.map_or_else(
            || settings.evaluate(needs),
            |id| settings.evaluate_rule(owner, id, calendar),
        );
        let decision = check.decision;
        if decision == Decision::Deny
            && let Some(id) = rule
        {
            self.db
                .trace(
                    &self.ticket.run,
                    "running",
                    format!("{} · 禁止 · {}", id.label(), check.reasons.join("，")),
                )
                .await??;
        }
        if decision == Decision::Deny || !emit(Event::Access(owner))? {
            return Ok(Gate::Denied);
        }
        let requested = settings.access.requested(needs);
        let uses_model = needs.contains(&Analyze);
        let (tx, mut rx) = oneshot::channel();
        let review = Review {
            owner: owner.clone(),
            rule,
            target: target.into(),
            requested: requested.clone(),
            uses_model,
            reply: (decision == Decision::Ask).then_some(Reply(tx)),
        };
        if let Some(r) = rule
            && decision == Decision::Allow
        {
            self.db
                .trace(
                    &self.ticket.run,
                    "running",
                    format!(
                        "{} · 按策略允许 · {} v{} · {}",
                        r.label(),
                        r.step_id(),
                        owl_ai::SKILL_VERSION,
                        r.declarations(calendar)
                            .map(|m| format!("{} v{}", m.id, m.version))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    ),
                )
                .await??;
        }
        if decision == Decision::Allow {
            return Ok(if rule.is_none() || emit(Event::Permission(review))? {
                Gate::Approved(Box::new(Cow::Borrowed(settings)))
            } else {
                Gate::Denied
            });
        }
        let answer = if let Some(yes) = self.answer
            && (self.ticket.rule == rule || rule.is_none())
        {
            // 同一封信已批准读取，后续动作仍需独立决定。
            Some(yes || self.ticket.rule != rule)
        } else {
            if !emit(Event::Permission(review))? {
                return Ok(Gate::Denied);
            }
            match rx.try_recv() {
                Ok(value) => value,
                Err(oneshot::error::TryRecvError::Closed) => Some(false),
                Err(oneshot::error::TryRecvError::Empty) => None,
            }
        };
        match answer {
            Some(true) if emit(Event::Access(owner))? => Ok(settings
                .for_approved_operation(needs)
                .map_or(Gate::Denied, |s| Gate::Approved(Box::new(Cow::Owned(s))))),
            Some(_) => {
                self.db
                    .trace(
                        &self.ticket.run,
                        "rejected",
                        format!("{} · 未获批准", rule.map_or("读取邮件", RuleId::label)),
                    )
                    .await??;
                Ok(Gate::Denied)
            }
            None => {
                let mut t = self.ticket.clone();
                t.renew();
                t.target = target.into();
                t.rule = rule;
                t.requested = requested;
                t.uses_model = uses_model;
                let customers = if t.report.is_some() {
                    owl_skills::flows::addresses(&settings.customers)
                        .map(str::to_ascii_lowercase)
                        .collect()
                } else {
                    vec![]
                };
                if let Some(saved) = self.db.park(t, customers).await?? {
                    emit(Event::Waiting(Box::new(saved)))?;
                }
                Ok(Gate::Waiting)
            }
        }
    }
}
