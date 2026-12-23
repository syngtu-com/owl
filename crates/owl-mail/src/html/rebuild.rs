//! 只重排已清洗的静态文档。这里没有网络、权限或原信 URL 解析入口。
use super::{css, reading::Builder, style::attr};
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
    states::RawKind,
};
use owl_core::model::reading::{Body, LAYOUT_VERSION, Node, WebDocument};
use std::sync::{Arc, Weak};

struct Replay<'a> {
    doc: &'a WebDocument,
    builder: Builder,
    image: usize,
    invalid: bool,
}
impl TokenSink for Replay<'_> {
    type Handle = ();
    fn process_token(&mut self, t: Token, _: u64) -> TokenSinkResult<()> {
        match t {
            CharacterTokens(s) => self.builder.text(&s, false),
            TagToken(tag) if tag.kind == EndTag => self.builder.end(tag.name.as_ref()),
            TagToken(tag) => {
                let hidden = self.builder.open(&tag);
                match tag.name.as_ref() {
                    "style" => return TokenSinkResult::RawData(RawKind::Rawtext),
                    "img" if !hidden && attr(&tag, "src").is_some() => {
                        if let Some((_, source, index)) = self.doc.images.get(self.image)
                            && attr(&tag, "src") == Some(format!("{}.png", self.image).as_str())
                        {
                            self.builder.picture(source.clone(), *index, &tag);
                            self.image += 1;
                        } else {
                            self.invalid = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

// 将旧树按阅读顺序展开。允许分组、行及字体边界变化，但保留全部文字、图片位置和锚点。
enum Leaf<'a> {
    Run(&'a owl_core::model::reading::Run),
    Object(&'a Node),
}
fn leaves<'a>(nodes: &'a [Node], out: &mut std::collections::VecDeque<Leaf<'a>>) {
    for n in nodes {
        match n {
            Node::Group(_, _, children) => leaves(children, out),
            Node::Line(runs) => {
                out.extend(runs.iter().filter(|r| !r.text.is_empty()).map(Leaf::Run))
            }
            _ => out.push_back(Leaf::Object(n)),
        }
    }
}
#[derive(Default)]
struct Cursor<'a> {
    old: std::collections::VecDeque<Leaf<'a>>,
    offset: usize,
}
impl Cursor<'_> {
    fn reconnect(&mut self, nodes: &mut [Node]) -> Option<()> {
        for n in nodes {
            match n {
                Node::Group(_, _, children) => self.reconnect(children)?,
                Node::Image {
                    source, index, alt, ..
                } => {
                    let Leaf::Object(Node::Image {
                        source: s,
                        index: i,
                        alt: a,
                        ..
                    }) = self.old.pop_front()?
                    else {
                        return None;
                    };
                    if source != s || index != i {
                        return None;
                    }
                    alt.clone_from(a);
                }
                Node::Divider => {
                    if !matches!(self.old.pop_front()?, Leaf::Object(Node::Divider)) {
                        return None;
                    }
                }
                Node::Line(runs) => {
                    let mut merged = Vec::new();
                    for run in runs.iter() {
                        let mut rest = run.text.as_str();
                        while !rest.is_empty() {
                            let Leaf::Run(r) = self.old.front()? else {
                                return None;
                            };
                            let old = r.text.get(self.offset..)?;
                            // 行内元素变为独立块时，HTML 会折叠行首空格。原有非链接空白照原样保留。
                            let pad = usize::from(
                                merged.is_empty()
                                    && r.anchor.is_none()
                                    && old.starts_with(' ')
                                    && !rest.starts_with(' '),
                            );
                            let n = (old.len() - pad).min(rest.len());
                            let text = old.get(..pad + n)?;
                            if text[pad..] != *rest.get(..n)? || r.href.is_some() {
                                return None;
                            }
                            if r.anchor.is_some() && n != r.text.len() {
                                return None;
                            }
                            merged.push(owl_core::model::reading::Run {
                                text: text.into(),
                                anchor: r.anchor,
                                font: run.font,
                                href: None,
                            });
                            rest = &rest[n..];
                            self.offset += text.len();
                            if self.offset == r.text.len() {
                                self.old.pop_front();
                                self.offset = 0;
                            }
                        }
                    }
                    *runs = merged;
                }
            }
        }
        Some(())
    }
}
fn rebuild(doc: &WebDocument, previous: &Body, width: Option<u16>) -> Option<Body> {
    let Body::Html(nodes) = previous else {
        return None;
    };
    let mut slot = 0;
    let markup = doc.materialize(|_, _| {
        let n = slot;
        slot += 1;
        Some(n)
    })?;
    let mut input = BufferQueue::default();
    input.push_back(markup.into());
    let mut builder = Builder::default();
    builder.width = width;
    let mut parser = Tokenizer::new(
        Replay {
            doc,
            builder,
            image: 0,
            invalid: false,
        },
        Default::default(),
    );
    let _ = parser.feed(&mut input);
    parser.end();
    let replay = parser.sink;
    if replay.invalid || replay.image != slot {
        return None;
    }
    let mut updated = replay.builder.cached()?;
    let mut cursor = Cursor::default();
    leaves(nodes, &mut cursor.old);
    cursor.reconnect(&mut updated)?;
    cursor.old.is_empty().then_some(Body::Html(updated))
}

/// 只保留当前邮件和当前宽度区间的排版，不在每个绘制帧内解析。
#[derive(Default)]
pub struct LayoutCache {
    doc: Weak<WebDocument>,
    base: Weak<Body>,
    points: Vec<u16>,
    bucket: Option<usize>,
    variant: Option<Arc<Body>>,
}
impl LayoutCache {
    pub fn upgrade(
        &mut self,
        doc: &Arc<WebDocument>,
        body: &Arc<Body>,
        version: u8,
    ) -> Option<Arc<Body>> {
        if self.doc.ptr_eq(&Arc::downgrade(doc)) && self.base.ptr_eq(&Arc::downgrade(body)) {
            return None;
        }
        *self = Self::default();
        self.doc = Arc::downgrade(doc);
        self.base = Arc::downgrade(body);
        if version > LAYOUT_VERSION
            || doc.markup.len() > 768 * 1024
            || !matches!(&**body, Body::Html(_))
        {
            return None;
        }
        let updated = if version == LAYOUT_VERSION {
            None
        } else {
            Some(Arc::new(rebuild(doc, body, None)?))
        };
        self.points = css::breakpoints(&doc.markup);
        let updated = updated?;
        self.base = Arc::downgrade(&updated);
        Some(updated)
    }
    pub fn responsive(&mut self, body: &Body, width: u16) -> Option<Arc<Body>> {
        if self.points.is_empty() || !std::ptr::eq(self.base.as_ptr(), body) {
            return None;
        }
        let bucket = self.points.partition_point(|p| *p <= width);
        if self.bucket != Some(bucket) {
            self.bucket = Some(bucket);
            self.variant = rebuild(self.doc.upgrade()?.as_ref(), body, Some(width)).map(Arc::new);
        }
        self.variant.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::{
        Mail,
        reading::{Align, Placement, Run, Style, Width},
    };
    fn mail(body: &str) -> Mail {
        crate::decode(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{body}").as_bytes())
            .unwrap()
    }
    fn children(node: &Node) -> (&Style, &[Node]) {
        let Node::Group(_, s, c) = node else { panic!() };
        (s, c)
    }
    fn lines(node: &Node) -> &[Run] {
        let Node::Line(r) = node else { panic!() };
        r
    }
    fn root(body: &Body) -> &[Node] {
        let Body::Html(v) = body else { panic!() };
        v
    }

    #[test]
    fn cascade_scopes_selectors_across_cousins_and_inherits_font() {
        let m = mail(
            r##"<style>
            /* comment */ .box > div.feature.hot .title {font-size:150%;line-height:1.5;text-align:center;color:#222}
            #x {color:#456!important}
            .box .title {color:#aaa!important;font-size:10px}
            .other > .title {font-size:32px}
            .box .title:hover {font-size:40px}
        </style><div class="box" style="font-size:16px"><div class="feature hot"><div><p class="title" id="x" style="color:#f00"><em>标题</em></p></div></div></div><p class="title">外部</p>"##,
        );
        let ns = root(m.reading.as_deref().unwrap());
        let (_, a) = children(&ns[0]);
        let (_, b) = children(&a[0]);
        let (_, c) = children(&b[0]);
        let (s, t) = children(&c[0]);
        let f = lines(&t[0])[0].font;
        assert_eq!(
            (f.size, f.color, f.italic, s.line_height, s.align),
            (24, 0x445566, true, 36, Align::Center)
        );
        assert_eq!(lines(&children(&ns[1]).1[0])[0].font.size, 15);
    }
    #[test]
    fn upgrades_previous_table_cache_without_replacing_nested_rows() {
        let m = mail(
            r#"<table><tr><td rowspan="2">A</td><td><table><tr><td>B</td></tr></table></td></tr><tr><td>C</td></tr></table>"#,
        );
        let old = mail(
            "<table><tr><td>A</td><td><table><tr><td>B</td></tr></table></td></tr><tr><td>C</td></tr></table>",
        );
        let new = LayoutCache::default()
            .upgrade(&m.web.unwrap(), &old.reading.unwrap(), 1)
            .unwrap();
        let (_, rows) = children(&root(&new)[0]);
        let (_, cells) = children(&rows[0]);
        assert_eq!(
            children(&cells[0]).0.layout.as_ref().unwrap().row_span,
            Some(2)
        );
        assert_eq!(children(&children(&cells[1]).1[0]).1.len(), 1);
    }

    #[test]
    fn flex_children_keep_their_own_box_and_alignment() {
        let m = mail(
            r#"<style>.column{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:8px}.column > span {margin-bottom:12px;max-width:70%;text-align:center;font-weight:600;font-size:24px}</style><div class="column"><span>Title</span><span>Caption</span></div>"#,
        );
        let (s, c) = children(&root(m.reading.as_deref().unwrap())[0]);
        let l = s.layout.as_deref().unwrap();
        assert_eq!(
            (l.column, l.items, l.justify, l.gap),
            (true, Some(Placement::Center), Some(Placement::Center), 8)
        );
        assert_eq!(c.len(), 2);
        let (s, v) = children(&c[0]);
        let l = s.layout.as_deref().unwrap();
        assert_eq!((s.align, l.margin[2]), (Align::Center, 12));
        assert!(matches!(l.max_width, Some(Width::Percent(70))));
        assert!(lines(&v[0])[0].font.bold);
    }
    #[test]
    fn migration_preserves_anchor_indices_images_and_whitespace() {
        let m = mail(
            r#"<style>.card{display:flex;flex-direction:column}.card .info{font-size:20px}</style><div class="card"><span>first</span><span class="info"> second <a href="https://example.org">link</a></span></div><img src="https://cdn.example.org/photo.png">"#,
        );
        let doc = m.web.unwrap();
        let old=mail(r#"<div>first second <a href="https://example.org">link</a></div><img src="https://cdn.example.org/photo.png">"#).reading.unwrap();
        let mut cache = LayoutCache::default();
        let new = cache.upgrade(&doc, &old, 0).unwrap();
        let ns = root(&new);
        let r = lines(&children(&children(&ns[0]).1[1]).1[0]);
        assert_eq!(
            (r[0].text.as_str(), r[0].font.size, r[1].anchor),
            (" second ", 20, Some(0))
        );
        assert!(matches!(ns[1], Node::Image { index: 0, .. }));
        assert!(cache.upgrade(&doc, &new, LAYOUT_VERSION).is_none());
        let mut bad = (*doc).clone();
        bad.images[0].2 += 1;
        assert!(rebuild(&bad, &old, None).is_none());
        let mut bad = (*doc).clone();
        bad.markup = bad.markup.replace("link", "text");
        assert!(rebuild(&bad, &old, None).is_none());
        assert!(
            LayoutCache::default()
                .upgrade(&doc, &old, LAYOUT_VERSION + 1)
                .is_none()
        );
    }
    #[test]
    fn responsive_changes_only_when_crossing_breakpoint() {
        let m = mail(
            "<style>.c{font-size:18px}@media screen and (max-width:520px){.c{font-size:12px}}@media print{.c{font-size:42px}}</style><div class=c>正文</div>",
        );
        let mut cache = LayoutCache::default();
        let body = m.reading.unwrap();
        let doc = m.web.unwrap();
        assert!(cache.upgrade(&doc, &body, LAYOUT_VERSION).is_none());
        let size = |b: &Body| lines(&children(&root(b)[0]).1[0])[0].font.size;
        assert_eq!(size(&body), 18);
        let a = cache.responsive(&body, 390).unwrap();
        assert_eq!(size(&a), 12);
        assert!(Arc::ptr_eq(&a, &cache.responsive(&body, 520).unwrap()));
        assert_eq!(size(&cache.responsive(&body, 521).unwrap()), 18);
        assert_eq!(size(&body), 18);
    }
}
