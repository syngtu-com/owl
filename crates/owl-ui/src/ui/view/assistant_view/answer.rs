//! 只格式化本地展示副本。复制、放入草稿和后续对话仍取原文。
use super::*;
use model::reading::{Block, Family, Node};

pub(super) fn format_answer(source: &str) -> Vec<Node> {
    // 兼容历史纯文本中的项目符号，不改写代码示例。
    let mut normalized = String::new();
    let input =
        if !source.contains("```") && !source.contains("~~~") && source.contains(['•', '–', '—'])
        {
            for line in source.split_inclusive('\n') {
                match line.strip_prefix(['•', '–', '—']) {
                    Some(rest) if rest.starts_with(' ') => {
                        normalized.push('-');
                        normalized.push_str(rest);
                    }
                    _ => normalized.push_str(line),
                }
            }
            normalized.as_str()
        } else {
            source
        };
    let mut nodes = rich::md::parse(input);
    theme_blocks(&mut nodes);
    nodes
}

fn theme_blocks(nodes: &mut [Node]) {
    for node in nodes {
        let Node::Group(kind, style, children) = node else {
            continue;
        };
        style.line_height = 22;
        let mut title = false;
        match kind {
            Block::Quote => {
                style.left_accent = Some(0x80a6d7);
                style.background = Some(PAGE);
                style.border = None;
                style.radius = 5;
            }
            Block::Section if style.background.is_some() => {
                style.background = Some(BAR);
                style.radius = 6;
            }
            Block::Cell(_) => {
                style.border = Some(EDGE);
                style.background = style.background.map(|_| HOVER);
                style.padding = [5, 6, 5, 6];
            }
            Block::Paragraph => {
                title = style.padding[0] > 0
                    || matches!(children.as_slice(),
                    [Node::Line(runs)] if matches!(runs.as_slice(),[r] if !r.text.contains('\n') && r.text.chars().count()<=20 && r.text.trim_end().ends_with(['：',':'])));
                style.padding = if title { [2, 0, 0, 0] } else { [0; 4] };
                if title {
                    style.line_height = 25;
                }
            }
            _ => {}
        }
        for child in children.iter_mut() {
            let Node::Line(runs) = child else { continue };
            for run in runs {
                let f = &mut run.font;
                let code = f.family == Some(Family::Mono);
                f.size = if title {
                    f.size.clamp(15, 18)
                } else if code || matches!(kind, Block::Cell(_)) {
                    13
                } else {
                    14
                };
                f.bold |= title;
                f.background = if code && style.background.is_none() {
                    Some(HOVER)
                } else {
                    None
                };
                f.color = if run.href.take().is_some() {
                    0x85bfff
                } else if code {
                    0xbddafd
                } else if f.bold {
                    TEXT
                } else {
                    0xe2e2e6
                };
            }
        }
        theme_blocks(children);
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Node, format_answer};
    #[test]
    fn previous_summary_and_markdown_share_hanging_lists() {
        for source in [
            "邮件摘要：\n\n– 已签发\n– 无需回复",
            "## 邮件摘要\n\n- **已签发**\n- 无需回复",
        ] {
            let nodes = format_answer(source);
            let [
                Node::Group(Block::Paragraph, _, head),
                Node::Group(Block::Section, _, items),
            ] = nodes.as_slice()
            else {
                panic!("{nodes:?}")
            };
            assert!(matches!(&head[0],Node::Line(runs) if runs[0].font.bold));
            assert_eq!(items.len(), 2);
            assert!(matches!(&items[0], Node::Group(Block::ListItem(0), _, _)));
        }
    }
    #[test]
    fn references_are_static_and_code_is_literal() {
        let answer = format_answer(
            "[文档](https://example.com/hidden) ![图](https://example.com/pixel)\n\n```\n– **原文**\n```\n\n|A|B|\n|-|-|\n|1|2|",
        );
        let debug = format!("{answer:?}");
        assert!(!debug.contains("example.com"));
        assert!(debug.contains("– **原文**"));
        assert!(matches!(answer.last(),Some(Node::Group(Block::Table,_,rows)) if rows.len()==2));
    }
}
