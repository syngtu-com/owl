//! 将受限 Markdown 转换为安全发信节点，供桌面宿主和回归基线共用。
//! @author Andersen
use super::reading::{Align, Block, Family, Font, Node, Run, Style, Width, web_link};
use markdown::{ParseOptions, mdast::Node as M, to_mdast};
use std::collections::HashMap;
/// 写信与助手共用输入限制，助手不再构造用于发信的排版树。
pub fn checked<T>(text: &str, render: impl FnOnce(&[M], Vec<&M>) -> T) -> Option<T> {
    if text.len() > 128 * 1024
        || text.lines().any(|line| {
            line.chars()
                .take_while(|c| matches!(c, '>' | ' ' | '\t' | '-' | '+' | '*'))
                .filter(|c| *c == '>')
                .count()
                > 32
        })
    {
        return None;
    }
    let M::Root(root) = std::panic::catch_unwind(|| {
        let mut options = ParseOptions::gfm();
        options.constructs.gfm_footnote_definition = false;
        options.constructs.gfm_label_start_footnote = false;
        options.gfm_strikethrough_single_tilde = false;
        to_mdast(text, &options)
    })
    .ok()?
    .ok()?
    else {
        return None;
    };
    // 限制结构复杂度，并按原文顺序提供引用与图片的位置。
    let mut nodes = Vec::new();
    let mut stack: Vec<_> = root.children.iter().rev().map(|n| (n, 0)).collect();
    while let Some((n, depth)) = stack.pop() {
        if nodes.len() >= 8192 || depth > 16 {
            return None;
        }
        nodes.push(n);
        if let Some(children) = n.children() {
            stack.extend(children.iter().rev().map(|child| (child, depth + 1)));
        }
    }
    Some(render(&root.children, nodes))
}
/// 为代码片段选择固定宽度的显示格式。
fn code(mut font: Font) -> Font {
    font.family = Some(Family::Mono);
    font.background = Some(0xeff3fa);
    font.color = 0x37568c;
    font
}

/// 创建具有独立格式的行内文字。
fn run(text: impl Into<String>, font: Font, href: Option<String>) -> Run {
    Run {
        anchor: None,
        text: text.into(),
        font,
        href,
    }
}

/// 从标记文本生成受限的邮件节点。
struct Renderer<'a> {
    /// 原始可编辑文本。
    source: &'a str,
    /// 文档内可引用的链接定义。
    definitions: HashMap<&'a str, &'a str>,
}

