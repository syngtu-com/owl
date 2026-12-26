//! 只调整收信的显示。保留缓存原文、链接文字及回复引用所依赖的排版树。
//! @author Andersen
use super::*;

/// 综合字号和显式样式确定行高。
pub(super) fn line_height(size: f32, style: &LayoutStyle) -> f32 {
    if style.line_height == 0 {
        size * 1.5
    } else {
        (style.line_height as f32).clamp(size * 1.12, 80.)
    }
}

/// 邮件编辑器常用 `<p>&nbsp;</p>` 占位。明确设置的间距、边框、背景及段内换行仍按原信绘制。
fn spacer(node: &Node) -> bool {
    let Node::Group(Block::Paragraph, style, children) = node else {
        return false;
    };
    style.padding == [0; 4]
        && style.line_height == 0
        && style.layout.is_none()
        && style.border.is_none()
        && style.left_accent.is_none()
        && style.background.is_none()
        && matches!(children.as_slice(), [Node::Line(runs)]
            if runs.iter().all(|r| r.anchor.is_none() && r.href.is_none()
                && r.font.background.is_none() && !r.font.underline && !r.font.strike
                && r.text.trim().is_empty()))
}

/// 合并连续占位段。首尾不额外撑开一行，单独的占位容器仍保留原有高度。
pub(super) fn spacing(rest: &[Node], at_start: bool) -> Option<(usize, f32)> {
    let count = rest.iter().take_while(|n| spacer(n)).count();
    if count == 0 || (at_start && count == rest.len()) {
        return None;
    }
    let gap = if at_start || count == rest.len() {
        0.
    } else if count == 1 {
        12.
    } else {
        18.
    };
    Some((count, gap))
}

/// 只收紧对称的固定内边距。不要覆盖分栏定位、百分比或表格单元格的尺寸。
pub(super) fn inset(kind: Block, style: &LayoutStyle, width: f32) -> Option<f32> {
    let [_, right, _, left] = style.padding;
    if kind != Block::Section
        || left != right
        || left < 16
        || style.layout.as_deref().is_some_and(|l| {
            l.inline || l.horizontal || l.padding_percent[1] != 0 || l.padding_percent[3] != 0
        })
    {
        return None;
    }
    Some((width * 0.045).round().clamp(12., f32::from(left)))
}

/// 从文字前缀识别项目符号。
fn marker(run: &Run) -> Option<&str> {
    if run.anchor.is_some() || run.href.is_some() {
        return None;
    }
    let (label, _) = run.text.split_once(' ')?;
    if label != "•" {
        let n = label.strip_suffix('.')?;
        if n.is_empty() || n.len() > 4 || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    Some(label)
}

/// 转换程序生成的可见列表前缀，不改写正文、选区和翻译键。
fn display_marker(label: &str, kind: Option<model::reading::ListMarker>) -> String {
    use model::reading::ListMarker::*;
    let Some(kind) = kind else {
        return label.into();
    };
    let number = label
        .trim_end_matches('.')
        .parse::<u16>()
        .ok()
        .filter(|n| *n > 0);
    match (kind, number) {
        (None, _) => String::new(),
        (Circle, _) => "◦".into(),
        (Square, _) => "▪".into(),
        (Disc, _) => "•".into(),
        (Padded, Some(n)) => format!("{n:02}."),
        (Alpha(upper), Some(mut n)) => {
            let mut out = String::new();
            while n > 0 {
                n -= 1;
                out.insert(
                    0,
                    char::from((if upper { b'A' } else { b'a' }) + (n % 26) as u8),
                );
                n /= 26;
            }
            format!("{out}.")
        }
        (Roman(upper), Some(mut n)) if n <= 3999 => {
            let mut out = String::new();
            for (value, symbol) in [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ] {
                while n >= value {
                    out.push_str(symbol);
                    n -= value;
                }
            }
            if !upper {
                out.make_ascii_lowercase();
            }
            format!("{out}.")
        }
        _ => label.into(),
    }
}

/// 收信解析器为 li 写入 "• " 或 "1. "，同一字体的后续文字可能合并到首个 Run。
/// 只在 List 的直接子项中提取前缀。正文使用剩余宽度，续行和嵌套列表均从正文起点排。
pub(super) fn item<'a>(
    children: &'a [Node],
    style: &LayoutStyle,
    count: usize,
    reader: &mut kit::Reader,
) -> Option<(Div, Div, &'a [Node], f32)> {
    let [Node::Line(runs), tail @ ..] = children else {
        return None;
    };
    let first = runs.first()?;
    let label = marker(first)?;
    let size = f32::from(first.font.size.clamp(10, 42));
    let shown = display_marker(label, style.effects().and_then(|e| e.marker));
    let indent = if shown.is_empty() {
        0.
    } else if shown.chars().count() == 1 {
        size * 1.5
    } else {
        let extra_digits = (count.max(1).ilog10() as usize).max(shown.len().saturating_sub(2));
        size * (1.4 + extra_digits as f32 * 0.65)
    }
    .ceil();
    let mark = text(shown, size, first.font.color)
        .when_some(first.font.family, |v, f| v.font_family(family(f)))
        .when(first.font.bold, |v| v.font_weight(FontWeight::BOLD))
        .line_height(px(line_height(size, style)))
        .text_right()
        .w(px(indent))
        .pr(px((size * 0.4).min(indent)))
        .flex_shrink_0();
    let mut body = v_flex().min_w_0().flex_1();
    let prefix = label.len() + 1;
    if runs.len() > 1 || first.text.len() > prefix {
        body = body.child(reader.line_after(runs, style, prefix));
    }
    Some((mark, body, tail, indent))
}

