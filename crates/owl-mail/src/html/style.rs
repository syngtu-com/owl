//! 只将明确支持的属性转成有界数值或枚举。任何 CSS 都不会交给浏览器。
//! @author Andersen
use html5ever::tokenizer::Tag;
use owl_core::model::reading::{Align, Family, Font, Placement, Style, Width};

/// 提取指定名称的元素属性。
pub(super) fn attr<'a>(tag: &'a Tag, key: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|a| a.name.local.as_ref() == key)
        .map(|a| a.value.trim())
}
/// 解析支持的颜色表示。
fn color(value: &str) -> Option<u32> {
    if let Some(hex) = value
        .strip_prefix('#')
        .filter(|v| v.as_bytes().iter().all(u8::is_ascii_hexdigit))
    {
        return match hex.len() {
            3 => Some(
                hex.chars()
                    .fold(0, |v, c| (v << 8) + c.to_digit(16).unwrap() * 17),
            ),
            6 => u32::from_str_radix(hex, 16).ok(),
            _ => None,
        };
    }
    if let Some(rgb) = value.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let mut parts = rgb
            .split(',')
            .map(|n| n.trim().parse::<u8>().ok().map(u32::from));
        let v = parts.next()?? << 16 | parts.next()?? << 8 | parts.next()??;
        return parts.next().is_none().then_some(v);
    }
    Some(match value {
        "white" => 0xffffff,
        "black" => 0,
        "red" => 0xff0000,
        "blue" => 0x0000ff,
        "green" => 0x008000,
        "gray" | "grey" => 0x808080,
        "silver" => 0xc0c0c0,
        "navy" => 0x000080,
        "yellow" => 0xffff00,
        "teal" => 0x008080,
        "orange" => 0xffa500,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        _ => return None,
    })
}

/// 将受限长度转换为布局值。
fn length(s: &str, em: u8) -> Option<u16> {
    let (n, factor) = if let Some(n) = s.strip_suffix("pt") {
        (n, 4. / 3.)
    } else if let Some(n) = s.strip_suffix("rem") {
        (n, 16.)
    } else if let Some(n) = s.strip_suffix("em") {
        (n, em as f32)
    } else {
        (s.trim_end_matches("px"), 1.)
    };
    let n = n.parse::<f32>().ok()? * factor;
    (n.is_finite() && n >= 0.).then(|| n.round() as u16)
}
/// 区分固定宽度与百分比。
fn width(s: &str, em: u8) -> Option<Width> {
    if let Some(n) = s.strip_suffix('%') {
        let n = n.parse::<f32>().ok()?;
        n.is_finite()
            .then(|| Width::Percent(n.round().clamp(1., 100.) as u8))
    } else {
        Some(Width::Px(length(s, em)?.clamp(1, 1600)))
    }
}

/// 将网页字体归入可用字体类别。
fn family(s: &str) -> Option<Family> {
    s.split(',').find_map(|part| {
        Some(match part.trim().trim_matches(['\'', '"']) {
            "serif" | "times" | "times new roman" => Family::Serif,
            "monospace" | "menlo" | "consolas" | "courier new" | "courier" => Family::Mono,
            "arial" | "sans-serif" | "helvetica" | "helvetica neue" => Family::Sans,
            "verdana" => Family::Verdana,
            "georgia" => Family::Georgia,
            "tahoma" => Family::Tahoma,
            "微软雅黑" | "microsoft yahei" | "pingfang sc" | "黑体" => Family::CjkSans,
            "宋体" | "simsun" | "songti sc" => Family::CjkSerif,
            _ => return None,
        })
    })
}

