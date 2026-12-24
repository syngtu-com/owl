//! 原生写信文档。文本使用 UTF-8 偏移，图片、表格和链接各占一个对象字符。
//! 仅在对象表有对应条目时还原对象，纯文本粘贴不能伪造图片或超链接。
//! @author Andersen
use super::*;
use model::reading::{Align, Block, Body, Font, ImageSource, Node, Run, Style, Width};
use std::{collections::BTreeMap, ops::Range};
mod input;
pub(super) mod md;
mod paper;
pub(super) mod typeset;
pub(super) use paper::TextBlock;

/// 正文编辑器内的浮动面板。
pub(super) enum Panel {
    /// 修改链接名称和目标。
    Link(Field, Field),
    /// 编辑表格单元格。
    Table(Vec<Vec<Field>>),
    /// 管理签名或模板。
    Library(bool, Field, Option<i64>),
}

/// 当前段落的列表风格。
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) enum List {
    /// 不附加列表标记。
    #[default]
    None,
    /// 使用项目符号。
    Bullet,
    /// 自动连续编号。
    Number,
}
/// 单段文字的格式属性。
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Para {
    /// 段落整体对齐方式。
    pub align: Align,
    /// 当前列表编号模式。
    pub list: List,
}

/// 可供撤销与恢复的完整编辑内容。
#[derive(Clone, Default)]
pub(super) struct Document {
    /// 是否按标记源码编辑。
    pub markdown: bool,
    /// 使用字节偏移索引的正文缓冲区。
    pub text: String,
    /// 占位位置对应的内嵌节点。
    pub objects: BTreeMap<usize, Node>,
    /// 各文字区间的字体样式。
    spans: Vec<(Range<usize>, Font)>,
    /// 按正文行号关联的段落属性。
    paras: Vec<Para>,
    /// 选区固定端的字节位置。
    pub anchor: usize,
    /// 当前插入点的字节位置。
    pub cursor: usize,
    /// 后续输入字符采用的格式。
    pub typing: Font,
}

/// 富文本编辑的视图和交互状态。
pub(super) struct Rich {
    /// 正文编辑焦点。
    pub focus: FocusHandle,
    /// 当前可编辑的内容快照。
    pub doc: Document,
    /// 预览模式下用于排版的静态节点。
    pub preview: Option<Vec<Node>>,
    /// 窄窗口下的预览选择。
    pub narrow_preview: bool,
    /// 是否明确随信附带标记源码。
    pub attach_source: bool,
    /// 切换编辑模式前保留的文档。
    alternate: Option<Document>,
    /// 当前打开的编辑面板。
    pub panel: Option<Panel>,
    /// 正在编辑的对象位置。
    pub editing: Option<usize>,
    /// 单独维护的原信引用结构。
    pub quote: Option<Node>,
    /// 正文引用的内嵌文件。
    pub images: Vec<File>,
    /// 已解析可供绘制的图片。
    pub pictures: Vec<(usize, Arc<Image>)>,
    /// 当前图片缩放的起始指针与尺寸。
    pub resize: Option<(usize, Pixels, f32, f32)>,
    /// 正文滚动位置。
    pub scroll: ScrollHandle,
    /// 是否需要让插入点保持可见。
    pub follow: std::cell::Cell<bool>,
    /// 可插入的签名与模板目录。
    pub library: Vec<crate::store::stationery::Entry>,
    /// 文字与对象的最近排版位置。
    pub layout: paper::Geometry,
    /// 是否正在拖动选择文字。
    pub selecting: bool,
    /// 输入法正在组合的字节区间。
    pub marked: Option<Range<usize>>,
    /// 可回退的历史快照。
    undo: Vec<Document>,
    /// 撤销后仍可重做的快照。
    redo: Vec<Document>,
}

/// 创建只含普通文字的正文行。
pub(super) fn line(text: String) -> Node {
    Node::Line(vec![Run {
        anchor: None,
        text,
        font: Font::default(),
        href: None,
    }])
}

