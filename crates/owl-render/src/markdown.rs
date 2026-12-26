//! 只处理助手展示副本。复制、放入草稿和后续对话仍取模型原文。
//! @author Andersen
mod extensions;
mod series;
use super::*;
use ::markdown::mdast::Node as M;
use ::markdown::{ParseOptions, mdast::Node, to_mdast};
use gpui_kit::base::text::TextView;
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

/// 用可读的替代文字表示未加载图片。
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

/// 为回答准备受限的格式化文本。
pub fn prepare(source: &str) -> Option<SharedString> {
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
    checked(input, |_, nodes| {
        // 图表过多时保留原文，限制组件数量。
        if nodes
            .iter()
            .filter(|n| matches!(n, Node::Code(c) if c.lang.as_deref()==Some("mermaid")))
            .take(9)
            .count()
            > 8
        {
            return None;
        }
        let mut display = String::new();
        let mut start = 0;
        for node in nodes {
            let pos = node.position()?;
            if pos.start.offset < start {
                continue;
            }
            let literal = input.get(pos.start.offset..pos.end.offset)?;
            let replacement = match node {
                Node::Link(link)
                    if link.url.len() > 64
                        && matches!(&link.children[..], [Node::Text(label)] if label.value == link.url) =>
                {
                    let Some(url) = model::reading::web_link(&link.url) else {
                        continue;
                    };
                    let host = url.split('/').nth(2)?;
                    if !host
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
                        || url.contains(['<', '>'])
                    {
                        continue;
                    }
                    format!("[{host} ↗](<{url}>)")
                }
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

/// 将处理后的回答绘制为可读内容。
pub fn view(
    colors: Colors,
    id: impl std::fmt::Display,
    index: usize,
    source: &str,
    display: Option<&SharedString>,
) -> Div {
    let area = document::frame(13.5, 21.)
        .font_weight(FontWeight::NORMAL)
        .text_color(rgb(colors.text));
    let Some(display) = display else {
        return area.child(source.to_owned());
    };
    // 窄停靠栏优先折行，降到列宽下限后只在表格内部横向滚动。
    let mut table = StyleRefinement::default()
        .bg(rgb(colors.page))
        .text_color(rgb(colors.text));
    table.overflow.x = Some(Overflow::Scroll);
    let style = document::typography(colors, colors.dark, colors.text, None, 0.52)
        .with_border(rgb(colors.edge).into())
        .with_code_background(rgb(colors.bar).into())
        .with_code_block(
            StyleRefinement::default()
                .pt(px(38.))
                .text_color(rgb(colors.text)),
        )
        .with_table(table)
        .with_table_head(StyleRefinement::default().bg(rgb(colors.hover)))
        .with_table_cell(
            StyleRefinement::default()
                .px(px(6.))
                .py(px(5.))
                .text_size(px(13.)),
        )
        .with_heading(move |level| {
            StyleRefinement::default()
                .text_size(px(match level {
                    1 => 18.,
                    2 => 17.,
                    3..=4 => 16.,
                    5 => 16.,
                    _ => 15.,
                }))
                .line_height(px(if level <= 2 { 28. } else { 24. }))
                .text_color(rgb(colors.text))
                .font_weight(FontWeight::SEMIBOLD)
        });
    let key = SharedString::from(format!("answer-{id}-{index}-{}", colors.page));
    // 模型提供的链接只能右键复制，中键也不能直接唤起系统浏览器。
    let view = TextView::markdown(key, display.clone())
        .markdown_extensions(extensions::extensions())
        .shared_code_block_highlighter(extensions::highlighter(colors.dark))
        .code_block_actions(extensions::actions)
        .link(|link, _| model::reading::web_link(&link.url).map(gpui_kit::base::text::Link::new))
        .link_tooltip(|url, w, cx| {
            tooltip::Tooltip::new(format!("模型提供的地址 · 右键复制，无法直接打开\n{url}"))
                .build(w, cx)
        });
    area.child(
        document::read_only(view, style).on_link_click(|url, event, _, cx| {
            if matches!(event,ClickEvent::Mouse(click) if click.up.button==MouseButton::Right)
                && let Some(url) = model::reading::web_link(url)
            {
                cx.write_to_clipboard(ClipboardItem::new_string(url));
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::prepare;

    /// 历史摘要保留代码和标记结构。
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

    /// 长地址保留真实目标，命名链接保留标签。
    #[test]
    fn long_web_urls_keep_the_destination_and_named_links_keep_their_label() {
        let url = format!("https://example.org/{}", "long".repeat(24));
        let prepared = prepare(&format!("<{url}>")).unwrap();
        assert!(prepared.contains("[example.org ↗]") && prepared.contains(&url));
        let named = format!("[操作说明]({url})");
        assert_eq!(prepare(&named).unwrap().as_ref(), named);
    }
    /// 图片不自动加载且输入上限生效。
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
