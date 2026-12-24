//! 只把 Markdown 转成 Owl 已有的静态排版节点。禁止原始 HTML、文件路径和远程图片加载。
//! @author Andersen
use super::*;
use markdown::{ParseOptions, mdast::Node as M, to_mdast};
use model::reading::{Family, web_link};

/// 为代码片段选择固定宽度的显示格式。
fn code(mut font: Font) -> Font {
    font.family = Some(Family::Mono);
    font.background = Some(0xeff3fa);
    font.color = 0x37568c;
    font
}

/// 创建具有独立格式的行内文字。
fn run(text: impl Into<String>, font: Font, href: Option<String>) -> Run {
    Run {
        anchor: None,
        text: text.into(),
        font,
        href,
    }
}

/// 从标记文本生成受限的邮件节点。
struct Renderer<'a> {
    /// 原始可编辑文本。
    source: &'a str,
    /// 文档内可引用的链接定义。
    definitions: HashMap<&'a str, &'a str>,
}

impl Renderer<'_> {
    /// 将不解析的内容保留为普通文本。
    fn literal(&self, n: &M) -> &str {
        n.position()
            .and_then(|p| self.source.get(p.start.offset..p.end.offset))
            .unwrap_or("")
    }

    /// 转换强调、链接等行内结构。
    fn inline(&self, nodes: &[M], font: Font, runs: &mut Vec<Run>) {
        for n in nodes {
            let mut f = font;
            match n {
                M::Strong(_) | M::Emphasis(_) | M::Delete(_) => {
                    match n {
                        M::Strong(_) => f.bold = true,
                        M::Emphasis(_) => f.italic = true,
                        _ => f.strike = true,
                    }
                    self.inline(n.children().unwrap(), f, runs);
                }
                M::InlineCode(c) => runs.push(run(&c.value, code(f), None)),
                M::Break(_) => runs.push(run("\n", f, None)),
                M::Text(t) => runs.push(run(&t.value, f, None)),
                M::Link(_) | M::LinkReference(_) => {
                    let dest = match n {
                        M::Link(link) => Some(link.url.as_str()),
                        M::LinkReference(link) => {
                            self.definitions.get(link.identifier.as_str()).copied()
                        }
                        _ => None,
                    };
                    if let Some(url) = dest.and_then(web_link) {
                        f.color = 0x1565c0;
                        f.underline = true;
                        let text = n.to_string();
                        runs.push(run(
                            if text.is_empty() { url.clone() } else { text },
                            f,
                            Some(url),
                        ));
                    } else {
                        runs.push(run(self.literal(n), f, None));
                    }
                }
                M::Image(_) | M::ImageReference(_) => {
                    let alt = match n {
                        M::Image(i) => &i.alt,
                        M::ImageReference(i) => &i.alt,
                        _ => unreachable!(),
                    };
                    runs.push(run(format!("[外部图片未嵌入：{alt}]"), f, None));
                }
                _ => runs.push(run(self.literal(n), f, None)),
            }
        }
    }

    /// 按块转换标题、列表、代码与表格。
    fn blocks(&self, nodes: &[M]) -> Vec<Node> {
        let mut out = vec![];
        for n in nodes {
            let mut f = Font::default();
            let children = n.children().map_or(&[][..], Vec::as_slice);
            let mut style = Style::default();
            let block = match n {
                M::Paragraph(_) | M::Heading(_) => {
                    if let M::Heading(h) = n {
                        f.size = [28, 24, 21, 18, 16, 15][usize::from(h.depth) - 1];
                        f.bold = true;
                        style.padding = [6, 0, 4, 0];
                    }
                    let mut runs = vec![];
                    self.inline(children, f, &mut runs);
                    Node::Group(Block::Paragraph, style, vec![Node::Line(runs)])
                }
                M::Blockquote(_) => {
                    // 最外层 Quote 专用于回复的原信引用。
                    style.border = Some(0xd9e0e8);
                    style.padding = [6, 10, 6, 10];
                    Node::Group(
                        Block::Section,
                        Style::default(),
                        vec![Node::Group(Block::Quote, style, self.blocks(children))],
                    )
                }
                M::Code(c) => {
                    style.background = Some(0xeff2f6);
                    style.padding = [9; 4];
                    Node::Group(
                        Block::Section,
                        style,
                        vec![Node::Line(vec![run(&c.value, code(f), None)])],
                    )
                }
                M::List(l) => {
                    let mut items = vec![];
                    for (i, item) in children.iter().enumerate() {
                        let M::ListItem(item) = item else { continue };
                        let mut body = self.blocks(&item.children);
                        if let Some(Node::Group(Block::Paragraph, _, _)) = body.first()
                            && let Node::Group(_, _, first) = body.remove(0)
                        {
                            body.splice(0..0, first);
                        }
                        if let Some(checked) = item.checked {
                            let mark = run(
                                if checked { "☑ " } else { "☐ " },
                                Font {
                                    color: if checked { 0x217957 } else { 0x64748b },
                                    size: 16,
                                    ..f
                                },
                                None,
                            );
                            if let Some(Node::Line(runs)) = body.first_mut() {
                                runs.insert(0, mark);
                            } else {
                                body.insert(0, Node::Line(vec![mark]));
                            }
                        }
                        let number = if l.ordered {
                            l.start.unwrap_or(1).max(1).saturating_add(i as u32)
                        } else {
                            0
                        };
                        let block = if item.checked.is_some() {
                            Block::Paragraph
                        } else {
                            Block::ListItem(number)
                        };
                        items.push(Node::Group(block, Style::default(), body));
                    }
                    // 不把相邻的独立列表拼成连续编号。
                    Node::Group(Block::Section, style, items)
                }
                M::Table(t) => {
                    let mut rows = vec![];
                    for (i, row) in children.iter().enumerate() {
                        let mut cells = vec![];
                        for (j, cell) in row.children().into_iter().flatten().enumerate() {
                            let mut runs = vec![];
                            f.bold = i == 0;
                            self.inline(cell.children().map_or(&[], Vec::as_slice), f, &mut runs);
                            let align = match t.align.get(j) {
                                Some(markdown::mdast::AlignKind::Center) => Align::Center,
                                Some(markdown::mdast::AlignKind::Right) => Align::Right,
                                _ => Align::Left,
                            };
                            cells.push(Node::Group(
                                Block::Cell(1),
                                Style {
                                    background: (i == 0).then_some(0xeff2f6),
                                    border: Some(0xd1d6df),
                                    padding: [7; 4],
                                    align,
                                    ..Default::default()
                                },
                                vec![Node::Line(runs)],
                            ));
                        }
                        rows.push(Node::Group(Block::Row, Style::default(), cells));
                    }
                    style.width = Some(Width::Percent(100));
                    Node::Group(Block::Table, style, rows)
                }
                M::Definition(_) => continue,
                M::ThematicBreak(_) => Node::Divider,
                _ => Node::Group(Block::Paragraph, style, vec![line(self.literal(n).into())]),
            };
            out.push(block);
        }
        out
    }
}