/// 从单元格文字构造表格节点。
pub(super) fn table(rows: Vec<Vec<String>>) -> Node {
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let cells = row
                .into_iter()
                .map(|value| {
                    Node::Group(
                        Block::Cell(1),
                        Style {
                            background: (i == 0).then_some(0xeff2f6),
                            border: Some(0xd1d6df),
                            padding: [7; 4],
                            ..Default::default()
                        },
                        vec![line(value)],
                    )
                })
                .collect();
            Node::Group(Block::Row, Style::default(), cells)
        })
        .collect();
    let mut node = Node::Group(
        Block::Table,
        Style {
            width: Some(Width::Percent(100)),
            ..Default::default()
        },
        rows,
    );
    typeset::arrange(std::slice::from_mut(&mut node));
    node
}

/// 提取可用于纯文本邮件的内容。
fn plain(nodes: &[Node]) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            Node::Line(runs) => {
                for r in runs {
                    out.push_str(&r.text);
                    if let Some(url) = &r.href
                        && url != &r.text
                    {
                        out.push_str(&format!(" <{url}>"));
                    }
                }
            }
            Node::Group(kind, _, children) => {
                if !out.is_empty() && !out.ends_with('\n') && !matches!(kind, Block::Cell(_)) {
                    out.push('\n');
                }
                if let Block::ListItem(n) = kind {
                    if *n == 0 {
                        out.push_str("• ");
                    } else {
                        out.push_str(&format!("{n}. "));
                    }
                }
                if *kind == Block::Quote {
                    out.push('\n');
                }
                out.push_str(&plain(children));
                if matches!(kind, Block::Cell(_)) {
                    out.push('\t');
                } else {
                    out.push('\n');
                }
            }
            Node::Divider => out.push_str("\n--------\n"),
            Node::Image { alt, .. } => out.push_str(&format!("[图片：{alt}]")),
        }
    }
    out
}

/// 正文内图片与普通附件分开管理。只收集仍被引用的文件，重排附件后重新计算 CID 序号。
fn collect(nodes: &mut [Node], src: &[File], dest: &mut Vec<File>) {
    for n in nodes {
        match n {
            Node::Group(_, _, children) => collect(children, src, dest),
            Node::Image {
                index,
                source: ImageSource::Embedded,
                ..
            } => {
                if let Some(file) = src.get(*index) {
                    *index = dest
                        .iter()
                        .position(|f| f.id == file.id)
                        .unwrap_or_else(|| {
                            dest.push(file.clone());
                            dest.len() - 1
                        });
                } else {
                    *n = line("[图片缺失]".into());
                }
            }
            _ => (),
        }
    }
}

/// 替换文字后调整受影响的样式范围。
fn shift(spans: &mut Vec<(Range<usize>, Font)>, old: Range<usize>, end: usize, font: Font) {
    let mut updated: Vec<(Range<usize>, Font)> = Vec::new();
    let mut push = |r: Range<usize>, f: Font| {
        if r.is_empty() || f == Font::default() {
            return;
        }
        if let Some((last, prev)) = updated.last_mut()
            && *prev == f
            && last.end == r.start
        {
            last.end = r.end;
        } else {
            updated.push((r, f));
        }
    };
    for (r, f) in spans.iter() {
        push(r.start..r.end.min(old.start), *f);
    }
    push(old.start..end, font);
    for (r, f) in spans.iter().filter(|(r, _)| r.end > old.end) {
        push(
            r.start.max(old.end) - old.end + end..r.end - old.end + end,
            *f,
        );
    }
    *spans = updated;
}

