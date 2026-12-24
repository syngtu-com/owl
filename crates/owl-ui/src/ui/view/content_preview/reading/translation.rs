//! Local reading affordances. No model output is interpreted as a target or an action.
//! @author Andersen
use super::*;
use crate::ai::TranslatedLayout;

/// 双语阅读中仅影响本地展示的选项。
#[derive(Default)]
pub(super) struct Options {
    /// 发起段落操作的弱窗口引用。
    pub(super) view: Option<WeakEntity<Owl>>,
    /// 当前显示的译文版本号。
    pub(super) version: Option<Uuid>,
    /// 阅读字号缩放档位。
    pub(super) zoom: i8,
    /// 可供导航使用的译文标签。
    pub(super) nav: Option<TranslatedLayout>,
    /// 为可操作段落分配的顺序号。
    pub(super) index: usize,
}

/// 按每档百分之十调整文字并限制最终字号。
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
    /// 向双语段落附加复制与局部重译操作。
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
    /// 收集需要组成段落对照的内容。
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
            Node::Group(Block::Paragraph | Block::Section | Block::Cell(_), _, nodes) => {
                nodes.iter().all(|n| collect(n, s))
            }
            Node::Group(Block::Table | Block::Row, _, children) if children.len() == 1 => {
                collect(&children[0], s)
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
        "manage your subscription",
        "取消订阅",
        "退订",
        "取消邮件订阅",
        "管理订阅",
    ]
    .iter()
    .any(|s| lower.starts_with(s))
        || ([
            "if you no longer wish",
            "if you would like to unsubscribe",
            "if you prefer not to receive",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
            && (lower.contains("unsubscribe") || lower.contains("subscription preferences")))
        || ([
            "如您不希望",
            "如果您不想再",
            "如果您不希望",
            "如您不想再",
            "如果您不愿再",
            "若您不想再",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
            && (lower.contains("订阅") || lower.contains("退订") || lower.contains("接收此类邮件")))
        || ((lower.contains("copyright") || lower.contains('©'))
            && (lower.contains("退订") || lower.contains("unsubscribe")))
}
/// 判断片段是否包含需要显示的有效内容。
fn meaningful(n: &Node) -> bool {
    match n {
        Node::Line(runs) => runs.iter().any(|r| r.text.trim().chars().count() >= 4),
        Node::Group(Block::Quote, _, _) => false,
        Node::Group(_, _, c) => c.iter().any(meaningful),
        _ => false,
    }
}
/// 识别可以折叠的尾部内容。
pub(super) fn fold(nodes: &mut Vec<Node>, expanded: bool) -> Option<&'static str> {
    find_tail(nodes, expanded, false)
}

// Walk the final vertical branch only. A trailing resource (e.g. an image
// beacon) is never removed or loaded here. Preserve all table structure.
fn find_tail(nodes: &mut Vec<Node>, expanded: bool, prior_text: bool) -> Option<&'static str> {
    let last = nodes.iter().rposition(|n| {
        !matches!(n, Node::Image { .. } | Node::Divider)
            && !matches!(n,Node::Line(runs) if runs.iter().all(|r|r.text.trim().is_empty()))
    })?;
    let has_body = prior_text || nodes[..last].iter().any(meaningful);
    if has_body {
        let name = match &nodes[last] {
            Node::Group(Block::Quote, ..) if last + 1 == nodes.len() => Some("历史引用"),
            n if footer(n) => Some("订阅页脚"),
            _ => None,
        };
        if name.is_some() {
            if !expanded {
                nodes.remove(last);
            }
            return name;
        }
    }
    let Node::Group(block, style, children) = &mut nodes[last] else {
        return None;
    };
    if style
        .layout
        .as_ref()
        .is_some_and(|l| l.inline || l.horizontal)
    {
        return None;
    }
    match block {
        Block::Section | Block::Cell(_) => find_tail(children, expanded, has_body),
        Block::Table => {
            let (end, prev) = children.split_last_mut()?;
            let Node::Group(Block::Row, _, cells) = end else {
                return None;
            };
            let [Node::Group(Block::Cell(_), _, kids)] = cells.as_mut_slice() else {
                return None;
            };
            find_tail(kids, expanded, has_body || prev.iter().any(meaningful))
        }
        _ => None,
    }
}

// Convert translated link labels back to the original text before the
// existing source/slot check. The slot is always taken from the reading tree.
pub(super) fn labels(
    nodes: &[Node],
    layout: &TranslatedLayout,
) -> std::collections::HashMap<(u8, String), String> {
    /// 递归检查嵌套正文的可折叠范围。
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
    /// 创建尾部折叠检测的测试行。
    fn line(text: &str) -> Node {
        Node::Line(vec![Run {
            text: text.into(),
            anchor: None,
            href: None,
            font: Default::default(),
        }])
    }
    /// 仅折叠具有明确特征的末尾内容。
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

    /// 嵌套页脚中的图片和混合分栏保持可见。
    #[test]
    fn nested_footer_keeps_images_and_mixed_columns() {
        use super::ImageSource;
        let group = |kind, v| Node::Group(kind, Default::default(), v);
        let img = Node::Image {
            source: ImageSource::Embedded,
            index: 0,
            width: None,
            height: None,
            alt: String::new(),
        };
        let footer = line("如果您不想再接收这类邮件，请设置订阅。");
        let mut nodes = vec![
            group(
                Block::Section,
                vec![
                    line("Service notice"),
                    group(Block::Section, vec![img.clone(), footer.clone()]),
                ],
            ),
            img.clone(),
        ];
        assert_eq!(fold(&mut nodes, true), Some("订阅页脚"));
        assert_eq!(fold(&mut nodes, false), Some("订阅页脚"));
        assert_eq!(nodes.len(), 2);
        let Node::Group(_, _, kids) = &nodes[0] else {
            panic!()
        };
        assert!(matches!(&kids[1],Node::Group(_,_,k) if matches!(k.as_slice(),[Node::Image{..}])));
        let cell = |n| group(Block::Cell(1), vec![n]);
        let row = |xs| group(Block::Row, xs);
        let table = |xs| group(Block::Table, xs);
        let mut mixed = vec![
            line("Mail body"),
            table(vec![row(vec![cell(line("invoice")), cell(footer.clone())])]),
        ];
        assert_eq!(fold(&mut mixed, false), None);
        let mut mono = vec![table(vec![
            row(vec![cell(line("Order details"))]),
            row(vec![cell(footer)]),
        ])];
        assert_eq!(fold(&mut mono, false), Some("订阅页脚"));
        assert!(matches!(&mono[0],Node::Group(Block::Table,_,rows) if rows.len()==2));
        for text in [
            "如果您不希望接收验证码，请联系管理员",
            "Please reply to this email",
        ] {
            assert_eq!(
                fold(&mut vec![line("Mail body"), line(text), img.clone()], false),
                None
            );
        }
    }

    /// 翻译后的链接文字只能映射到原始核验位置。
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
