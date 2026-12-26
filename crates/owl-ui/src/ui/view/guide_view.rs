//! 助手里的设置指南。沿用原有标题、模型选择、停靠和窗口控制。
//! @author Andersen
use super::*;
use crate::ai::{Kind, guide::lookup};
use crate::ui::guide::{Command, Guide};

impl Owl {
    /// 首屏直接呈现当前设置说明，输入问题后支持跨页检索。
    pub(super) fn guide_view(&self, g: &Guide, bottom: bool, cx: &Context<Self>) -> Div {
        let (topic, provider) = self.guide_topic();
        let pending = g.task.is_some();
        let available = self.ai.settings.available(Kind::Chat) && self.assistant.allows(Kind::Chat);
        let idle = g.query.is_empty() && g.response.is_none();
        let articles = lookup(topic, &g.query);
        let mut body = v_flex()
            .gap_3()
            .p_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(text(
                        if idle {
                            format!("本地指南 · {topic}")
                        } else {
                            "查找结果".into()
                        },
                        13.,
                        palette().sub,
                    ))
                    .child(spacer())
                    .when(!idle && !pending, |r| {
                        r.child(self.button(
                            "guide-clear",
                            G::X,
                            "返回推荐",
                            A::Guide(Command::Clear),
                            cx,
                        ))
                    }),
            )
            .when_some(provider.filter(|_| idle), |e, p| {
                e.child(hint_box(format!("{} · {}", p.name, p.hint)))
            })
            .when(pending, |e| {
                e.child(text("正在询问 AI…", 13., palette().sub))
            })
            .when_some(g.response.as_ref(), |e, s| {
                e.child(text(s.clone(), 14., palette().text))
            });
        for (i, a) in articles.into_iter().enumerate() {
            body = body.child(
                v_flex()
                    .gap_1()
                    .child(
                        Button::new(("guide-suggestion", i))
                            .small()
                            .ghost()
                            .px_1()
                            .text_color(rgb(palette().accent))
                            .child(a.title)
                            .child(spacer())
                            .tooltip("将这个问题填入下方输入框")
                            .disabled(pending)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Guide(Command::Pick(a)), w, cx)
                            })),
                    )
                    .child(text(a.answer, 13., palette().text).px_1()),
            );
        }
        let controls = h_flex()
            .gap_1()
            .child(
                self.button(
                    "guide-local",
                    G::Search,
                    "本地查找",
                    A::Guide(Command::Lookup),
                    cx,
                )
                .disabled(pending),
            )
            .child(if pending {
                self.button("guide-stop", G::X, "停止", A::Guide(Command::Stop), cx)
                    .disabled(false)
            } else {
                self.button("guide-ask", G::Send, "询问 AI", A::Guide(Command::Ask), cx)
                    .primary()
                    .disabled(!available || self.ai.testing || self.busy)
            });
        let input = control(&g.input).small().disabled(pending);
        let notice = if available {
            "仅发送问题、页面类别和公开说明，可能计费。勿填凭据。"
        } else {
            "本地查找无需联网。启用模型与对话权限后可询问 AI。"
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("guide-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(palette().edge))
                    .p_2()
                    .child(text(notice, 12., palette().sub))
                    .child(
                        (if bottom { h_flex() } else { v_flex() })
                            .gap_2()
                            .child(div().min_w_0().when(bottom, |e| e.flex_1()).child(input))
                            .child(controls.justify_end()),
                    ),
            )
    }
}
