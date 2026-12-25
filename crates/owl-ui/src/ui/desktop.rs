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

impl Owl {
    /// 系统回调仅写入队列，不在操作系统的菜单事件循环里修改窗口。
    pub fn connect_desktop(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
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
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() && this.desktop.hidden {
                this.desktop.hidden = false;
                cx.notify();
            }
        })
        .detach();
        self.desktop.badge();
        self.desktop.response = Some(tx);
        self.configure_notifications(cx);
        cx.spawn_in(w, async move |this, cx| {
            while let Some(action) = rx.recv().await {
                if !matches!(
                    cx.update(
                        |w, cx| this.update(cx, |this, cx| this.desktop_action(action, w, cx))
                    ),
                    Ok(Ok(()))
                ) {
                    break;
                }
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
        if matches!(action, DesktopAction::Sync) {
            self.sync_enabled(true, cx);
            return;
        }
        self.desktop.hidden = false;
        cx.notify();
        if let Some(tray) = &self.desktop.tray {
            tray.show()
        }
        cx.activate(true);
        w.activate_window();
        match action {
            DesktopAction::Quit => self.act(Action::Quit, w, cx),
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
