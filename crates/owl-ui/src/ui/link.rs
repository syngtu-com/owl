//! 一个邮箱只有一个写回任务。不同邮箱互不等待，应用重启时由例行同步继续处理。
//! @author Andersen
use super::*;
use owl_app::link::{LinkSettings, Operation};

/// 每个账号独立的远程联动任务。
#[derive(Default)]
pub(super) struct Writer {
    /// 结束当前账号联动的信号。
    pub stop: Arc<AtomicBool>,
    /// 唤醒等待新任务的执行者。
    wake: bool,
}

impl Owl {
    /// 持久化本地变化及授权的联动请求。
    pub(super) fn persist_action(&mut self, index: usize, op: Operation, cx: &mut Context<Self>) {
        let mail = &self.mails[index];
        let Some(account) = self.profiles.owner(mail).cloned() else {
            return;
        };
        let key = account.key();
        let requested = self.profiles.links.get(&key).is_some_and(|s| s.allows(op));
        if requested && !self.profiles.vault.contains_key(&key) {
            self.status = "仅在本地更改 · 请先在邮箱管理中保存授权码".into();
        } else if requested && owl_app::link::Location::original(&mail.id).is_none() {
            self.status = "仅在本地更改 · 这封邮件没有服务器编号".into();
        }
        let refresh = requested || !self.ai.pending.is_empty();
        let rx = self.db.save_action(&account, mail, op);
        if refresh {
            self.refresh_reviews(cx);
        }
        cx.spawn(async move |this, cx| {
            let saved = rx.await;
            let _ = this.update(cx, |this, cx| {
                match saved {
                    Ok(Ok(true)) => this.push_actions(account, cx),
                    Ok(Ok(false)) => return,
                    _ => this.status = "本地更改未保存，未提交联动操作".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 推进指定邮箱尚未完成的操作。
    pub(super) fn push_actions(&mut self, account: Account, cx: &mut Context<Self>) {
        let key = account.key();
        if protocol::simulated(&account)
            || !self.profiles.links.get(&key).is_some_and(|s| s.enabled)
            || !self.profiles.enabled().any(|(_, a)| a == &account)
            || !self.profiles.vault.contains_key(&key)
        {
            return;
        }
        if let Some(writer) = self.writers.get_mut(&account) {
            writer.wake = true;
            return;
        }
        let index = self.profiles.accounts.iter().position(|a| a == &account);
        let writer = Writer::default();
        let stop = writer.stop.clone();
        self.writers.insert(account.clone(), writer);
        let db = self.db.clone();
        let rt = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let mut after = 0;
            let mut failed = None;
            let mut done = 0;
            loop {
                while !stop.load(Ordering::Relaxed) {
                    match owl_app::sync::write_one(&db, &rt, &account, after, stop.clone()).await {
                        Ok(Some((seq, result))) => {
                            after = seq;
                            match result {
                                Ok(()) => done += 1,
                                Err(e) => {
                                    if !stop.load(Ordering::Relaxed) {
                                        db.log_event(LogEvent::Writeback, Some(&e), index);
                                    }
                                    failed = Some(e.to_string());
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            if !stop.load(Ordering::Relaxed) {
                                db.log_event(LogEvent::Writeback, Some(&e), index);
                            }
                            failed = Some(e.to_string());
                            break;
                        }
                    }
                }
                let again = this.update(cx, |this, cx| {
                    let cancelled = stop.load(Ordering::Relaxed);
                    let Some(writer) = this.writers.get_mut(&account) else {
                        return false;
                    };
                    let wake = std::mem::take(&mut writer.wake);
                    if wake && !cancelled {
                        return true;
                    }
                    this.writers.remove(&account);
                    this.refresh_reviews(cx);
                    if cancelled {
                        if wake {
                            this.push_actions(account.clone(), cx);
                        }
                    } else if let Some(error) = failed.take() {
                        this.status = format!("{} · 联动异常 · {error}", account.email);
                        this.link_errors.insert(account.clone(), error);
                    } else if done > 0 {
                        this.link_errors.remove(&account);
                        this.status = format!("{} · 已联动 {done} 项操作", account.email);
                    }
                    cx.notify();
                    false
                });
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// 更新服务器联动选项。
    pub(super) fn link_action(&mut self, action: LinkAction, cx: &mut Context<Self>) -> Result<()> {
        match action {
            LinkAction::Show(i) => {
                let a = self
                    .profiles
                    .accounts
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("请先添加真实邮箱"))?;
                let settings = self
                    .profiles
                    .links
                    .get(&a.key())
                    .copied()
                    .unwrap_or_default();
                self.page = Some(Page::Link(i, settings));
                self.status = "操作联动 · 保存后对新操作生效".into();
            }
            LinkAction::Set(value) => {
                if let Some(Page::Link(_, settings)) = &mut self.page {
                    *settings = value;
                }
            }
            LinkAction::Save => {
                let Some(Page::Link(i, settings)) = self.page else {
                    return Ok(());
                };
                let mut next = self.profiles.clone();
                let Some(account) = next.accounts.get(i) else {
                    return Ok(());
                };
                next.links.insert(account.key(), settings);
                self.update_accounts(next, owl_app::accounts::Change::Link(i), cx);
            }
        }
        Ok(())
    }
}
/// 服务商联动配置动作。
#[derive(Clone, Copy)]
pub(super) enum LinkAction {
    /// 打开指定账号的配置页。
    Show(usize),
    /// 更新未保存的联动选项。
    Set(LinkSettings),
    /// 确认并保存联动策略。
    Save,
}

/// 将已打开邮件标记为已读并按需同步。
pub(super) fn mark_opened(mail: &mut Mail) -> Option<Operation> {
    mail.mark_opened().then_some(Operation::Seen(true))
}

/// 本机更新和联动由同一个动作产生，避免把星标或移动误记为已读。
pub(super) fn apply_manual(m: &mut Mail, action: Action) -> Option<Operation> {
    Some(match action {
        Action::Star => {
            owl_app::tools::set_star(m, !m.starred);
            Operation::Star(m.starred)
        }
        Action::Mark => {
            m.unread = !m.unread;
            Operation::Seen(!m.unread)
        }
        Action::Archive => {
            owl_app::tools::set_archived(m, m.folder != Folder::Archive);
            Operation::Archive(m.folder == Folder::Archive)
        }
        Action::Trash => {
            m.trash_or_restore();
            Operation::Trash(m.folder == Folder::Trash)
        }
        Action::Spam if matches!(m.folder, Folder::Inbox | Folder::Spam) => {
            m.toggle_spam();
            Operation::Junk(m.folder == Folder::Spam)
        }
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::{Action, Folder, Mail, Operation, apply_manual};
    /// 未读列表保留当前行且只写入一次。
    #[test]
    fn reading_in_unread_keeps_only_current_row_and_writes_once() {
        use super::{list_matches, mark_opened};
        let mut mail = Mail {
            unread: true,
            folder: Folder::Inbox,
            ..Default::default()
        };
        assert!(list_matches(Folder::Unread, &mail, false));
        assert_eq!(mark_opened(&mut mail), Some(Operation::Seen(true)));
        assert!(!Folder::Unread.matches(&mail));
        assert!(list_matches(Folder::Unread, &mail, true));
        assert!(!list_matches(Folder::Unread, &mail, false));
        assert_eq!(mark_opened(&mut mail), None);
        assert_eq!(
            apply_manual(&mut mail, Action::Mark),
            Some(Operation::Seen(false))
        );
        assert!(Folder::Unread.matches(&mail));
        for folder in [Folder::Trash, Folder::Spam] {
            mail.folder = folder;
            assert!(!list_matches(Folder::Unread, &mail, true));
        }
        assert_eq!(mark_opened(&mut mail), None);
        assert!(mail.unread);
        assert_eq!(
            apply_manual(&mut mail, Action::Mark),
            Some(Operation::Seen(true))
        );
    }
    /// 工具栏切换仅触发对应的服务商操作。
    #[test]
    fn toolbar_toggles_target_the_matching_provider_operation() {
        let mut m = Mail {
            unread: true,
            ..Default::default()
        };
        for (action, op) in [
            (Action::Star, Operation::Star(true)),
            (Action::Star, Operation::Star(false)),
            (Action::Mark, Operation::Seen(true)),
            (Action::Mark, Operation::Seen(false)),
            (Action::Archive, Operation::Archive(true)),
            (Action::Trash, Operation::Trash(true)),
            (Action::Trash, Operation::Trash(false)),
            (Action::Archive, Operation::Archive(false)),
            (Action::Spam, Operation::Junk(true)),
            (Action::Spam, Operation::Junk(false)),
        ] {
            assert_eq!(apply_manual(&mut m, action), Some(op));
        }
        assert!(m.unread && !m.starred && m.folder == Folder::Inbox);
    }
}