/// 用于内嵌对象定位的替代字符。
const OBJECT: char = '\u{fffc}';
impl Document {
    /// 按正序返回当前字节选区。
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    /// 查找字节位置对应的段落。
    pub fn row(&self, pos: usize) -> usize {
        self.text[..pos].matches('\n').count()
    }
    /// 返回指定行的段落属性。
    pub fn para(&self, i: usize) -> Para {
        self.paras.get(i).copied().unwrap_or_default()
    }
    /// 计算当前选择涉及的连续行范围。
    pub fn rows(&self) -> std::ops::RangeInclusive<usize> {
        let r = self.selection();
        let last = if !r.is_empty() && self.text[..r.end].ends_with('\n') {
            r.end - 1
        } else {
            r.end
        };
        self.row(r.start)..=self.row(last)
    }
    /// 移动插入点或扩展已有选区。
    pub fn select(&mut self, pos: usize, extend: bool) {
        if !self.text.is_char_boundary(pos) {
            return;
        }
        if !extend {
            self.anchor = pos;
        }
        self.cursor = pos;
        self.typing = self.at(if self.text[..pos].ends_with('\n') {
            pos
        } else {
            pos.saturating_sub(1)
        });
    }
    /// 解析插入位置附近的字体样式。
    pub fn at(&self, offset: usize) -> Font {
        self.spans
            .iter()
            .find(|(range, _)| range.contains(&offset))
            .map(|(_, f)| *f)
            .unwrap_or_default()
    }
    /// 替换文字并同步对象、样式和行号。
    pub(super) fn replace(&mut self, r: Range<usize>, value: &str) {
        let start = r.start;
        let end = start + value.len();
        let row = self.row(start);
        let last = self.row(r.end);
        let para = self.para(row);
        if self.paras.is_empty() {
            self.paras.push(para);
        }
        self.paras.splice(
            row + 1..last + 1,
            std::iter::repeat_n(para, value.matches('\n').count()),
        );
        shift(&mut self.spans, r.clone(), end, self.typing);
        let after = self.objects.split_off(&r.end);
        self.objects.split_off(&start);
        self.objects
            .extend(after.into_iter().map(|(i, n)| (end + (i - r.end), n)));
        self.text.replace_range(r, value);
        self.anchor = end;
        self.cursor = end;
    }
    /// 在指定选区放置内嵌节点。
    fn object(&mut self, r: Range<usize>, node: Node) {
        let start = r.start;
        self.replace(r, "\u{fffc}");
        self.objects.insert(start, node);
    }
    /// 把排版节点追加到编辑文档。
    fn append(&mut self, nodes: &[Node]) {
        for n in nodes {
            match n {
                Node::Line(runs) => {
                    for r in runs {
                        if r.href.is_some() {
                            self.object(self.selection(), Node::Line(vec![r.clone()]));
                        } else {
                            self.typing = r.font;
                            self.replace(self.selection(), &r.text);
                        }
                    }
                }
                _ => {
                    self.typing = Font::default();
                    self.object(self.selection(), n.clone());
                }
            }
        }
    }
    /// 将已保存节点还原为可编辑内容。
    fn from_nodes(nodes: &[Node]) -> Self {
        let mut doc = Self {
            paras: vec![Para::default()],
            ..Default::default()
        };
        for (i, n) in nodes.iter().enumerate() {
            if let Node::Group(block @ (Block::Paragraph | Block::ListItem(_)), style, children) = n
            {
                if i > 0 {
                    doc.replace(doc.selection(), "\n");
                }
                *doc.paras.last_mut().unwrap() = Para {
                    align: style.align,
                    list: match block {
                        Block::ListItem(0) => List::Bullet,
                        Block::ListItem(_) => List::Number,
                        _ => List::None,
                    },
                };
                doc.append(children);
            } else {
                doc.append(std::slice::from_ref(n));
            }
        }
        for node in doc.objects.values_mut() {
            typeset::arrange(std::slice::from_mut(node));
        }
        doc.select(0, false);
        doc
    }
    /// 截取选区覆盖的样式分段。
    pub fn styles(&self, r: Range<usize>) -> Vec<(Range<usize>, Font)> {
        let mut result = vec![];
        let mut start = r.start;
        for (s, f) in &self.spans {
            if s.end <= start {
                continue;
            }
            if s.start >= r.end {
                break;
            }
            if start < s.start {
                result.push((start..s.start, Font::default()));
            }
            let end = s.end.min(r.end);
            result.push((start.max(s.start)..end, *f));
            start = end;
        }
        if start < r.end {
            result.push((start..r.end, Font::default()));
        }
        result
    }
    /// 将连续文字转换为带格式的片段。
    fn runs(&self, r: Range<usize>, out: &mut Vec<Run>) {
        for (range, font) in self.styles(r) {
            out.push(Run {
                anchor: None,
                text: self.text[range].into(),
                font,
                href: None,
            });
        }
    }
    /// 按选区生成段落与对象节点。
    pub fn nodes(&self, selection: Range<usize>) -> Vec<Node> {
        let mut nodes = vec![];
        let mut start = selection.start;
        let first = self.row(start);
        let mut count = 0;
        for (i, part) in self.text[selection].split('\n').enumerate() {
            let end = start + part.len();
            let para = self.para(first + i);
            if para.list != List::Number {
                count = 0;
            }
            let block = match para.list {
                List::None => Block::Paragraph,
                List::Bullet => Block::ListItem(0),
                List::Number => {
                    count += 1;
                    Block::ListItem(count)
                }
            };
            let mut children = vec![];
            let mut runs = vec![];
            for (&pos, n) in self.objects.range(start..end) {
                self.runs(start..pos, &mut runs);
                if let Node::Line(link) = n {
                    runs.extend(link.clone());
                } else {
                    if !runs.is_empty() {
                        children.push(Node::Line(std::mem::take(&mut runs)));
                    }
                    children.push(n.clone());
                }
                start = pos + OBJECT.len_utf8();
            }
            self.runs(start..end, &mut runs);
            if !runs.is_empty() {
                children.push(Node::Line(runs));
            }
            nodes.push(Node::Group(
                block,
                Style {
                    align: para.align,
                    ..Style::default()
                },
                children,
            ));
            start = end + 1;
        }
        nodes
    }
    /// 应用当前排版约定后导出选区。
    pub fn formatted(&self, selection: Range<usize>) -> Vec<Node> {
        let mut nodes = self.output(selection);
        typeset::body(&mut nodes);
        nodes
    }
    /// 提取可复制的选中文字。
    pub fn selected_text(&self) -> String {
        let range = self.selection();
        if self.objects.range(range.clone()).next().is_none() {
            return self.text[range].to_string();
        }
        plain(&self.nodes(range)).trim_end_matches('\n').into()
    }
    /// 插入另一文档并修正对象偏移。
    fn splice(&mut self, at: usize, other: Self) {
        let row = self.row(at);
        let mut value = other.text;
        let leading = at > 0 && !self.text[..at].ends_with('\n');
        let trailing = at < self.text.len() && !self.text[at..].starts_with('\n');
        if leading {
            value.insert(0, '\n');
        }
        if trailing {
            value.push('\n');
        }
        let offset = at + usize::from(leading);
        self.typing = Font::default();
        self.replace(at..at, &value);
        for (i, p) in other.paras.into_iter().enumerate() {
            self.paras[row + usize::from(leading) + i] = p;
        }
        self.objects
            .extend(other.objects.into_iter().map(|(i, n)| (i + offset, n)));
        for (r, f) in other.spans {
            shift(
                &mut self.spans,
                r.start + offset..r.end + offset,
                r.end + offset,
                f,
            );
        }
    }
}

