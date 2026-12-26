//! Local reading affordances. No model output is interpreted as a target or an action.
//! @author Andersen
use super::*;
/// 已核验的译文，宿主提供只读适配器。
pub trait Translation {
    /// 仅写入可展示的译文片段。
    fn apply(&self, runs: &mut [Run]) -> bool;
    /// 解析段落操作标识。
    fn paragraph(&self, runs: &[Run]) -> Vec<[u8; 32]>;
}
/// 对当前译文版本发起重译请求。
pub type Retry = std::rc::Rc<dyn Fn(Vec<[u8; 32]>, &mut Window, &mut App)>;

/// 双语阅读中仅影响本地展示的选项。
#[derive(Default)]
pub struct Options {
    /// 是否展示复制菜单。
    pub interactive: bool,
    /// 由宿主绑定译文版本号。
    pub retry: Option<Retry>,
    /// 阅读字号缩放档位。
    pub zoom: i8,
    /// 可供导航使用的译文标签。
    pub nav: Option<std::rc::Rc<dyn Translation>>,
    /// 为可操作段落分配的顺序号。
    pub index: usize,
}

/// 按每档百分之十调整文字并限制最终字号。
pub fn scale(runs: &mut [Run], step: i8) {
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
    pub fn pair(&mut self, pair: Div, keys: Vec<[u8; 32]>, copy: String) -> Div {
        if !self.interactive {
            return pair;
        }
        let retry = self.retry.clone();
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
                    if let Some(target) = retry.as_ref()
                        && !keys.is_empty()
                    {
                        let target = target.clone();
                        let keys = keys.clone();
                        menu.item(
                            PopupMenuItem::new("重新翻译此段")
                                .icon(icon(G::RefreshCw, 15.))
                                .on_click(move |_, w, cx| {
                                    target(keys.clone(), w, cx);
                                }),
                        )
                    } else {
                        menu
                    }
                }),
        )
    }
}

/// 只移除末尾独立的引用或短订阅页脚，保留表格单元格、图片、正文和后续回复。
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
/// 只读检查原文末尾，不为展开的正文复制排版树。
pub fn original_tail(nodes: &[Node]) -> Option<&'static str> {
    find_tail(nodes, false, true, &mut Vec::new())
}

/// 仅从显示副本移除尾部，不触碰原文和翻译索引。
fn remove_tail(nodes: &mut Vec<Node>, path: &[usize]) {
    let Some((&index, next)) = path.split_first() else {
        return;
    };
    if next.is_empty() {
        nodes.remove(index);
    } else if let Node::Group(_, _, children) = &mut nodes[index] {
        remove_tail(children, next);
    }
}

/// 按用户选择折叠原文，原文默认展示所有内容。
pub fn collapse_original(nodes: &mut Vec<Node>) -> Option<&'static str> {
    let mut path = Vec::new();
    let name = find_tail(nodes, false, true, &mut path)?;
    remove_tail(nodes, &path);
    Some(name)
}

/// 译文保留原先的折叠策略，不因发件方标记签名而自动隐藏。
pub fn fold(nodes: &mut Vec<Node>, expanded: bool) -> Option<&'static str> {
    let mut path = Vec::new();
    let name = find_tail(nodes, false, false, &mut path)?;
    if !expanded {
        remove_tail(nodes, &path);
    }
    Some(name)
}

/// 只沿最后一个纵向分支查找，保留全部表格结构，不删除或加载尾部资源。
fn find_tail(
    nodes: &[Node],
    prior_text: bool,
    original: bool,
    path: &mut Vec<usize>,
) -> Option<&'static str> {
    let last = nodes.iter().rposition(|n| {
        !matches!(n, Node::Image { .. } | Node::Divider)
            && !matches!(n,Node::Line(runs) if runs.iter().all(|r|r.text.trim().is_empty()))
    })?;
    path.push(last);
    let has_body = prior_text || nodes[..last].iter().any(meaningful);
    if has_body {
        match &nodes[last] {
            Node::Group(Block::Quote, ..) if last + 1 == nodes.len() => return Some("历史引用"),
            Node::Group(Block::Section, s, _)
                if original
                    && last + 1 == nodes.len()
                    && s.effects().is_some_and(|e| e.signature) =>
            {
                return Some("邮件签名");
            }
            n if footer(n) => return Some("订阅页脚"),
            _ => {}
        }
    }
    let Node::Group(block, style, children) = &nodes[last] else {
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
        Block::Section | Block::Cell(_) => find_tail(children, has_body, original, path),
        Block::Table => {
            let (Node::Group(Block::Row, _, cells), prev) = children.split_last()? else {
                return None;
            };
            let [Node::Group(Block::Cell(_), _, kids)] = cells.as_slice() else {
                return None;
            };
            path.extend([prev.len(), 0]);
            find_tail(
                kids,
                has_body || prev.iter().any(meaningful),
                original,
                path,
            )
        }
        _ => None,
    }
}

/// 核对原文和链接编号前还原已翻译的标签，编号始终取自阅读树。
pub fn labels(
    nodes: &[Node],
    layout: &dyn Translation,
) -> std::collections::HashMap<(u8, String), String> {
    /// 递归检查嵌套正文的可折叠范围。
    fn visit(
        nodes: &[Node],
        map: &dyn Translation,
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
    /// 签名只在用户主动折叠时移除，译文和中间段落保留。
    #[test]
    fn original_signature_is_opt_in() {
        let mut style = owl_core::model::reading::Style::default();
        style.effects_mut().signature = true;
        let mut mail = vec![
            line("正文内容"),
            Node::Group(Block::Section, style, vec![line("Alice")]),
        ];
        assert_eq!(super::original_tail(&mail), Some("邮件签名"));
        assert_eq!(fold(&mut mail, false), None);
        assert_eq!(mail.len(), 2);
        assert_eq!(super::collapse_original(&mut mail), Some("邮件签名"));
        assert_eq!(mail.len(), 1);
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
}
