//! Local reading affordances. No model output is interpreted as a target or an action.
use super::*;
use crate::ai::TranslatedLayout;

#[derive(Default)]
pub(super) struct Options {
    pub(super) view: Option<WeakEntity<Owl>>,
    pub(super) version: Option<Uuid>,
    pub(super) zoom: i8,
    pub(super) nav: Option<TranslatedLayout>,
    pub(super) index: usize,
}

pub(super) fn scale(runs: &mut [Run], step: i8) {
    if step == 0 {
        return;
    }
    for run in runs {
        run.font.size =
            ((run.font.size as f32 * (1. + 0.1 * step as f32)).round() as u8).clamp(9, 72);
    }
}

impl Options {
    pub(super) fn pair(&mut self, pair: Div, keys: Vec<[u8; 32]>, copy: String) -> Div {
        let Some(view) = &self.view else { return pair };
        let view = view.clone();
        let version = self.version;
        self.index += 1;
        div().min_w_0().w_full().flex_shrink_0().child(
            pair.id(("paired-text", self.index))
                .rounded_md()
                .hover(|e| e.bg(rgba(0x448be719)))
                .context_menu(move |menu, _, _| {
                    let text = copy.clone();
                    let menu = menu.item(
                        PopupMenuItem::new("复制本段译文")
                            .icon(icon(G::Copy, 15.))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            }),
                    );
                    if let Some(id) = version
                        && !keys.is_empty()
                    {
                        let target = view.clone();
                        let keys = keys.clone();
                        menu.item(
                            PopupMenuItem::new("重新翻译此段")
                                .icon(icon(G::RefreshCw, 15.))
                                .on_click(move |_, w, cx| {
                                    let _ = target.update(cx, |this, cx| {
                                        this.retranslate(id, keys.clone(), w, cx)
                                    });
                                }),
                        )
                    } else {
                        menu
                    }
                }),
        )
    }
}

// Only remove a trailing, self-contained quote or a small subscription
// footer. Never drop a table cell, image, main message or subsequent reply.
fn footer(node: &Node) -> bool {
    fn collect(n: &Node, s: &mut String) -> bool {
        match n {
            Node::Line(runs) => {
                for r in runs {
                    s.push_str(&r.text);
                    if s.len() > 720 {
                        return false;
                    }
                }
                true
            }
            Node::Group(Block::Paragraph | Block::Section, _, nodes) => {
                nodes.iter().all(|n| collect(n, s))
            }
            _ => false,
        }
    }
    let mut text = String::new();
    if !collect(node, &mut text) {
        return false;
    }
    let lower = text.trim().to_ascii_lowercase();
    [
        "unsubscribe",
        "manage subscriptions",
        "取消订阅",
        "退订",
        "取消邮件订阅",
        "管理订阅",
    ]
    .iter()
    .any(|s| lower.starts_with(s))
        || (["如您不希望", "如果您不想再", "如果您不希望", "如您不想再"]
            .iter()
            .any(|s| lower.starts_with(s))
            && (lower.contains("订阅") || lower.contains("接收")))
        || ((lower.contains("copyright") || lower.contains('©'))
            && (lower.contains("退订") || lower.contains("unsubscribe")))
}
fn meaningful(n: &Node) -> bool {
    match n {
        Node::Line(runs) => runs.iter().any(|r| r.text.trim().chars().count() >= 4),
        Node::Group(Block::Quote, _, _) => false,
        Node::Group(_, _, c) => c.iter().any(meaningful),
        _ => false,
    }
}
pub(super) fn fold(nodes: &mut Vec<Node>, expanded: bool) -> Option<&'static str> {
    let last = nodes.len().checked_sub(1)?;
    let tail = &nodes[last];
    let name = match tail {
        Node::Group(Block::Quote, _, _) => Some("历史引用"),
        _ if footer(tail) => Some("订阅页脚"),
        _ => None,
    };
    if let Some(name) = name
        && nodes[..last].iter().any(meaningful)
    {
        if !expanded {
            nodes.pop();
        }
        return Some(name);
    }
    if let Node::Group(Block::Section, style, children) = &mut nodes[last]
        && !style
            .layout
            .as_ref()
            .is_some_and(|l| l.inline || l.horizontal)
    {
        return fold(children, expanded);
    }
    None
}

// Convert translated link labels back to the original text before the
// existing source/slot check. The slot is always taken from the reading tree.
pub(super) fn labels(
    nodes: &[Node],
    layout: &TranslatedLayout,
) -> std::collections::HashMap<(u8, String), String> {
    fn visit(
        nodes: &[Node],
        map: &TranslatedLayout,
        out: &mut std::collections::HashMap<(u8, String), String>,
    ) {
        for n in nodes {
            match n {
                Node::Group(_, _, c) => visit(c, map, out),
                Node::Line(runs) => {
                    for r in runs {
                        if let Some(slot) = r.anchor {
                            let mut translated = r.clone();
                            if map.apply(std::slice::from_mut(&mut translated)) {
                                out.insert((slot, translated.text), r.text.clone());
                            }
                        }
                    }
                }
                _ => (),
            }
        }
    }
    let mut out = std::collections::HashMap::new();
    visit(nodes, layout, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{Block, Node, Run, fold};
    fn line(text: &str) -> Node {
        Node::Line(vec![Run {
            text: text.into(),
            anchor: None,
            href: None,
            font: Default::default(),
        }])
    }
    #[test]
    fn folds_only_explicit_trailing_content() {
        let quote = Node::Group(Block::Quote, Default::default(), vec![line("old reply")]);
        let mut mail = vec![line("new reply"), quote.clone(), line("important")];
        assert_eq!(fold(&mut mail, false), None);
        mail.pop();
        assert_eq!(fold(&mut mail, true), Some("历史引用"));
        assert_eq!(mail.len(), 2);
        assert_eq!(fold(&mut mail, false), Some("历史引用"));
        assert_eq!(mail.len(), 1);
        assert_eq!(fold(&mut vec![quote], false), None);
        mail.push(line("Unsubscribe from this newsletter"));
        assert_eq!(fold(&mut mail, false), Some("订阅页脚"));
        mail.push(line("Please do not unsubscribe from notifications"));
        assert_eq!(fold(&mut mail, false), None);
    }

    #[test]
    fn translated_label_maps_only_to_its_verified_source_slot() {
        use super::{Arc, Body, Mail, labels};
        use crate::ai::{Language, TranslationPlan};
        let mut n = line("操作指南");
        let Node::Line(runs) = &mut n else { panic!() };
        runs[0].anchor = Some(3);
        let mail = Mail {
            body: "操作指南".into(),
            reading: Some(Arc::new(Body::Html(vec![n.clone()]))),
            ..Default::default()
        };
        let plan = TranslationPlan::for_mail(&mail, &mail.body, Language::English, false);
        let (info, body, _) = plan.finish("[[1]] Guide");
        let map = info.layout(&mail.body, &body).unwrap();
        let original = labels(&[n], &map);
        assert_eq!(original.get(&(3, "Guide".into())).unwrap(), "操作指南");
        assert!(!original.contains_key(&(0, "Guide".into())));
    }
}
