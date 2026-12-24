//! 基于与安全检测相同的分词结果构建静态排版，不保留原始标签。
//! @author Andersen
use super::css::{self, Element, Rule};
use super::style::{Format, attr};
use crate::remote::Sources;
use html5ever::tokenizer::Tag;
use owl_core::model::reading::ImageSource;
use owl_core::model::reading::{Block, Body, Node, Run, Width};

/// 正在解析且尚未闭合的布局层。
#[derive(Default)]
struct Frame {
    /// 当前元素的匹配信息。
    element: Element,
    /// 关联链接的稳定序号。
    anchor: Option<u8>,
    /// 用于闭合匹配的标签名。
    name: String,
    /// 继承后的文字与块样式。
    format: Format,
    /// 所属的块结构。
    block: Option<Block>,
    /// 已完成的子节点。
    children: Vec<Node>,
    /// 列表项序号。
    number: usize,
    /// 表格单元格的内容间距。
    cell_padding: Option<u8>,
}

/// 将解析事件转换为原生节点。
#[derive(Default)]
pub(super) struct Builder {
    /// 已完成的顶层内容。
    root: Vec<Node>,
    /// 正在处理的嵌套元素栈。
    stack: Vec<Frame>,
    /// 当前文档可用的样式规则。
    rules: Vec<Rule>,
    /// 排版参照宽度，单位为像素。
    pub(super) width: Option<u16>,
    /// 待解析的样式文字。
    css: String,
    /// 已处理的内容规模。
    count: usize,
    /// 是否已超过解析边界。
    failed: bool,
    /// 是否存在可供展示的内容。
    has_content: bool,
}

/// 根据标签选择布局结构。
fn block(tag: &Tag) -> Option<Block> {
    Some(match tag.name.as_ref() {
        "body" | "article" | "main" | "div" | "section" | "header" | "footer" | "address"
        | "center" | "figure" | "aside" => Block::Section,
        "pre" | "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "caption" | "figcaption" => {
            Block::Paragraph
        }
        "blockquote" => Block::Quote,
        "ul" | "ol" => Block::List,
        "table" => Block::Table,
        "tr" => Block::Row,
        "td" | "th" => Block::Cell(
            attr(tag, "colspan")
                .and_then(|n| n.parse::<u8>().ok())
                .unwrap_or(1)
                .clamp(1, 32),
        ),
        _ => return None,
    })
}

