//! 取色器仅在编辑页存活。未保存的选择只用于本地样例，离开页面自动丢弃。
//! @author Andersen
use super::*;
use crate::store::layout::CustomColors;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};

/// 四个字段分别对应强调色和三栏背景，退出编辑页时连同弹层与输入框一起释放。
pub(in crate::ui) struct ColorDraft {
    /// 固定顺序与下方编辑控件一致。
    fields: [Entity<ColorPickerState>; 4],
}

impl ColorDraft {
    /// 只在用户打开编辑器时创建原生取色器，不在邮件列表渲染时分配。
    fn new(colors: CustomColors, w: &mut Window, cx: &mut Context<Owl>) -> Self {
        let fields = [colors.accent, colors.side, colors.list, colors.page].map(|color| {
            let picker = cx.new(|cx| ColorPickerState::new(w, cx).default_value(rgba(color)));
            cx.subscribe(&picker, |_, _, _: &ColorPickerEvent, cx| cx.notify())
                .detach();
            picker
        });
        Self { fields }
    }

    /// 使用已确认的色值，鼠标经过色块时不写入草稿。四舍五入避免重复编辑导致颜色漂移。
    fn colors(&self, cx: &App) -> CustomColors {
        let [accent, side, list, page] = self.fields.each_ref().map(|picker| {
            let c = picker.read(cx).value().expect("取色器已初始化").to_rgb();
            u32::from_be_bytes([c.r, c.g, c.b, c.a].map(|v| (v * 255.).round() as u8))
        });
        CustomColors {
            accent,
            side,
            list,
            page,
        }
    }
}

/// 使用虚构内容演示选区、未读标记与主按钮，不访问真实邮件或远程图片。
fn example(p: Palette) -> Div {
    let title = |s: &'static str| text(s, 13., p.text).font_weight(FontWeight::SEMIBOLD);
    let pane = |bg| {
        v_flex()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .p_3()
            .gap_2()
            .bg(rgb(bg))
    };
    h_flex()
        .w_full()
        .h(px(158.))
        .rounded(px(10.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(palette().outline))
        .child(
            pane(p.side)
                .w(relative(0.24))
                .child(
                    h_flex()
                        .justify_center()
                        .py_1()
                        .rounded(px(6.))
                        .bg(rgb(p.accent))
                        .child(text("写邮件", 13., p.on_accent)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .bg(rgb(p.selected))
                        .child(text("收件箱", 13., p.accent))
                        .child(spacer())
                        .child(text("3", 12., p.accent)),
                )
                .child(text("草稿箱", 13., p.sub).ml_2())
                .child(text("已发送", 13., p.sub).ml_2()),
        )
        .child(
            pane(p.list)
                .w(relative(0.34))
                .child(
                    v_flex()
                        .rounded(px(6.))
                        .p_2()
                        .gap_1()
                        .bg(rgb(p.selected))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().size(px(7.)).bg(rgb(p.unread)).rounded_full())
                                .child(title("设计团队")),
                        )
                        .child(text("本周设计周报", 12., p.sub)),
                )
                .child(title("项目组").ml_2())
                .child(text("下周工作安排", 12., p.dim).ml_2()),
        )
        .child(
            pane(p.page)
                .flex_1()
                .gap_3()
                .child(text("本周设计周报", 16., p.text).font_weight(FontWeight::SEMIBOLD))
                .child(text("设计团队 · 今天 09:30", 12., p.dim))
                .child(div().w_full().h(px(1.)).bg(rgb(p.edge)))
                .child(text("本周的设计稿已更新。", 13., p.text))
                .child(text("查看详情", 13., p.accent)),
        )
}

