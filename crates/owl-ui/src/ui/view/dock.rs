//! 助手与邮件工作区共享窗口，保留足够的阅读宽度。两个方向分别记忆拖动尺寸。
//! @author Andersen
use super::*;

/// 助手相对邮件工作区的停靠方式。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dock {
    /// 在阅读区域右侧显示。
    Right(f32),
    /// 在正文下方显示。
    Bottom(f32),
}
impl Dock {
    /// 根据当前窗口限制可拖动范围。
    pub fn fit(
        width: f32,
        height: f32,
        compact: bool,
        side: Option<f32>,
        bottom: Option<f32>,
    ) -> Self {
        let min_work = if compact { 720. } else { 880. };
        if width >= min_work + 360. {
            Self::Right(
                side.unwrap_or(388.)
                    .clamp(360., (width - min_work).min(620.)),
            )
        } else {
            // height 已扣除标题栏、状态栏和提醒。短窗口为邮件正文保留空间。
            let max = (height * 0.52).min(height - 232.).clamp(150., 440.);
            Self::Bottom(bottom.unwrap_or(height * 0.34).clamp(190_f32.min(max), max))
        }
    }
    /// 计算底部停靠实际占用的高度。
    pub fn occupied_height(self) -> f32 {
        match self {
            Self::Bottom(height) => height,
            Self::Right(_) => 0.,
        }
    }
    /// 计算右侧停靠实际占用的宽度。
    pub fn occupied_width(self) -> f32 {
        match self {
            Self::Right(width) => width,
            Self::Bottom(_) => 0.,
        }
    }
}

/// 拖动助手分隔线的交互标记。
struct DragDock;
impl Render for DragDock {
    /// 提供拖动助手时的视觉反馈。
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Owl {
    /// 组装停靠助手和尺寸调整入口。
    pub(super) fn dock_panel(
        &self,
        dock: Dock,
        chat: &crate::ui::sessions::Chat,
        cx: &Context<Self>,
    ) -> Div {
        if chat.minimized {
            let restore = Button::new("restore-assistant")
                .small()
                .ghost()
                .h(px(32.))
                .flex_1()
                .child(icon(G::Sparkles, 16.).text_color(rgb(palette().accent)))
                .child("展开 AI 助手")
                .child(
                    text(
                        self.ai
                            .session(chat.id)
                            .map(|s| s.title().to_owned())
                            .unwrap_or_default(),
                        12.,
                        palette().sub,
                    )
                    .min_w_0()
                    .truncate(),
                )
                .child(spacer())
                .child(icon(G::ChevronUp, 14.))
                .on_click(cx.listener(|this, _, w, cx| {
                    if let Some(chat) = this.ai.chat.as_mut() {
                        chat.minimized = false;
                        chat.input.update(cx, |s, cx| s.focus(w, cx));
                    }
                    cx.notify()
                }));
            return h_flex()
                .w_full()
                .h(px(42.))
                .px_3()
                .border_t_1()
                .border_color(rgb(palette().edge))
                .bg(rgb(palette().side))
                .child(restore)
                .child(self.tool("close-mini", G::X, "关闭助手", A::Ai(Op::Hide), cx));
        }
        let bottom = matches!(dock, Dock::Bottom(_));
        let resize = move |this: &mut Owl, point: Point<Pixels>, cx: &mut Context<Owl>| {
            let Some((origin, initial)) = this.ai.drag_start else {
                return;
            };
            if bottom {
                this.ai.layout.dock_height = Some(initial + f32::from(origin.y - point.y));
            } else {
                this.ai.layout.dock_width = Some(initial + f32::from(origin.x - point.x));
            }
            cx.notify();
        };
        let finish =
            move |this: &mut Owl, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Owl>| {
                resize(this, event.position, cx);
                if this.ai.drag_start.take().is_some() {
                    this.save_layout(cx);
                }
            };
        // 分隔线只画一像素，命中区域向面板内延伸。快速拖动时释放点可能已离开分隔线。
        let edge = div()
            .id("assistant-edge")
            .absolute()
            .left_0()
            .top_0()
            .occlude()
            .border_color(rgb(palette().edge))
            .when(bottom, |e| {
                e.w_full().h(px(9.)).border_t_1().cursor_row_resize()
            })
            .when(!bottom, |e| {
                e.h_full().w(px(9.)).border_l_1().cursor_col_resize()
            })
            .hover(|e| e.border_color(rgb(palette().sub)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let (Dock::Right(size) | Dock::Bottom(size)) = dock;
                    this.ai.drag_start = Some((event.position, size));
                    cx.notify();
                }),
            )
            .on_drag(DragDock, |_, _, _, cx| cx.new(|_| DragDock))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragDock>, _, cx| {
                    resize(this, event.event.position, cx)
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(finish))
            .on_mouse_up_out(MouseButton::Left, cx.listener(finish));
        let panel = v_flex()
            .relative()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .flex_shrink_0()
            .bg(rgb(palette().side));
        match dock {
            Dock::Right(width) => panel.w(px(width)).h_full(),
            Dock::Bottom(height) => panel.h(px(height)).w_full(),
        }
        .child(self.chat_panel(chat, bottom, cx))
        .child(edge)
    }
}

