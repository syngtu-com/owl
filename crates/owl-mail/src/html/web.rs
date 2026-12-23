//! 仅重建白名单标签和排版声明。地址、事件、任意属性和活动内容均不进入阅读缓存。
use super::{Sources, Tag, style::attr};
use crate::compose::escape;
use owl_core::model::reading::{ImageSource, WebDocument, visible_urls};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Builder {
    doc: WebDocument,
    css: Option<String>,
    invalid: bool,
    anchor: bool,
}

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

// 值的语法不允许转义、注释、分隔符、变量或任何资源函数。
fn declarations(raw: &str) -> String {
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
        let v = v.trim();
        if v.is_empty()
            || v.len() > 240
            || v.chars()
                .any(|c| !c.is_alphanumeric() && !" .,#%!-_()'".contains(c))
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
        if v.contains(['(', ')'])
            && !(["rgb(", "rgba(", "hsl(", "hsla(", "calc(", "repeat("]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
                && lower.ends_with(')')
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

fn stylesheet(raw: &str, media: bool) -> String {
    let mut rest = raw;
    let mut out = String::new();
    for _ in 0..128 {
        let Some((selector, body)) = rest.split_once('{') else {
            break;
        };
        let mut level = 1;
        let Some(end) = body.char_indices().find_map(|(i, c)| {
            match c {
                '{' => level += 1,
                '}' => level -= 1,
                _ => {}
            }
            (level == 0).then_some(i)
        }) else {
            break;
        };
        rest = &body[end + 1..];
        let selector = selector.trim();
        if selector.len() > 200 {
            continue;
        }
        if media
            && selector.starts_with("@media ")
            && selector.contains("width")
            && selector[7..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " .-():,".contains(c))
        {
            let rules = stylesheet(&body[..end], false);
            let _ = write!(out, "{selector}{{{rules}}}");
        } else if !selector.is_empty()
            && selector
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " -_.,#*>".contains(c))
        {
            let css = declarations(&body[..end]);
            if !css.is_empty() {
                let _ = write!(out, "{selector}{{{css}}}");
            }
        }
    }
    out
}

impl Builder {
    fn full(&mut self) -> bool {
        self.invalid |= self.doc.markup.len() > 768 * 1024 || self.doc.images.len() > 128;
        self.invalid
    }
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
                    let css = declarations(val);
                    if !css.is_empty() {
                        let _ = write!(out, " style=\"{css}\"");
                    }
                }
                "alt" if tag.name.as_ref() == "img" => {
                    let _ = write!(out, " alt=\"{}\"", escape(val));
                }
                "colspan" | "rowspan" | "cellspacing" | "cellpadding" | "border" | "size"
                | "start" => {
                    if let Ok(n) = val.parse::<u16>() {
                        let _ = write!(out, " {name}=\"{}\"", n.min(64));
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
    pub fn end(&mut self, name: &str, hidden: bool) {
        if self.full() {
            return;
        }
        if name == "style"
            && let Some(css) = self.css.take()
        {
            let css = stylesheet(&css, true);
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
    pub fn image(&mut self, tag: &Tag, source: ImageSource, index: usize) {
        if self.full() || tag.name.as_ref() != "img" {
            return;
        }
        self.doc.markup.push_str("<img");
        self.doc.images.push((self.doc.markup.len(), source, index));
        self.attributes(tag);
        if attr(tag, "alt").is_none_or(str::is_empty) {
            self.doc.markup.push_str(" alt=\"图片未加载\"");
        }
        self.doc.markup.push('>');
    }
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
