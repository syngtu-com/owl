use super::*;
use owl_app::safety::content::{Decision, Kind};
use owl_app::safety::{RiskReview, SenderRule, SenderRules};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Risk,
    Acknowledged,
    Restored,
    Content,
    History,
    Lists,
    Stats,
}
impl Tab {
    pub fn risk(self) -> bool {
        matches!(self, Self::Risk | Self::Acknowledged | Self::Restored)
    }
}
#[derive(Clone, Copy)]
pub(super) enum GuardAction {
    Open,
    Tab(Tab),
    More,
    Kind(Option<Kind>),
    State(Option<Decision>),
    Grants(bool),
    Events(bool),
    Details(usize),
    View(usize),
    Review(usize),
    Confirm,
    Cancel,
    Add(SenderRule),
    Remove(usize),
    Prefill(usize),
    Filter(Option<usize>),
}

pub(super) type MailKey = (String, String);
pub(super) struct Guard {
    pub selected: HashSet<MailKey>,
    pub tab: Tab,
    pub kind: Option<Kind>,
    pub state: Option<Decision>,
    pub grants: bool,
    pub events: bool,
    pub input: Field,
    pub query: Field,
    pub rules: Option<SenderRules>,
    pub pending: Option<(String, String, bool)>,
    pub filter: Option<usize>,
    pub limit: usize,
    pub message: String,
}
impl Guard {
    pub fn reset_scope(&mut self) {
        self.selected.clear();
        self.pending = None;
        self.limit = 30;
        self.message.clear();
    }
}

impl Owl {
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

    pub(super) fn save_selected_risks(&mut self, scope: &[MailKey], cx: &mut Context<Self>) {
        let Some(Page::Guard(p)) = &mut self.page else {
            return;
        };
        let action = match p.tab {
            Tab::Risk => RiskReview::Acknowledge,
            Tab::Acknowledged => RiskReview::Reopen,
            _ => return,
        };
        if self.busy {
            return;
        }
        let selected: HashSet<_> = scope
            .iter()
            .filter(|key| p.selected.contains(*key))
            .map(|(owner, id)| (owner.as_str(), id.as_str()))
            .collect();
        if selected.is_empty() {
            return;
        }
        let targets: Vec<_> = self
            .mails
            .iter()
            .filter(|m| selected.contains(&(m.owner.as_str(), m.id.as_str())))
            .collect();
        if targets.len() != selected.len() {
            p.reset_scope();
            p.message = "列表已变化，请重新选择。".into();
            cx.notify();
            return;
        }
        let task = self.db.review_security_batch(&targets, action);
        self.busy = true;
        p.pending = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                let note = if let Ok(Ok(mut changed)) = result {
                    let count = changed.len();
                    for mail in &mut this.mails {
                        if mail.restricted()
                            && let Some(f) = changed.remove(&(mail.owner.clone(), mail.id.clone()))
                        {
                            mail.security = Some(f);
                        }
                    }
                    if let Some(Page::Guard(p)) = &mut this.page {
                        p.selected.clear();
                    }
                    if action == RiskReview::Acknowledge {
                        format!("已将 {count} 封邮件标为已知晓，仍保留防护。")
                    } else {
                        format!("已将 {count} 封邮件移回待复核列表。")
                    }
                } else {
                    "风险状态已变化或保存失败，整批未更改。请重新核对。".to_string()
                };
                this.status = note.clone();
                if let Some(Page::Guard(p)) = &mut this.page {
                    p.message = note;
                }
                cx.notify();
            });
        })
        .detach();
    }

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
                        if let Some(Page::Guard(p)) = &mut this.page {
                            p.selected.remove(&(owner.clone(), id.clone()));
                        }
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
