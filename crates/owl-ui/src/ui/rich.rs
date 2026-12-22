//! 写信只编辑排版树。普通文本的格式随 UTF-8 编辑移动，图片、表格和链接使用
//! 输入控件的原子对象，粘贴同名文本不会获得对象身份。
use super::*;
use gpui_kit::component::input::{InlineToken, InputContent, InputEditsEvent};
use model::reading::{Block, Body, Font, ImageSource, Node, Run, Style, Width};
use std::ops::Range;

pub(super) enum Panel {
    Link(Field, Field),
    Table(Vec<Vec<Field>>),
}
pub(super) struct Rich {
    pub body: Entity<TextareaState>,
    pub panel: Option<Panel>,
    pub editing: Option<String>,
    pub objects: HashMap<String, Node>,
    pub quote: Option<Node>,
    pub images: Vec<File>,
    pub pictures: Vec<(usize, Arc<Image>)>,
    pub preview: bool,
    pub typing: Font,
    text: String,
    spans: Vec<(Range<usize>, Font)>,
}

pub(super) fn line(text: String) -> Node {
    Node::Line(vec![Run {
        text,
        font: Font::default(),
        href: None,
    }])
}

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
    Node::Group(
        Block::Table,
        Style {
            width: Some(Width::Percent(100)),
            ..Default::default()
        },
        rows,
    )
}

fn token(id: String, node: &Node) -> InlineToken {
    let label = match node {
        Node::Image { .. } => "▧ 图片".to_string(),
        Node::Line(runs) => format!(
            "↗ {}",
            runs[0]
                .text
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
                .take(24)
                .collect::<String>()
        ),
        _ => "▦ 表格".to_string(),
    };
    InlineToken::new(id, format!("【{label}】")).with_label(label)
}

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

// 正文内图片与普通附件分开管理。只收集仍被引用的文件，重排附件后重新计算 CID 序号。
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

