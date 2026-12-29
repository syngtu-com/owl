//! 对话审批留在当前会话，后台审批按持久化令牌一次领取。
//! @author Andersen
use super::*;
use crate::ai::{AuditEntry, Kind};
use crate::store::chats::MailRef;
use owl_app::automation::Review;
use uuid::Uuid;

/// 权限设置与审计页面。
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    /// 受控操作列表。
    #[default]
    Operations,
    /// 数据访问范围。
    Data,
    /// 隐私与预算保护。
    Protection,
    /// 执行前的策略模拟。
    Simulation,
    /// 历史授权决策。
    History,
    /// 后台运行详情。
    Runs,
}

/// 可异步答复的审批请求。
pub(super) type Pending = owl_app::automation::Ticket;
/// 在指定会话内短期有效的许可。
pub(super) struct SessionGrant {
    /// 获准的会话编号。
    pub session: Uuid,
    /// 本次许可覆盖的邮件引用集合。
    pub mails: Vec<MailRef>,
    /// 获准的请求用途。
    pub kind: Kind,
    /// 授权时的配置代次。
    pub epoch: u64,
    /// 临时许可失效时刻。
    pub until: std::time::Instant,
}
impl SessionGrant {
    /// 核验会话、邮件范围、请求用途和期限。
    pub fn applies(&self, session: Uuid, mails: &[MailRef], kind: Kind, epoch: u64) -> bool {
        self.session == session
            && self.mails == mails
            && self.kind == kind
            && self.epoch == epoch
            && std::time::Instant::now() < self.until
    }
}
/// 等待用户决定的对话请求。
pub(super) struct ChatReview {
    /// 标识当前申请以排除旧答复。
    pub id: Uuid,
    /// 发起请求的会话号。
    pub session: Uuid,
    /// 当前申请需要的邮件集合。
    pub mails: Vec<MailRef>,
    /// 模型任务类别。
    pub kind: Kind,
    /// 用户提交的输入内容。
    pub prompt: String,
    /// 申请建立时的策略代次。
    pub epoch: u64,
    /// 需要恢复的草稿关联。
    pub draft: Option<usize>,
}
impl Owl {
    /// 授权完成后唤醒对应的联动执行者。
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
    /// 更新可审阅的任务运行记录。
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
    /// 按用户对未决提交的选择继续处理。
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
    /// 持久化授权判断的可见摘要。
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
                code: None,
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
    /// 将后台请求转换为可答复的审批步骤。
    pub(super) fn review_step(&mut self, review: Review, cx: &mut Context<Self>) {
        if let Some(reply) = review.reply {
            reply.defer();
        } else {
            self.audit(review.label(), "按策略允许", cx);
        }
    }
    /// 将待确认请求加入当前列表。
    pub(super) fn waiting_step(&mut self, t: Pending, cx: &mut Context<Self>) {
        self.status = format!("{}等待确认 · 请在权限管理中核对", t.label());
        self.ai.pending.push(t);
        cx.notify();
    }
    /// 逐项提交用户选择并复核目标。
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
    /// 从本地存储恢复仍有效的审批项。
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
    /// 取消不再适用的审批请求。
    pub(super) fn cancel_reviews(&mut self, cx: &mut Context<Self>) {
        self.ai.chat_review = None;
        self.ai.grant = None;
        self.ai.checked.clear();
        self.refresh_reviews(cx);
    }
}