impl Rich {
    /// 从草稿恢复正文与独立引用。
    pub fn open(mail: &mut Mail, _w: &mut Window, cx: &mut Context<Owl>) -> Self {
        let mut images = vec![];
        let mut quote = None;
        let source = mail.markdown.take();
        let mut attach_source = false;
        let doc = if let Some(Body::Html(original)) = mail.reading.as_deref() {
            let mut nodes = original.clone();
            collect(&mut nodes, &mail.files, &mut images);
            if matches!(nodes.last(), Some(Node::Group(Block::Quote, _, _))) {
                quote = nodes.pop();
            }
            if let Some(md) = source {
                let mut raw = md.source.clone();
                collect(&mut raw, &mail.files, &mut images);
                if let Some(id) = &md.attachment_id {
                    mail.files.retain(|f| &f.id != id);
                    attach_source = true;
                }
                Document {
                    markdown: true,
                    ..Document::from_nodes(&raw)
                }
            } else {
                Document::from_nodes(&nodes)
            }
        } else {
            Document::from_nodes(&[line(mail.body.clone())])
        };
        mail.files.retain(|f| !images.iter().any(|i| i.id == f.id));
        let pictures = images
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                f.bytes.as_ref().map(|b| {
                    (
                        i,
                        Arc::new(Image::from_bytes(ImageFormat::Png, (**b).clone())),
                    )
                })
            })
            .collect();
        Self {
            focus: cx.focus_handle(),
            doc,
            preview: None,
            narrow_preview: false,
            attach_source,
            alternate: None,
            panel: None,
            editing: None,
            quote,
            images,
            pictures,
            resize: None,
            scroll: ScrollHandle::new(),
            follow: std::cell::Cell::new(false),
            library: vec![],
            layout: Default::default(),
            selecting: false,
            marked: None,
            undo: vec![],
            redo: vec![],
        }
    }
    /// 在修改前保留可撤销状态。
    pub fn checkpoint(&mut self) {
        self.alternate = None;
        self.preview = None;
        self.redo.clear();
        self.undo.push(self.doc.clone());
        while self.undo.len() > 80
            || (self.undo.len() > 1
                && self.undo.iter().map(|d| d.text.len()).sum::<usize>() > 4 * 1024 * 1024)
        {
            self.undo.remove(0);
        }
    }
    /// 在撤销与重做之间转移文档快照。
    pub fn history(&mut self, redo: bool) {
        let (source, target) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(old) = source.pop() {
            self.alternate = None;
            self.preview = None;
            target.push(std::mem::replace(&mut self.doc, old));
            self.marked = None;
            self.follow.set(true);
        }
    }
    /// 将字体变化应用到选择或后续输入。
    pub fn format(&mut self, change: impl Fn(&mut Font), w: &mut Window, cx: &mut Context<Owl>) {
        self.checkpoint();
        self.apply_format(self.doc.selection(), change);
        self.focus.focus(w, cx);
        cx.notify();
    }
    /// 仅调整给定字节区间的样式。
    fn apply_format(&mut self, r: Range<usize>, change: impl Fn(&mut Font)) {
        if r.is_empty() {
            change(&mut self.doc.typing);
        } else {
            for (part, mut font) in self.doc.styles(r.clone()) {
                change(&mut font);
                let end = part.end;
                shift(&mut self.doc.spans, part, end, font);
            }
            for (_, node) in self.doc.objects.range_mut(r) {
                if let Node::Line(runs) = node {
                    for run in runs {
                        change(&mut run.font);
                    }
                }
            }
        }
    }
    /// 按标题级别调整所选段落。
    pub fn heading(&mut self, size: u8, w: &mut Window, cx: &mut Context<Owl>) {
        let range = self.doc.selection();
        self.checkpoint();
        let start = self.doc.text[..range.start]
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let end = if !range.is_empty() && self.doc.text[..range.end].ends_with('\n') {
            range.end - 1
        } else {
            self.doc.text[range.end..]
                .find('\n')
                .map_or(self.doc.text.len(), |i| i + range.end)
        };
        let set = |font: &mut Font| {
            font.size = size;
            font.bold = size > 15;
        };
        self.apply_format(start..end, set);
        set(&mut self.doc.typing);
        self.focus.focus(w, cx);
        cx.notify();
    }
    /// 统一修改选中各行的对齐或列表属性。
    pub fn paragraph(&mut self, align: Option<Align>, list: Option<List>) {
        self.checkpoint();
        let rows = self.doc.rows();
        let clear = list == Some(self.doc.para(*rows.start()).list);
        for i in rows {
            if let Some(a) = align {
                self.doc.paras[i].align = a;
            }
            if let Some(l) = list {
                self.doc.paras[i].list = if clear { List::None } else { l };
            }
        }
    }
    /// 在光标处加入指定结构节点。
    pub fn insert(&mut self, n: Node, w: &mut Window, cx: &mut Context<Owl>) {
        self.checkpoint();
        let range = self
            .editing
            .take()
            .filter(|p| self.doc.objects.contains_key(p))
            .map(|p| p..p + OBJECT.len_utf8())
            .unwrap_or_else(|| self.doc.selection());
        let block = !matches!(n, Node::Line(_));
        self.doc.object(range, n);
        if block && self.doc.cursor == self.doc.text.len() {
            self.doc.replace(self.doc.selection(), "\n");
        }
        self.panel = None;
        self.follow.set(true);
        self.focus.focus(w, cx);
        cx.notify()
    }
    /// 将图片文件与占位节点同时加入正文。
    pub fn image(&mut self, file: File, w: &mut Window, cx: &mut Context<Owl>) {
        let index = self.images.len();
        let alt = file.name.clone();
        if let Some(b) = &file.bytes {
            self.pictures.push((
                index,
                Arc::new(Image::from_bytes(ImageFormat::Png, (**b).clone())),
            ));
        }
        self.images.push(file);
        self.insert(
            Node::Image {
                index,
                alt,
                width: None,
                height: None,
                source: ImageSource::Embedded,
            },
            w,
            cx,
        )
    }
    /// 把仍在正文中使用的资源写回草稿。
    pub fn write(&self, m: &mut Mail, _cx: &App) {
        let mut nodes = if self.doc.text.is_empty() {
            vec![]
        } else {
            self.doc.formatted(0..self.doc.text.len())
        };
        nodes.extend(self.quote.clone());
        collect(&mut nodes, &self.images, &mut m.files);
        m.body = plain(&nodes);
        if m.body.ends_with('\n') {
            m.body.pop();
        }
        m.markdown = self.doc.markdown.then(|| {
            let mut source = self.doc.nodes(0..self.doc.text.len());
            collect(&mut source, &self.images, &mut m.files);
            let attachment_id = self.attach_source.then(|| {
                let file = File::new("message.md", self.doc.source_file().into_bytes());
                let id = file.id.clone();
                m.files.push(file);
                id
            });
            Arc::new(model::reading::MarkdownDraft {
                source,
                attachment_id,
            })
        });
        m.web = None;
        m.reading = (!nodes.is_empty() || self.doc.markdown).then(|| Arc::new(Body::Html(nodes)));
    }
}
impl Rich {
    /// 提取可供模板和签名重复使用的内容。
    pub fn reusable(&self, subject: String) -> crate::store::stationery::Content {
        let mut range = self.doc.selection();
        if range.is_empty() {
            range = 0..self.doc.text.len();
        }
        let mut nodes = self.doc.formatted(range);
        let mut files = vec![];
        collect(&mut nodes, &self.images, &mut files);
        crate::store::stationery::Content {
            subject,
            nodes,
            files,
        }
    }
    /// 将已保存的素材插入当前编辑区。
    pub fn apply_content(
        &mut self,
        mut content: crate::store::stationery::Content,
        signature: bool,
    ) {
        let offset = self.images.len();
        collect(&mut content.nodes, &content.files, &mut self.images);
        for (i, file) in self.images.iter().enumerate().skip(offset) {
            if let Some(b) = &file.bytes {
                self.pictures.push((
                    i,
                    Arc::new(Image::from_bytes(ImageFormat::Png, (**b).clone())),
                ));
            }
        }
        self.checkpoint();
        let at = if signature {
            self.doc.text.len()
        } else {
            self.doc.selection().start
        };
        let fragment = if self.doc.markdown {
            Document::as_source(&content.nodes)
        } else {
            Document::from_nodes(&content.nodes)
        };
        self.doc.splice(at, fragment);
        self.follow.set(true);
        self.panel = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, File, Font, ImageSource, Node, Run, Style, collect, plain, shift, table};
    /// 构造绑定指定文件序号的图片。
    fn pic(index: usize) -> Node {
        Node::Image {
            source: ImageSource::Embedded,
            index,
            width: None,
            height: None,
            alt: "封面".into(),
        }
    }
    /// 测试多字节编辑对样式区间的拆分与合并。
    #[test]
    fn utf8_edits_split_and_rejoin_styled_ranges() {
        let f = Font {
            bold: true,
            ..Font::default()
        };
        let mut spans = vec![(0..6, f)];
        shift(&mut spans, 3..3, 7, Font::default());
        assert_eq!(spans, vec![(0..3, f), (7..10, f)]);
        shift(&mut spans, 3..7, 3, Font::default());
        assert_eq!(spans, vec![(0..6, f)]);
        shift(&mut spans, 0..6, 0, Font::default());
        assert!(spans.is_empty());
    }
    /// 删除正文对象后不能残留对应附件。
    #[test]
    fn deleted_objects_never_turn_into_attachments() {
        let images = [
            File::new("a", vec![1]),
            File::new("removed", vec![2]),
            File::new("b", vec![3]),
        ];
        let mut nodes = vec![
            pic(2),
            Node::Group(Block::Quote, Style::default(), vec![pic(2), pic(0)]),
        ];
        let mut out = vec![File::new("ordinary", vec![4])];
        collect(&mut nodes, &images, &mut out);
        assert_eq!(
            out.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["ordinary", "b", "a"]
        );
        assert!(matches!(nodes[0], Node::Image { index: 1, .. }));
        assert!(
            matches!(&nodes[1],Node::Group(_,_,v) if matches!(v[..],[Node::Image{index:1,..},Node::Image{index:2,..}]))
        );
        nodes.clear();
        let mut removed = vec![];
        collect(&mut nodes, &images, &mut removed);
        assert!(removed.is_empty());
    }
    /// 纯文本副本保留链接、表格字段与图片说明。
    #[test]
    fn text_alternative_keeps_links_fields_and_image_description() {
        let s = plain(&[
            Node::Line(vec![Run {
                anchor: None,
                text: "详情".into(),
                href: Some("https://example.com/".into()),
                font: Font::default(),
            }]),
            table(vec![vec!["上午".into(), "影展".into()]]),
            pic(0),
        ]);
        assert!(s.contains("详情 <https://example.com/>"));
        assert!(s.contains("上午\t影展"));
        assert!(s.contains("[图片：封面]"));
    }

