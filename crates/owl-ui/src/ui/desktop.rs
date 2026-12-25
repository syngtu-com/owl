//! 桌面事件只在界面线程消费。通知中心不接收邮件正文、主题、地址或数据库键。
//! @author Andersen
use super::*;
use crate::store::layout::DesktopPreferences;
use std::time::Duration;

/// 原生实现由桌面入口注入，测试和无托盘环境仍可正常关闭窗口。
pub trait DesktopTray {
    /// 失败时窗口必须保持可见或走正常关闭。
    fn hide(&self) -> bool;
    /// 还原最小化或隐藏的窗口。
    fn show(&self);
    /// 关联新主窗口，托盘宿主不随主窗口销毁。
    #[cfg(windows)]
    fn attach(&self, window: &Window);
    /// 零表示清空数字。
    fn set_unread(&self, count: usize);
}

/// 通过通道合并两个平台的通知和菜单事件。
pub enum DesktopAction {
    /// 仅激活窗口。
    Show,
    /// 同步可用邮箱。
    Sync,
    /// 保存草稿并退出。
    Quit,
    /// 系统返回不包含个人数据的通知编号。
    Notification(String),
}

/// 仅保存会话中的临时通知映射。
pub(super) struct DesktopState {
    /// 窗口已隐藏，暂停正文与图片渲染。
    pub(super) hidden: bool,
    /// 状态项失效时禁止隐藏主窗口。
    pub(super) tray: Option<Box<dyn DesktopTray>>,
    /// 与主题分开保存。
    pub(super) preferences: DesktopPreferences,
    /// 按邮箱复用随机标签，同一轮多封信只发一条。
    tags: HashMap<String, String>,
    /// 记住本会话已同步过的空邮箱。
    initialized: std::collections::HashSet<String>,
    /// 只在本轮释放了独立助手时重建，保持原有停靠偏好。
    restore_assistant: bool,
    /// 快速唤回时取消待释放任务，避免误关新窗口。
    release: Option<gpui_kit::Task<()>>,
    /// Dock 复用托盘事件队列，串行处理唤回请求。
    commands: Option<tokio::sync::mpsc::UnboundedSender<DesktopAction>>,
    /// 当前会话首次需要系统通知时注册回调。
    response: Option<tokio::sync::mpsc::UnboundedSender<DesktopAction>>,
    /// 最近一次成功查询的数字。
    unread: usize,
}
impl DesktopState {
    /// 缺失偏好时使用默认值，托盘不可用时仍正常退出。
    pub(super) fn load(db: &Store) -> Self {
        let preferences = db
            .desktop_preferences()
            .blocking_recv()
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        Self {
            hidden: false,
            restore_assistant: false,
            release: None,
            commands: None,
            response: None,
            tray: None,
            preferences,
            tags: HashMap::new(),
            initialized: Default::default(),
            unread: 0,
        }
    }
    /// 不向系统传递被隐藏的未读数。
    fn badge(&self) {
        if let Some(tray) = &self.tray {
            tray.set_unread(if self.preferences.badge {
                self.unread
            } else {
                0
            });
        }
    }
}

/// 由桌面入口按最新显示器范围打开同一会话的新渲染根。
type Reopen =
    fn(Entity<Owl>, &mut App) -> gpui_kit::Task<anyhow::Result<(AnyWindowHandle, Entity<Owl>)>>;

