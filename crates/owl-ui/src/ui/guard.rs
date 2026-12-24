//! 安全中心的筛选、名单管理与批量复核提交。
//! @author Andersen
use super::*;
use owl_app::safety::content::{Decision, Kind};
use owl_app::safety::{RiskReview, SenderRule, SenderRules};
use std::collections::HashSet;

/// 安全中心的审阅范围。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    /// 仍待用户处理的风险。
    Risk,
    /// 已确认提醒的邮件。
    Acknowledged,
    /// 已经手动放行的邮件。
    Restored,
    /// 受控内容与访问规则。
    Content,
    /// 安全处置历史。
    History,
    /// 发件人信任和阻止名单。
    Lists,
    /// 本机安全统计。
    Stats,
}
impl Tab {
    /// 判断页面是否按风险邮件展示。
    pub fn risk(self) -> bool {
        matches!(self, Self::Risk | Self::Acknowledged | Self::Restored)
    }
}
/// 安全中心的用户操作。
#[derive(Clone, Copy)]
pub(super) enum GuardAction {
    /// 打开安全中心。
    Open,
    /// 切换当前复核范围。
    Tab(Tab),
    /// 继续显示更多匹配项。
    More,
    /// 按资源类型筛选。
    Kind(Option<Kind>),
    /// 按访问结论筛选。
    State(Option<Decision>),
    /// 显示已保存的内容授权。
    Grants(bool),
    /// 查看访问记录。
    Events(bool),
    /// 展开指定邮件的受限内容。
    Details(usize),
    /// 查看对应原信。
    View(usize),
    /// 对指定风险执行复核。
    Review(usize),
    /// 确认当前待提交变更。
    Confirm,
    /// 放弃本次确认。
    Cancel,
    /// 添加发件人规则。
    Add(SenderRule),
    /// 移除所选名单条目。
    Remove(usize),
    /// 用原信填充发件人输入。
    Prefill(usize),
    /// 按账号过滤风险列表。
    Filter(Option<usize>),
}

/// 同时区分邮箱与邮件编号的复核键。
pub(super) type MailKey = (String, String);
/// 只防止同封邮件重复提交。这里不使用窗口的 busy，避免本地写入让整页控件闪灰。
#[derive(Default)]
pub(super) struct ReviewWrites(HashSet<MailKey>);

impl ReviewWrites {
    /// 判断是否仍有尚未完成的复核写入。
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 仅在批次完全不冲突时占用目标键。
    fn begin(&mut self, keys: &HashSet<MailKey>) -> bool {
        if keys.is_empty() || !keys.is_disjoint(&self.0) {
            return false;
        }
        self.0.extend(keys.iter().cloned());
        true
    }

    /// 释放本次提交占用的邮件键。
    fn finish(&mut self, keys: &HashSet<MailKey>) {
        for key in keys {
            self.0.remove(key);
        }
    }
}

/// 安全中心当前的查询与复核状态。
pub(super) struct Guard {
    /// 勾选的原信集合。
    pub selected: HashSet<MailKey>,
    /// 已打开的安全栏目。
    pub tab: Tab,
    /// 当前资源类型筛选。
    pub kind: Option<Kind>,
    /// 当前访问状态筛选。
    pub state: Option<Decision>,
    /// 是否展示授权规则。
    pub grants: bool,
    /// 是否展示访问事件。
    pub events: bool,
    /// 添加发件人规则时的地址输入。
    pub input: Field,
    /// 当前风险搜索框。
    pub query: Field,
    /// 已载入的发件人名单。
    pub rules: Option<SenderRules>,
    /// 待确认的规则或复核目标。
    pub pending: Option<(String, String, bool)>,
    /// 当前选中的邮箱范围。
    pub filter: Option<usize>,
    /// 本次显示的最大记录数。
    pub limit: usize,
    /// 操作结束后的结果提示。
    pub message: String,
}
impl Guard {
    /// 筛选变化时重置当前结果范围。
    pub fn reset_scope(&mut self) {
        self.selected.clear();
        self.pending = None;
        self.limit = 30;
        self.message.clear();
    }
}

impl Owl {
    /// 对给定邮件集合统一调整勾选状态。
    pub(super) fn select_risks(&mut self, keys: &[MailKey], on: bool, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(Page::Guard(p)) = &mut self.page
        {
            p.pending = None;
            p.message.clear();
            if on {
                p.selected.extend(keys.iter().cloned());
            } else {
                for key in keys {
                    p.selected.remove(key);
                }
            }
            cx.notify();
        }
    }

    /// 只提交当前范围内选中的邮件。
    pub(super) fn save_selected_risks(&mut self, scope: &[MailKey], cx: &mut Context<Self>) {
        let Some(Page::Guard(p)) = &mut self.page else {
            return;
        };
        let action = match p.tab {
            Tab::Risk => RiskReview::Acknowledge,
            Tab::Acknowledged => RiskReview::Reopen,
            _ => return,
        };
        let selected = scope
            .iter()
            .filter(|key| p.selected.contains(*key))
            .cloned()
            .collect();
        self.submit_review(selected, action, cx);
    }

