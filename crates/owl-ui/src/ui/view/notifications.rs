//! 系统通知按关注项独立授权，不影响应用内消息。
//! @author Andersen
use super::*;
use gpui_kit::component::checkbox::Checkbox;

impl Owl {
    /// 窄窗口沿用设置页滚动区域，系统权限只在开启或测试时请求。
    pub(super) fn notification_page(&self, cx: &Context<Self>) -> Div {
        let prefs = self.desktop.preferences;
        let row = |id: &'static str, label: &'static str, detail: &'static str, checked: bool| {
            h_flex()
                .py_3()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .child(text(label, 14., palette().text))
                        .child(text(detail, 12., palette().dim)),
                )
                .child(
                    Checkbox::new(id)
                        .checked(checked)
                        .accessibility_label(label)
                        .on_change(cx.listener(move |this, value: &bool, _, cx| {
                            let mut next = this.desktop.preferences;
                            match id {
                                "mail-notify" => next.mail = *value,
                                "task-notify" => next.tasks = *value,
                                "unread-badge" => next.badge = *value,
                                _ => next.close_to_tray = *value,
                            }
                            this.change_desktop(next, cx);
                        })),
                )
        };
        v_flex().gap_3().child(heading("通知管理"))
            .child(text("只发送你开启的系统通知。关闭后，Owl 内的提醒仍会保留。",13.,palette().dim))
            .child(surface().px_4()
                .child(row("mail-notify","新到未读邮件","按邮箱汇总新邮件数量，首次导入不提醒。",prefs.mail))
                .child(line())
                .child(row("task-notify","待办到期","仅提醒已设置到期提醒的待办，通知中隐藏任务标题。",prefs.tasks)))
            .when(self.desktop.tray.is_some(),|panel|panel.child(heading("角标与后台运行").mt_3())
                .child(surface().px_4()
                    .child(row("unread-badge","显示未读邮件数","统计所有启用的邮箱，不含垃圾邮件和已删除邮件。",prefs.badge))
                    .child(line())
                    .child(row("tray-close","关闭主窗口后继续运行",if cfg!(windows){"从系统托盘打开或退出，后台继续同步和提醒。"}else{"从菜单栏打开或退出，后台继续同步和提醒。"},prefs.close_to_tray))))
            .child(heading("系统权限").mt_3())
            .child(text("首次收到系统授权提示时，请选择是否允许通知。横幅、锁屏、通知中心和声音由系统管理。",12.5,palette().dim))
            .child(h_flex().gap_2()
                .child(Button::new("test-notification").small().label("发送测试通知").on_click(cx.listener(|this,_,_,cx|{
                    this.enable_notifications(cx);
                    cx.show_system_notification(SystemNotification{tag:"owl-test".into(),title:this.product.name.into(),body:"测试通知 · 系统提醒已送达".into(),actions:vec![]});
                })))
                .child(Button::new("system-notifications").small().ghost().label("系统通知设置").on_click(|_,_,cx|{
                    cx.open_url(if cfg!(windows){"ms-settings:notifications"}else{"x-apple.systempreferences:com.apple.Notifications-Settings.extension"});
                })))
    }
}