impl Owl {
    /// 已保存的方案可一键换回。编辑时默认恢复原始色值，不以校正后的显示色覆盖输入。
    pub(super) fn custom_row(&self, cx: &Context<Self>) -> Div {
        let saved = self.appearance.custom;
        let active = self.appearance.skin == Skin::Custom;
        surface()
            .px_3()
            .py_2()
            .when(active, |e| e.border_color(rgb(palette().accent)))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(icon(G::Palette, 16.))
                    .child(text("自定义配色", 14., palette().text).font_weight(FontWeight::MEDIUM))
                    .when_some(saved, |mut row, colors| {
                        let p = Palette::custom(colors);
                        for color in [p.accent, p.side, p.list, p.page] {
                            row = row.child(
                                div()
                                    .size(px(17.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(palette().outline))
                                    .bg(rgb(color)),
                            );
                        }
                        row
                    })
                    .child(spacer())
                    .when(active, |row| {
                        row.child(icon(G::Check, 16.).text_color(rgb(palette().accent)))
                    })
                    .when(saved.is_some() && !active, |row| {
                        row.child(
                            Button::new("use-custom")
                                .small()
                                .ghost()
                                .label("使用")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.change_appearance(
                                        Appearance {
                                            skin: Skin::Custom,
                                            ..this.appearance
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                    })
                    .child(
                        Button::new("edit-custom")
                            .small()
                            .outline()
                            .label(if saved.is_some() {
                                "编辑配色"
                            } else {
                                "创建配色"
                            })
                            .on_click(cx.listener(|this, _, w, cx| {
                                let colors = this
                                    .appearance
                                    .custom
                                    .unwrap_or_else(|| palette().editable());
                                this.page =
                                    Some(Page::Appearance(Some(ColorDraft::new(colors, w, cx))));
                                cx.notify();
                            })),
                    ),
            )
    }

    /// 独立预览可避免用户输入极端配色时无法看清取消及保存操作。
    pub(in crate::ui::view) fn color_editor(&self, draft: &ColorDraft, cx: &Context<Self>) -> Div {
        let values = draft.colors(cx);
        let preview = Palette::custom(values);
        let mut fields = div().grid().grid_cols(2).gap_4().w_full();
        for (i, label) in ["强调色", "侧栏", "邮件列表", "阅读区"]
            .into_iter()
            .enumerate()
        {
            fields = fields.child(
                v_flex()
                    .min_w_0()
                    .gap_2()
                    .child(text(label, 13., palette().sub))
                    .child(
                        div().id(("custom-field", i)).test_support().w_full().child(
                            ColorSelect::new(&draft.fields[i])
                                .w_full()
                                .featured_colors(
                                    [
                                        0xf37589, 0xffb0cd, 0xf29e6e, 0xffda88, 0x6fcf97, 0x3cbcb2,
                                        0x87d9ff, 0x5799ed, 0x9571ec, 0xc8acff, 0x9299a5,
                                    ]
                                    .map(|c| rgb(c).into())
                                    .to_vec(),
                                )
                                .accessibility_label(label),
                        ),
                    ),
            );
        }
        let mut bases = h_flex()
            .gap_1()
            .flex_wrap()
            .child(text("从主题开始", 13., palette().sub).mr_2());
        for (index, (skin, name, _)) in presets().into_iter().enumerate().skip(1) {
            bases = bases.child(
                Button::new(("custom-base", index))
                    .small()
                    .ghost()
                    .label(name)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let p = resolve(
                            Appearance {
                                skin,
                                ..this.appearance
                            },
                            w.appearance(),
                        );
                        this.page =
                            Some(Page::Appearance(Some(ColorDraft::new(p.editable(), w, cx))));
                        cx.notify();
                    })),
            );
        }
        let cancel = Button::new("cancel-custom")
            .small()
            .ghost()
            .label("取消")
            .on_click(cx.listener(|this, _, _, cx| {
                this.page = Some(Page::Appearance(None));
                cx.notify();
            }));
        let save = Button::new("save-custom")
            .small()
            .primary()
            .label("保存并使用")
            .on_click(cx.listener(|this, _, w, cx| {
                let Some(Page::Appearance(Some(draft))) = &this.page else {
                    return;
                };
                let next = Appearance {
                    skin: Skin::Custom,
                    custom: Some(draft.colors(cx)),
                    ..this.appearance
                };
                this.page = Some(Page::Appearance(None));
                this.change_appearance(next, w, cx);
            }));
        let hint =
            "点击色块选择颜色，或输入 HEX 色值并回车。阅读区决定深浅模式，Owl 会自动调整对比度。";
        let note = "仅更改本机界面。原始邮件和写信内容保留各自的颜色。";
        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("自定义配色"))
                    .child(spacer())
                    .child(cancel)
                    .child(save),
            )
            .child(example(preview))
            .child(bases)
            .child(
                surface()
                    .p_4()
                    .gap_4()
                    .child(fields)
                    .child(line())
                    .child(text(hint, 12.5, palette().dim)),
            )
            .child(text(note, 12.5, palette().dim))
    }
}
