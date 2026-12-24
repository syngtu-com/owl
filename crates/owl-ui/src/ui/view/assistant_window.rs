//! 两个窗口共用 Owl 的会话、工具箱和任务状态。只在目标窗口构建输入控件。
//! @author Andersen
use super::*;
use crate::layout;

/// 与主窗口共享会话的独立助手窗口。
struct AssistantWindow {
    /// 系统标题使用的应用名称。
    name: &'static str,
    /// 拥有助手状态的主窗口实体。
    owner: WeakEntity<Owl>,
    /// 合并连续位置变化的保存任务。
    bounds_save: Option<gpui_kit::Task<()>>,
}

/// 计算当前显示器内的可用窗口区域。
fn geometry(
    screen: Bounds<Pixels>,
    saved: Option<[f32; 4]>,
) -> (Bounds<Pixels>, gpui_kit::Size<Pixels>) {
    let min = size(
        screen.size.width.min(px(400.)),
        screen.size.height.min(px(480.)),
    );
    let initial = [
        f32::from(screen.right()) - 524.,
        f32::from(screen.origin.y) + 24.,
        500.,
        720.,
    ];
    let fallback = layout::restore(screen, screen, min, Some(initial));
    (layout::restore(screen, fallback, min, saved), min)
}

impl Owl {
    /// 持久化独立窗口与停靠偏好。
    pub(in crate::ui) fn save_layout(&self, cx: &mut Context<Self>) {
        let rx = self
            .db
            .save_preference("assistant_layout", self.ai.layout.clone());
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "无法保存助手窗口布局".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// 捕获窗口移动和尺寸变化。
    fn remember_bounds(&mut self, w: &Window, cx: &App) {
        let (display, bounds) = layout::snapshot(w, cx);
        self.ai.layout.bounds = Some(bounds);
        self.ai.layout.display = display;
    }

    /// 关闭助手界面并同步主视图。
    pub(in crate::ui) fn dismiss_assistant(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.ai.window.take() {
            self.save_layout(cx);
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            });
        }
        self.ai.close_chat();
    }

    /// 将停靠面板移入独立窗口。
    pub(in crate::ui) fn detach_assistant(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let layout = &self.ai.layout;
        let display = layout::display(cx, layout.display.as_deref())
            .or_else(|| w.display(cx))
            .or_else(|| cx.primary_display());
        let visible = display
            .as_ref()
            .map(|d| d.visible_bounds())
            .unwrap_or_else(|| w.bounds());
        let (bounds, min) = geometry(visible, layout.bounds);
        let options = WindowOptions {
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(min),
            ..TitleBar::window_options()
        };
        let owner = cx.weak_entity();
        self.focus.focus(w, cx);
        cx.defer(move |cx| {
            let Some(entity) = owner.upgrade() else {
                return;
            };
            let ai = &entity.read(cx).ai;
            if ai.chat.is_none() || ai.window.is_some() {
                return;
            }
            let fallback = owner.clone();
            let result = gpui_kit::open_window(options, cx, move |w, cx| {
                let name = entity.read(cx).product.name;
                w.set_window_title(&format!("{name} · AI 助手"));
                entity.update(cx, |this, cx| {
                    this.ai.window = Some(w.window_handle());
                    this.ai.layout.detached = true;
                    this.ai.drag_start = None;
                    this.remember_bounds(w, cx);
                    this.rebind_chat(w, cx);
                    this.save_layout(cx);
                });
                let target = owner.clone();
                w.on_window_should_close(cx, move |w, cx| AssistantWindow::close(&target, w, cx));
                cx.new(|cx: &mut Context<AssistantWindow>| {
                    cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                    cx.observe_window_bounds(w, |this, w, cx| {
                        let _ = this.owner.update(cx, |owl, cx| {
                            if owl.ai.window == Some(w.window_handle()) {
                                owl.remember_bounds(w, cx);
                            }
                        });
                        // 连续调整窗口时只写入最后一次位置。主动关闭或停靠时立即保存。
                        this.bounds_save = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(400))
                                .await;
                            let _ = this.update(cx, |this, cx| {
                                let _ = this.owner.update(cx, |owl, cx| owl.save_layout(cx));
                            });
                        }));
                    })
                    .detach();
                    AssistantWindow {
                        name,
                        owner,
                        bounds_save: None,
                    }
                })
            });
            cx.spawn(async move |cx| {
                if result.await.is_err() {
                    let _ = fallback.update(cx, |this, cx| {
                        this.ai.window = None;
                        this.ai.layout.detached = false;
                        this.status = "无法打开独立窗口，助手已停靠到工作区".into();
                        cx.notify();
                    });
                }
            })
            .detach();
        });
    }

    /// 在主窗口和独立窗口间转交操作。
    pub(in crate::ui) fn route_window_action(
        &mut self,
        action: A,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let here = w.window_handle();
        if matches!(action, A::Ai(Op::Detach | Op::Dock)) {
            if self.busy
                || self.ai.testing
                || !self
                    .ai
                    .chat
                    .as_ref()
                    .is_some_and(|chat| chat.manage.is_none())
            {
                return true;
            }
            if self.ai.window == Some(here) && matches!(action, A::Ai(Op::Dock)) {
                self.remember_bounds(w, cx);
                self.ai.layout.detached = false;
                self.ai.window = None;
                self.save_layout(cx);
                let main = self.main_window;
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, w, cx| {
                        w.activate_window();
                        let _ = owner.update(cx, |owl, cx| owl.rebind_chat(w, cx));
                    });
                });
                w.remove_window();
            } else if self.ai.window.is_none() && matches!(action, A::Ai(Op::Detach)) {
                self.detach_assistant(w, cx);
            }
            return true;
        }
        let Some(handle) = self.ai.window else {
            return false;
        };
        // 写信、编辑待办、设置等入口必须回到主窗口，邮件快捷操作转交给现有助手。
        let target = match action {
            A::Ai(Op::Open | Op::MailChat | Op::Batch) if here == self.main_window => handle,
            A::Ai(
                Op::Settings
                | Op::PermissionsPage
                | Op::AuditPage
                | Op::AnswerChat(_, _, true)
                | Op::Automation
                | Op::ReportSettings
                | Op::Report(_)
                | Op::Reports
                | Op::History(crate::ui::sessions::HistoryAction::Original(..))
                | Op::Draft(_),
            )
            | A::Task(_)
            | A::New
            | A::Find
            | A::About
            | A::ResumeSettings
            | A::Settings
            | A::Save
                if here == handle =>
            {
                self.main_window
            }
            _ => return false,
        };
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = target.update(cx, |_, w, cx| {
                w.activate_window();
                if !matches!(action, A::Ai(Op::Open)) {
                    let _ = owner.update(cx, |owl, cx| owl.act(action, w, cx));
                }
            });
        });
        true
    }
}