impl Rich {
    pub fn open(mail: &mut Mail, w: &mut Window, cx: &mut Context<Owl>) -> Self {
        let mut text = String::new();
        let mut objects = HashMap::new();
        let mut images = vec![];
        let mut quote = None;
        let mut tokens = vec![];
        let mut spans = vec![];
        if let Some(Body::Html(original)) = mail.reading.as_deref() {
            let mut nodes = original.clone();
            collect(&mut nodes, &mail.files, &mut images);
            mail.files.retain(|f| !images.iter().any(|i| i.id == f.id));
            let mut push_object = |text: &mut String, n: Node| {
                let id = uuid::Uuid::new_v4().to_string();
                let t = token(id.clone(), &n);
                let start = text.len();
                text.push_str(t.text());
                tokens.push((start..text.len(), t));
                objects.insert(id, n);
            };
            for n in nodes {
                match n {
                    Node::Line(runs) => {
                        for r in runs {
                            if r.href.is_some() {
                                push_object(&mut text, Node::Line(vec![r]));
                                continue;
                            }
                            let start = text.len();
                            text.push_str(&r.text);
                            if r.font != Font::default() {
                                spans.push((start..text.len(), r.font));
                            }
                        }
                    }
                    Node::Group(Block::Quote, _, _) => quote = Some(n),
                    _ => push_object(&mut text, n),
                }
            }
        } else {
            text.clone_from(&mail.body);
        }
        let mut content = InputContent::new(text.clone());
        for (range, t) in tokens {
            if let Ok(next) = content.clone().with_token(range, t) {
                content = next;
            }
        }
        let body = cx.new(|cx| {
            let mut s = TextareaState::new(w, cx).placeholder("撰写邮件…");
            s.set_value(content, w, cx);
            s.set_selected_range(0..0, cx);
            s
        });
        cx.subscribe(&body, |this, body, ev: &InputEditsEvent, cx| {
            if let Some(e) = &mut this.editor
                && e.rich.body == body
            {
                for (edit, after) in ev.edits() {
                    let r = &mut e.rich;
                    let new = after.to_string();
                    let mut old = edit.start_byte..edit.old_end_byte;
                    let mut end = edit.new_end_byte;
                    // 输入法提交时控件可能报告全文替换，保留未改动的前后文。
                    if old == (0..r.text.len()) && end == new.len() {
                        let prefix = r
                            .text
                            .chars()
                            .zip(new.chars())
                            .take_while(|(a, b)| a == b)
                            .map(|(c, _)| c.len_utf8())
                            .sum::<usize>();
                        let suffix = r.text[prefix..]
                            .chars()
                            .rev()
                            .zip(new[prefix..].chars().rev())
                            .take_while(|(a, b)| a == b)
                            .map(|(c, _)| c.len_utf8())
                            .sum::<usize>();
                        old = prefix..old.end - suffix;
                        end -= suffix;
                    }
                    shift(&mut r.spans, old, end, r.typing);
                    r.text = new;
                }
                cx.notify()
            }
        })
        .detach();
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
            body,
            panel: None,
            editing: None,
            objects,
            quote,
            images,
            pictures,
            text,
            spans,
            typing: Font::default(),
            preview: true,
        }
    }

    pub fn format(&mut self, change: impl Fn(&mut Font), w: &mut Window, cx: &mut Context<Owl>) {
        let selected = self.body.read(cx).selected_range();
        if selected.is_empty() {
            change(&mut self.typing);
        } else {
            // 颜色、字号等独立修改，跨越多个字形的选择保留每段原先的其他属性。
            let mut cuts = vec![selected.start, selected.end];
            for (r, _) in &self.spans {
                cuts.extend(
                    [r.start, r.end]
                        .into_iter()
                        .filter(|pos| selected.contains(pos)),
                );
            }
            cuts.sort_unstable();
            cuts.dedup();
            for pair in cuts.windows(2) {
                let mut font = self.at(pair[0]);
                change(&mut font);
                shift(&mut self.spans, pair[0]..pair[1], pair[1], font);
            }
        }
        self.body.update(cx, |s, cx| s.focus(w, cx));
        cx.notify();
    }
    pub fn at(&self, offset: usize) -> Font {
        self.spans
            .iter()
            .find(|(range, _)| range.contains(&offset))
            .map(|(_, f)| *f)
            .unwrap_or_default()
    }
    pub fn insert(&mut self, n: Node, w: &mut Window, cx: &mut Context<Owl>) {
        let id = self
            .editing
            .take()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let t = token(id.clone(), &n);
        let result = self.body.update(cx, |s, cx| {
            let range = s
                .tokens()
                .iter()
                .find(|t| t.token().id() == &id)
                .map(|t| t.range())
                .unwrap_or_else(|| s.selected_range());
            let result = s.replace_range_with_token(range, t, w, cx);
            s.focus(w, cx);
            result
        });
        if result.is_ok() {
            self.objects.insert(id, n);
            self.panel = None;
        }
        cx.notify()
    }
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
        );
    }
    fn runs(&self, s: &str, range: Range<usize>) -> Vec<Run> {
        let mut runs = vec![];
        let mut add = |r: Range<usize>, font| {
            if let Some(part) = s.get(r)
                && !part.is_empty()
            {
                runs.push(Run {
                    text: part.into(),
                    font,
                    href: None,
                });
            }
        };
        let mut start = range.start;
        for (r, f) in &self.spans {
            if r.end <= start
                || r.start >= range.end
                || !s.is_char_boundary(r.start)
                || !s.is_char_boundary(r.end)
            {
                continue;
            }
            add(start..r.start, Font::default());
            add(start.max(r.start)..range.end.min(r.end), *f);
            start = r.end;
        }
        add(start..range.end, Font::default());
        runs
    }
    pub fn nodes(&self, cx: &App) -> Vec<Node> {
        let s = self.body.read(cx);
        let value = s.value();
        let mut start = 0;
        let mut nodes = vec![];
        for span in s.tokens() {
            let r = span.range();
            if let Some(n) = self.objects.get(span.token().id().as_ref()) {
                if start < r.start {
                    nodes.push(Node::Line(self.runs(&value, start..r.start)));
                }
                nodes.push(n.clone());
                start = r.end;
            }
        }
        if start < value.len() {
            nodes.push(Node::Line(self.runs(&value, start..value.len())));
        }
        // 将相邻的链接和文字还原为同一行，草稿、已发送和实时预览使用相同排版。
        let mut merged = Vec::new();
        for node in nodes {
            match (merged.last_mut(), node) {
                (Some(Node::Line(last)), Node::Line(mut runs)) => last.append(&mut runs),
                (_, n) => merged.push(n),
            }
        }
        merged.extend(self.quote.clone());
        merged
    }
    pub fn write(&self, m: &mut Mail, cx: &App) {
        let mut nodes = self.nodes(cx);
        collect(&mut nodes, &self.images, &mut m.files);
        m.body = plain(&nodes);
        m.reading = (!nodes.is_empty()).then(|| Arc::new(Body::Html(nodes)));
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, File, Font, ImageSource, Node, Run, Style, collect, plain, shift, table};
    fn pic(index: usize) -> Node {
        Node::Image {
            source: ImageSource::Embedded,
            index,
            width: None,
            height: None,
            alt: "封面".into(),
        }
    }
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
    #[test]
    fn text_alternative_keeps_links_fields_and_image_description() {
        let s = plain(&[
            Node::Line(vec![Run {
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
}
