//! 根据原文对齐信息组织双语阅读和纯文本回退。
//! @author Andersen
use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use model::reading::Body;
use std::collections::HashMap;

impl Owl {
    /// 提供译文目标语选择。
    pub(super) fn language_selector(
        &self,
        lang: Language,
        label: &'static str,
        op: OutputOp,
        narrow: bool,
        cx: &Context<Self>,
    ) -> Div {
        let state = &self.outputs;
        let enabled = self.ai.settings.available(crate::ai::Kind::TranslateMail);
        let waiting = !matches!(state.quick, Quick::Idle | Quick::Error(..))
            || state.loading
            || state.error
            || self.busy;
        let cached = Language::ALL
            .into_iter()
            .filter(|l| {
                state
                    .rows
                    .iter()
                    .any(|r| r.translation.as_ref().is_some_and(|t| t.target == l.code()))
            })
            .collect::<Vec<_>>();
        let legacy = state
            .rows
            .iter()
            .find(|r| r.kind == Kind::Translation && r.translation.is_none())
            .map(|r| r.id);
        let target = cx.entity().downgrade();
        let cached_current = cached.contains(&lang);
        let selector =
            Button::new("select-language")
                .small()
                .ghost()
                .p_0()
                .w(px(22.))
                .h(px(ACTION_HEIGHT))
                .child(icon(G::ChevronDown, 13.))
                .tooltip("选择目标语言或查看已有译文")
                .accessibility_label("选择目标语言")
                .disabled(waiting)
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu.min_w(px(188.));
                    for l in Language::ALL {
                        let saved = cached.contains(&l);
                        if !enabled && !saved {
                            continue;
                        }
                        let view = target.clone();
                        let name = format!(
                            "{} · {}",
                            l.label(),
                            if saved { "查看译文" } else { "翻译" }
                        );
                        menu = menu.item(PopupMenuItem::new(name).checked(l == lang).on_click(
                            move |_, w, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.act(act(OutputOp::Translate(l)), w, cx)
                                });
                            },
                        ));
                    }
                    if let Some(id) = legacy {
                        let view = target.clone();
                        menu = menu.separator().item(
                            PopupMenuItem::new("查看旧版译文与摘要").on_click(move |_, w, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.act(act(OutputOp::Legacy(id)), w, cx)
                                });
                            }),
                        );
                    }
                    menu
                });
        if state.mode != Mode::Original || state.show_original {
            return h_flex()
                .child(text(lang.label(), 12., palette().sub))
                .child(selector);
        }
        h_flex()
            .child(
                self.button("translate-current", G::Languages, label, act(op), cx)
                    .outline()
                    .when(narrow, |b| b.px_1())
                    .disabled(
                        state.mode == Mode::Original && (waiting || (!enabled && !cached_current)),
                    ),
            )
            .child(selector)
    }

    /// 校验译文与原文是否仍可对齐。
    fn aligned<'a>(&self, r: &'a Artifact) -> Option<Vec<(&str, &'a str)>> {
        let info = r.translation.as_ref()?;
        let source = self.outputs.source.as_deref()?;
        info.pairs(source, &r.body)
    }
    /// 选择适合当前布局的双语阅读方式。
    pub(in crate::ui::view) fn reading_translation(
        &self,
    ) -> Option<(crate::ai::TranslatedLayout, bool)> {
        if self.prefer_plain || self.outputs.library || self.outputs.translation_text {
            return None;
        }
        if let Some(preview) = &self.outputs.preview {
            return Some((preview.clone(), true));
        }
        if self.outputs.mode == Mode::Original {
            return None;
        }
        let item = self.outputs.current(Kind::Translation)?;
        if let Some(layout) = self.outputs.layout_cache.borrow().get(&item.id) {
            return layout.clone().map(|v| (v, self.outputs.mode == Mode::Both));
        }
        let source = self.outputs.source.as_deref()?;
        let info = item.translation.as_ref()?;
        let layout = if !info.blocks.is_empty() {
            info.layout(source, &item.body)?
        } else {
            // Legacy translations are safe to place only for unambiguous lines.
            let mut pairs = HashMap::new();
            for (src, dst) in self.aligned(item)? {
                pairs.entry(src).and_modify(|d| *d = "").or_insert(dst);
            }
            crate::ai::TranslatedLayout::new(pairs)
        };
        let Body::Html(nodes) = self.selected_mail()?.reading.as_deref()? else {
            return None;
        };
        let mapped = layout.matches(nodes).then_some(layout);
        self.outputs
            .layout_cache
            .borrow_mut()
            .insert(item.id, mapped.clone());
        mapped.map(|layout| (layout, self.outputs.mode == Mode::Both))
    }
    /// 对缺少排版信息的译文提供文字回退。
    pub(in crate::ui::view) fn text_translation_only(&self) -> bool {
        self.outputs.translation_only() && self.reading_translation().is_none()
    }
    /// 在原信布局中呈现已核对的译文。
    pub(super) fn translated_body(&self, mut panel: Div, r: &Artifact, width: f32) -> Div {
        let Some(info) = &r.translation else {
            panel = panel.child(text("旧版译文与摘要 · 未记录目标语言", 12., palette().sub));
            if self.outputs.mode == Mode::Both
                && let Some(m) = self.selected_mail()
            {
                panel = panel
                    .child(text(m.display_body().to_string(), 14., palette().sub))
                    .child(line());
            }
            return panel.child(answer::view(
                document_colors(),
                r.id,
                0,
                &r.body,
                answer::prepare(&r.body).as_ref(),
            ));
        };
        let target = Language::parse(&info.target).map_or("译文", Language::label);
        panel = panel.child(text(
            format!(
                "{}{}",
                target,
                if info.partial {
                    " · 仅翻译已提供的正文片段"
                } else {
                    ""
                }
            ),
            12.,
            palette().sub,
        ));
        let display = if info.alignment.is_none() && !info.blocks.is_empty() {
            r.body
                .lines()
                .map(|s| {
                    s.trim_start()
                        .strip_prefix("[[")
                        .and_then(|l| l.split_once("]]"))
                        .filter(|(key, _)| key.parse::<usize>().is_ok())
                        .map_or(s, |(_, v)| v.trim_start())
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            r.body.clone()
        };
        let zoom = self.outputs.translation_zoom;
        let para = |s: &str, color| {
            let factor = if color == palette().text {
                1. + 0.1 * f32::from(zoom)
            } else {
                1.
            };
            text(s.to_owned(), 14. * factor, color)
                .line_height(px(22. * factor))
                .min_w_0()
        };
        if self.outputs.mode != Mode::Both {
            return panel.child(para(&display, palette().text));
        }
        let wide = width >= 780.;
        if let Some(pairs) = self.aligned(r) {
            panel = paired_rows(panel, &pairs, target, wide, zoom);
            return panel;
        }
        panel = panel.child(text("无法准确逐段对齐，按全文对照", 12., palette().sub));
        if let Some(m) = self.selected_mail() {
            panel = panel
                .child(para(&m.display_body(), palette().sub))
                .child(line())
        }
        panel.child(para(&display, palette().text))
    }
}
/// 按来源顺序绘制段落对照。
pub(super) fn paired_rows(
    mut panel: Div,
    pairs: &[(&str, &str)],
    target: &'static str,
    wide: bool,
    zoom: i8,
) -> Div {
    let para = |s: &str, color| {
        let factor = if color == palette().text {
            1. + 0.1 * f32::from(zoom)
        } else {
            1.
        };
        text(s.to_owned(), 14. * factor, color)
            .line_height(px(22. * factor))
            .min_w_0()
    };
    if wide {
        panel = panel.child(
            h_flex()
                .gap_4()
                .child(text("原文 · 已按权限过滤", 12., palette().dim).flex_1())
                .child(text(target, 12., palette().dim).flex_1()),
        )
    }
    for (idx, (src, dst)) in pairs.iter().enumerate() {
        let value = dst.to_string();
        panel = panel.child(
            if wide {
                h_flex()
                    .items_start()
                    .gap_4()
                    .child(para(src, palette().sub).flex_1())
                    .child(para(dst, palette().text).flex_1())
            } else {
                v_flex()
                    .gap_1()
                    .child(para(src, palette().sub))
                    .child(para(dst, palette().text))
                    .pb_2()
                    .border_b_1()
                    .border_color(rgb(palette().edge))
            }
            .flex_shrink_0()
            .min_w_0()
            .id(("text-pair", idx))
            .hover(|v| v.bg(rgb(palette().hover)))
            .context_menu(move |menu, _, _| {
                let value = value.clone();
                menu.item(
                    PopupMenuItem::new("复制本段译文").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
                    }),
                )
            }),
        );
    }

    panel
}
/// 生成双语阅读视觉回归样例。
#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub fn visual_bilingual(width: f32) -> Div {
    let pairs = [
        (
            "请在下周五之前确认订单。",
            "Please confirm the order by next Friday.",
        ),
        (
            "交付安排与注意事项",
            "Delivery schedule and important notes",
        ),
        (
            "发票已附在邮件中。如需更改收件地址，请在发货前告知。",
            "The invoice is attached. Please notify us before shipment if you need to change the delivery address.",
        ),
    ];
    paired_rows(
        v_flex().size_full().bg(rgb(0x181b21)).p_3().gap_2(),
        &pairs,
        "英文",
        width >= 780.,
        0,
    )
}
