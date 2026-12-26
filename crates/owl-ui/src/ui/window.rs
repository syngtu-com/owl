//! 邮件主窗口的布局只根据主窗口事件更新，独立助手触发退出时仍然使用主窗口坐标。
//! @author Andersen
use super::*;

/// 根据可用空间判断侧栏是否应收起。
fn sidebar_compact(preference: Option<bool>, width: f32, docked: bool) -> bool {
    preference.unwrap_or(width < if docked { 1240. } else { 1060. })
}

impl Owl {
    /// 合并窗口宽度和手动选择决定折叠状态。
    pub(super) fn compact_sidebar(&self, width: f32) -> bool {
        let docked = self.ai.chat.is_some() && self.ai.window.is_none() && self.page.is_none();
        sidebar_compact(self.layout.sidebar_collapsed, width, docked)
    }

    /// 记录用户明确选择的侧栏状态。
    pub(super) fn toggle_sidebar(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.layout.sidebar_collapsed =
            Some(!self.compact_sidebar(f32::from(w.viewport_size().width)));
        self.save_main_layout(cx);
    }

    /// 获取主窗口当前屏幕与边界。
    pub(super) fn capture_main_window(&mut self, w: &Window, cx: &App) {
        if w.window_handle() != self.main_window {
            return;
        }
        let (display, bounds) = crate::layout::snapshot(w, cx);
        if bounds[2] <= 0. || bounds[3] <= 0. {
            return;
        }
        self.layout.display = display;
        self.layout.bounds = Some(bounds);
        self.layout.maximized = matches!(w.window_bounds(), WindowBounds::Maximized(_));
    }

    /// 只重建输入框的窗口监听。保留实体编号及其业务订阅、选区、掩码和未提交值。
    /// 密码和密钥仍只在内存里，不为恢复窗口额外写入配置或访问钥匙串。
    pub(super) fn rebind_inputs(&self, w: &mut Window, cx: &mut Context<Self>) {
        let mut bind = |input: &Field| {
            input.update(cx, |state, cx| {
                let style = state.presentation();
                let selection = state.selections();
                *state = InputState::new(w, cx)
                    .placeholder(style.placeholder().clone())
                    .masked(style.is_masked())
                    .default_value(state.value());
                state.set_selections(selection, cx);
            });
        };
        bind(&self.search);
        if let Some(editor) = &self.editor {
            for input in [&editor.to, &editor.cc, &editor.subject] {
                bind(input);
            }
            match &editor.rich.panel {
                Some(rich::Panel::Link(label, address)) => {
                    bind(label);
                    bind(address);
                }
                Some(rich::Panel::Table(rows)) => rows.iter().flatten().for_each(&mut bind),
                Some(rich::Panel::Library(_, name, _)) => bind(name),
                None => {}
            }
        }
        if let Some(form) = &self.planner.form {
            bind(&form.title);
            bind(&form.person);
            bind(&form.due);
        }
        match &self.page {
            Some(Page::OAuthApps(o)) => {
                bind(&o.id);
                bind(&o.directory);
            }
            Some(Page::Edit(form)) => {
                for input in [
                    &form.setup.endpoint,
                    &form.email,
                    &form.password,
                    &form.imap,
                    &form.smtp,
                ] {
                    bind(input);
                }
                if let Some(oauth) = &form.oauth {
                    bind(&oauth.id);
                    bind(&oauth.directory);
                    bind(&oauth.secret);
                }
            }
            Some(Page::Proxy(form)) => bind(&form.address),
            Some(Page::Logs(panel)) => bind(&panel.search),
            Some(Page::Guard(g)) => {
                bind(&g.input);
                bind(&g.query);
            }
            Some(Page::Automation(form)) => {
                bind(&form.customers);
                form.times.iter().for_each(&mut bind);
                if let Some(g) = &form.origin {
                    bind(&g.input);
                    bind(&g.query);
                }
            }
            Some(Page::Ai(form)) => {
                if let Some(edit) = &form.edit {
                    for input in [
                        &edit.alias,
                        &edit.endpoint,
                        &edit.model,
                        &edit.key,
                        &edit.model_filter,
                    ] {
                        bind(input);
                    }
                }
                form.terms.iter().for_each(&mut bind);
                form.protect.search.iter().for_each(&mut bind);
                form.protect.fields.iter().flatten().for_each(&mut bind);
            }
            _ => {}
        }
    }

    /// 监听窗口尺寸和显示器变化。
    pub(super) fn track_main_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.capture_main_window(w, cx);
        let entity = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            entity
                .update(cx, |this, cx| {
                    this.capture_main_window(w, cx);
                    if this.desktop.preferences.close_to_tray
                        && this.desktop.tray.as_ref().is_some_and(|tray| tray.hide())
                    {
                        this.background(cx);
                        return false;
                    }
                    this.close_window(cx)
                })
                .unwrap_or(true)
        });
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() && this.in_background() {
                this.desktop.hidden = false;
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_appearance(w, |this, w, cx| {
            if this.appearance.skin == crate::store::layout::Skin::System {
                install(resolve(this.appearance, w.appearance()), cx);
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_bounds(w, |this, w, cx| {
            this.capture_main_window(w, cx);
            this.layout_save = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                let _ = this.update(cx, |this, cx| this.save_main_layout(cx));
            }));
        })
        .detach();
    }

    /// 按最终位置合并保存窗口偏好。
    pub(super) fn save_main_layout(&self, cx: &mut Context<Self>) {
        let rx = self.db.save_preference("main_layout", self.layout.clone());
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "无法保存主窗口布局".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::sidebar_compact;
    /// 调整窗口或停靠助手后保留手动选择。
    #[test]
    fn explicit_sidebar_choice_is_stable_across_sizes_and_docking() {
        assert!(sidebar_compact(None, 900., false));
        assert!(!sidebar_compact(None, 1150., false));
        assert!(sidebar_compact(None, 1150., true));
        for width in [800., 1100., 1600.] {
            for docked in [false, true] {
                for choice in [false, true] {
                    assert_eq!(sidebar_compact(Some(choice), width, docked), choice);
                }
            }
        }
    }
}
