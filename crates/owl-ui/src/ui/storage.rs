//! 本地存储面板。只在二次确认后才提交迁移和清理。
use super::*;
use crate::store::storage::{Category, Cleanup, Policy};
use std::{path::PathBuf, time::Duration};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Overview,
    Mailboxes,
    Automatic,
    Location,
}

#[derive(Clone, Copy)]
pub(super) enum StorageAction {
    Show,
    Tab(Tab),
    Edit(Policy),
    Save,
    Category(Category),
    Run,
    Open,
    Choose,
    Join,
    DefaultDir,
    Compact,
    Cache,
    Mailbox(usize),
    Pictures(usize),
    ClearAll,
    Confirm,
}
pub(super) enum Pending {
    Move(PathBuf),
    Pictures(String),
    Clean(Cleanup),
    Category(Category),
    Run,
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
            if !matches!(self.page, Some(Page::Storage(_))) {
                self.storage_tab = Tab::Overview;
            }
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
            StorageAction::Tab(tab) => self.storage_tab = tab,
            StorageAction::Edit(policy) => self.maintenance = policy,
            StorageAction::Save => {
                let request = self.db.set_maintenance(self.maintenance);
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let result: Result<()> = async { request.await? }.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        match result {
                            Ok(()) => {
                                this.invalidate_mail_images();
                                this.status = "存储策略已保存".into();
                                this.refresh_usage(false, cx);
                            }
                            Err(e) => {
                                this.db.error(LogEvent::Storage, &e);
                                this.status = format!("保存失败 · {e:#}");
                            }
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            StorageAction::Category(category) => *pending = Some(Pending::Category(category)),
            StorageAction::Run => *pending = Some(Pending::Run),
            StorageAction::Open => cx.open_with_system(&usage.home),
            StorageAction::Join => *pending = Some(Pending::Move(usage.home.clone())),
            StorageAction::DefaultDir => *pending = Some(Pending::Move(usage.root.clone())),
            StorageAction::Compact => *pending = Some(Pending::Clean(Cleanup::Compact)),
            StorageAction::Cache => *pending = Some(Pending::Clean(Cleanup::Cache)),
            StorageAction::ClearAll => *pending = Some(Pending::Clean(Cleanup::All)),
            StorageAction::Pictures(index) => {
                if let Some(row) = usage.mailboxes.get(index).filter(|row| row.images > 0) {
                    *pending = Some(Pending::Pictures(row.key.clone()))
                }
            }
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
                if matches!(op, Pending::Category(_) | Pending::Run) {
                    self.maintain_category(op, cx);
                    return;
                }
                if let Pending::Pictures(key) = op {
                    self.busy = true;
                    let task = self.db.clear_pictures(key);
                    cx.spawn(async move |this, cx| {
                        let result: Result<_> = async { task.await? }.await;
                        let _ = this.update(cx, |this, cx| {
                            this.invalidate_mail_images();
                            this.status = result.unwrap_or_else(|e| format!("清理失败 · {e}"));
                            this.refresh_usage(false, cx);
                            cx.notify();
                        });
                    })
                    .detach();
                    return;
                }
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
                    Pending::Category(_) | Pending::Run | Pending::Pictures(_) => unreachable!(),
                    Pending::Move(dir) => {
                        self.status = "正在迁移并验证邮件与日志库，请勿断开存储设备…".into();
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

    fn maintain_category(&mut self, op: Pending, cx: &mut Context<Self>) {
        let category = if let Pending::Category(c) = op {
            Some(c)
        } else {
            None
        };
        if matches!(category, Some(Category::Chats))
            && (self.ai.chat.is_some() || self.ai.sessions.iter().any(|s| s.pending))
        {
            self.status = "请等待回复完成并关闭 AI 助手后再清理会话".into();
            return;
        }
        let db = self.db.clone();
        self.busy = true;
        self.status = "正在清理所选内容…".into();
        cx.spawn(async move |this, cx| {
            let result: Result<String> = async {
                if let Some(c) = category {
                    db.clear_category(c).await?
                } else if db.maintain_storage(true).await?? {
                    Ok("已按保存的策略完成清理".into())
                } else {
                    Ok("自动清理未开启".into())
                }
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(msg) => {
                        this.status = msg;
                        this.outputs.invalidate();
                        match category {
                            Some(Category::Chats) => {
                                this.ai.sessions.retain(|s| s.updated == 0);
                                this.ai.last = None;
                                this.ai.resume = None;
                                this.ai.grant = None;
                                this.ai.chat_review = None;
                            }
                            Some(Category::Pictures) => this.invalidate_mail_images(),
                            Some(Category::Calls) => this.ai.stats.logs.clear(),
                            Some(Category::Content(_)) => this.refresh_content(cx),
                            Some(Category::Tasks) => this.refresh_runs(cx),
                            None => {
                                this.refresh_content(cx);
                                this.refresh_runs(cx);
                            }
                            _ => (),
                        }
                        this.refresh_meter(cx);
                    }
                    Err(e) => {
                        this.db.error(LogEvent::Storage, &e);
                        this.status = format!("清理失败 · {e:#}");
                    }
                }
                this.refresh_usage(false, cx);
                cx.notify()
            });
        })
        .detach();
    }

    // 先让首屏加载完成。后台仅检查到期策略，运行时间记录在数据库，重启不重复执行。
    pub(super) fn schedule_maintenance(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut delay = 10;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(delay))
                    .await;
                let Ok(request) = this.update(cx, |this, _| {
                    if this.busy || this.editor.is_some() || this.page.is_some() {
                        None
                    } else {
                        Some(this.db.maintain_storage(false))
                    }
                }) else {
                    break;
                };
                let Some(request) = request else {
                    delay = 60;
                    continue;
                };
                delay = 3600;
                let result: Result<bool> = async { request.await? }.await;
                if this
                    .update(cx, |this, cx| match result {
                        Ok(true) => {
                            this.outputs.invalidate();
                            this.refresh_runs(cx);
                            this.refresh_meter(cx);
                            if this.content_book.is_some() {
                                let task = this.db.content_book();

                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(new)) = task.await {
                                        let _ = this.update(cx, |this, cx| {
                                            if this
                                                .content_book
                                                .as_ref()
                                                .is_none_or(|b| b.rules != new.rules)
                                            {
                                                this.invalidate_mail_images();
                                            }
                                            this.content_book = Some(new);
                                            cx.notify()
                                        });
                                    }
                                })
                                .detach();
                            }
                        }
                        Ok(false) => (),
                        Err(e) => this.db.error(LogEvent::Storage, &e),
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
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
                        this.maintenance = stats.policy;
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
