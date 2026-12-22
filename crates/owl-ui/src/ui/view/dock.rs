//! 助手与邮件工作区共享窗口，保留足够的阅读宽度。两个方向分别记忆拖动尺寸。
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dock {
    Right(f32),
    Bottom(f32),
}
impl Dock {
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
            Self::Bottom(bottom.unwrap_or(height * 0.42).clamp(190_f32.min(max), max))
        }
    }
    pub fn occupied_height(self) -> f32 {
        match self {
            Self::Bottom(height) => height,
            Self::Right(_) => 0.,
        }
    }
    pub fn occupied_width(self) -> f32 {
        match self {
            Self::Right(width) => width,
            Self::Bottom(_) => 0.,
        }
    }
}

struct DragDock;
impl Render for DragDock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Owl {
    pub(super) fn dock_panel(
        &self,
        dock: Dock,
        chat: &crate::ui::sessions::Chat,
        cx: &Context<Self>,
    ) -> Div {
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
            .border_color(rgb(EDGE))
            .when(bottom, |e| {
                e.w_full().h(px(9.)).border_t_1().cursor_row_resize()
            })
            .when(!bottom, |e| {
                e.h_full().w(px(9.)).border_l_1().cursor_col_resize()
            })
            .hover(|e| e.border_color(rgb(SUB)))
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
            .bg(rgb(SIDE));
        match dock {
            Dock::Right(width) => panel.w(px(width)).h_full(),
            Dock::Bottom(height) => panel.h(px(height)).w_full(),
        }
        .child(self.chat_panel(chat, bottom, cx))
        .child(edge)
    }
}

#[cfg(test)]
mod tests {
    use super::Dock;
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