impl Renderer<'_> {
    /// 将不解析的内容保留为普通文本。
    fn literal(&self, n: &M) -> &str {
        n.position()
            .and_then(|p| self.source.get(p.start.offset..p.end.offset))
            .unwrap_or("")
    }

    /// 转换强调、链接等行内结构。
    fn inline(&self, nodes: &[M], font: Font, runs: &mut Vec<Run>) {
        for n in nodes {
            let mut f = font;
            match n {
                M::Strong(_) | M::Emphasis(_) | M::Delete(_) => {
                    match n {
                        M::Strong(_) => f.bold = true,
                        M::Emphasis(_) => f.italic = true,
                        _ => f.strike = true,
                    }
                    self.inline(n.children().unwrap(), f, runs);
                }
                M::InlineCode(c) => runs.push(run(&c.value, code(f), None)),
                M::Break(_) => runs.push(run("\n", f, None)),
                M::Text(t) => runs.push(run(&t.value, f, None)),
                M::Link(_) | M::LinkReference(_) => {
                    let dest = match n {
                        M::Link(link) => Some(link.url.as_str()),
                        M::LinkReference(link) => {
                            self.definitions.get(link.identifier.as_str()).copied()
                        }
                        _ => None,
                    };
                    if let Some(url) = dest.and_then(web_link) {
                        f.color = 0x1565c0;
                        f.underline = true;
                        let text = n.to_string();
                        runs.push(run(
                            if text.is_empty() { url.clone() } else { text },
                            f,
                            Some(url),
                        ));
                    } else {
                        runs.push(run(self.literal(n), f, None));
                    }
                }
                M::Image(_) | M::ImageReference(_) => {
                    let alt = match n {
                        M::Image(i) => &i.alt,
                        M::ImageReference(i) => &i.alt,
                        _ => unreachable!(),
                    };
                    runs.push(run(format!("[外部图片未嵌入：{alt}]"), f, None));
                }
                _ => runs.push(run(self.literal(n), f, None)),
            }
        }
    }

    /// 按块转换标题、列表、代码与表格。
    fn blocks(&self, nodes: &[M]) -> Vec<Node> {
        let mut out = vec![];
        for n in nodes {
            let mut f = Font::default();
            let children = n.children().map_or(&[][..], Vec::as_slice);
            let mut style = Style::default();
            let block = match n {
                M::Paragraph(_) | M::Heading(_) => {
                    if let M::Heading(h) = n {
                        f.size = [28, 24, 21, 18, 16, 15][usize::from(h.depth) - 1];
                        f.bold = true;
                        style.padding = [6, 0, 4, 0];
                    }
                    let mut runs = vec![];
                    self.inline(children, f, &mut runs);
                    Node::Group(Block::Paragraph, style, vec![Node::Line(runs)])
                }
                M::Blockquote(_) => {
                    // 最外层 Quote 专用于回复的原信引用。
                    style.border = Some(0xd9e0e8);
                    style.padding = [6, 10, 6, 10];
                    Node::Group(
                        Block::Section,
                        Style::default(),
                        vec![Node::Group(Block::Quote, style, self.blocks(children))],
                    )
                }
                M::Code(c) => {
                    style.background = Some(0xeff2f6);
                    style.padding = [9; 4];
                    Node::Group(
                        Block::Section,
                        style,
                        vec![Node::Line(vec![run(&c.value, code(f), None)])],
                    )
                }
                M::List(l) => {
                    let mut items = vec![];
                    for (i, item) in children.iter().enumerate() {
                        let M::ListItem(item) = item else { continue };
                        let mut body = self.blocks(&item.children);
                        if let Some(Node::Group(Block::Paragraph, _, _)) = body.first()
                            && let Node::Group(_, _, first) = body.remove(0)
                        {
                            body.splice(0..0, first);
                        }
                        if let Some(checked) = item.checked {
                            let mark = run(
                                if checked { "☑ " } else { "☐ " },
                                Font {
                                    color: if checked { 0x217957 } else { 0x64748b },
                                    size: 16,
                                    ..f
                                },
                                None,
                            );
                            if let Some(Node::Line(runs)) = body.first_mut() {
                                runs.insert(0, mark);
                            } else {
                                body.insert(0, Node::Line(vec![mark]));
                            }
                        }
                        let number = if l.ordered {
                            l.start.unwrap_or(1).max(1).saturating_add(i as u32)
                        } else {
                            0
                        };
                        let block = if item.checked.is_some() {
                            Block::Paragraph
                        } else {
                            Block::ListItem(number)
                        };
                        items.push(Node::Group(block, Style::default(), body));
                    }
                    // 不把相邻的独立列表拼成连续编号。
                    Node::Group(Block::Section, style, items)
                }
                M::Table(t) => {
                    let mut rows = vec![];
                    for (i, row) in children.iter().enumerate() {
                        let mut cells = vec![];
                        for (j, cell) in row.children().into_iter().flatten().enumerate() {
                            let mut runs = vec![];
                            f.bold = i == 0;
                            self.inline(cell.children().map_or(&[], Vec::as_slice), f, &mut runs);
                            let align = match t.align.get(j) {
                                Some(markdown::mdast::AlignKind::Center) => Align::Center,
                                Some(markdown::mdast::AlignKind::Right) => Align::Right,
                                _ => Align::Left,
                            };
                            cells.push(Node::Group(
                                Block::Cell(1),
                                Style {
                                    background: (i == 0).then_some(0xeff2f6),
                                    border: Some(0xd1d6df),
                                    padding: [7; 4],
                                    align,
                                    ..Default::default()
                                },
                                vec![Node::Line(runs)],
                            ));
                        }
                        rows.push(Node::Group(Block::Row, Style::default(), cells));
                    }
                    style.width = Some(Width::Percent(100));
                    Node::Group(Block::Table, style, rows)
                }
                M::Definition(_) => continue,
                M::ThematicBreak(_) => Node::Divider,
                _ => Node::Group(
                    Block::Paragraph,
                    style,
                    vec![Node::Line(vec![run(
                        self.literal(n),
                        Font::default(),
                        None,
                    )])],
                ),
            };
            out.push(block);
        }
        out
    }
}

/// 解析标记文本并应用安全约束。
pub fn parse(text: &str) -> Vec<Node> {
    if text.trim().is_empty() {
        return vec![];
    }
    checked(text, |children, nodes| {
        let mut render = Renderer {
            source: text,
            definitions: HashMap::new(),
        };
        for node in nodes.into_iter().rev() {
            if let M::Definition(d) = node {
                render.definitions.entry(&d.identifier).or_insert(&d.url);
            }
        }
        render.blocks(children)
    })
    .filter(|out| !out.is_empty())
    .unwrap_or_else(|| {
        vec![Node::Group(
            Block::Paragraph,
            Style::default(),
            vec![Node::Line(vec![run(text, Font::default(), None)])],
        )]
    })
}

/// HTML 的纯文本替代部分，不解引用外部资源。
pub fn plain(nodes: &[Node]) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            Node::Line(runs) => {
                for r in runs {
                    out.push_str(&r.text);
                    if let Some(url) = &r.href
                        && url != &r.text
                    {
                        out.push_str(&format!(" <{url}>"));
                    }
                }
            }
            Node::Group(kind, _, children) => {
                if !out.is_empty() && !out.ends_with('\n') && !matches!(kind, Block::Cell(_)) {
                    out.push('\n');
                }
                if let Block::ListItem(n) = kind {
                    if *n == 0 {
                        out.push_str("• ");
                    } else {
                        out.push_str(&format!("{n}. "));
                    }
                }
                if *kind == Block::Quote {
                    out.push('\n');
                }
                out.push_str(&plain(children));
                if matches!(kind, Block::Cell(_)) {
                    out.push('\t');
                } else {
                    out.push('\n');
                }
            }
            Node::Divider => out.push_str("\n--------\n"),
            Node::Image { alt, .. } => out.push_str(&format!("[图片：{alt}]")),
        }
    }
    out
}

/// 为报告提取不带链接目标的预览。
pub fn report_preview(body: &str) -> String {
    let line: String = body
        .lines()
        .find(|l| !l.trim().is_empty() && !l.contains(" 封 · "))
        .unwrap_or("")
        .chars()
        .take(240)
        .collect();
    checked(&line, |nodes, _| {
        nodes.iter().map(ToString::to_string).collect::<String>()
    })
    .filter(|s| !s.trim().is_empty())
    .unwrap_or(line)
    .chars()
    .take(120)
    .collect()
}