    /// 保存针对单封邮件的复核动作。
    pub(super) fn save_review(
        &mut self,
        owner: &str,
        id: &str,
        action: RiskReview,
        cx: &mut Context<Self>,
    ) {
        self.submit_review(
            HashSet::from([(owner.to_owned(), id.to_owned())]),
            action,
            cx,
        );
    }

    /// 登记写入范围并在异步完成后释放。
    fn submit_review(
        &mut self,
        keys: HashSet<MailKey>,
        action: RiskReview,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.risk_writes.begin(&keys) {
            return;
        }
        let lookup: HashSet<_> = keys
            .iter()
            .map(|(owner, id)| (owner.as_str(), id.as_str()))
            .collect();
        let targets: Vec<_> = self
            .mails
            .iter()
            .filter(|m| lookup.contains(&(m.owner.as_str(), m.id.as_str())))
            .collect();
        if targets.len() != keys.len() {
            self.risk_writes.finish(&keys);
            if let Some(Page::Guard(p)) = &mut self.page {
                p.reset_scope();
                p.message = "列表已变化，请重新选择。".into();
            }
            cx.notify();
            return;
        }
        let origin = match &mut self.page {
            Some(Page::Guard(p)) => {
                p.pending = None;
                Some((p.input.entity_id(), p.tab, p.filter))
            }
            _ => None,
        };
        // 事务完成前保留当前列表、选择和提示，无需绘制一帧过渡状态。
        let db = &self.db;
        let task: std::pin::Pin<Box<dyn Future<Output = _>>> = if let [mail] = targets.as_slice() {
            let rx = db.review_security(mail, action);
            let key = (mail.owner.clone(), mail.id.clone());
            Box::pin(async move { Some(HashMap::from([(key, rx.await.ok()?.ok()?)])) })
        } else {
            let rx = db.review_security_batch(&targets, action);
            Box::pin(async move { rx.await.ok()?.ok() })
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.risk_writes.finish(&keys);
                let saved = result.is_some();
                let note = if let Some(mut changed) = result {
                    let count = changed.len();
                    for mail in &mut this.mails {
                        if mail.security.is_some()
                            && let Some(f) = changed.remove(&(mail.owner.clone(), mail.id.clone()))
                        {
                            mail.security = Some(f);
                        }
                    }
                    match action {
                        RiskReview::Acknowledge if count == 1 => {
                            "已知晓，仍保留防护。可在「已知晓」中重新提醒。".into()
                        }
                        RiskReview::Acknowledge => {
                            format!("已将 {count} 封邮件标为已知晓，仍保留防护。")
                        }
                        RiskReview::Reopen => format!("已将 {count} 封邮件移回待复核列表。"),
                        RiskReview::Release => "已恢复此邮件。可在拦截记录中重新拦截。".into(),
                        RiskReview::Reinstate => "已恢复拦截，原信保留。".into(),
                    }
                } else if keys.len() > 1 {
                    "风险状态已变化或保存失败，整批未更改。请重新核对。".to_string()
                } else {
                    "状态已变化或写入失败，请重新核对。".to_string()
                };
                if let Some(Page::Guard(p)) = &mut this.page {
                    if saved {
                        p.selected.retain(|key| !keys.contains(key));
                    }
                    if origin == Some((p.input.entity_id(), p.tab, p.filter)) {
                        // 成功反馈只更新固定状态栏，避免插入提示框引发滚动跳动。
                        if saved {
                            p.message.clear();
                        } else {
                            p.message = note.clone();
                        }
                    }
                }
                this.status = note;
                cx.notify();
            });
        })
        .detach();
    }

    /// 处理安全页路由、筛选和复核命令。
    pub(super) fn guard_action(&mut self, op: GuardAction, w: &mut Window, cx: &mut Context<Self>) {
        use GuardAction as G;
        if matches!(op, G::Open) {
            self.dismiss_assistant(cx);
            self.refresh_content(cx);
            let input = field("邮箱地址或域名，例如 example.com", "", w, cx);
            let query = field("搜索主题、发件人、域名或风险原因", "", w, cx);
            cx.subscribe(&query, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(Page::Guard(g)) = &mut this.page
                {
                    g.reset_scope();
                    if !g.query.read(cx).value().is_empty()
                        || !this
                            .content_preview
                            .as_ref()
                            .is_some_and(|p| p.opened_from_risk)
                    {
                        this.content_preview = None;
                    }
                    cx.notify();
                }
            })
            .detach();
            let key = input.entity_id();
            self.page = Some(Page::Guard(Guard {
                tab: Tab::Risk,
                kind: None,
                state: None,
                grants: false,
                events: false,
                selected: HashSet::new(),
                input,
                query,
                rules: None,
                pending: None,
                filter: None,
                limit: 30,
                message: String::new(),
            }));
            self.status = "安全中心 · 当前邮箱视图 · 仅在本机保存".into();
            let task = self.db.sender_rules();
            cx.spawn(async move |this, cx| {
                let value = task.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(Page::Guard(p)) = &mut this.page
                        && p.input.entity_id() == key
                    {
                        if let Ok(Ok(rules)) = value {
                            p.rules = Some(rules)
                        } else {
                            p.message = "名单读取失败，请重新打开安全中心".into();
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        let Some(Page::Guard(p)) = &mut self.page else {
            return;
        };
        if !matches!(op, G::More) {
            self.content_preview = None;
        }
        p.message.clear();
        match op {
            G::Open => {}
            G::Tab(tab) => {
                if p.tab != tab {
                    p.query.update(cx, |q, cx| q.set_value("", w, cx));
                }
                p.tab = tab;
                p.reset_scope();
            }
            G::Kind(k) => {
                p.kind = k;
                p.reset_scope();
            }
            G::State(s) => {
                p.state = s;
                p.reset_scope();
            }
            G::Grants(value) => {
                p.grants = value;
                p.reset_scope();
            }
            G::Events(value) => {
                p.events = value;
                p.reset_scope();
            }
            G::Details(i) => {
                p.tab = Tab::Content;
                p.kind = None;
                p.state = None;
                p.reset_scope();
                p.query.update(cx, |q, cx| q.set_value("", w, cx));
                self.expand_content(i, cx);
                if let Some(entry) = &mut self.content_preview {
                    entry.opened_from_risk = true;
                }
            }
            G::Filter(i) => {
                p.filter = i;
                p.reset_scope();
            }
            G::More => p.limit += 30,
            G::Cancel => p.pending = None,
            G::Review(i) => {
                if let Some(m) = self.mails.get(i)
                    && let Some(f) = &m.security
                    && !f.risks.is_empty()
                {
                    p.pending = Some((m.owner.clone(), m.id.clone(), !f.released));
                }
            }
            G::Confirm => {
                let Some((owner, id, release)) = p.pending.take() else {
                    return;
                };
                let action = if release {
                    RiskReview::Release
                } else {
                    RiskReview::Reinstate
                };
                self.save_review(&owner, &id, action, cx);
            }
            G::View(i) => {
                if let Some(m) = self.mails.get(i) {
                    self.folder = m.folder;
                    self.query.clear();
                    self.search.update(cx, |s, cx| s.set_value("", w, cx));
                    self.checked = None;
                    self.outputs.library = false;
                    self.planner.visible = false;
                    self.planner.mail_board = false;
                    self.page = None;
                    self.selected = Some(i);
                    self.focus.focus(w, cx);
                    if let Some(idx) = self.visible().iter().position(|&n| n == i) {
                        self.list_scroll.scroll_to_item(idx, ScrollStrategy::Top);
                    }
                    self.status = "安全预览 · 已保留邮件的未读状态".into();
                }
            }
            G::Prefill(i) => {
                if let Some(mail) = self.mails.get(i) {
                    p.input
                        .update(cx, |f, cx| f.set_value(mail.from.clone(), w, cx));
                    p.tab = Tab::Lists;
                    p.grants = false;
                    p.reset_scope();
                }
            }
            G::Add(_) | G::Remove(_) => {
                let Some(mut rules) = p.rules.clone() else {
                    return;
                };
                if let G::Add(rule) = op {
                    let key = match SenderRules::normalize(p.input.read(cx).value().as_ref()) {
                        Ok(key) => key,
                        Err(e) => {
                            p.message = e.to_string();
                            return;
                        }
                    };
                    if rules.0.contains_key(&key) {
                        p.message = "该地址或域名已在名单中。如需变更，请先移除。".into();
                        return;
                    }
                    rules.0.insert(key, rule);
                } else if let G::Remove(i) = op
                    && let Some(key) = rules.0.keys().nth(i).cloned()
                {
                    rules.0.remove(&key);
                }
                let save = self.db.save_preference("security_senders", rules.clone());
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let ok = matches!(save.await, Ok(Ok(())));
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        if let Some(Page::Guard(p)) = &mut this.page {
                            if ok {
                                p.rules = Some(rules);
                                p.message = "名单已保存，将在下次本机检测时生效。".into();
                            } else {
                                p.message = "名单保存失败，请检查本地存储。".into();
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HashSet, ReviewWrites};

    /// 冲突只阻止重叠邮件且不可拆分批量提交。
    #[test]
    fn pending_reviews_block_only_overlapping_mail_and_never_split_a_batch() {
        let first = ("work".to_owned(), "42".to_owned());
        let other = ("life".to_owned(), "42".to_owned());
        let batch = HashSet::from([first.clone(), other.clone()]);
        let a = HashSet::from([first]);
        let b = HashSet::from([other]);
        let mut writes = ReviewWrites::default();
        assert!(!writes.begin(&HashSet::new()));
        assert!(writes.begin(&a));
        assert!(!writes.begin(&a));
        assert!(!writes.begin(&batch));
        assert!(writes.begin(&b));
        writes.finish(&a);
        assert!(!writes.is_empty());
        assert!(!writes.begin(&batch));
        writes.finish(&b);
        assert!(writes.begin(&batch));
        assert!(!writes.begin(&b));
        writes.finish(&batch);
        assert!(writes.is_empty());
    }
}
