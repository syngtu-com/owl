//! 只重排已清洗的静态文档。这里没有网络、权限或原信 URL 解析入口。
//! @author Andersen
use super::{css, reading::Builder, style::attr};
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
    states::RawKind,
};
use owl_core::model::reading::{Body, LAYOUT_VERSION, Node, WebDocument};
use std::sync::{Arc, Weak};

/// 根据缓存标记重新构造原生布局。
struct Replay<'a> {
    /// 只读的历史文档输入。
    doc: &'a WebDocument,
    /// 当前宽度下的排版构造器。
    builder: Builder,
    /// 下一个需恢复的图片索引。
    image: usize,
    /// 是否已经无法安全对应旧内容。
    invalid: bool,
}
impl TokenSink for Replay<'_> {
    /// 向分词器传递重排状态。
    type Handle = ();
    /// 重放标签、文字和本地图片槽位。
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
                            if attr(&tag, "data-owl-bg") == Some("1") {
                                if !self.builder.backdrop(source.clone(), *index) {
                                    self.invalid = true;
                                }
                            } else {
                                self.builder.picture(source.clone(), *index, &tag);
                            }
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

/// 将旧树按阅读顺序展开。允许分组、行及字体边界变化，但保留全部文字、图片位置和锚点。
enum Leaf<'a> {
    /// 待匹配的行内文本。
    Run(&'a owl_core::model::reading::Run),
    /// 需要保留的非文字节点。
    Object(&'a Node),
}
/// 按阅读顺序收集叶节点。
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
/// 追踪新旧布局匹配进度。
#[derive(Default)]
struct Cursor<'a> {
    /// 尚未消费的原始节点。
    old: std::collections::VecDeque<Leaf<'a>>,
    /// 当前原文片段内的偏移。
    offset: usize,
}
impl Cursor<'_> {
    /// 把原始链接和资源重新绑定到新布局。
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
/// 重排失败时允许调用方保留原文。
fn rebuild(doc: &WebDocument, previous: &Body, width: Option<u16>, dark: bool) -> Option<Body> {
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
    builder.dark = dark;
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
    /// 用于重排的受限标记。
    doc: Weak<WebDocument>,
    /// 作为回退的基础排版。
    base: Weak<Body>,
    /// 可能改变布局的宽度断点。
    points: Vec<u16>,
    /// 当前宽度所在区间。
    bucket: Option<(usize, bool)>,
    /// 对应区间复用的布局。
    variant: Option<Arc<Body>>,
}
impl LayoutCache {
    /// 补齐可安全恢复的历史排列信息。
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
            Some(Arc::new(rebuild(doc, body, None, false)?))
        };
        self.points = css::breakpoints(&doc.markup);
        let updated = updated?;
        self.base = Arc::downgrade(&updated);
        Some(updated)
    }
    /// 仅跨越断点后重新排版。
    pub fn responsive(&mut self, body: &Body, width: u16) -> Option<Arc<Body>> {
        self.for_window(body, width, false)
    }
    /// 皮肤仅对显式声明配色的模板触发重排，仍只缓存单一变体。
    pub fn for_window(&mut self, body: &Body, width: u16, dark: bool) -> Option<Arc<Body>> {
        if self.points.is_empty() || !std::ptr::eq(self.base.as_ptr(), body) {
            return None;
        }
        let bucket = (
            self.points.partition_point(|p| *p <= width),
            dark && self.points.first() == Some(&0),
        );
        if self.bucket != Some(bucket) {
            self.bucket = Some(bucket);
            self.variant =
                rebuild(self.doc.upgrade()?.as_ref(), body, Some(width), dark).map(Arc::new);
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
    /// 皮肤切换必须只保留一个变体，不能改变正文与链接目标。
    #[test]
    fn dark_and_light_reuse_only_the_current_layout() {
        let m = mail(
            r##"<style>@media (prefers-color-scheme:dark){.x{color:#eeeeee;background:#111111}}</style><p class=x style="letter-spacing:4px;word-break:break-all">121212</p>"##,
        );
        let doc = m.web.unwrap();
        let body = m.reading.unwrap();
        let mut cache = LayoutCache::default();
        cache.upgrade(&doc, &body, LAYOUT_VERSION);
        let dark = cache.for_window(&body, 400, true).unwrap();
        let (s, c) = children(&root(&dark)[0]);
        assert_eq!(s.background, Some(0x111111));
        assert_eq!(s.effects().unwrap().tracking, 4);
        assert!(s.effects().unwrap().anywhere);
        assert_eq!(lines(&c[0])[0].font.color, 0xeeeeee);
        let old = Arc::downgrade(&dark);
        drop(dark);
        let light = cache.for_window(&body, 400, false).unwrap();
        assert_ne!(children(&root(&light)[0]).0.background, Some(0x111111));
        assert!(old.upgrade().is_none());
    }
    /// 受限样式只保留局部数值，兼容 Office 和邮件模板常见的分隔形式。
    #[test]
    fn native_effects_round_trip() {
        let m = mail(
            r##"<div dir="rtl" style="background:linear-gradient(90deg,#ff0000,#0000ff);border-radius:10px 2px;box-shadow:0 2px 9px #223344">العربية</div><table cellspacing="6"><tr><td valign="bottom">A</td><td>B</td></tr></table>"##,
        );
        let body = m.reading.unwrap();
        let ns = root(&body);
        let e = children(&ns[0]).0.effects().unwrap();
        assert_eq!(e.gradient, Some((0xff0000, 0xff, 90)));
        assert!(e.rtl);
        assert_eq!(e.corners, Some([10, 2, 10, 2]));
        assert!(e.shadow.is_some());
        let (t, rows) = children(&ns[1]);
        assert_eq!(t.effects().unwrap().spacing, [6, 6]);
        let cell = children(&rows[0]).1;
        assert!(children(&cell[0]).0.effects().unwrap().bottom);
        let rebuilt = rebuild(&m.web.unwrap(), &body, Some(460), false).unwrap();
        assert_eq!(
            children(&root(&rebuilt)[0]).0.effects().unwrap().gradient,
            e.gradient
        );
    }
    /// 图片候选选择一个地址；背景图仅使用本地槽位，追踪项不参与布局。
    #[test]
    fn picture_and_background_keep_private_locations_out_of_cache() {
        let m = mail(
            r#"<div style="background-image:url(https://static.example/hero.png?secret=1)">账单</div><picture><source srcset="https://img.example/a.png 1x, https://img.example/b.png 2x"><img src="https://img.example/f.png" alt="封面"></picture><img width="1" height="1" src="https://track.example/t.gif">"#,
        );
        let doc = m.web.unwrap();
        let body = m.reading.unwrap();
        assert_eq!(doc.images.len(), 2);
        assert!(!doc.markup.contains("secret"));
        assert!(!doc.markup.contains("https:"));
        assert!(children(&root(&body)[0]).0.effects().unwrap().backdrop);
        assert!(rebuild(&doc, &body, Some(420), false).is_some());
        assert_eq!(
            super::super::candidate("https://a.invalid/i.png 1x, https://a.invalid/j.png 2x"),
            Some("https://a.invalid/j.png")
        );
    }
    /// 选择非 Outlook 的公开分支，专有注释不生成请求，普通内边距优先。
    #[test]
    fn outlook_fallback_retains_standard_content() {
        let m = mail(
            r#"<!--[if mso]><img src="https://tracker.invalid/x.png"><![endif]--><!--[if !mso]><!--><div style="mso-padding-alt:10px">可见正文</div><!--<![endif]--><div class="gmail_signature" style="padding:4px;mso-padding-alt:30px">签名</div>"#,
        );
        let web = m.web.unwrap();
        assert!(web.images.is_empty());
        assert!(!web.markup.contains("tracker"));
        let body = m.reading.unwrap();
        let parts = root(&body);
        assert_eq!(children(&parts[0]).0.padding, [10; 4]);
        let last = children(parts.last().unwrap()).0;
        assert_eq!(last.padding, [4; 4]);
        assert!(last.effects().unwrap().signature);
        assert!(rebuild(&web, &body, Some(360), false).is_some());
    }
    /// 准备含测试标记的邮件。
    fn mail(body: &str) -> Mail {
        crate::decode(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{body}").as_bytes())
            .unwrap()
    }
    /// 取出测试节点的样式和子项。
    fn children(node: &Node) -> (&Style, &[Node]) {
        let Node::Group(_, s, c) = node else { panic!() };
        (s, c)
    }
    /// 校验并提取行内文字片段。
    fn lines(node: &Node) -> &[Run] {
        let Node::Line(r) = node else { panic!() };
        r
    }
    /// 取出网页正文的顶层节点。
    fn root(body: &Body) -> &[Node] {
        let Body::Html(v) = body else { panic!() };
        v
    }

    /// 验证相邻分支的选择器隔离与字体继承。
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
    /// 升级旧表格缓存时保留嵌套行。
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

    /// 验证弹性子项各自的边框和对齐。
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
    /// 重排时保留链接、图片编号与空白。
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
        assert!(rebuild(&bad, &old, None, false).is_none());
        let mut bad = (*doc).clone();
        bad.markup = bad.markup.replace("link", "text");
        assert!(rebuild(&bad, &old, None, false).is_none());
        assert!(
            LayoutCache::default()
                .upgrade(&doc, &old, LAYOUT_VERSION + 1)
                .is_none()
        );
    }
    /// 长信切换断点不积累旧树，离开阅读区后没有保留基础树的强引用。
    #[test]
    fn long_message_responsive_variants_are_released() {
        let m = mail(&format!(
            "<style>@media only screen and (max-width: 30em){{p{{color:red!important}}}}</style>{}",
            "<p style='color:blue'>message</p>".repeat(1000)
        ));
        let doc = m.web.unwrap();
        let body = m.reading.unwrap();
        let mut cache = LayoutCache::default();
        cache.upgrade(&doc, &body, LAYOUT_VERSION);
        for w in [360, 480, 600, 768, 960, 1200, 360] {
            let variant = cache.responsive(&body, w).unwrap();
            let runs = lines(&children(&root(&variant)[0]).1[0]);
            assert_eq!(
                runs[0].font.color,
                if w <= 480 { 0xff0000 } else { 0x0000ff }
            );
            assert_eq!(root(&variant).len(), 1000);
            let weak = Arc::downgrade(&variant);
            drop(variant);
            cache.responsive(&body, if w <= 480 { 481 } else { 480 });
            assert!(weak.upgrade().is_none());
        }
        assert_eq!(Arc::strong_count(&body), 1);
        assert_eq!(Arc::strong_count(&doc), 1);
    }
    /// 简写保持字重、字号、行高和字族的层叠顺序。重排后仅改变几何。
    #[test]
    fn outlined_link_and_font_shorthand_survive_replay() {
        let m = mail(
            r#"<style>.action{font:italic 600 14px/1.5 Georgia;font-size:16px!important}</style><a class="action" href="https://example.org/pay" style="border:1px solid blue;padding:.75em 1.5em;font-size:12px">Review</a>"#,
        );
        let body = m.reading.unwrap();
        let replay = rebuild(&m.web.unwrap(), &body, Some(410), false).unwrap();
        let unsafe_values = mail("<p style='font:14px//example.invalid/;padding:2px/*x*/'>x</p>");
        assert!(
            !unsafe_values
                .web
                .unwrap()
                .markup
                .contains("example.invalid")
        );
        for doc in [&*body, &replay] {
            let (s, nodes) = children(&root(doc)[0]);
            let r = &lines(&nodes[0])[0];
            assert_eq!(s.padding, [12, 24, 12, 24]);
            assert_eq!(s.line_height, 24);
            assert_eq!(r.font.size, 16);
            assert!(r.font.bold && r.font.italic);
            assert_eq!(
                r.font.family,
                Some(owl_core::model::reading::Family::Georgia)
            );
            assert_eq!(r.anchor, Some(0));
        }
    }
    /// 验证同一断点区间内复用布局。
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
