//! 本地存储面板。只在二次确认后才提交迁移和清理。
use super::*;
use crate::store::storage::Cleanup;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(super) enum StorageAction {
    Show,
    Open,
    Choose,
    DefaultDir,
    Compact,
    Cache,
    Mailbox(usize),
    ClearAll,
    Confirm,
}
pub(super) enum Pending {
    Move(PathBuf),
    Clean(Cleanup),
}

impl Owl {
    pub(super) fn storage_action(
        &mut self,
        action: StorageAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(w, cx);
        if matches!(action, StorageAction::Show) {
            self.page = Some(Page::Storage(None));
            self.status = "统计所有邮箱的本地存储占用…".into();
            self.refresh_usage(true, cx);
            return;
        }
        let (Some(Page::Storage(pending)), Some(usage)) = (&mut self.page, &self.usage) else {
            return;
        };
        match action {
            StorageAction::Show => unreachable!(),
            StorageAction::Open => cx.open_with_system(&usage.home),
            StorageAction::DefaultDir => *pending = Some(Pending::Move(usage.root.clone())),
            StorageAction::Compact => *pending = Some(Pending::Clean(Cleanup::Compact)),
            StorageAction::Cache => *pending = Some(Pending::Clean(Cleanup::Cache)),
            StorageAction::ClearAll => *pending = Some(Pending::Clean(Cleanup::All)),
            StorageAction::Mailbox(index) => {
                if let Some(row) = usage.mailboxes.get(index).filter(|m| m.cached > 0) {
                    *pending = Some(Pending::Clean(Cleanup::Mailbox(row.key.clone())));
                }
            }
            StorageAction::Choose => {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("选择存储文件夹".into()),
                });
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let result: Result<_> =
                        async { Ok(rx.await??.and_then(|mut dirs| dirs.pop())) }.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        match result {
                            Ok(Some(dir)) => {
                                this.page = Some(Page::Storage(Some(Pending::Move(dir))))
                            }
                            Ok(None) => (),
                            Err(e) => {
                                this.db.error(LogEvent::Storage, &e);
                                this.status = format!("选择文件夹失败 · {e:#}")
                            }
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            StorageAction::Confirm => {
                let Some(op) = pending.take() else { return };
                self.cancel_scans(cx);
                if let Pending::Clean(Cleanup::Mailbox(key)) = &op {
                    for (a, writer) in &self.writers {
                        if a.key() == *key {
                            writer.stop.store(true, Ordering::Relaxed);
                        }
                    }
                    self.jobs.retain(|account, flag| {
                        if account.key() == *key {
                            flag.store(true, Ordering::Relaxed);
                            return false;
                        }
                        true
                    });
                } else {
                    self.cancel_all();
                }
                self.busy = true;
                match &op {
                    Pending::Clean(Cleanup::Mailbox(key)) => {
                        self.link_errors.retain(|a, _| a.key() != *key)
                    }
                    Pending::Clean(Cleanup::All | Cleanup::Cache) => self.link_errors.clear(),
                    _ => (),
                }
                let task = match op {
                    Pending::Move(dir) => {
                        self.status = "正在迁移并验证邮件数据库，请勿断开存储设备…".into();
                        self.db.relocate(dir, self.profiles.clone())
                    }
                    Pending::Clean(mode) => {
                        self.status = "正在清理本地数据并回收空间…".into();
                        self.db.clean(mode, self.profiles.clone())
                    }
                };
                cx.spawn(async move |this, cx| {
                    let result: Result<_> = async { task.await? }.await;
                    let _ = this.update(cx, |this, cx| {
                        match result {
                            Ok(change) => {
                                let prior = this.selected.and_then(|i| this.mails.get(i));
                                let keep = prior.and_then(|old| {
                                    change
                                        .mails
                                        .iter()
                                        .position(|m| m.owner == old.owner && m.id == old.id)
                                });
                                this.mails = change.mails;
                                this.refresh_content(cx);
                                this.refresh_reviews(cx);
                                if keep.is_some() {
                                    this.selected = keep
                                } else {
                                    this.first()
                                }
                                this.status = change.message;
                            }
                            Err(e) => {
                                this.db.error(LogEvent::Storage, &e);
                                this.status = format!("存储操作失败 · {e:#}")
                            }
                        }
                        this.refresh_usage(false, cx);
                        cx.notify()
                    });
                })
                .detach();
            }
        }
    }

    fn refresh_usage(&mut self, initial: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.usage = None;
        let task = self.db.usage();
        cx.spawn(async move |this, cx| {
            let result: Result<_> = async { task.await? }.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(stats) => {
                        this.usage = Some(stats);
                        if initial {
                            this.status = "本地存储 · 包含所有邮箱及历史缓存".into();
                        }
                    }
                    Err(e) => {
                        this.db.error(LogEvent::Usage, &e);
                        this.status = format!("存储统计失败 · {e:#}")
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
}
