//! 只处理助手展示副本。复制、放入草稿和后续对话仍取模型原文。
use super::*;
use gpui_kit::base::text::{TextView, TextViewStyle};
use markdown::mdast::Node;

fn placeholder(alt: &str) -> String {
    // 替代文本可以含 Markdown 标记，只作为普通文字展示。
    let mut text = String::from("【外部图片未嵌入：");
    for ch in alt.chars() {
        if ch.is_ascii_punctuation() {
            text.push('\\');
        }
        text.push(if ch.is_control() { ' ' } else { ch });
    }
    text.push('】');
    text
}

pub(super) fn prepare(source: &str) -> Option<SharedString> {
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
    // 按源码位置替换，保持代码块、行内代码、表格和转义文字不变。
    rich::md::checked(input, |_, nodes| {
        let mut display = String::new();
        let mut start = 0;
        for node in nodes {
            let pos = node.position()?;
            let literal = input.get(pos.start.offset..pos.end.offset)?;
            let replacement = match node {
                Node::Image(i) => placeholder(&i.alt),
                Node::ImageReference(i) => placeholder(&i.alt),
                Node::Paragraph(p)
                    if matches!(&p.children[..], [Node::Text(_)])
                        && !literal.contains('\n')
                        && literal.chars().count() <= 20
                        && literal.trim_end().ends_with(['：', ':']) =>
                {
                    format!("**{}**", literal.trim_end())
                }
                // Kit 会合并中文软换行，保留模型在普通文本中的分行。
                Node::Text(_) if literal.contains('\n') => {
                    literal.replace("\r\n", "\n").replace('\n', "  \n")
                }
                _ => continue,
            };
            display.push_str(input.get(start..pos.start.offset)?);
            display.push_str(&replacement);
            start = pos.end.offset;
        }
        display.push_str(input.get(start..)?);
        Some(display.into())
    })?
}

pub(super) fn view(
    id: uuid::Uuid,
    index: usize,
    source: &str,
    display: Option<&SharedString>,
) -> Div {
    let area = document::frame(14., 22.)
        .font_weight(FontWeight::NORMAL)
        .text_color(rgb(0xe2e2e6));
    let Some(display) = display else {
        return area.child(source.to_owned());
    };
    // 窄停靠栏优先折行，降到列宽下限后只在表格内部横向滚动。
    let mut table = StyleRefinement::default();
    table.overflow.x = Some(Overflow::Scroll);
    let style = TextViewStyle::default()
        .with_table(table)
        .with_link(rgb(0x85bfff).into())
        .with_inline_code_style(
            StyleRefinement::default()
                .bg(rgb(HOVER))
                .text_color(rgb(0xbddafd)),
        )
        .with_dark(true)
        .with_foreground(rgb(0xe2e2e6).into())
        .with_muted_foreground(rgb(SUB).into())
        .with_paragraph_gap(rems(0.5))
        .with_border(rgb(EDGE).into())
        .with_code_background(rgb(BAR).into())
        .with_table_head(StyleRefinement::default().bg(rgb(HOVER)))
        .with_table_cell(
            StyleRefinement::default()
                .px(px(6.))
                .py(px(5.))
                .text_size(px(13.)),
        )
        .with_heading(|level| {
            StyleRefinement::default()
                .text_size(px(match level {
                    1..=4 => 18.,
                    5 => 16.,
                    _ => 15.,
                }))
                .line_height(px(25.))
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::BOLD)
        });
    let key = SharedString::from(format!("answer-{id}-{index}"));
    let view = TextView::markdown(key, display.clone())
        .link(|_, _| Some(gpui_kit::base::text::Link::new("")));
    area.child(document::read_only(view, style))
}

#[cfg(test)]
mod tests {
    use super::prepare;

    #[test]
    fn legacy_summary_preserves_code_and_structured_markdown() {
        assert_eq!(
            prepare("第一行\n第二行").unwrap().as_ref(),
            "第一行  \n第二行"
        );
        let old = "邮件摘要：\n\n– 已签发\n• 无需回复";
        assert_eq!(
            prepare(old).unwrap().as_ref(),
            "**邮件摘要：**\n\n- 已签发\n- 无需回复"
        );
        let markdown = "## 结果\n\n- **重点**\n\n```\n– ![示例](local)\n```\n\n|A|B|\n|-|-|\n|1|2|";
        assert_eq!(prepare(markdown).unwrap().as_ref(), markdown);
    }

    #[test]
    fn images_stay_inert_and_input_limits_still_apply() {
        let source = "中文 ![图](https://example.org/x) ![附件][id]\n\n[id]: file:///tmp/x";
        let content = prepare(source).unwrap();
        assert!(content.starts_with("中文 【外部图片未嵌入：图】 【外部图片未嵌入：附件】"));
        assert!(!content.contains("https://example.org"));
        assert!(prepare(&"a".repeat(128 * 1024 + 1)).is_none());
        assert!(prepare(&format!("{}正文", "> ".repeat(21))).is_none());
    }
}
