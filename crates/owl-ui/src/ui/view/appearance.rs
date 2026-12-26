//! 外观偏好只影响当前客户端，原信样式与草稿颜色不随主题改写。
//! @author Andersen
use super::*;
mod editor;
use crate::store::layout::{Appearance, Density, Skin};
pub(in crate::ui) use editor::ColorDraft;
use gpui_kit::component::checkbox::Checkbox;

/// 写入失败时仅提示当前会话。
const SAVE_ERROR: &str = "外观已切换，但未能保存。请重新选择。";

/// 三栏缩略图使用目标色板，与真实收件箱共用颜色。
fn thumbnail(p: &Palette) -> Div {
    let stroke = |width: f32, color: u32| {
        div()
            .w(relative(width))
            .h(px(3.))
            .rounded_full()
            .bg(rgb(color))
    };
    let item = |selected: bool| {
        v_flex()
            .p_1()
            .gap_1()
            .rounded(px(3.))
            .when(selected, |e| e.bg(rgb(p.selected)))
            .child(stroke(0.65, if selected { p.accent } else { p.sub }))
            .child(stroke(0.9, p.outline))
    };
    h_flex()
        .w_full()
        .h(px(73.))
        .rounded(px(7.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(p.edge))
        .child(
            v_flex()
                .h_full()
                .w(relative(0.23))
                .p_1()
                .gap_2()
                .bg(rgb(p.side))
                .child(div().w_full().h(px(9.)).rounded(px(3.)).bg(rgb(p.accent)))
                .child(stroke(0.9, p.sub))
                .child(stroke(0.7, p.outline))
                .child(stroke(0.8, p.outline)),
        )
        .child(
            v_flex()
                .h_full()
                .w(relative(0.34))
                .p_1()
                .gap_1()
                .bg(rgb(p.list))
                .child(item(true))
                .child(item(false))
                .child(item(false)),
        )
        .child(
            v_flex()
                .h_full()
                .flex_1()
                .p_2()
                .gap_2()
                .bg(rgb(p.page))
                .child(stroke(0.75, p.text))
                .child(stroke(0.48, p.accent))
                .child(div().h(px(1.)).bg(rgb(p.edge)))
                .child(stroke(1., p.outline))
                .child(stroke(0.85, p.outline))
                .child(stroke(0.6, p.outline)),
        )
}

/// 将外观选择映射到界面标签和对应图标。
fn presets() -> [(Skin, &'static str, G); 6] {
    [
        (Skin::System, "跟随系统", G::SunMoon),
        (Skin::Snow, "晨雾白", G::Sun),
        (Skin::Night, "夜枭黑", G::Moon),
        (Skin::Violet, "曜夜紫", G::Sparkles),
        (Skin::Ocean, "深海蓝", G::Globe),
        (Skin::Amber, "琥珀棕", G::BookOpen),
    ]
}

impl Owl {
    /// 立即刷新当前会话。持久化失败时保留预览并提示用户重试。
    fn change_appearance(&mut self, next: Appearance, w: &mut Window, cx: &mut Context<Self>) {
        if self.appearance.skin != next.skin || self.appearance.custom != next.custom {
            install(resolve(next, w.appearance()), cx);
        }
        self.appearance = next;
        if self.status == SAVE_ERROR {
            self.status = self.mailbox_status();
        }
        let saved = self.db.save_appearance(next);
        cx.spawn(async move |this, cx| {
            if !matches!(saved.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    if this.appearance == next {
                        this.status = SAVE_ERROR.into();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// 从收件箱直接试用主题，保留列表位置与阅读选择。
    pub(super) fn skin_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let target = cx.weak_entity();
        let current = self.appearance.skin;
        let custom = self
            .appearance
            .custom
            .map(|_| (Skin::Custom, "自定义配色", G::Palette));
        Button::new("skin-menu")
            .small()
            .ghost()
            .size(px(ACTION_HEIGHT))
            .p_0()
            .accessibility_label("切换外观")
            .tooltip("切换外观")
            .child(icon(G::Palette, 16.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(166.)).check_side(Side::Right);
                for (skin, name, glyph) in presets().into_iter().chain(custom) {
                    let owner = target.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name)
                            .icon(icon(glyph, 16.))
                            .checked(current == skin)
                            .on_click(move |_, w, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    this.change_appearance(
                                        Appearance {
                                            skin,
                                            ..this.appearance
                                        },
                                        w,
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                menu
            })
    }

    /// 分两行呈现系统外观和五套配色，用勾号与描边同时标识当前选择。
    pub(super) fn appearance_page(&self, cx: &Context<Self>) -> Div {
        let current = self.appearance;
        let mut choices = div().grid().grid_cols(3).w_full().gap_3().flex_shrink_0();
        for (i, (skin, name, glyph)) in presets().into_iter().enumerate() {
            let selected = current.skin == skin;
            let p = resolve(Appearance { skin, ..current }, cx.window_appearance());
            choices = choices.child(
                Button::new(("appearance-skin", i))
                    .ghost()
                    .w_full()
                    .min_w_0()
                    .h(px(125.))
                    .p_2()
                    .rounded(px(11.))
                    .border_2()
                    .border_color(rgb(if selected {
                        palette().accent
                    } else {
                        palette().edge
                    }))
                    .aria_selected(selected)
                    .accessibility_label(name)
                    .child(
                        v_flex().w_full().gap_2().child(thumbnail(&p)).child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .child(icon(glyph, 15.))
                                .child(
                                    text(name, 13., palette().text).font_weight(FontWeight::MEDIUM),
                                )
                                .child(spacer())
                                .when(selected, |e| {
                                    e.child(icon(G::Check, 16.).text_color(rgb(palette().accent)))
                                }),
                        ),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.change_appearance(
                            Appearance {
                                skin,
                                ..this.appearance
                            },
                            w,
                            cx,
                        );
                    })),
            );
        }
        let mut density = h_flex().gap_1();
        for (i, (choice, label)) in [
            (Density::Compact, "紧凑"),
            (Density::Standard, "标准"),
            (Density::Comfortable, "舒适"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = choice == current.density;
            density = density.child(
                Button::new(("density", i))
                    .small()
                    .label(label)
                    .h(px(30.))
                    .px_3()
                    .aria_selected(active)
                    .accessibility_label(format!("{label}列表"))
                    .when(active, |b| b.primary())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.change_appearance(
                            Appearance {
                                density: choice,
                                ..this.appearance
                            },
                            w,
                            cx,
                        );
                    })),
            );
        }
        let avatars = Checkbox::new("sender-avatars")
            .checked(!current.hide_avatars)
            .accessibility_label("显示发件人头像")
            .on_change(cx.listener(|this, _, w, cx| {
                this.change_appearance(
                    Appearance {
                        hide_avatars: !this.appearance.hide_avatars,
                        ..this.appearance
                    },
                    w,
                    cx,
                );
            }));
        v_flex()
            .gap_4()
            .child(
                h_flex().child(heading("外观")).child(spacer()).child(
                    Button::new("reset-appearance")
                        .small()
                        .ghost()
                        .label("恢复默认外观")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.change_appearance(
                                Appearance {
                                    custom: this.appearance.custom,
                                    ..Default::default()
                                },
                                w,
                                cx,
                            )
                        })),
                ),
            )
            .child(choices)
            .child(self.custom_row(cx))
            .child(text(
                "跟随系统会在晨雾白和夜枭黑之间切换。原始邮件和写信内容保留各自的颜色。",
                12.5,
                palette().dim,
            ))
            .child(heading("邮件列表").mt_3())
            .child(
                surface()
                    .px_4()
                    .child(
                        h_flex()
                            .py_3()
                            .gap_3()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_1()
                                    .child(text("列表密度", 14., palette().text))
                                    .child(text(
                                        "紧凑模式隐藏普通摘要，保留安全提醒。",
                                        12.,
                                        palette().dim,
                                    )),
                            )
                            .child(density),
                    )
                    .child(line())
                    .child(
                        h_flex()
                            .py_4()
                            .child(text("显示发件人头像", 14., palette().text))
                            .child(spacer())
                            .child(avatars),
                    ),
            )
    }
}
