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

pub(super) fn frame(size: f32, height: f32) -> Div {
    div()
        .min_w_0()
        .w_full()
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