    /// 重开草稿保留段落和对象布局。
    #[test]
    fn paragraphs_and_objects_reopen_without_losing_layout() {
        use super::{Align, Document, List, line};
        let mut doc = Document::from_nodes(&[line("标题\n行一\n行二\n行三".into())]);
        doc.paras[0].align = Align::Center;
        doc.paras[1].list = List::Number;
        doc.paras[2].list = List::Number;
        doc.paras[3].list = List::Bullet;
        let p = "标题".len();
        doc.object(p..p, pic(0));
        doc.object(0..0, table(vec![vec!["列".into()]]));
        let nodes = doc.nodes(0..doc.text.len());
        let reopened = Document::from_nodes(&nodes);
        assert_eq!(reopened.text, doc.text);
        assert_eq!(reopened.objects.len(), 2);
        assert_eq!(reopened.para(0).align, Align::Center);
        assert_eq!(reopened.para(3).list, List::Bullet);
        assert!(plain(&nodes).contains("1. 行一\n2. 行二\n• 行三"));
        assert_eq!(
            plain(&reopened.nodes(0..reopened.text.len())),
            plain(&nodes)
        );
    }
    /// 替换多字节文字后校正对象序号与段落数量。
    #[test]
    fn replacing_unicode_range_reindexes_objects_and_absorbs_only_deleted_rows() {
        use super::{Align, Document, OBJECT, line};
        let mut d = Document::from_nodes(&[line("你好\n世界".into())]);
        d.paras[1].align = Align::Right;
        d.object(0..0, pic(0));
        d.object(d.text.len()..d.text.len(), pic(1));
        d.replace(0..OBJECT.len_utf8(), "🦉");
        assert_eq!(d.objects.len(), 1);
        assert!(d.objects.contains_key(&(d.text.len() - OBJECT.len_utf8())));
        d.replace(0..0, "前言\n");
        assert_eq!(d.para(2).align, Align::Right);
        d.replace(0.."前言\n".len(), "");
        assert_eq!(d.para(1).align, Align::Right);
        d.replace(0..d.text.len(), "\u{fffc}");
        assert!(d.objects.is_empty());
        assert_eq!(d.paras.len(), 1);
    }
    /// 插入模板不改变相邻文字和图片顺序。
    #[test]
    fn inserting_template_preserves_adjacent_text_and_image_order() {
        use super::{Document, line};
        let mut original = Document::from_nodes(&[line("原文结尾".into()), pic(0)]);
        let template = Document::from_nodes(&[line("正文".into()), pic(1), line("\n提示".into())]);
        original.splice("原文".len(), template);
        assert_eq!(original.text, "原文\n正文\u{fffc}\n提示\n结尾\u{fffc}");
        let mut it = original.objects.values();
        assert!(matches!(it.next(), Some(Node::Image { index: 1, .. })));
        assert!(matches!(it.next(), Some(Node::Image { index: 0, .. })));
        assert_eq!(original.paras.len(), 4);
    }
}