impl AssistantWindow {
    /// 关闭时记录最后的布局状态。
    fn close(owner: &WeakEntity<Owl>, w: &mut Window, cx: &mut App) -> bool {
        owner
            .update(cx, |owl, cx| {
                if owl.ai.window != Some(w.window_handle()) {
                    return true;
                }
                // 密钥写入完成后需要回到发起操作的窗口更新会话。
                if owl.busy {
                    if let Some(chat) = owl.ai.chat.as_mut() {
                        chat.error = "请等待当前操作完成后再关闭窗口".into();
                    }
                    cx.notify();
                    return false;
                }
                owl.remember_bounds(w, cx);
                owl.ai.window = None;
                owl.ai.close_chat();
                owl.save_layout(cx);
                cx.notify();
                true
            })
            .unwrap_or(true)
    }
}
impl Render for AssistantWindow {
    /// 绘制独立助手的标题和内容。
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self
            .owner
            .update(cx, |owl, cx| {
                owl.ai
                    .chat
                    .as_ref()
                    .map(|chat| owl.chat_panel(chat, false, cx))
            })
            .ok()
            .flatten();
        let close_target = self.owner.clone();
        let dispatch = |action| {
            let owner = self.owner.clone();
            move |w: &mut Window, cx: &mut App| {
                let _ = owner.update(cx, |owl, cx| owl.act(action, w, cx));
            }
        };
        v_flex()
            .id("assistant-window")
            .size_full()
            .bg(rgb(SIDE))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(relative(1.45))
            .text_color(rgb(TEXT))
            .on_action({
                let f = dispatch(A::Quit);
                move |_: &Quit, w, cx| f(w, cx)
            })
            .on_action({
                let f = dispatch(A::Settings);
                move |_: &Settings, w, cx| f(w, cx)
            })
            .on_action({
                let f = dispatch(A::New);
                move |_: &Compose, w, cx| f(w, cx)
            })
            .on_action({
                let f = dispatch(A::Find);
                move |_: &FindMail, w, cx| f(w, cx)
            })
            .on_action({
                let f = dispatch(A::About);
                move |_: &AboutOwl, w, cx| f(w, cx)
            })
            .on_action({
                let f = dispatch(A::Save);
                move |_: &SaveDraft, w, cx| f(w, cx)
            })
            .child(
                TitleBar::new()
                    .bg(rgb(BAR))
                    .h(px(40.))
                    .on_close_window(move |_, w, cx| {
                        if Self::close(&close_target, w, cx) {
                            w.remove_window();
                        }
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .child(img("owl.png").size(px(25.)))
                            .child(text(self.name, 14., TEXT).font_weight(FontWeight::SEMIBOLD)),
                    ),
            )
            .child(div().flex_1().min_h_0().children(panel))
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, geometry, point, px, size};
    /// 恢复位置时确保标题栏仍在可用屏幕内。
    #[test]
    fn restores_position_and_keeps_title_bar_on_available_display() {
        let screen = Bounds::new(point(px(-1440.), px(30.)), size(px(1440.), px(860.)));
        let (b, _) = geometry(screen, Some([-1100., 70., 550., 680.]));
        assert_eq!(
            b,
            Bounds::new(point(px(-1100.), px(70.)), size(px(550.), px(680.)))
        );
        let (b, _) = geometry(screen, Some([2600., -900., 2000., 1300.]));
        assert_eq!(b, screen);
        let (b, min) = geometry(screen, Some([200., 4000., 25., 150.]));
        assert_eq!(b.size, min);
        assert_eq!(b.origin, point(px(-400.), px(410.)));
    }
}
