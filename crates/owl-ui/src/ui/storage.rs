//! 本地存储面板。只在二次确认后才提交迁移和清理。
//! @author Andersen
use super::*;
use crate::store::storage::{Category, Cleanup, Policy};
use std::{path::PathBuf, time::Duration};

/// 存储管理设置的分区。
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    /// 本机占用概览。
    #[default]
    Overview,
    /// 按账号查看用量。
    Mailboxes,
    /// 自动维护配置。
    Automatic,
    /// 存储路径与迁移。
    Location,
}

/// 存储设置的用户操作。
#[derive(Clone, Copy)]
pub(super) enum StorageAction {
    /// 展示当前使用量。
    Show,
    /// 切换存储面板。
    Tab(Tab),
    /// 编辑维护策略。
    Edit(Policy),
    /// 保存保留期限及上限。
    Save,
    /// 指定要清理的记录类别。
    Category(Category),
    /// 立即执行维护。
    Run,
    /// 打开当前数据位置。
    Open,
    /// 选择新的存储目录。
    Choose,
    /// 合并存放邮件与运行日志。
    Join,
    /// 请求恢复默认目录。
    DefaultDir,
    /// 回收数据库闲置空间。
    Compact,
    /// 可回收的升级文件，按选择包含远程图片副本。
    Disposable(bool),
    /// 清除服务器缓存。
    Cache,
    /// 只清除指定邮箱缓存。
    Mailbox(usize),
    /// 清理指定邮箱的图片。
    Pictures(usize),
    /// 清空全部本地邮件。
    ClearAll,
    /// 确认所选存储操作。
    Confirm,
}
/// 需要人工确认的待执行变更。
pub(super) enum Pending {
    /// 独立缓存操作，永远不调用邮件、附件或会话清理。
    Disposable(bool),
    /// 待切换到的目标目录。
    Move(PathBuf),
    /// 待清理图片的邮箱键。
    Pictures(String),
    /// 按指定范围整理邮件数据。
    Clean(Cleanup),
    /// 清理单独的记录类别。
    Category(Category),
    /// 按当前策略执行维护。
    Run,
}

impl Owl {
    /// 处理目录选择、维护及清理确认。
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
            StorageAction::Disposable(images) => {
                let images = images && usage.images > 0;
                if images || self.update_usage.is_some_and(|u| u.reclaimable > 0) {
                    *pending = Some(Pending::Disposable(images));
                }
            }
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
                if let Pending::Disposable(images) = op {
                    self.clean_disposable(images, cx);
                    return;
                }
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
                    Pending::Category(_)
                    | Pending::Run
                    | Pending::Pictures(_)
                    | Pending::Disposable(_) => unreachable!(),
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

    /// 两类可重建缓存分别提交。任一操作失败时保留另一项的真实结果。
    fn clean_disposable(&mut self, images: bool, cx: &mut Context<Self>) {
        let updates = self.updater.official && self.update_usage.is_some_and(|u| u.reclaimable > 0);
        let task = updates.then(|| self.runtime.spawn_blocking(owl_app::updates::clean_cache));
        let pictures = images.then(|| self.db.clear_category(Category::Pictures));
        self.busy = true;
        self.status = "正在核对并清理缓存…".into();
        cx.spawn(async move |this, cx| {
            let mut messages = Vec::new();
            if let Some(task) = task {
                messages.push(match task.await {
                    Ok(Ok(u)) => format!(
                        "升级缓存已回收 {}{}",
                        view::storage::size_label(u.removed),
                        if u.skipped > 0 {
                            "，已跳过占用或异常文件"
                        } else {
                            ""
                        }
                    ),
                    _ => "升级缓存清理失败".to_owned(),
                });
            }
            let mut cleared = false;
            if let Some(request) = pictures {
                cleared = matches!(request.await, Ok(Ok(_)));
                messages.push(
                    if cleared {
                        "图片缓存已清除，数据库空间可复用"
                    } else {
                        "图片缓存清理失败"
                    }
                    .into(),
                );
            }
            let _ = this.update(cx, |this, cx| {
                if cleared {
                    this.invalidate_mail_images();
                }
                this.status = messages.join(" · ");
                this.refresh_usage(false, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// 提交指定类别的维护任务。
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

    /// 先让首屏加载完成。后台仅检查到期策略，运行时间记录在数据库，重启不重复执行。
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

    /// 获取操作后的实际容量快照。
    fn refresh_usage(&mut self, initial: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.usage = None;
        let task = self.db.usage();
        let cache = self
            .updater
            .official
            .then(|| self.runtime.spawn_blocking(owl_app::updates::cache_usage));
        cx.spawn(async move |this, cx| {
            let result: Result<_> = async { task.await? }.await;
            let cache = match cache {
                Some(job) => job.await.ok().and_then(Result::ok),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.update_usage = cache;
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
