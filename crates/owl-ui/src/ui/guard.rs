use super::*;
use owl_app::safety::{RiskReview, SenderRule, SenderRules};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Risk,
    Acknowledged,
    History,
    Lists,
    Stats,
}
#[derive(Clone, Copy)]
pub(super) enum GuardAction {
    Open,
    Tab(Tab),
    More,
    View(usize),
    Review(usize),
    Confirm,
    Cancel,
    Add(SenderRule),
    Remove(usize),
    Prefill(usize),
    Filter(Option<usize>),
}

pub(super) struct Guard {
    pub tab: Tab,
    pub input: Field,
    pub query: Field,
    pub rules: Option<SenderRules>,
    pub pending: Option<(String, String, bool)>,
    pub filter: Option<usize>,
    pub limit: usize,
    pub message: String,
}
impl Owl {
    pub(super) fn save_review(
        &mut self,
        owner: &str,
        id: &str,
        action: RiskReview,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(mail) = self.mails.iter().find(|m| m.owner == owner && m.id == id) else {
            return;
        };
        let task = self.db.review_security(mail, action);
        let (owner, id) = (owner.to_owned(), id.to_owned());
        if let Some(Page::Guard(p)) = &mut self.page {
            p.pending = None;
            p.message.clear();
        }
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                let note = match result {
                    Ok(Ok(f)) => {
                        if let Some(m) = this
                            .mails
                            .iter_mut()
                            .find(|m| m.owner == owner && m.id == id)
                        {
                            m.security = Some(f);
                        }
                        match action {
                            RiskReview::Acknowledge => {
                                "已知晓，仍保留防护。可在「已知晓」中重新提醒。"
                            }
                            RiskReview::Reopen => "已移回待复核列表。",
                            RiskReview::Release => "已恢复此邮件。可在拦截记录中重新拦截。",
                            RiskReview::Reinstate => "已恢复拦截，原信保留。",
                        }
                    }
                    _ => "状态已变化或写入失败，请重新核对。",
                };
                this.status = note.into();
                if let Some(Page::Guard(p)) = &mut this.page {
                    p.message = note.into();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn guard_action(&mut self, op: GuardAction, w: &mut Window, cx: &mut Context<Self>) {
        use GuardAction as G;
        if matches!(op, G::Open) {
            self.dismiss_assistant(cx);
            let input = field("邮箱地址或域名，例如 example.com", "", w, cx);
            let query = field("搜索主题、发件地址或风险原因", "", w, cx);
            cx.subscribe(&query, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(Page::Guard(g)) = &mut this.page
                {
                    g.limit = 30;
                    cx.notify();
                }
            })
            .detach();
            let key = input.entity_id();
            self.page = Some(Page::Guard(Guard {
                tab: Tab::Risk,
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
        p.message.clear();
        match op {
            G::Open => {}
            G::Tab(tab) => {
                p.tab = tab;
                p.limit = 30;
                p.pending = None;
            }
            G::Filter(i) => {
                p.filter = i;
                p.pending = None;
                p.limit = 30;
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
                    self.planner.visible = false;
                    self.planner.mail_board = false;
                    self.page = None;
                    self.selected = Some(i);
                    self.focus.focus(w, cx);
                    if let Some(idx) = self.visible().iter().position(|&n| n == i) {
                        self.list_scroll.scroll_to_item(idx);
                    }
                    self.status = "安全预览 · 已保留邮件的未读状态".into();
                }
            }
            G::Prefill(i) => {
                if let Some(mail) = self.mails.get(i) {
                    p.input
                        .update(cx, |f, cx| f.set_value(mail.from.clone(), w, cx));
                    p.tab = Tab::Lists;
                    p.pending = None;
                    p.limit = 30;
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
