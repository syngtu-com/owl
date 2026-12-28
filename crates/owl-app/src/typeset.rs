//! 自写正文共用的排版。只在生成预览、模板和发信节点时调用，不覆盖来信和原信引用。
//! @author Andersen
use crate::model::reading::Family;
use crate::model::{
    File,
    reading::{Align, Block, Font, ImageSource, Node, Run, Style, Width},
};

/// 邮件正文默认墨色。
const INK: u32 = 0x243550;
/// 链接和强调文字的显示色。
const BLUE: u32 = 0x3667b3;
/// 正文参考栏宽，单位为像素。
pub const COLUMN: f32 = 780.;

/// 根据文字大小选择阅读行高。
pub fn leading(size: u8) -> u8 {
    match size {
        0..=16 => (size as f32 * 1.73).round() as u8,
        17..=23 => (size as f32 * 1.52).round() as u8,
        _ => (size as f32 * 1.4).round() as u8,
    }
}

/// 按字号、位置和列表状态安排段间距。
pub fn spacing(size: u8, first: bool, listed: bool) -> (u8, u8) {
    if listed {
        return (2, 2);
    }
    match size {
        24.. => (if first { 0 } else { 16 }, 10),
        18.. => (if first { 0 } else { 13 }, 7),
        _ => (2, 6),
    }
}

/// 为图片与表格选择独立留白。
pub fn object_spacing(node: &Node) -> Option<(u8, u8)> {
    match node {
        Node::Group(Block::Table, _, _) => Some((4, 10)),
        Node::Group(Block::Section, _, _) => Some((0, 0)),
        Node::Image { .. } => Some((6, 8)),
        _ => None,
    }
}

/// 推断内容使用的代表字号。
fn text_size(nodes: &[Node]) -> u8 {
    nodes
        .iter()
        .filter_map(|n| match n {
            Node::Line(runs) => runs.iter().map(|r| r.font.size).max(),
            _ => None,
        })
        .max()
        .unwrap_or(15)
}

/// 统一表格的边界和单元格间距。
fn style_cells(rows: &mut [Node]) {
    for (i, row) in rows.iter_mut().enumerate() {
        let Node::Group(Block::Row, _, cells) = row else {
            continue;
        };
        for cell in cells {
            let Node::Group(Block::Cell(_), style, children) = cell else {
                continue;
            };
            style.border = None;
            style.padding = [8, 12, 8, 12];
            style.background = Some(match i {
                0 => 0xe9eff8,
                _ if i % 2 == 0 => 0xf5f8fc,
                _ => 0xffffff,
            });
            style.line_height = 23;
            for child in children {
                if let Node::Line(runs) = child {
                    for run in runs {
                        if run.font == Font::default()
                            || run.font
                                == (Font {
                                    bold: true,
                                    ..Default::default()
                                })
                        {
                            run.font.size = 14;
                            run.font.color = if i == 0 { INK } else { 0x334155 };
                            run.font.bold |= i == 0;
                        }
                    }
                }
            }
        }
    }
}

/// 按正文节点类型整理排版层级。
pub fn arrange(nodes: &mut [Node]) {
    for (index, node) in nodes.iter_mut().enumerate() {
        let Node::Group(kind, style, children) = node else {
            continue;
        };
        match kind {
            Block::Table => {
                style.border = Some(0xdce3ee);
                style.radius = 8;
                style_cells(children);
                continue;
            }
            Block::Paragraph | Block::ListItem(_) => {
                let size = text_size(children);
                let (t, b) = match children.as_slice() {
                    [child] if *kind == Block::Paragraph => object_spacing(child),
                    _ => None,
                }
                .unwrap_or_else(|| spacing(size, index == 0, matches!(kind, Block::ListItem(_))));
                style.padding = [t, 0, b, 0];
                style.line_height = leading(size);
            }
            Block::Quote => {
                style.background = Some(0xf0f5fc);
                style.border = None;
                style.left_accent = Some(BLUE);
                style.padding = [8, 16, 6, 16];
                style.radius = 5;
            }
            Block::Section if matches!(children.as_slice(), [Node::Line(r)] if r.first().is_some_and(|v|v.font.family==Some(Family::Mono))) =>
            {
                style.background = Some(0x222d3d);
                style.padding = [14, 17, 14, 17];
                style.radius = 8;
                style.line_height = 23;
                if let Node::Line(runs) = &mut children[0] {
                    for run in runs {
                        run.font.color = 0xe9eff9;
                        run.font.size = 14;
                        run.font.background = None;
                    }
                }
            }
            Block::Section => {
                style.padding = [6, 0, 6, 0];
            }
            _ => {}
        }
        arrange(children);
    }
}

/// 为待投递内容应用整体版式。
pub fn body(nodes: &mut [Node]) {
    arrange(nodes);
    // Markdown 的独立表格没有富文本编辑器的外层段落。
    for n in nodes {
        if matches!(n, Node::Group(Block::Table, _, _)) {
            let table = std::mem::replace(n, Node::Divider);
            *n = Node::Group(
                Block::Paragraph,
                Style {
                    align: Align::Left,
                    padding: [4, 0, 10, 0],
                    ..Default::default()
                },
                vec![table],
            );
        }
    }
}

/// 创建只含普通文字的正文行。
pub fn line(text: String) -> Node {
    Node::Line(vec![Run {
        anchor: None,
        text,
        font: Font::default(),
        href: None,
    }])
}

/// 从单元格文字构造表格节点。
pub fn table(rows: Vec<Vec<String>>) -> Node {
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let cells = row
                .into_iter()
                .map(|value| {
                    Node::Group(
                        Block::Cell(1),
                        Style {
                            background: (i == 0).then_some(0xeff2f6),
                            border: Some(0xd1d6df),
                            padding: [7; 4],
                            ..Default::default()
                        },
                        vec![line(value)],
                    )
                })
                .collect();
            Node::Group(Block::Row, Style::default(), cells)
        })
        .collect();
    let mut node = Node::Group(
        Block::Table,
        Style {
            width: Some(Width::Percent(100)),
            ..Default::default()
        },
        rows,
    );
    arrange(std::slice::from_mut(&mut node));
    node
}

/// 正文内图片与普通附件分开管理。只收集仍被引用的文件，重排附件后重新计算 CID 序号。
pub fn collect(nodes: &mut [Node], src: &[File], dest: &mut Vec<File>) {
    for n in nodes {
        match n {
            Node::Group(_, _, children) => collect(children, src, dest),
            Node::Image {
                index,
                source: ImageSource::Embedded,
                ..
            } => {
                if let Some(file) = src.get(*index) {
                    *index = dest
                        .iter()
                        .position(|f| f.id == file.id)
                        .unwrap_or_else(|| {
                            dest.push(file.clone());
                            dest.len() - 1
                        });
                } else {
                    *n = line("[图片缺失]".into());
                }
            }
            _ => (),
        }
    }
}