/// 写信与助手共用输入限制，助手不再构造用于发信的排版树。
pub(in crate::ui) fn checked<T>(text: &str, render: impl FnOnce(&[M], Vec<&M>) -> T) -> Option<T> {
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

/// 解析标记文本并应用安全约束。
fn parse(text: &str) -> Vec<Node> {
    if text.trim().is_empty() {
        return vec![];
    }
    checked(text, |children, nodes| {
        let mut render = Renderer {
            source: text,
            definitions: HashMap::new(),
        };
        for node in nodes.into_iter().rev() {
            if let M::Definition(d) = node {
                render.definitions.entry(&d.identifier).or_insert(&d.url);
            }
        }
        render.blocks(children)
    })
    .filter(|out| !out.is_empty())
    .unwrap_or_else(|| {
        vec![Node::Group(
            Block::Paragraph,
            Style::default(),
            vec![line(text.into())],
        )]
    })
}

/// 富文本转源码时只改写能准确表达的格式，其余内容保留为原生对象。
fn source_line(n: &Node) -> Option<String> {
    let Node::Group(kind @ (Block::Paragraph | Block::ListItem(_)), style, children) = n else {
        return None;
    };
    if style.align != Align::Left {
        return None;
    }
    let mut out = match kind {
        Block::ListItem(0) => "- ".into(),
        Block::ListItem(k) => format!("{k}. "),
        _ => String::new(),
    };
    for child in children {
        let Node::Line(runs) = child else { return None };
        for r in runs {
            let f = r.font;
            if let Some(href) = &r.href {
                if f.color != 0x1565c0
                    || !f.underline
                    || f.bold
                    || f.italic
                    || f.strike
                    || f.size != 15
                    || f.family.is_some()
                    || f.background.is_some()
                    || r.text.contains(['[', ']', '\\'])
                {
                    return None;
                }
                out.push_str(&format!("[{}](<{}>)", r.text, web_link(href)?));
                continue;
            }
            let clean = Font {
                bold: f.bold,
                italic: f.italic,
                strike: f.strike,
                ..Default::default()
            };
            if f != clean {
                if let Some(index) = [28, 24, 21, 18, 16].iter().position(|size| *size == f.size)
                    && f == (Font {
                        size: f.size,
                        bold: true,
                        ..Default::default()
                    })
                    && runs.len() == 1
                    && children.len() == 1
                    && *kind == Block::Paragraph
                {
                    out.push_str(&"#".repeat(index + 1));
                    out.push(' ');
                    out.push_str(&r.text);
                    continue;
                }
                return None;
            }
            let marker = match (f.bold, f.italic) {
                (true, true) => "***",
                (true, false) => "**",
                (false, true) => "*",
                _ => "",
            };
            if f != Font::default() && (r.text.trim() != r.text || r.text.contains(['*', '~'])) {
                return None;
            }
            let strike = if f.strike { "~~" } else { "" };
            out.push_str(&format!("{strike}{marker}{}{marker}{strike}", r.text));
        }
    }
    Some(out)
}

impl Document {
    /// 生成用于预览或投递的正文节点。
    pub fn output(&self, range: Range<usize>) -> Vec<Node> {
        if !self.markdown {
            return self.nodes(range);
        }
        let mut start = range.start;
        let end = range.end;
        let mut out = vec![];
        for (&pos, object) in self.objects.range(range) {
            out.extend(parse(&self.text[start..pos]));
            out.push(object.clone());
            start = pos + OBJECT.len_utf8();
        }
        out.extend(parse(&self.text[start..end]));
        out
    }

    /// 图片和无法无损表达的富文本段落保留为原生对象，不写出伪造的本机路径。
    pub(super) fn as_source(nodes: &[Node]) -> Self {
        let mut d = Self {
            markdown: true,
            ..Default::default()
        };
        for (i, n) in nodes.iter().enumerate() {
            if i > 0 {
                d.replace(d.selection(), "\n");
            }
            if let Some(value) = source_line(n) {
                d.replace(d.selection(), &value);
                continue;
            }
            let object = match n {
                Node::Group(Block::Paragraph, s, c)
                    if s.align == Align::Left
                        && matches!(
                            c.as_slice(),
                            [Node::Image { .. }
                                | Node::Group(Block::Table | Block::Section, _, _)
                                | Node::Divider]
                        ) =>
                {
                    &c[0]
                }
                _ => n,
            };
            d.object(d.selection(), object.clone());
        }
        d.select(0, false);
        d
    }

    /// 按当前选区插入常用语法。
    pub fn snippet(&mut self, before: &str, example: &str, after: &str, block: bool) {
        let sel = self.selection();
        let text = if sel.is_empty() {
            example
        } else {
            &self.text[sel.clone()]
        };
        let prefix = if block && sel.start > 0 && !self.text[..sel.start].ends_with('\n') {
            "\n"
        } else {
            ""
        };
        let suffix =
            if block && sel.end < self.text.len() && !self.text[sel.end..].starts_with('\n') {
                "\n"
            } else {
                ""
            };
        if text.contains('\n') && matches!(before, "- " | "1. " | "> " | "- [ ] ") {
            let mut value = String::from(prefix);
            for (i, part) in text.split_inclusive('\n').enumerate() {
                if before == "1. " {
                    value.push_str(&format!("{}. ", i + 1))
                } else {
                    value.push_str(before)
                }
                value.push_str(part);
            }
            value.push_str(suffix);
            self.replace(sel, &value);
            return;
        }
        let value = format!("{prefix}{before}{text}{after}{suffix}");
        let a = sel.start + prefix.len() + before.len();
        let b = a + text.len();
        self.replace(sel, &value);
        self.anchor = a;
        self.cursor = b;
    }
}

impl Document {
    /// 用户明确选择时生成源码附件。
    pub(super) fn source_file(&self) -> String {
        let mut text = String::new();
        let mut start = 0;
        for (&pos, n) in &self.objects {
            text.push_str(&self.text[start..pos]);
            text.push_str(plain(std::slice::from_ref(n)).trim_end());
            start = pos + OBJECT.len_utf8();
        }
        text.push_str(&self.text[start..]);
        text
    }

    /// 转换为另一种编辑模式下的文档。
    fn converted(&self) -> Self {
        if !self.markdown {
            return Self::as_source(&self.nodes(0..self.text.len()));
        }
        let mut nodes = vec![];
        for node in self.formatted(0..self.text.len()) {
            match node {
                Node::Group(Block::Paragraph | Block::ListItem(_),_,_) => nodes.push(node),
                Node::Group(Block::Section,_,items)
                    if items.iter().enumerate().all(|(i,item)| matches!(item,Node::Group(Block::ListItem(n),_,lines)
                        if (*n==0 || *n as usize==i+1) && lines.iter().all(|l|matches!(l,Node::Line(_))))) => nodes.extend(items),
                obj=>nodes.push(Node::Group(Block::Paragraph,Style::default(),vec![obj])),
            }
        }
        Self::from_nodes(&nodes)
    }
}

impl Rich {
    /// 统计需要在切换时保持的图片引用。
    pub fn image_count(&self, m: &Mail, ordinary: usize) -> usize {
        m.files
            .len()
            .saturating_sub(ordinary + usize::from(self.doc.markdown && self.attach_source))
    }
    /// 在标记文本和富文本之间切换。
    pub fn switch_markdown(&mut self) {
        let target = self
            .alternate
            .take()
            .unwrap_or_else(|| self.doc.converted());
        self.checkpoint();
        self.alternate = self.undo.last().cloned();
        self.doc = target;
        self.marked = None;
        self.selecting = false;
        self.resize = None;
        self.layout.clear();
        self.follow.set(true);
    }
    /// 插入语法模板并更新选择范围。
    pub fn insert_snippet(&mut self, before: &str, example: &str, after: &str, block: bool) {
        if self
            .doc
            .objects
            .range(self.doc.selection())
            .next()
            .is_some()
        {
            return;
        }
        self.checkpoint();
        self.doc.snippet(before, example, after, block);
        self.follow.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Align, Block, Document, Family, File, Font, ImageSource, Node, Width, collect, parse, plain,
    };

    /// 取出仍可编辑的标记原文。
    fn source(value: &str) -> Document {
        let mut doc = Document {
            markdown: true,
            ..Default::default()
        };
        doc.replace(0..0, value);
        doc
    }

    /// 两种模式使用一致的表格样式与代码显示。
    #[test]
    fn rich_and_markdown_use_the_same_table_style_and_readable_code() {
        let doc = source(
            "| 项目 | 状态 |\n| --- | --- |\n| 展览 | 已确认 |\n\n> 说明\n\n```\nlet a = 1;\n```",
        );
        let md = doc.formatted(0..doc.text.len());
        let rich = doc.converted();
        let formatted = rich.formatted(0..rich.text.len());
        for nodes in [&md, &formatted] {
            let Node::Group(Block::Paragraph, outer, table) = &nodes[0] else {
                panic!()
            };
            assert_eq!(outer.padding, [4, 0, 10, 0]);
            let Node::Group(Block::Table, s, rows) = &table[0] else {
                panic!()
            };
            assert!(s.radius > 0);
            let Node::Group(Block::Row, _, cells) = &rows[0] else {
                panic!()
            };
            assert!(
                matches!(&cells[0],Node::Group(Block::Cell(_),st,_) if st.border.is_none() && st.background.is_some())
            );
        }
        let Node::Group(Block::Section, _, quote) = &md[1] else {
            panic!()
        };
        assert!(matches!(&quote[0],Node::Group(Block::Quote,st,_) if st.left_accent.is_some()));
        let Node::Group(Block::Section, s, code) = &md[2] else {
            panic!()
        };
        assert!(s.background.unwrap() < 0x404040);
        assert!(matches!(&code[0],Node::Line(runs) if runs[0].font.color>0xcccccc));
    }

    /// 验证转换后只包含受支持的邮件结构。
    #[test]
    fn markdown_to_safe_mail_layout() {
        let nodes = parse(
            "# 标题\n\n**粗体** *斜体* ~~删除~~ `code` [网站](https://example.com)\n\n- [x] 完成\n- [ ] 下一步\n\n1. 甲\n2. 乙\n\n|名称|状态|\n|---|---:|\n|甲|确认|\n\n> 引用\n\n```rust\nlet a = 1;\n```\n\n---",
        );
        let text = plain(&nodes);
        for literal in [
            "标题",
            "网站 <https://example.com/>",
            "☑ 完成",
            "☐ 下一步",
            "1. 甲",
            "2. 乙",
            "甲\t确认",
            "引用",
            "let a = 1;",
        ] {
            assert!(text.contains(literal), "{literal} missing from {text}");
        }
        let Node::Group(Block::Paragraph, _, p) = &nodes[0] else {
            panic!()
        };
        assert!(matches!(&p[0],Node::Line(runs) if runs[0].font.size==28 && runs[0].font.bold));
        let Node::Group(Block::Paragraph, _, p) = &nodes[1] else {
            panic!()
        };
        let Node::Line(runs) = &p[0] else { panic!() };
        assert!(runs.iter().any(|r| r.font.italic));
        assert!(runs.iter().any(|r| r.font.bold));
        assert!(runs.iter().any(|r| r.font.strike));
        assert!(runs.iter().any(|r| r.font.family == Some(Family::Mono)));
        assert!(matches!(nodes.last(), Some(Node::Divider)));
    }
    /// 外部媒体与非网页链接保持不可执行。
    #[test]
    fn markdown_external_media_and_non_web_links_are_inert() {
        let result = parse(
            "[文件](file:///tmp/a) ![封面](https://example.test/track) [跳转](javascript:alert)\n\n<img src='https://example.test/raw'>",
        );
        for node in &result {
            let Node::Group(Block::Paragraph, _, nodes) = node else {
                panic!()
            };
            for child in nodes {
                assert!(matches!(child,Node::Line(runs) if runs.iter().all(|r| r.href.is_none())));
            }
        }
        let text = plain(&result);
        assert!(text.contains("外部图片未嵌入"));
        assert!(!text.contains("/track"));
        assert!(text.contains("<img"));
    }

    /// 保存草稿后保留源码、图片与引文。
    #[test]
    fn markdown_source_survives_draft_save_with_images_and_quotes() {
        let raw = "# 标题 🦉\n\n**正文**  \n\n";
        let mut doc = source(raw);
        doc.object(
            doc.selection(),
            Node::Image {
                source: ImageSource::Embedded,
                index: 1,
                width: Some(Width::Px(220)),
                height: None,
                alt: "山脊".into(),
            },
        );
        doc.replace(doc.selection(), "\n\n> 保留引用\n");
        let mut stored = doc.nodes(0..doc.text.len());
        let mut files = vec![];
        collect(
            &mut stored,
            &[File::new("a", vec![]), File::new("b", vec![])],
            &mut files,
        );
        assert_eq!(files.len(), 1);
        let restored = Document {
            markdown: true,
            ..Document::from_nodes(&stored)
        };
        assert_eq!(doc.text, restored.text);
        assert_eq!(
            restored.source_file(),
            format!("{raw}[图片：山脊]\n\n> 保留引用\n")
        );
        let out = restored.output(0..restored.text.len());
        assert!(matches!(
            out.last(),
            Some(Node::Group(Block::Section, _, _))
        ));
        assert!(
            out.iter()
                .any(|n| matches!(n, Node::Image { index: 0, .. }))
        );
    }

    /// 多字节选区插入语法后光标位置正确。
    #[test]
    fn markdown_snippets_preserve_multibyte_selection_and_caret() {
        let mut d = source("周五🦉");
        d.anchor = 0;
        d.snippet("**", "示例", "**", false);
        assert_eq!(d.text, "**周五🦉**");
        assert_eq!(d.selected_text(), "周五🦉");
        d.select(d.text.len(), false);
        d.snippet("## ", "标题", "", true);
        assert_eq!(d.text, "**周五🦉**\n## 标题");
        assert_eq!(d.selected_text(), "标题");
    }

    /// 切换模式保留可编辑标题与普通列表。
    #[test]
    fn markdown_switch_preserves_editable_headings_and_simple_lists() {
        let md = source("# 标题\n\n**注意**\n\n1. 春\n2. 夏");
        let doc = md.converted();
        assert_eq!(doc.text, "标题\n注意\n春\n夏");
        let again = doc.converted();
        assert_eq!(again.text, "# 标题\n**注意**\n1. 春\n2. 夏");
        let mut lines = source("周一\n周二");
        lines.anchor = 0;
        lines.snippet("1. ", "", "", true);
        assert_eq!(lines.text, "1. 周一\n2. 周二");
    }

    /// 自定义富文本段落不因切换模式丢失。
    #[test]
    fn markdown_does_not_drop_custom_rich_paragraphs() {
        let mut doc = source("排版");
        doc.markdown = false;
        doc.paras[0].align = Align::Center;
        doc.spans.push((
            0..doc.text.len(),
            Font {
                color: 0x123456,
                ..Default::default()
            },
        ));
        let md = doc.converted();
        let rich = md.converted();
        assert_eq!(rich.text, doc.text);
        assert_eq!(rich.at(0).color, 0x123456);
        assert_eq!(rich.para(0).align, Align::Center);
    }
}