impl Builder {
    /// 判断当前分支是否应跳过。
    pub fn hidden(&self) -> bool {
        self.failed || self.stack.last().is_some_and(|f| f.format.hidden)
    }
    /// 定位接收下一节点的子列表。
    fn children(&mut self) -> &mut Vec<Node> {
        self.stack
            .iter_mut()
            .rev()
            .find(|f| f.block.is_some())
            .map_or(&mut self.root, |f| &mut f.children)
    }
    /// 收起当前层并并入父节点。
    fn pop(&mut self) {
        let Some(f) = self.stack.pop() else { return };
        if f.name == "style" {
            css::extend(&mut self.rules, &self.css, self.width);
            self.css.clear();
        }
        if !f.format.hidden
            && let Some(k) = f.block
            && (!f.children.is_empty() || matches!(k, Block::Cell(_)))
        {
            self.children()
                .push(Node::Group(k, f.format.style, f.children));
        }
    }
    /// 处理显式闭合标记。
    pub fn end(&mut self, name: &str) {
        if let Some(i) = self.stack.iter().rposition(|f| f.name == name) {
            while self.stack.len() > i {
                self.pop()
            }
        }
    }
    /// 自动闭合不允许彼此嵌套的同级元素。
    fn close_peer(&mut self, peers: &[&str], parents: &[&str]) {
        if let Some(i) = self
            .stack
            .iter()
            .rposition(|f| peers.contains(&f.name.as_str()) || parents.contains(&f.name.as_str()))
            && peers.contains(&self.stack[i].name.as_str())
        {
            while self.stack.len() > i {
                self.pop()
            }
        }
    }
    /// 取得当前继承的文本样式。
    fn format(&self, parent: &Format, tag: &Tag, element: &Element) -> Format {
        let parents: Vec<_> = self.stack.iter().map(|f| &f.element).collect();
        Format::child(
            parent,
            tag,
            self.rules
                .iter()
                .filter(|r| r.matches(&parents, element))
                .map(Rule::declarations),
        )
    }
    /// 按标签及属性开始新的结构层。
    pub fn open(&mut self, tag: &Tag) -> bool {
        let name = tag.name.as_ref();
        if self.failed || self.count >= 2400 || self.stack.len() >= 24 {
            self.failed = true;
            return true;
        }
        self.count += 1;
        match name {
            "tr" => self.close_peer(&["tr"], &["table"]),
            "th" | "td" => self.close_peer(&["th", "td"], &["tr", "table"]),
            "li" => self.close_peer(&["li"], &["ul", "ol"]),
            "p" => self.close_peer(&["p"], &["td", "th", "table"]),
            "body" => self.end("head"),
            _ => {}
        }
        let parent = self.stack.last().map(|f| &f.format);
        let flex_child = parent
            .and_then(|p| p.style.layout.as_deref())
            .is_some_and(|l| l.horizontal);
        let element = Element::new(tag);
        let mut format = self.format(parent.unwrap_or(&Format::default()), tag, &element);
        if matches!(name, "th" | "td")
            && let Some(table) = self.stack.iter().rev().find(|f| f.name == "table")
        {
            if let Some(n) = attr(tag, "rowspan")
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|n| *n > 1)
            {
                format.style.layout_mut().row_span = Some(n.min(64) as u8);
            }
            if format.style.padding == [0; 4]
                && !format.style.layout.as_ref().is_some_and(|l| l.flush)
                && let Some(pad) = table.cell_padding
            {
                format.style.padding = [pad; 4];
                if pad == 0 {
                    format.style.layout_mut().flush = true;
                }
            }
            if format.style.border.is_none() {
                format.style.border = table.format.style.border
            }
        }
        let hidden = format.hidden
            || (matches!(format.style.width, Some(Width::Px(0 | 1)))
                && matches!(format.height, Some(0 | 1)));
        if !hidden {
            if name == "br" {
                self.text("\n", true)
            }
            if name == "hr" {
                self.children().push(Node::Divider)
            }
        }
        let void = matches!(
            name,
            "br" | "hr"
                | "base"
                | "col"
                | "link"
                | "meta"
                | "wbr"
                | "area"
                | "source"
                | "track"
                | "param"
                | "embed"
                | "input"
                | "img"
                | "image"
        );
        if !void {
            let kind = block(tag).or_else(|| {
                (matches!(name, "span" | "a" | "nav")
                    && (flex_child
                        || format
                            .style
                            .layout
                            .as_ref()
                            .is_some_and(|l| l.inline || l.horizontal || l.block)))
                .then_some(Block::Section)
            });
            self.stack.push(Frame {
                element,
                name: name.to_owned(),
                format,
                block: kind,
                cell_padding: attr(tag, "cellpadding")
                    .and_then(|p| p.parse::<u8>().ok())
                    .map(|n| n.min(40)),
                ..Default::default()
            });
            if name == "li" && !hidden {
                let prefix = if let Some(f) = self
                    .stack
                    .iter_mut()
                    .rev()
                    .find(|f| matches!(f.name.as_str(), "ol" | "ul"))
                    && f.name == "ol"
                {
                    f.number += 1;
                    format!("{}. ", f.number)
                } else {
                    "• ".into()
                };
                self.text(&prefix, true);
            }
        }
        hidden
    }

    /// 关联已核验的链接槽位。
    pub fn set_anchor(&mut self, index: u8) {
        if let Some(frame) = self.stack.last_mut().filter(|f| f.name == "a") {
            frame.anchor = Some(index);
        }
    }

    /// 合并相邻的可见文字。
    pub fn text(&mut self, s: &str, force: bool) {
        let top = self.stack.last();
        if top.is_some_and(|f| f.name == "style") && self.css.len() + s.len() <= 32768 {
            self.css.push_str(s);
        }
        if self.hidden() {
            return;
        }
        let font = top.map(|f| f.format.font).unwrap_or_default();
        let pre = force || top.is_some_and(|f| f.format.pre);
        let mut value = String::new();
        if pre {
            value.push_str(s)
        } else {
            let mut space = match self.children().last() {
                Some(Node::Line(runs)) => runs.last().is_none_or(|r| r.text.ends_with([' ', '\n'])),
                _ => true,
            };
            for ch in s.chars() {
                if ch.is_ascii_whitespace() {
                    if !space {
                        value.push(' ')
                    }
                    space = true;
                } else {
                    value.push(ch);
                    space = false
                }
            }
        }
        if value.is_empty() {
            return;
        }
        self.has_content |= !value.trim().is_empty();
        let anchor = self
            .stack
            .iter()
            .rev()
            .find(|f| f.name == "a")
            .and_then(|f| f.anchor);
        let children = self.children();
        if let Some(Node::Line(runs)) = children.last_mut() {
            if let Some(last) = runs.last_mut()
                && last.font == font
                && last.anchor == anchor
            {
                last.text.push_str(&value)
            } else {
                runs.push(Run {
                    anchor,
                    font,
                    text: value,
                    href: None,
                })
            }
        } else {
            children.push(Node::Line(vec![Run {
                anchor,
                font,
                text: value,
                href: None,
            }]))
        }
    }
    /// 将图片占位写入阅读布局。
    pub fn picture(&mut self, source: ImageSource, mark: usize, tag: &Tag) {
        if self.hidden() {
            return;
        }
        let fmt = self.format(&Format::default(), tag, &Element::new(tag));
        let alt = attr(tag, "alt").unwrap_or("").chars().take(128).collect();
        self.children().push(Node::Image {
            source,
            index: mark,
            width: match (
                fmt.style.width,
                fmt.style.layout.as_deref().and_then(|l| l.max_width),
            ) {
                (Some(Width::Px(a)), Some(Width::Px(b))) => Some(Width::Px(a.min(b))),
                (Some(Width::Percent(100)) | None, Some(Width::Px(max))) => Some(Width::Px(max)),
                (w, _) => w,
            },
            height: fmt.height,
            alt,
        });
    }
    /// 完成当前内容片段的整理。
    pub fn finish_part(&mut self) {
        while !self.stack.is_empty() {
            self.pop()
        }
        self.rules.clear();
    }
    /// 恢复可复用的已解析内容。
    pub(super) fn cached(mut self) -> Option<Vec<Node>> {
        self.finish_part();
        (!self.failed && !self.root.is_empty()).then_some(self.root)
    }
    /// 校验并收回最终正文节点。
    pub fn finish(mut self, src: &Sources, html: bool) -> Body {
        if !html {
            return Body::Plain;
        }
        if self.failed {
            return Body::Fallback;
        }
        /// 地址去重、追踪升级后再分配域名内序号。仅留下经校验的普通图。
        fn resolve(nodes: &mut Vec<Node>, src: &Sources, found: &mut bool) {
            nodes.retain_mut(|node| match node {
                Node::Image {
                    source: ImageSource::Embedded,
                    ..
                } => {
                    *found = true;
                    true
                }
                Node::Image {
                    source: ImageSource::Remote(host),
                    index,
                    ..
                } => {
                    let Some((h, i)) = src.picture(*index) else {
                        return false;
                    };
                    *host = h.into();
                    *index = i;
                    *found = true;
                    true
                }
                Node::Group(_, _, children) => {
                    resolve(children, src, found);
                    true
                }
                _ => true,
            })
        }
        resolve(&mut self.root, src, &mut self.has_content);
        if self.has_content {
            Body::Html(self.root)
        } else {
            Body::Fallback
        }
    }
}