/// 拖动邮件列表边界的交互标记。
struct DragList;
impl Render for DragList {
    /// 绘制当前拖动状态的反馈。
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Owl {
    /// 处理邮件列表与正文之间的分隔边界。
    pub(super) fn list_edge(
        &self,
        width: f32,
        work: f32,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let resize = move |this: &mut Owl, point: Point<Pixels>, cx: &mut Context<Owl>| {
            if let Some((origin, initial, _)) = this.list_drag {
                let target = initial + f32::from(point.x - origin);
                this.layout.list_width = Some(MailPanes::fit(work, compact, Some(target)).list);
                cx.notify();
            }
        };
        let finish =
            move |this: &mut Owl, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Owl>| {
                if let Some((origin, _, previous)) = this.list_drag {
                    if event.position.x == origin {
                        // 点击或拖回起点时保留原始偏好，尤其不能将自动宽度锁定为像素值。
                        this.layout.list_width = previous;
                    } else {
                        resize(this, event.position, cx);
                        this.save_main_layout(cx);
                    }
                    this.list_drag = None;
                    cx.notify();
                }
            };
        div()
            .id("mail-list-edge")
            .absolute()
            .right_0()
            .top_0()
            .h_full()
            .w(px(6.))
            .occlude()
            .cursor_col_resize()
            .border_r_1()
            .border_color(rgb(if self.list_drag.is_some() {
                palette().accent
            } else {
                palette().edge
            }))
            .hover(|e| e.border_color(rgb(palette().accent)))
            .tooltip(|w, cx| {
                tooltip::Tooltip::new("拖动调整邮件列表，双击恢复自动宽度").build(w, cx)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.list_drag = None;
                        this.layout.list_width = None;
                        this.save_main_layout(cx);
                    } else {
                        this.list_drag = Some((event.position.x, width, this.layout.list_width));
                    }
                    cx.notify();
                }),
            )
            .on_drag(DragList, |_, _, _, cx| cx.new(|_| DragList))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragList>, _, cx| {
                    resize(this, event.event.position, cx)
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(finish))
            .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
    }
}

#[cfg(test)]
mod tests {
    use super::Dock;
    /// 限制拖动尺寸以保留最小可读区域。
    #[test]
    fn dock_protects_reader_and_clamps_drag_sizes() {
        for compact in [true, false] {
            for width in [800., 1024., 1080., 1200., 1240., 1380., 1920.] {
                for size in [None, Some(-500.), Some(5000.)] {
                    let dock = Dock::fit(width, 424., compact, size, size);
                    match dock {
                        Dock::Right(w) => {
                            assert!((360. ..=620.).contains(&w));
                            assert!(width - w >= if compact { 720. } else { 880. });
                        }
                        Dock::Bottom(h) => {
                            assert_eq!(dock.occupied_width(), 0.);
                            assert!((190. ..=192.).contains(&h));
                            assert!(424. - dock.occupied_height() >= 232.);
                        }
                    }
                }
            }
        }
        assert_eq!(Dock::fit(1380., 880., false, None, None), Dock::Right(388.));
        assert!(matches!(
            Dock::fit(800., 500., true, None, None),
            Dock::Bottom(_)
        ));
    }
}
