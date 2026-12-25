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

    /// 监听窗口尺寸和显示器变化。
    pub(super) fn track_main_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.capture_main_window(w, cx);
        cx.observe_window_appearance(w, |this, w, cx| {
            if this.appearance.skin == crate::store::layout::Skin::System {
                install(resolve(this.appearance.skin, w.appearance()), cx);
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
