//! 只把 Markdown 转成 Owl 已有的静态排版节点。禁止原始 HTML、文件路径和远程图片加载。
//! @author Andersen
use super::*;
#[cfg(test)]
use model::reading::Family;
use model::{markup::parse, reading::web_link};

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
