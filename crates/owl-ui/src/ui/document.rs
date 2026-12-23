//! 邮件与对话共用 GPUI Kit 的只读文本入口。编辑及预览共用同一份字体映射。
use super::*;
use gpui_kit::base::text::{SelectionFormat, TextView, TextViewStyle};
use model::reading::{Family, Font};

// 默认禁止组件处理外部资源。仅邮件正文可替换点击处理器，接收本地编号后再核验来源。
pub(super) fn read_only(view: TextView, style: TextViewStyle) -> TextView {
    view.style(style)
        .selectable(true)
        .selection_format(SelectionFormat::Plain)
        .markdown_raw_html(false)
        .image_source(|_| gpui_kit::ImageSource::from(|_: &mut Window, _: &mut App| None))
        .on_link_click(|_, _, _, _| {})
}

/// 收信保留模板前景色。深色对话和纯文本采用同一强调、链接、引用及段落基准。
pub(super) fn typography(dark: bool, ink: u32, link: Option<u32>, gap: f32) -> TextViewStyle {
    let link = link.unwrap_or(if dark { 0x85bfff } else { 0x1266d6 });
    let style = TextViewStyle::default()
        .with_dark(dark)
        .with_foreground(rgb(ink).into())
        .with_link(rgb(link).into())
        .with_link_hover(rgb(if dark { 0xa5d6ff } else { 0x084ca6 }).into())
        .with_paragraph_gap(rems(gap));
    if !dark {
        return style;
    }
    style
        .with_strong(HighlightStyle {
            color: Some(rgb(TEXT).into()),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        })
        .with_muted_foreground(rgb(SUB).into())
        .with_border(rgb(EDGE).into())
        .with_list_style(
            StyleRefinement::default()
                .gap_y(px(5.))
                .text_color(rgb(SUB)),
        )
        .with_blockquote_style(
            StyleRefinement::default()
                .border_color(rgb(ACTIVE))
                .pl(px(12.))
                .py(px(3.)),
        )
        .with_code_background(rgb(BAR).into())
        .with_inline_code_style(
            StyleRefinement::default()
                .bg(rgb(HOVER))
                .text_color(rgb(0xbddafd)),
        )
}

pub(super) fn frame(size: f32, height: f32) -> Div {
    div()
        .min_w_0()
        .w_full()
        .whitespace_normal()
        .text_size(px(size))
        .line_height(px(height))
}

pub(super) fn highlight(f: Font) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(f.color).into()),
        background_color: f.background.map(|c| rgb(c).into()),
        font_weight: f.bold.then_some(FontWeight::BOLD),
        font_style: f.italic.then_some(FontStyle::Italic),
        underline: f.underline.then(|| UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        strikethrough: f.strike.then(|| StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub(super) fn family(f: Family) -> &'static str {
    match f {
        Family::Sans => "Arial",
        Family::Serif => "Times New Roman",
        Family::Georgia => "Georgia",
        Family::Verdana => "Verdana",
        Family::Tahoma => "Tahoma",
        Family::Mono if cfg!(target_os = "macos") => "Menlo",
        Family::Mono => "Consolas",
        Family::CjkSans if cfg!(target_os = "macos") => "PingFang SC",
        Family::CjkSans => "Microsoft YaHei",
        Family::CjkSerif if cfg!(target_os = "macos") => "Songti SC",
        Family::CjkSerif => "SimSun",
    }
}

// 只决定链接前的可选换行。链接本身仍交给 Kit 排版，不插入零宽符，不修改目标或复制原文。
pub(super) fn advance(ch: char, size: f32) -> f32 {
    size * if ch.is_ascii() { 0.54 } else { 1. }
}
pub(super) fn break_before_link(label: &str, size: f32, used: f32, width: f32) -> bool {
    if used <= 0. || used >= width || width < 10. * size {
        return false;
    }
    let len = label.chars().map(|ch| advance(ch, size)).sum::<f32>();
    let remaining = width - used;
    len > remaining
        && (len <= width
            || (label.starts_with("https://") || label.starts_with("http://"))
                && remaining < 12. * size)
}

#[cfg(test)]
mod tests {
    use super::break_before_link;
    #[test]
    fn short_labels_and_schemes_stay_together() {
        assert!(break_before_link("操作说明", 14., 285., 320.));
        assert!(break_before_link(
            "https://docs.example.org/long-path/to/guide",
            14.,
            250.,
            320.
        ));
        assert!(!break_before_link("操作说明", 14., 120., 320.));
        assert!(!break_before_link("https://example.org", 14., 0., 100.));
    }
}