/// 从父元素继承的显示上下文。
#[derive(Default)]
pub(super) struct Format {
    /// 行内文字的字形设置。
    pub font: Font,
    /// 当前元素的块级布局规则。
    pub style: Style,
    /// 是否隐藏整段内容。
    pub hidden: bool,
    /// 是否保留原始空白。
    pub pre: bool,
    /// 元素声明的高度。
    pub height: Option<u16>,
}
impl Format {
    /// 按继承规则创建子级样式。
    pub fn child<'a>(parent: &Self, tag: &'a Tag, rules: impl Iterator<Item = &'a str>) -> Self {
        let name = tag.name.as_ref();
        let mut f = Self {
            font: parent.font,
            style: Style {
                align: parent.style.align,
                line_height: parent.style.line_height,
                ..Default::default()
            },
            hidden: parent.hidden
                || attr(tag, "hidden").is_some()
                || matches!(
                    name,
                    "head"
                        | "style"
                        | "script"
                        | "scriptlet"
                        | "title"
                        | "template"
                        | "iframe"
                        | "object"
                        | "embed"
                        | "form"
                        | "textarea"
                        | "select"
                        | "button"
                        | "svg"
                        | "math"
                        | "audio"
                        | "video"
                        | "canvas"
                        | "noscript"
                ),
            pre: parent.pre,
            height: None,
        };
        match name {
            "strong" | "b" => f.font.bold = true,
            "th" => {
                f.font.bold = true;
                f.style.align = Align::Center
            }
            "i" | "em" => f.font.italic = true,
            "u" | "ins" => f.font.underline = true,
            "strike" | "s" | "del" => f.font.strike = true,
            "a" => {
                f.font.color = 0x2563c7;
                f.font.underline = true
            }
            "small" => f.font.size = 12,
            "mark" => f.font.background = Some(0xffec86),
            "pre" | "kbd" | "code" => {
                f.font.family = Some(Family::Mono);
                f.pre |= name == "pre"
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                f.font.bold = true;
                f.font.size = [30, 25, 21, 18, 16, 14][(name.as_bytes()[1] - b'1') as usize];
            }
            "center" => f.style.align = Align::Center,
            "font" => {
                if let Some(n) = attr(tag, "size").and_then(|s| s.parse::<usize>().ok()) {
                    f.font.size = [10, 12, 15, 18, 22, 28, 36][n.clamp(1, 7) - 1]
                }
            }
            _ => {}
        }
        for (attr_name, key) in [
            ("align", "text-align"),
            ("bgcolor", "background-color"),
            ("color", "color"),
            ("face", "font-family"),
            ("width", "width"),
            ("height", "height"),
            ("border", "border"),
            ("valign", "vertical-align"),
        ] {
            if let Some(v) = attr(tag, attr_name) {
                f.apply(key, &v.to_ascii_lowercase())
            }
        }
        if name == "table" && attr(tag, "align").is_some_and(|v| v.eq_ignore_ascii_case("center")) {
            f.style.layout_mut().centered = true;
            f.style.align = parent.style.align;
        }
        // 先按选择器优先级与源码顺序，最后应用行内声明。重要声明单独排序。
        let mut declarations = Vec::new();
        for css in rules.chain(attr(tag, "style")) {
            for part in css.split(';').take(96) {
                let Some((key, value)) = part.split_once(':') else {
                    continue;
                };
                if key.len() > 64 || value.len() > 512 {
                    continue;
                }
                if declarations.len() >= 256 {
                    f.hidden = true;
                    return f;
                }
                let (v, important) = match value.rsplit_once('!') {
                    Some((v, hint)) if hint.trim().eq_ignore_ascii_case("important") => (v, true),
                    _ => (value, false),
                };
                declarations.push((
                    important,
                    key.trim().to_ascii_lowercase(),
                    v.trim().to_ascii_lowercase(),
                ));
            }
        }
        // 相对字号相对于父级计算，em 间距和行高依赖最终字号。
        declarations.sort_by_key(|(important, key, _)| (key != "font-size", *important));
        for (_, key, value) in declarations {
            if matches!(value.as_str(), "inherit" | "unset") {
                match key.as_str() {
                    "font-size" => f.font.size = parent.font.size,
                    "font-family" => f.font.family = parent.font.family,
                    "font-weight" => f.font.bold = parent.font.bold,
                    "font-style" => f.font.italic = parent.font.italic,
                    "color" => f.font.color = parent.font.color,
                    "text-align" => f.style.align = parent.style.align,
                    "line-height" => f.style.line_height = parent.style.line_height,
                    _ => {}
                }
            } else if key == "font-size" {
                let n = value
                    .strip_suffix('%')
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|n| n.is_finite() && *n >= 0.)
                    .map(|n| (n * f32::from(parent.font.size) / 100.).round() as u16)
                    .or_else(|| length(&value, parent.font.size));
                if let Some(n) = n {
                    f.font.size = n.clamp(10, 42) as u8;
                }
            } else {
                f.apply(&key, &value)
            }
        }
        if matches!(
            name,
            "span" | "mark" | "font" | "b" | "strong" | "a" | "em" | "i"
        ) && f.style.background.is_some()
        {
            f.font.background = f.style.background;
        }
        f
    }
    /// 将允许的样式声明合并到当前层。
    fn apply(&mut self, key: &str, v: &str) {
        let len = |v: &str| length(v, self.font.size);
        let spacing = |v: &str| len(v).map(|n| n.min(40) as u8);
        let inset = |v: &str| {
            if let Some(p) = v.strip_suffix('%') {
                let n = p.parse::<f32>().ok()?;
                (n.is_finite() && n >= 0.).then_some((0, n.round().min(12.) as u8))
            } else {
                spacing(v).map(|px| (px, 0))
            }
        };
        let style = &mut self.style;
        match key {
            "display" if v == "none" => self.hidden = true,
            "display"
                if matches!(
                    v,
                    "inline-block" | "inline-flex" | "inline-table" | "flex" | "block"
                ) =>
            {
                let l = style.layout_mut();
                l.inline = v.starts_with("inline-") || l.float_right;
                l.horizontal = matches!(v, "flex" | "inline-flex");
                l.block = !l.inline;
            }
            "float" if matches!(v, "left" | "right") => {
                let l = style.layout_mut();
                l.inline = true;
                l.float_right = v == "right";
            }
            "flex-direction" => style.layout_mut().column = v.starts_with("column"),
            "justify-content" | "align-items" => {
                let p = match v {
                    "center" => Placement::Center,
                    "start" | "flex-start" => Placement::Start,
                    "end" | "flex-end" => Placement::End,
                    "space-between" => Placement::Between,
                    "space-around" => Placement::Around,
                    "space-evenly" => Placement::Evenly,
                    "stretch" => Placement::Stretch,
                    _ => return,
                };
                let l = style.layout_mut();
                if key == "align-items" {
                    l.items = Some(p);
                    l.middle = p == Placement::Center;
                } else {
                    l.justify = Some(p);
                }
            }
            "min-width" => style.layout_mut().min_width = width(v, self.font.size),
            "vertical-align" => style.layout_mut().middle = matches!(v, "center" | "middle"),
            "gap" | "column-gap" => {
                if let Some(n) = spacing(v.split_whitespace().next_back().unwrap_or("")) {
                    style.layout_mut().gap = n
                }
            }
            "max-width" => {
                if let Some(n) = width(v, self.font.size) {
                    style.layout_mut().max_width = Some(n)
                }
            }
            "min-height" => {
                if let Some(n) = len(v) {
                    style.layout_mut().min_height = n.min(320)
                }
            }
            "visibility" if matches!(v, "hidden" | "collapse") => self.hidden = true,
            "opacity" if v.parse::<f32>().is_ok_and(|x| x <= 0.) => self.hidden = true,
            "mso-hide" if v == "all" => self.hidden = true,
            "font-family" => {
                if let Some(f) = family(v) {
                    self.font.family = Some(f)
                }
            }
            "font-weight" => {
                self.font.bold = matches!(v, "bold" | "bolder" | "600" | "700" | "800" | "900")
            }
            "font-style" => self.font.italic = matches!(v, "italic" | "oblique"),
            "white-space" => self.pre = matches!(v, "pre" | "pre-wrap"),
            "text-decoration" => {
                self.font.underline = v.contains("underline");
                self.font.strike = v.contains("line-through")
            }
            "text-align" => {
                style.align = match v {
                    "center" => Align::Center,
                    "right" | "end" => Align::Right,
                    _ => Align::Left,
                }
            }
            "color" => {
                if let Some(c) = color(v) {
                    self.font.color = c
                }
            }
            "background" | "background-color" => {
                if let Some(c) = color(v) {
                    style.background = Some(c)
                }
            }
            "width" => style.width = width(v, self.font.size),
            "height" => {
                self.height = len(v);
                if let Some(h) = self.height {
                    style.layout_mut().min_height = h.min(320);
                }
            }
            "line-height" => {
                if let Some(n) = v
                    .parse::<f32>()
                    .ok()
                    .map(|n| (n * self.font.size as f32) as u16)
                    .or_else(|| {
                        v.strip_suffix('%')?
                            .parse::<f32>()
                            .ok()
                            .map(|n| (n * self.font.size as f32 / 100.).round() as u16)
                    })
                    .or_else(|| len(v))
                {
                    style.line_height = n.clamp(12, 80) as u8
                }
            }
            "border-radius" => style.radius = spacing(v).unwrap_or_default(),
            "border" | "border-color" if !matches!(v, "0" | "none" | "0px") => {
                style.border = Some(v.split_whitespace().find_map(color).unwrap_or(0xd3d8df))
            }
            "border-top" | "border-bottom" | "border-left" | "border-right" => {
                let index = match key {
                    "border-top" => 0,
                    "border-right" => 1,
                    "border-bottom" => 2,
                    _ => 3,
                };
                style.layout_mut().edges[index] = if v
                    .split_whitespace()
                    .any(|s| matches!(s, "0" | "0px" | "none" | "transparent"))
                {
                    None
                } else {
                    Some(v.split_whitespace().find_map(color).unwrap_or(0xd3d8df))
                };
            }
            "margin" | "padding" => {
                let margin = key == "margin";
                let auto = margin
                    && (v == "auto" || v.split_ascii_whitespace().nth(1) == Some("auto"))
                    && v.split_ascii_whitespace()
                        .nth(3)
                        .is_none_or(|n| n == "auto");
                let p = v
                    .split_whitespace()
                    .take(4)
                    .map(|v| {
                        if !margin {
                            inset(v)
                        } else if v == "auto" {
                            Some((0, 0))
                        } else {
                            len(v).map(|px| (px.min(80) as u8, 0))
                        }
                    })
                    .collect::<Option<Vec<_>>>();
                let Some(p) = p else {
                    return;
                };
                let sides = match p.as_slice() {
                    [a] => [*a; 4],
                    [a, b] => [*a, *b, *a, *b],
                    [a, b, c] => [*a, *b, *c, *b],
                    [a, b, c, d] => [*a, *b, *c, *d],
                    _ => return,
                };
                if margin {
                    let l = style.layout_mut();
                    l.margin = sides.map(|v| v.0);
                    l.centered = auto;
                    l.flush = true;
                } else {
                    style.padding = sides.map(|v| v.0);
                    let percent = sides.map(|v| v.1);
                    if percent != [0; 4] || style.layout.is_some() || style.padding == [0; 4] {
                        let l = style.layout_mut();
                        l.padding_percent = percent;
                        l.flush = true;
                    }
                }
            }
            "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
                let index = match key {
                    "margin-top" => 0,
                    "margin-right" => 1,
                    "margin-bottom" => 2,
                    _ => 3,
                };
                if let Some(n) = len(v) {
                    style.layout_mut().margin[index] = n.min(80) as u8;
                }
            }
            _ => {
                if let Some(i) = [
                    "padding-top",
                    "padding-right",
                    "padding-bottom",
                    "padding-left",
                ]
                .iter()
                .position(|k| *k == key)
                    && let Some((n, percent)) = inset(v)
                {
                    style.padding[i] = n;
                    if percent > 0 || style.layout.is_some() {
                        style.layout_mut().padding_percent[i] = percent;
                    }
                }
            }
        }
    }
}
