//! 对话审批留在当前会话，后台审批按持久化令牌一次领取。
use super::*;
use crate::ai::{AuditEntry, Kind};
use crate::store::chats::MailRef;
use owl_app::automation::Review;
use uuid::Uuid;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    Operations,
    Data,
    Protection,
    Simulation,
    History,
    Runs,
}

pub(super) type Pending = owl_app::automation::Ticket;
pub(super) struct SessionGrant {
    pub session: Uuid,
    pub mails: Vec<MailRef>,
    pub kind: Kind,
    pub epoch: u64,
    pub until: std::time::Instant,
}
impl SessionGrant {
    pub fn applies(&self, session: Uuid, mails: &[MailRef], kind: Kind, epoch: u64) -> bool {
        self.session == session
            && self.mails == mails
            && self.kind == kind
            && self.epoch == epoch
            && std::time::Instant::now() < self.until
    }
}
pub(super) struct ChatReview {
    pub id: Uuid,
    pub session: Uuid,
    pub mails: Vec<MailRef>,
    pub kind: Kind,
    pub prompt: String,
    pub epoch: u64,
    pub draft: Option<usize>,
}
impl Owl {
    pub(super) fn wake_provider(&mut self, owner: &str, cx: &mut Context<Self>) {
        if let Some(a) = self
            .profiles
            .accounts
            .iter()
            .find(|a| a.key() == owner)
            .cloned()
        {
            self.push_actions(a, cx);
        }
    }
    pub(super) fn refresh_runs(&mut self, cx: &mut Context<Self>) {
        let rx = self.db.task_runs();
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(rows)) => this.ai.runs = rows,
                    _ => this.status = "执行记录读取失败".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn handle_submission(&mut self, id: Uuid, retry: bool, cx: &mut Context<Self>) {
        let Some(row) = self
            .ai
            .runs
            .iter()
            .find(|r| Uuid::parse_str(&r.id) == Ok(id))
        else {
            return;
        };
        let key = row.account.clone();
        let rx = self.db.resolve_submission(row.id.clone(), retry);
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |this, cx| {
                if matches!(result, Ok(Ok(()))) {
                    this.wake_provider(&key, cx);
                } else {
                    this.status = "任务已变化，请刷新核对".into();
                }
                this.refresh_runs(cx);
            });
        })
        .detach();
    }
    pub(super) fn audit(
        &mut self,
        action: impl Into<String>,
        result: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let history = &mut self.ai.audit;
        history.insert(
            0,
            AuditEntry {
                time: Local::now().timestamp(),
                action: action.into(),
                result: result.into(),
            },
        );
        history.truncate(200);
        let rx = self
            .db
            .save_preference("permission_history", history.clone());
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "权限记录保存失败，请检查本地存储".into();
                    cx.notify()
                });
            }
        })
        .detach();
    }
    pub(super) fn review_step(&mut self, review: Review, cx: &mut Context<Self>) {
        if let Some(reply) = review.reply {
            reply.defer();
        } else {
            self.audit(review.label(), "按策略允许", cx);
        }
    }
    pub(super) fn waiting_step(&mut self, t: Pending, cx: &mut Context<Self>) {
        self.status = format!("{}等待确认 · 请在权限管理中核对", t.label());
        self.ai.pending.push(t);
        cx.notify();
    }
    pub(super) fn answer_steps(&mut self, ids: Vec<Uuid>, approve: bool, cx: &mut Context<Self>) {
        if self.busy || self.ai.resolving {
            return;
        }
        let mut batch = Vec::new();
        for id in ids {
            if let Some(i) = self.ai.pending.iter().position(|p| p.id == id) {
                batch.push(self.ai.pending.remove(i));
            }
            self.ai.checked.remove(&id);
        }
        if batch.is_empty() {
            return;
        }
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let service = self.assistant.clone();
        let epoch = self.ai.epoch;
        let settings = self.ai.settings.clone();
        self.ai.resolving = true;
        cx.spawn(async move |this, cx| {
            for ticket in batch {
                let mut report = super::assistant::Report::default();
                let result = owl_app::automation::resolve(
                    &db,
                    &rt,
                    &service,
                    &settings,
                    &ticket,
                    approve,
                    |event| {
                        this.update(cx, |this, cx| {
                            this.scoped_scan_event(
                                this.ai.epoch == epoch,
                                ticket.history,
                                event,
                                &mut report,
                                cx,
                            )
                        })
                    },
                )
                .await;
                let _ = this.update(cx, |this, cx| {
                    if ticket.remote.is_some() && result.is_ok() {
                        this.wake_provider(&ticket.owner, cx);
                    }
                    let note = match result {
                        Err(e) => format!("未完成 · {e}"),
                        Ok(()) if approve => "仅本次允许".to_string(),
                        _ => "已拒绝".to_string(),
                    };
                    let address = this
                        .profiles
                        .accounts
                        .iter()
                        .find(|a| a.key() == ticket.owner)
                        .map(Account::address)
                        .unwrap_or_default();
                    let label = format!("{} · {}", ticket.label(), address);
                    this.status = format!("{label} · {note}");
                    this.audit(label, note, cx);
                    cx.notify();
                });
            }
            let _ = this.update(cx, |this, cx| {
                this.ai.resolving = false;
                this.refresh_reviews(cx);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn refresh_reviews(&mut self, cx: &mut Context<Self>) {
        if matches!(&self.page,Some(Page::Ai(f)) if f.panel==Panel::Runs) {
            self.refresh_runs(cx);
        }
        let rx = self.db.waiting(self.ai.settings.clone());
        let epoch = self.ai.epoch;
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |this, cx| {
                if epoch != this.ai.epoch || this.ai.resolving {
                    return;
                }
                match result {
                    Ok(Ok(items)) => {
                        this.ai
                            .checked
                            .retain(|id| items.iter().any(|t| t.id == *id));
                        this.ai.pending = items;
                    }
                    _ => this.status = "待审批记录读取失败".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn cancel_reviews(&mut self, cx: &mut Context<Self>) {
        self.ai.chat_review = None;
        self.ai.grant = None;
        self.ai.checked.clear();
        self.refresh_reviews(cx);
    }
}
