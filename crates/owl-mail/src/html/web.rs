//! 仅重建白名单标签和排版声明。地址、事件、任意属性和活动内容均不进入阅读缓存。
//! @author Andersen
use super::{Sources, Tag};
use crate::compose::escape;
use owl_core::model::reading::{ImageSource, WebDocument, visible_urls};
use std::fmt::Write;

/// 生成只含安全标记与资源占位的文档。
#[derive(Default)]
pub(super) struct Builder {
    /// 仅回读时核对 v1.0.6 生成的文档摘要，绝不作为新排版输出。
    pub(super) legacy: bool,
    /// 正在组装的缓存文档。
    doc: WebDocument,
    /// 已收集的布局样式。
    css: Option<String>,
    /// 是否需放弃当前重建结果。
    invalid: bool,
    /// 当前链接位置。
    anchor: bool,
}

/// 过滤不支持的标签。
fn safe_tag(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "span"
            | "p"
            | "br"
            | "wbr"
            | "hr"
            | "b"
            | "i"
            | "strong"
            | "em"
            | "font"
            | "small"
            | "big"
            | "sub"
            | "sup"
            | "a"
            | "u"
            | "s"
            | "del"
            | "strike"
            | "code"
            | "kbd"
            | "samp"
            | "mark"
            | "ins"
            | "time"
            | "pre"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "caption"
            | "col"
            | "colgroup"
            | "tr"
            | "th"
            | "td"
            | "blockquote"
            | "ul"
            | "ol"
            | "li"
            | "center"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "section"
            | "nav"
            | "article"
            | "header"
            | "main"
            | "footer"
            | "address"
            | "figure"
            | "figcaption"
            | "dl"
            | "dt"
            | "dd"
    )
}

/// 值的语法不允许转义、注释、分隔符、变量或任何资源函数。
fn declarations(raw: &str, legacy: bool) -> String {
    let mut out = String::new();
    for pair in raw.split(';').take(96) {
        let Some((k, v)) = pair.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        if !matches!(
            key.as_str(),
            "display"
                | "float"
                | "clear"
                | "box-sizing"
                | "width"
                | "min-width"
                | "max-width"
                | "height"
                | "min-height"
                | "max-height"
                | "margin"
                | "margin-left"
                | "margin-right"
                | "margin-top"
                | "margin-bottom"
                | "mso-padding-alt"
                | "padding"
                | "padding-left"
                | "padding-right"
                | "padding-bottom"
                | "padding-top"
                | "border"
                | "border-color"
                | "border-style"
                | "border-width"
                | "border-left"
                | "border-right"
                | "border-top"
                | "border-bottom"
                | "border-top-color"
                | "border-right-color"
                | "border-bottom-color"
                | "border-left-color"
                | "background-image"
                | "direction"
                | "box-shadow"
                | "border-top-left-radius"
                | "border-top-right-radius"
                | "border-bottom-right-radius"
                | "border-bottom-left-radius"
                | "border-radius"
                | "border-collapse"
                | "border-spacing"
                | "table-layout"
                | "vertical-align"
                | "font"
                | "font-family"
                | "font-size"
                | "font-weight"
                | "font-style"
                | "color"
                | "background"
                | "background-color"
                | "text-align"
                | "text-decoration"
                | "text-indent"
                | "text-transform"
                | "line-height"
                | "letter-spacing"
                | "white-space"
                | "word-break"
                | "overflow-wrap"
                | "word-wrap"
                | "list-style-type"
                | "flex"
                | "flex-wrap"
                | "flex-direction"
                | "align-items"
                | "justify-content"
                | "gap"
                | "column-gap"
                | "row-gap"
                | "grid-template-columns"
                | "object-fit"
        ) {
            continue;
        }
        // 邮件生成器常把字体列表折成数行，并在字体名两侧使用双引号。
        // 双引号只在字体声明中转为原先已允许的单引号，不扩大 HTML 属性的字符集。
        let v = v.trim();
        if v.len() > 240 {
            continue;
        }
        let folded;
        let v = if !legacy && v.contains(['\n', '\r', '\t']) {
            folded = v.replace(['\n', '\r', '\t'], " ");
            folded.as_str()
        } else {
            v
        };
        let quoted;
        let v = if !legacy && matches!(key.as_str(), "font" | "font-family") && v.contains('"') {
            quoted = v.replace('"', "'");
            quoted.as_str()
        } else {
            v
        };
        // font 简写只在明确的字号与行高之间接收一个斜线。其他属性仍禁止斜线和资源语法。
        let font_ratio = key == "font"
            && v.matches('/').count() == 1
            && v.split_ascii_whitespace().any(|part| {
                let Some((size, line)) = part.split_once('/') else {
                    return false;
                };
                let number = |s: &str| {
                    !s.is_empty() && s.bytes().all(|ch| ch.is_ascii_digit() || ch == b'.')
                };
                ["px", "pt", "rem", "em", "%"]
                    .iter()
                    .any(|unit| size.strip_suffix(unit).is_some_and(number))
                    && number(line.trim_end_matches("px").trim_end_matches('%'))
            });
        if v.is_empty()
            || v.chars().any(|c| {
                !(c.is_alphanumeric() || " .,#%!-_()'".contains(c) || c == '/' && font_ratio)
            })
        {
            continue;
        }
        let lower = v.to_ascii_lowercase();
        if lower.contains("url")
            || lower.contains("image")
            || lower.contains("expression")
            || lower.contains("var(")
        {
            continue;
        }
        let function = if legacy {
            lower.as_str()
        } else {
            lower
                .strip_suffix("!important")
                .unwrap_or(&lower)
                .trim_end()
        };
        if v.contains(['(', ')'])
            && !([
                "linear-gradient(",
                "rgb(",
                "rgba(",
                "hsl(",
                "hsla(",
                "calc(",
                "repeat(",
            ]
            .iter()
            .any(|prefix| function.starts_with(prefix))
                && function.ends_with(')')
                && lower.matches('(').count() == 1
                && lower.matches(')').count() == 1)
        {
            continue;
        }
        if key == "display" && lower.starts_with("none") {
            continue;
        }
        let _ = write!(out, "{key}:{v};");
    }
    out
}