impl Owl {
    /// 系统回调仅写入队列，不在操作系统的菜单事件循环里修改窗口。
    pub fn connect_desktop(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        reopen: Reopen,
        install: impl FnOnce(&Window, Box<dyn Fn(DesktopAction)>) -> Option<Box<dyn DesktopTray>>,
    ) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let menu = tx.clone();
        self.desktop.tray = install(
            w,
            Box::new(move |cmd| {
                let _ = menu.send(cmd);
            }),
        );
        self.desktop.badge();
        self.desktop.commands = Some(tx.clone());
        self.desktop.response = Some(tx);
        self.configure_notifications(cx);
        // 监听器只依赖应用上下文。重建完成前排队，避免两次点击打开两个窗口。
        cx.spawn(async move |this, cx| {
            while let Some(action) = rx.recv().await {
                let Some(session) = this.upgrade() else { break };
                let target = session.update(cx, |owl, cx| {
                    match action {
                        DesktopAction::Sync => {
                            owl.sync_enabled(true, cx);
                            return None;
                        }
                        DesktopAction::Quit if owl.close_window(cx) => {
                            cx.quit();
                            return None;
                        }
                        _ => {}
                    }
                    owl.desktop.release = None;
                    Some(owl.main_window)
                });
                let Some(mut handle) = target else { continue };
                if !cx.update(|cx| cx.windows().contains(&handle)) {
                    let task = cx.update(|cx| reopen(session.clone(), cx));
                    match task.await {
                        Ok((opened, _)) => handle = opened,
                        Err(_) => {
                            session.update(cx, |owl, _| owl.db.note(LogEvent::Window));
                            continue;
                        }
                    }
                }
                let _ = handle.update(cx, |_, w, cx| {
                    session.update(cx, |owl, cx| owl.desktop_action(action, w, cx));
                });
            }
        })
        .detach();
        if self.desktop.tray.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut previous = None;
            let mut scope = Vec::new();
            loop {
                let Ok(query) = this.update(cx, |this, _| {
                    if !this.desktop.preferences.badge {
                        previous = None;
                        return None;
                    }
                    let keys = this
                        .profiles
                        .enabled()
                        .map(|(_, a)| a.key())
                        .collect::<Vec<_>>();
                    if keys != scope {
                        previous = None;
                        scope = keys;
                    }
                    Some(this.db.desktop_unread(scope.clone(), previous))
                }) else {
                    break;
                };
                if let Some(query) = query
                    && let Ok(Ok(Some((version, count)))) = query.await
                {
                    previous = Some(version);
                    let _ = this.update(cx, |this, cx| {
                        if count == 0 && this.desktop.unread > 0 {
                            for tag in this.desktop.tags.values() {
                                cx.dismiss_system_notification(tag).detach();
                            }
                        }
                        if this.desktop.unread != count {
                            this.desktop.unread = count;
                            this.desktop.badge();
                        }
                    });
                }
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        })
        .detach();
    }

    /// 关闭所有项目时不主动请求系统授权。
    fn configure_notifications(&mut self, cx: &App) {
        let p = self.desktop.preferences;
        if p.mail || p.tasks || p.badge {
            self.enable_notifications(cx);
        }
    }
    /// 根据通知偏好或主动测试注册。系统拒绝后通过系统设置修改。
    pub(super) fn enable_notifications(&mut self, cx: &App) {
        let Some(tx) = self.desktop.response.take() else {
            return;
        };
        cx.on_system_notification_response(move |response, _| {
            let _ = tx.send(DesktopAction::Notification(response.tag.to_string()));
        });
    }

    /// 最后一个窗口消失时由桌面入口判断是否继续运行。
    pub fn in_background(&self) -> bool {
        self.desktop.hidden
    }

    /// 无窗口时也保留布局，不为重新打开而读取磁盘。
    pub fn main_layout(&self) -> &crate::store::layout::MainLayout {
        &self.layout
    }

    /// 由系统、保存失败或 Dock 请求唤回。
    pub fn request_show(&self) {
        if let Some(tx) = &self.desktop.commands {
            let _ = tx.send(DesktopAction::Show);
        }
    }

    /// 只为新窗口重建焦点、输入监听和渲染，不再次注册后台任务。
    pub fn attach_main(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.main_window = w.window_handle();
        self.desktop.hidden = false;
        w.set_window_title(&format!("{} · 邮件", self.product.name));
        #[cfg(windows)]
        if let Some(tray) = &self.desktop.tray {
            tray.attach(w);
        }
        install(resolve(self.appearance.skin, w.appearance()), cx);
        self.track_main_window(w, cx);
        self.rebind_inputs(w, cx);
        self.focus.focus(w, cx);
        self.rebind_chat(w, cx);
        if std::mem::take(&mut self.desktop.restore_assistant) && self.ai.chat.is_some() {
            self.detach_assistant(w, cx);
        }
        if let Some(e) = &self.editor {
            e.rich.focus.focus(w, cx);
        }
        cx.notify();
    }

    /// 隐藏后给快速恢复和窗口内异步操作留出时间。只移除原窗口，绝不走退出分支。
    pub(super) fn background(&mut self, cx: &mut Context<Self>) {
        self.suspend_view(cx);
        let handle = self.main_window;
        self.desktop.release = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let retry = this.update(cx, |owl, cx| {
                    if !owl.desktop.hidden || owl.main_window != handle {
                        return false;
                    }
                    if owl.busy || owl.ai.testing || owl.outputs.window_busy()
                        || matches!(&owl.page, Some(Page::Ai(f)) if f.edit.as_ref().is_some_and(|edit| edit.loading.is_some())) {
                        return true;
                    }
                    if !owl.checkpoint_draft(cx) {
                        owl.request_show();
                        return false;
                    }
                    // 扩展没有窗口重绑契约。输入法组合文本提交前也保留原生输入上下文。
                    if matches!(owl.page, Some(Page::Extension(..)))
                        || owl.editor.as_ref().is_some_and(|e| e.rich.marked.is_some()) {
                        return false;
                    }
                    if let Some(assistant) = owl.ai.window.take() {
                        owl.desktop.restore_assistant = true;
                        owl.save_layout(cx);
                        cx.defer(move |cx| {
                            let _ = assistant.update(cx, |_, w, _| w.remove_window());
                        });
                    }
                    owl.save_main_layout(cx);
                    owl.list_drag = None;
                    if let Some(e) = &mut owl.editor {
                        e.rich.layout = Default::default();
                        e.rich.selecting = false;
                        e.rich.resize = None;
                        for (_, image) in &e.rich.pictures {
                            ImageSource::from(image.clone()).remove_asset(cx);
                        }
                    }
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, w, _| w.remove_window());
                    });
                    false
                });
                if !matches!(retry, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// 仅回收可重建的视图数据，保留草稿、选区、同步与提醒任务。
    pub(super) fn suspend_view(&mut self, cx: &mut Context<Self>) {
        self.desktop.hidden = true;
        self.release_mail_view(cx);
        *self.layout_cache.get_mut() = Default::default();
        self.outputs.release_view_cache();
        cx.notify();
    }

    /// 激活时保留未保存的写信、设置和待办表单。
    pub(super) fn desktop_action(
        &mut self,
        action: DesktopAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.desktop.hidden = false;
        cx.notify();
        if let Some(tray) = &self.desktop.tray {
            tray.show()
        }
        cx.activate(true);
        w.activate_window();
        match action {
            // 退出被草稿或运行中的任务阻止时，只恢复窗口显示原因。
            DesktopAction::Quit => (),
            DesktopAction::Notification(tag)
                if tag.starts_with("todo-")
                    && self.editor.is_none()
                    && self.page.is_none()
                    && self.planner.form.is_none()
                    && !self.busy =>
            {
                self.act(Action::Task(T::Alerts), w, cx)
            }
            DesktopAction::Notification(tag)
                if tag.starts_with("mail-")
                    && self.editor.is_none()
                    && self.page.is_none()
                    && self.planner.form.is_none()
                    && !self.busy =>
            {
                let switch = self
                    .profiles
                    .enabled()
                    .find(|(_, a)| {
                        self.desktop.tags.get(&a.key()) == Some(&tag) && !self.profiles.includes(a)
                    })
                    .map(|(i, _)| i);
                self.act(Action::Folder(Folder::Inbox), w, cx);
                if let Some(index) = switch {
                    self.act(Action::Switch(index), w, cx);
                }
            }
            _ => (),
        }
    }

    /// 只统计本轮真正新增并提交的未读收件箱邮件。
    pub(super) fn notify_incoming(
        &mut self,
        account: &Account,
        added: &[Mail],
        initial: bool,
        cx: &App,
    ) {
        let key = account.key();
        let first = self.desktop.initialized.insert(key.clone());
        let count = mail_count(
            added,
            initial && first,
            self.desktop.preferences.mail && self.profiles.enabled().any(|(_, a)| a == account),
        );
        if count == 0 {
            return;
        }
        let tag = self
            .desktop
            .tags
            .entry(key)
            .or_insert_with(|| format!("mail-{}", uuid::Uuid::new_v4()));
        cx.show_system_notification(SystemNotification {
            tag: tag.clone().into(),
            title: format!("{} · 新邮件", self.product.name).into(),
            body: format!("收到 {count} 封新邮件").into(),
            actions: vec![],
        });
    }

    /// 会话立即生效，落盘失败提示用户。
    pub(super) fn change_desktop(&mut self, next: DesktopPreferences, cx: &mut Context<Self>) {
        if self.desktop.preferences.tasks && !next.tasks {
            for t in self.planner.data.todos.iter().filter(|t| t.notified) {
                cx.dismiss_system_notification(&todos::task_tag(t.id))
                    .detach();
            }
        }
        self.desktop.preferences = next;
        self.configure_notifications(cx);
        self.desktop.badge();
        if !next.mail {
            for tag in self.desktop.tags.values() {
                cx.dismiss_system_notification(tag).detach();
            }
        }
        let saved = self.db.save_preference("desktop_preferences", next);
        cx.spawn(async move |this, cx| {
            if !matches!(saved.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    if this.desktop.preferences == next {
                        this.status = "未能保存托盘与通知设置".into();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }
}

#[cfg(all(debug_assertions, feature = "visual-tests"))]
impl Owl {
    /// 离线验收走正式编辑器和释放路径，不触发真实发送。
    #[doc(hidden)]
    pub fn visual_background(
        &mut self,
        draft: Option<Mail>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mail) = draft {
            self.start_edit(mail, w, cx);
        }
        self.background(cx);
    }

    /// 仅测试构建允许对照编辑器和数据库内容。
    #[doc(hidden)]
    pub fn visual_draft(&self, cx: &App) -> Option<Mail> {
        self.editor.as_ref().map(|e| e.snapshot(cx))
    }
}

/// 历史导入和未订阅的项目不构造系统通知。
fn mail_count(added: &[Mail], historical: bool, enabled: bool) -> usize {
    if historical || !enabled {
        return 0;
    }
    added
        .iter()
        .filter(|m| m.folder == Folder::Inbox && m.unread)
        .count()
}

#[cfg(test)]
mod tests {
    use super::{DesktopPreferences, Folder, Mail, mail_count};
    /// 多封信汇总时忽略已读、已发送、已删除和垃圾邮件；待办开关不能替代邮件授权。
    #[test]
    fn mail_notifications_require_explicit_interest_and_new_inbox_rows() {
        let inbox = Mail {
            folder: Folder::Inbox,
            unread: true,
            ..Default::default()
        };
        let mut added = vec![
            inbox.clone(),
            inbox.clone(),
            Mail {
                unread: false,
                ..inbox.clone()
            },
        ];
        for folder in [Folder::Sent, Folder::Spam, Folder::Trash, Folder::Drafts] {
            added.push(Mail {
                folder,
                ..inbox.clone()
            });
        }
        let prefs = DesktopPreferences {
            mail: false,
            ..Default::default()
        };
        assert_eq!(mail_count(&added, false, prefs.mail), 0);
        assert_eq!(mail_count(&added, true, true), 0);
        assert_eq!(mail_count(&added, false, true), 2);
        assert_eq!(mail_count(&[], false, true), 0);
    }
}