#[cfg(test)]
mod tests {
    use super::{Block, LayoutStyle, Node, Run, inset, marker, model, spacer, spacing};
    use model::reading::Font;

    /// 构造测试用的文字片段。
    fn run(text: &str) -> Run {
        Run {
            text: text.into(),
            font: Font::default(),
            href: None,
            anchor: None,
        }
    }

    /// 构建带正文的测试段落。
    fn paragraph(text: &str) -> Node {
        Node::Group(
            Block::Paragraph,
            LayoutStyle::default(),
            vec![Node::Line(vec![run(text)])],
        )
    }

    /// 只折叠两段有效内容之间的空白。
    #[test]
    fn spacer_paragraphs_collapse_only_between_content() {
        let nodes = [
            paragraph("\u{a0}"),
            paragraph("\n"),
            paragraph("下一节"),
            paragraph(" "),
        ];
        assert_eq!(spacing(&nodes, true), Some((2, 0.)));
        assert_eq!(spacing(&nodes, false), Some((2, 18.)));
        assert_eq!(spacing(&nodes[1..], false), Some((1, 12.)));
        assert_eq!(spacing(&nodes[2..], false), None);
        assert_eq!(spacing(&nodes[3..], false), Some((1, 0.)));
        assert_eq!(spacing(&nodes[3..], true), None);
        assert!(!spacer(&paragraph("第一行\n\n第三行")));
        let mut decorated = paragraph(" ");
        if let Node::Group(_, s, _) = &mut decorated {
            s.layout_mut().min_height = 36;
        }
        assert!(!spacer(&decorated));
    }

    /// 字母进位和罗马数字仅影响标记本身。
    #[test]
    fn ordered_markers() {
        use model::reading::ListMarker::*;
        assert_eq!(super::display_marker("27.", Some(Alpha(true))), "AA.");
        assert_eq!(super::display_marker("49.", Some(Roman(false))), "xlix.");
        assert_eq!(super::display_marker("•", Some(None)), "");
    }
    /// 占用同一片段的列表标记不得拆断链接。
    #[test]
    fn hanging_prefix_can_share_a_run_but_never_splits_a_link() {
        for (text, expected) in [("• 内容", "•"), ("1. ", "1."), ("12. 内容", "12.")] {
            assert_eq!(marker(&run(text)), Some(expected));
        }
        for text in ["1.2 版本", "•内容", "正文", ". 备注", "1、步骤"] {
            assert_eq!(marker(&run(text)), None);
        }
        let mut linked = run("1. 详情");
        linked.anchor = Some(0);
        assert_eq!(marker(&linked), None);
    }

    /// 收窄正文留白时不更改表格或分栏。
    #[test]
    fn narrow_prose_reclaims_space_without_affecting_columns_or_tables() {
        let mut s = LayoutStyle {
            padding: [32; 4],
            ..Default::default()
        };
        assert_eq!(inset(Block::Section, &s, 1200.), Some(32.));
        assert_eq!(inset(Block::Section, &s, 390.), Some(18.));
        assert_eq!(inset(Block::Cell(1), &s, 390.), None);
        s.layout_mut().inline = true;
        assert_eq!(inset(Block::Section, &s, 390.), None);
        s.layout_mut().inline = false;
        s.layout_mut().padding_percent[1] = 3;
        assert_eq!(inset(Block::Section, &s, 390.), None);
    }
}
