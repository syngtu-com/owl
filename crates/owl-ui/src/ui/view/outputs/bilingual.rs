use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use model::reading::{Body, Node};
use std::collections::HashMap;

fn replaceable(run: &str, translated: &str) -> bool {
    !run.is_empty()
        && [run, translated]
            .iter()
            .all(|s| model::reading::visible_urls(s).next().is_none())
}
fn has_line(nodes: &[Node], pairs: &HashMap<&str, &str>) -> bool {
    nodes.iter().any(|node| match node {
        Node::Group(_, _, children) => has_line(children, pairs),
        Node::Line(runs) => runs.iter().any(|run| {
            run.anchor.is_none() && run.href.is_none() && pairs.contains_key(run.text.trim())
        }),
        _ => false,
    })
}
// Keep the original, locally parsed tree. Never turn model text into markup, URLs or image sources.
fn replace_lines(nodes: &mut [Node], pairs: &mut HashMap<&str, &str>) -> usize {
    let mut n = 0;
    for node in nodes {
        match node {
            Node::Group(_, _, children) => n += replace_lines(children, pairs),
            Node::Line(runs) => {
                for run in runs {
                    if run.anchor.is_some() || run.href.is_some() {
                        continue;
                    }
                    let line = run.text.trim();
                    if let Some(translated) = pairs.remove(line) {
                        run.text = run.text.replacen(line, translated, 1);
                        n += 1;
                    }
                }
            }
            _ => (),
        }
    }
    n
}
impl Owl {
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

    fn aligned<'a>(&self, r: &'a Artifact) -> Option<Vec<(&str, &'a str)>> {
        let info = r.translation.as_ref()?;
        let source = self.outputs.source.as_deref()?;
        info.pairs(source, &r.body)
    }
    fn inline_parts(&self) -> Option<(&[Node], HashMap<&str, &str>)> {
        if self.outputs.mode == Mode::Original || self.prefer_plain {
            return None;
        }
        let item = self.outputs.current(Kind::Translation)?;
        let pairs = self.aligned(item)?;
        let Body::Html(nodes) = self.selected_mail()?.reading.as_deref()? else {
            return None;
        };
        let mut replacements = HashMap::new();
        for (src, dst) in pairs {
            replacements
                .entry(src)
                .and_modify(|s| *s = "")
                .or_insert(dst);
        }
        replacements.retain(|src, dst| !dst.is_empty() && replaceable(src, dst));
        Some((nodes, replacements))
    }
    pub(super) fn has_inline(&self) -> bool {
        self.inline_parts()
            .is_some_and(|(nodes, map)| has_line(nodes, &map))
    }
    pub(in crate::ui::view) fn translated_nodes(&self, nodes: &[Node]) -> Option<Vec<Node>> {
        if self.outputs.mode != Mode::Inline {
            return None;
        }
        let (_, mut replacements) = self.inline_parts()?;
        let mut result = nodes.to_vec();
        (replace_lines(&mut result, &mut replacements) > 0).then_some(result)
    }
    pub(super) fn translated_body(&self, mut panel: Div, r: &Artifact, width: f32) -> Div {
        let Some(info) = &r.translation else {
            panel = panel.child(text("旧版译文与摘要 · 未记录目标语言", 12., SUB));
            if self.outputs.mode == Mode::Both
                && let Some(m) = self.selected_mail()
            {
                panel = panel
                    .child(text(m.display_body().to_string(), 14., SUB))
                    .child(line());
            }
            return panel.child(answer::view(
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
            SUB,
        ));
        if self.outputs.mode == Mode::Inline && self.has_inline() {
            return panel.child(text(
                "仅替换可精确匹配的文字，链接和未匹配部分保留原文",
                12.,
                SUB,
            ));
        }
        let para = |s: &str, color| {
            text(s.to_owned(), 14., color)
                .line_height(px(22.))
                .min_w_0()
        };
        if self.outputs.mode != Mode::Both {
            return panel.child(para(&r.body, TEXT));
        }
        let wide = width >= 780.;
        if let Some(pairs) = self.aligned(r) {
            panel = paired_rows(panel, &pairs, target, wide);
            return panel;
        }
        panel = panel.child(text("无法准确逐段对齐，按全文对照", 12., SUB));
        if let Some(m) = self.selected_mail() {
            panel = panel.child(para(&m.display_body(), SUB)).child(line())
        }
        panel.child(para(&r.body, TEXT))
    }
}
pub(super) fn paired_rows(
    mut panel: Div,
    pairs: &[(&str, &str)],
    target: &'static str,
    wide: bool,
) -> Div {
    let para = |s: &str, color| {
        text(s.to_owned(), 14., color)
            .line_height(px(22.))
            .min_w_0()
    };
    if wide {
        panel = panel.child(
            h_flex()
                .gap_4()
                .child(text("原文 · 已按权限过滤", 12., DIM).flex_1())
                .child(text(target, 12., DIM).flex_1()),
        )
    }
    for (src, dst) in pairs {
        panel = panel.child(
            if wide {
                h_flex()
                    .items_start()
                    .gap_4()
                    .child(para(src, SUB).flex_1())
                    .child(para(dst, TEXT).flex_1())
            } else {
                v_flex()
                    .gap_1()
                    .child(para(src, SUB))
                    .child(para(dst, TEXT))
                    .pb_2()
                    .border_b_1()
                    .border_color(rgb(EDGE))
            }
            .flex_shrink_0()
            .min_w_0(),
        );
    }

    panel
}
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
    )
}
#[cfg(test)]
mod tests {
    use super::{HashMap, Node, replace_lines, rich};
    #[test]
    fn model_urls_are_never_inserted_into_original_runs() {
        assert!(!super::replaceable("here", "https://example.org/"));
        assert!(!super::replaceable("https://example.org/", "here"));
    }
    #[test]
    fn inline_preserves_links_and_never_parses_model_markup() {
        let mut nodes = vec![rich::line("hello".into()), rich::line("world".into())];
        if let Node::Line(r) = &mut nodes[1] {
            r[0].anchor = Some(1);
        }
        let mut pairs = HashMap::from([("hello", "<img src=x>"), ("world", "替换")]);
        assert_eq!(replace_lines(&mut nodes, &mut pairs), 1);
        assert!(matches!(&nodes[0],Node::Line(r) if r[0].text=="<img src=x>"&&r[0].href.is_none()));
        assert!(matches!(&nodes[1],Node::Line(r) if r[0].text=="world"&&r[0].anchor==Some(1)));
    }
}
