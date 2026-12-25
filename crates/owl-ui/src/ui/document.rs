//! 邮件与对话共用 GPUI Kit 的只读文本入口。编辑及预览共用同一份字体映射。
//! @author Andersen
use super::*;
use gpui_kit::base::text::{SelectionFormat, TextView, TextViewStyle};
use model::reading::{Family, Font};

/// 默认禁止组件处理外部资源。仅邮件正文可替换点击处理器，接收本地编号后再核验来源。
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
            color: Some(rgb(palette().text).into()),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        })
        .with_muted_foreground(rgb(palette().sub).into())
        .with_border(rgb(palette().edge).into())
        .with_list_style(
            StyleRefinement::default()
                .gap_y(px(5.))
                .text_color(rgb(palette().sub)),
        )
        .with_blockquote_style(
            StyleRefinement::default()
                .border_color(rgb(palette().active))
                .pl(px(12.))
                .py(px(3.)),
        )
        .with_code_background(rgb(palette().bar).into())
        .with_inline_code_style(
            StyleRefinement::default()
                .bg(rgb(palette().hover))
                .text_color(rgb(0xbddafd)),
        )
}

/// 为文字片段设置字号与行高。
pub(super) fn frame(size: f32, height: f32) -> Div {
    div()
        .min_w_0()
        .w_full()
        .whitespace_normal()
        .text_size(px(size))
        .line_height(px(height))
}

/// 将受限的邮件字体属性映射为高亮效果。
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

/// 为各类字体选择本机可用字族。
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
