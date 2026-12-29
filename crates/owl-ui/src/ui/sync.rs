//! 每个邮箱独立拉取并提交，网络等待期间可以继续读写邮件。
//! @author Andersen
use super::*;
use std::time::Duration;

/// 正常后台同步间隔，每五分钟一轮。
const INTERVAL: Duration = Duration::from_secs(300);

impl Owl {
    /// 空闲且凭据可用时调度下一轮同步。
    pub(super) fn schedule(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(delay) = this.update(cx, |this, cx| {
                    if this.busy || !owl_app::credentials_available() {
                        return Duration::from_secs(5);
                    }
                    this.sync_enabled(false, cx);
                    INTERVAL
                }) else {
                    break;
                };
                cx.background_executor().timer(delay).await;
            }
        })
        .detach();
    }

    /// 通知各账号停止尚未完成的同步。
    pub(super) fn cancel_all(&mut self) {
        for writer in self.writers.values() {
            writer.stop.store(true, Ordering::Relaxed);
        }
        for (_, flag) in self.jobs.drain() {
            flag.store(true, Ordering::Relaxed)
        }
    }

    /// 仅为当前启用的邮箱启动独立拉取。
    pub(super) fn sync_enabled(&mut self, manual: bool, cx: &mut Context<Self>) {
        self.sync_target(manual, None, cx)
    }

    /// 首次连接只调度当前邮箱，避免连续添加触发其他邮箱重复同步。
    pub(super) fn sync_target(
        &mut self,
        manual: bool,
        only: Option<&Account>,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if manual {
            owl_app::retry_mail();
        }
        let targets = self
            .profiles
            .enabled()
            .filter(|(_, a)| only.is_none_or(|owner| owner == *a) && !protocol::simulated(a))
            .filter_map(|(_, a)| Some((a.clone(), self.profiles.vault.get(&a.key())?.clone())))
            .collect::<Vec<_>>();
        if manual && targets.is_empty() {
            if self.only_simulated() {
                self.status = "离线邮箱仅使用本地邮件，无需同步".into();
                return;
            }
            self.db.note(LogEvent::NoAccount);
            // 托盘同步不能覆盖尚未确认的设置或编辑中的草稿。
            if !self.desktop.hidden
                && self.page.is_none()
                && self.editor.is_none()
                && self.planner.form.is_none()
            {
                self.page = Some(Page::Accounts);
            }
            self.status = "请启用邮箱并保存授权码".into();
            return;
        }
        for (account, id) in targets {
            self.push_actions(account.clone(), cx);
            if self.jobs.contains_key(&account) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            self.jobs.insert(account.clone(), stop.clone());
            let db = self.db.clone();
            let rt = self.runtime.clone();
            cx.spawn(async move |this, cx| {
                let result = owl_app::sync::receive(
                    db.clone(),
                    rt,
                    account.clone(),
                    stop.clone(),
                    id,
                    manual,
                )
                .await;
                // 只在服务器移动或已读变化后重读该邮箱，按稳定标识原位刷新，不替换其他账号或草稿。
                let mut updates = std::collections::HashMap::new();
                if result.as_ref().is_ok_and(|(_, info)| info.reconciled)
                    && let Ok(Ok(mails)) = db.visible(Profiles::from_legacy(account.clone())).await
                {
                    for mail in mails {
                        if mail.folder != Folder::Drafts {
                            updates.insert(mail.id.clone(), mail);
                        }
                    }
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let _ = this.update(cx, |this, cx| {
                    this.jobs.remove(&account);
                    let now = Local::now().format("%H:%M").to_string();
                    let index = this.profiles.accounts.iter().position(|a| a == &account);
                    match &result {
                        Err(e) => this.db.log_event(LogEvent::Receive, Some(e), index),
                        Ok((_, info)) if info.partial() => {
                            this.db.log_event(LogEvent::Partial, None, index)
                        }
                        Ok(_) if manual => this.db.log_event(LogEvent::Manual, None, index),
                        _ => (),
                    }
                    let message = match result {
                        Ok((incoming, mut info)) => {
                            if !this.desktop.hidden {
                                for (id, src) in std::mem::take(&mut info.images).into_iter().rev()
                                {
                                    if let Some(m) = incoming.iter().find(|m| m.id == id) {
                                        this.picture_cache.synced(m, src);
                                    }
                                }
                            }
                            this.notify_incoming(&account, &incoming, info.initial, cx);
                            let n = incoming.len();
                            this.enqueue_scan(
                                incoming
                                    .iter()
                                    .filter(|m| m.can_scan())
                                    .map(|m| (m.owner.clone(), m.id.clone()))
                                    .collect(),
                                cx,
                            );
                            // 新信追加，不移动当前行索引。显示顺序由 visible 按时间维护。
                            if this.profiles.includes(&account) {
                                if !updates.is_empty() {
                                    let key = account.key();
                                    for old in &mut this.mails {
                                        if old.owner == key
                                            && old.folder != Folder::Drafts
                                            && let Some(mail) = updates.remove(&old.id)
                                        {
                                            *old = mail;
                                        }
                                    }
                                }
                                // 切换视图的查询可能已包含本批次。
                                for m in incoming {
                                    if !this
                                        .mails
                                        .iter()
                                        .any(|old| old.owner == m.owner && old.id == m.id)
                                    {
                                        this.mails.push(m);
                                    }
                                }
                                if this.selected.is_none() && this.folder != Folder::Unread {
                                    this.first()
                                }
                            }
                            Ok(format!("{now} {}", info.status(n)))
                        }
                        Err(e) => Err(format!("{now} 同步失败 · {e:#}")),
                    };
                    this.reports.insert(account, message);
                    cx.notify()
                });
            })
            .detach();
        }
        cx.notify()
    }
}