/// 仅保留允许的样式规则。
fn stylesheet(raw: &str, media: bool, legacy: bool) -> String {
    let mut out = String::new();
    super::css::blocks(raw, |selector, body| {
        if selector.len() > 200 {
            return;
        }
        if media
            && selector
                .get(..6)
                .is_some_and(|key| key.eq_ignore_ascii_case("@media"))
            && (selector.contains("width") || selector.contains("prefers-color-scheme"))
            && selector[6..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " .-():,".contains(c))
        {
            let rules = stylesheet(body, false, legacy);
            let _ = write!(out, "{selector}{{{rules}}}");
        } else if !selector.is_empty()
            && selector
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " -_.,#*>".contains(c))
        {
            let css = declarations(body, legacy);
            if !css.is_empty() {
                let _ = write!(out, "{selector}{{{css}}}");
            }
        }
    });
    out
}

impl Builder {
    /// 判断文档是否达到容量上限。
    fn full(&mut self) -> bool {
        self.invalid |= self.doc.markup.len() > 768 * 1024 || self.doc.images.len() > 128;
        self.invalid
    }
    /// 筛选可安全保留的标签属性。
    fn attributes(&mut self, tag: &Tag) {
        let out = &mut self.doc.markup;
        for a in tag.attrs.iter().take(48) {
            let name = a.name.local.as_ref();
            let val = a.value.trim();
            if val.len() > 2048 {
                continue;
            }
            match name {
                "style" => {
                    let css = declarations(val, self.legacy);
                    if !css.is_empty() {
                        let _ = write!(out, " style=\"{css}\"");
                    }
                }
                "colspan" | "rowspan" | "cellspacing" | "cellpadding" | "border" | "size" => {
                    if let Ok(n) = val.parse::<u16>() {
                        let _ = write!(out, " {name}=\"{}\"", n.min(64));
                    }
                }
                "type"
                    if matches!(tag.name.as_ref(), "ol" | "ul" | "li")
                        && matches!(
                            val,
                            "a" | "A" | "i" | "I" | "1" | "square" | "circle" | "disc"
                        ) =>
                {
                    let _ = write!(out, " type=\"{val}\"");
                }
                "start" | "value"
                    if matches!((tag.name.as_ref(), name), ("ol", "start") | ("li", "value")) =>
                {
                    if let Ok(n) = val.parse::<u16>() {
                        let _ = write!(out, " {name}=\"{}\"", n.clamp(1, 9999));
                    }
                }
                "alt" if self.legacy && tag.name.as_ref() == "img" => {
                    let _ = write!(out, " alt=\"{}\"", escape(val));
                }
                "width" | "height" if !self.legacy => {
                    // HTML 尺寸只认数字或百分比。把常见的 px 写法规范化，保留百分比列宽。
                    let raw = val.to_ascii_lowercase();
                    let percent = raw.ends_with('%');
                    let number = raw
                        .strip_suffix("px")
                        .or_else(|| raw.strip_suffix('%'))
                        .unwrap_or(&raw)
                        .trim();
                    if !number.is_empty()
                        && number.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                        && let Ok(n) = number.parse::<f32>()
                        && n.is_finite()
                    {
                        let n = n.min(if percent { 100. } else { 8192. });
                        let unit = if percent { "%" } else { "" };
                        let _ = write!(out, r#" {name}="{n}{unit}""#);
                    }
                }
                "width" | "height" | "align" | "valign" | "dir" | "bgcolor" | "color" | "face"
                | "class" | "id"
                    if val.len() <= 200
                        && val
                            .chars()
                            .all(|c| c.is_alphanumeric() || " -_#%.,:".contains(c)) =>
                {
                    let _ = write!(out, " {name}=\"{val}\"");
                }
                _ => {}
            }
        }
    }
    /// 静态缓存只记数值化的色块，不保留任何 SVG 属性。
    pub fn icon(&mut self, shape: &super::svg::Shape) {
        if self.full() {
            return;
        }
        if self.legacy {
            let _ = write!(
                self.doc.markup,
                r#"<div style="width:{}px;height:{}px;background-color:#{:06x};border-radius:{}px"></div>"#,
                shape.width, shape.height, shape.color, shape.radius
            );
        } else {
            let _ = write!(
                self.doc.markup,
                r#"<span style="display:inline-block;vertical-align:middle;width:{}px;height:{}px;background-color:#{:06x};border-radius:{}px"></span>"#,
                shape.width, shape.height, shape.color, shape.radius
            );
        }
    }
    /// 写入允许的起始标签。
    pub fn open(&mut self, tag: &Tag, hidden: bool) {
        if self.full() {
            return;
        }
        let name = tag.name.as_ref();
        if name == "style" {
            self.css = Some(String::new());
            return;
        }
        if hidden || !(safe_tag(name) || name == "body") {
            return;
        }
        self.anchor |= name == "a";
        let tagname = if name == "body" { "div" } else { name };
        let _ = write!(self.doc.markup, "<{tagname}");
        self.attributes(tag);
        self.doc.markup.push('>');
    }
    /// 收尾当前结构。
    pub fn end(&mut self, name: &str, hidden: bool) {
        if self.full() {
            return;
        }
        if name == "style"
            && let Some(css) = self.css.take()
        {
            let css = stylesheet(&css, true, self.legacy);
            let _ = write!(self.doc.markup, "<style>{css}</style>");
        }
        if name == "a" {
            self.anchor = false;
        }
        if !hidden && (safe_tag(name) || name == "body") {
            let tagname = if name == "body" { "div" } else { name };
            let _ = write!(self.doc.markup, "</{tagname}>");
        }
    }
    /// 转义并记录可见文字。
    pub fn text(&mut self, text: &str, hidden: bool) {
        if self.full() {
            return;
        }
        if let Some(css) = &mut self.css {
            if css.len() + text.len() <= 32768 {
                css.push_str(text)
            }
            return;
        }
        if hidden {
            return;
        }
        let mut start = 0;
        if !self.anchor && text.contains('.') {
            for r in visible_urls(text) {
                self.doc.markup.push_str(&escape(&text[start..r.start]));
                start = r.end;
                let _ = write!(self.doc.markup, "<a>{}</a>", escape(&text[r]));
            }
        }
        self.doc.markup.push_str(&escape(&text[start..]));
    }
    /// 生成仅供重排的背景槽位，不接受原信提供的自定义属性。
    pub fn backdrop(&mut self, source: ImageSource, index: usize) {
        if self.full() {
            return;
        }
        self.doc.markup.push_str("<img");
        self.doc.images.push((self.doc.markup.len(), source, index));
        self.doc.markup.push_str(" data-owl-bg=\"1\">");
    }
    /// 用槽位代替外部图片地址。
    pub fn image(&mut self, tag: &Tag, source: ImageSource, index: usize) {
        if self.full() || tag.name.as_ref() != "img" {
            return;
        }
        self.doc.markup.push_str("<img");
        self.doc.images.push((self.doc.markup.len(), source, index));
        self.attributes(tag);
        if self.legacy {
            if super::style::attr(tag, "alt").is_none_or(str::is_empty) {
                self.doc.markup.push_str(" alt=\"图片未加载\"");
            }
            self.doc.markup.push('>');
            return;
        }
        // 不向小尺寸占位塞入说明文案。权限提示在应用工具栏展示。
        let alt = super::style::attr(tag, "alt")
            .filter(|v| v.len() <= 2048)
            .unwrap_or_default();
        let _ = write!(self.doc.markup, r#" alt="{}">"#, escape(alt));
    }
    /// 校验后返回可复用的静态文档。
    pub fn finish(mut self, src: &Sources) -> Option<WebDocument> {
        if self.full() || self.doc.markup.is_empty() {
            return None;
        }
        self.doc.images.retain_mut(|(_, source, index)| {
            if matches!(source, ImageSource::Embedded) {
                return true;
            }
            let Some((host, n)) = src.picture(*index) else {
                return false;
            };
            *source = ImageSource::Remote(host.into());
            *index = n;
            true
        });
        self.doc.version = WebDocument::VERSION;
        Some(self.doc)
    }
}
