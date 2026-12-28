//! 安全信号和原生排版使用同一次分词。同步时不保存原始 HTML 和资源地址。
//! @author Andersen
mod css;
mod reading;
mod rebuild;
pub use rebuild::LayoutCache;
mod style;
mod svg;
mod web;
use crate::remote::Sources;
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
};
use html5ever::tokenizer::{Tag, states::RawKind};
use mail_parser::{Message, MimeHeaders, PartType};
use owl_core::model::reading::ImageSource;
use owl_core::safety::{
    Findings, Risk,
    content::{self, Item, Kind, Link},
};

/// 一次解析中同步收集风险和布局。
#[derive(Default)]
struct Collector {
    /// 检测出的安全信号。
    facts: Findings,
    /// 静态排版构造器。
    builder: reading::Builder,
    /// 受限标记文档的生成状态。
    web: web::Builder,
    /// 回读时共用分词及来源索引，仅额外计算旧版排版摘要。
    previous: Option<web::Builder>,
    /// 已识别的信内资源。
    embedded: std::collections::HashMap<String, usize>,
    /// 记录图片及链接的访问来源。
    sources: Sources,
    /// 正在收集文字的链接。
    anchor: Option<(String, String)>,
    /// 当前 picture 的首个可用后备源，仅在 img 到达时使用。
    candidate: Option<String>,
    /// 是否处于 picture 容器。
    in_picture: bool,
}
/// 优先采用最接近双倍像素或常规邮件宽度的一个候选。不会请求未选中的地址。
fn candidate(raw: &str) -> Option<&str> {
    if raw.len() > 8192 || raw.contains("data:") {
        return None;
    }
    raw.split(',')
        .take(12)
        .filter_map(|entry| {
            let mut parts = entry.split_whitespace();
            let url = parts.next()?;
            if !(url.starts_with("https://") || url.starts_with("//"))
                || url.len() > 4096
                || content::tracking_path(url)
            {
                return None;
            }
            let desc = parts.next().unwrap_or("1x");
            if parts.next().is_some() {
                return None;
            }
            let scale = if let Some(w) = desc.strip_suffix('w') {
                w.parse::<f32>().ok()? / 600.
            } else {
                desc.strip_suffix('x')?.parse::<f32>().ok()?
            };
            (scale.is_finite() && scale > 0. && scale <= 8.).then_some(((scale - 2.).abs(), url))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, url)| url)
}
/// 仅识别单个内联背景图片，不解析 CSS 表达式、变量、拼接或嵌套函数。
fn background(tag: &Tag) -> Option<&str> {
    if let Some(raw) = style::attr(tag, "style") {
        for pair in raw.split(';').take(96) {
            let Some((key, val)) = pair.split_once(':') else {
                continue;
            };
            if matches!(key.trim(), "background-image" | "background")
                && let Some(url) = val
                    .trim()
                    .strip_prefix("url(")
                    .and_then(|v| v.strip_suffix(')'))
            {
                let url = url.trim().trim_matches(['"', '\'']);
                if url.len() <= 4096 && !url.contains(['(', ')', '\\', '"', '\'']) {
                    return Some(url);
                }
            }
        }
    }
    style::attr(tag, "background")
}
impl Collector {
    /// 收尾当前标签并完成风险核对。
    fn close(&mut self) {
        if let Some((host, label)) = self.anchor.take() {
            self.facts.anchor(&host, &label);
        }
    }
    /// 登记图片来源与排版位置。
    fn image(&mut self, value: &str, hidden: bool, tag: &Tag, paint: bool) {
        let s = value.trim();
        if !hidden
            && paint
            && let Some(cid) = s.strip_prefix("cid:")
            && let Some(&index) = self.embedded.get(cid.trim_matches(['<', '>']))
        {
            if tag.name.as_ref() != "img" {
                if self.builder.backdrop(ImageSource::Embedded, index) {
                    for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                        web.backdrop(ImageSource::Embedded, index);
                    }
                }
                return;
            }
            for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                web.image(tag, ImageSource::Embedded, index);
            }
            self.builder.picture(ImageSource::Embedded, index, tag);
            return;
        }
        if s.starts_with("//")
            || ["https:", "http:"].iter().any(|prefix| {
                s.get(..prefix.len())
                    .is_some_and(|v| v.eq_ignore_ascii_case(prefix))
            })
        {
            self.facts.remote_images = true;
            let kind = if hidden || content::tracking_path(s) {
                Kind::Tracker
            } else {
                Kind::Image
            };
            Item::group(
                &mut self.facts.resources,
                kind,
                &content::domain(s).unwrap_or_default(),
            );
            if paint || kind == Kind::Tracker {
                let mark = self.sources.mark_count();
                self.sources.add(kind, s);
                if paint && !hidden && self.sources.mark_count() > mark {
                    let source = ImageSource::Remote(String::new());
                    if tag.name.as_ref() == "img" {
                        for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                            web.image(tag, source.clone(), mark);
                        }
                        self.builder.picture(source, mark, tag);
                    } else if self.builder.backdrop(source.clone(), mark) {
                        for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                            web.backdrop(source.clone(), mark);
                        }
                    }
                }
            }
        }
        if !s
            .get(..11)
            .is_some_and(|v| v.eq_ignore_ascii_case("data:image/"))
        {
            self.facts.link(s);
        }
    }
}
impl TokenSink for Collector {
    /// 连接分词器与收集器的句柄。
    type Handle = ();
    /// 按标记类别分派解析事件。
    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            CharacterTokens(text) => {
                if !self.builder.hidden() {
                    self.sources.visible_text(&text)
                }
                for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                    web.text(&text, self.builder.hidden());
                }
                self.builder.text(&text, false);
                if let Some((_, label)) = &mut self.anchor
                    && label.len() < 2048
                {
                    label.push_str(&text[..text.floor_char_boundary(2048 - label.len())]);
                }
            }
            TagToken(tag) => {
                let name = tag.name.as_ref();
                if name == "a" {
                    self.close();
                }
                if name == "picture" {
                    self.in_picture = tag.kind != EndTag;
                    self.candidate = None;
                }
                if tag.kind == EndTag {
                    if name == "svg"
                        && let Some(shape) = self.builder.finish_icon()
                    {
                        for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                            web.icon(&shape);
                        }
                        return TokenSinkResult::Continue;
                    }
                    for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                        web.end(name, self.builder.hidden());
                    }
                    self.builder.end(name);
                    return TokenSinkResult::Continue;
                }
                if matches!(name, "script" | "iframe" | "object" | "embed" | "form") {
                    self.facts.risks.insert(Risk::Active);
                }
                let tiny = |key: &str| {
                    tag.attrs.iter().any(|a| {
                        a.name.local.as_ref() == key
                            && matches!(a.value.trim().trim_end_matches("px"), "0" | "1")
                    })
                };
                let hidden = self.builder.open(&tag)
                    || (tiny("width") && tiny("height"))
                    || tag.attrs.iter().any(|a| {
                        if a.name.local.as_ref() != "style" {
                            return false;
                        }
                        let style = a.value.to_ascii_lowercase().replace([' ', '\t', '\n'], "");
                        style.contains("display:none")
                            || style.contains("visibility:hidden")
                            || (style.contains("width:1px") && style.contains("height:1px"))
                    });
                for web in std::iter::once(&mut self.web).chain(&mut self.previous) {
                    web.open(&tag, hidden);
                }
                let from_picture = (name == "img").then(|| self.candidate.take()).flatten();
                let mut painted = None;
                if name == "img" {
                    let src = style::attr(&tag, "src");
                    let selected = if src
                        .is_some_and(|v| v.starts_with("cid:") || content::tracking_path(v))
                    {
                        src
                    } else {
                        style::attr(&tag, "srcset")
                            .and_then(candidate)
                            .or(from_picture.as_deref())
                            .or(src)
                    };
                    painted = selected;
                    if let Some(url) = selected {
                        self.image(url, hidden, &tag, true);
                    }
                } else if name == "source"
                    && self.in_picture
                    && !hidden
                    && self.candidate.is_none()
                    && style::attr(&tag, "media").is_none()
                    && style::attr(&tag, "type").is_none_or(|t| {
                        matches!(t, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
                    })
                {
                    self.candidate = style::attr(&tag, "srcset")
                        .and_then(candidate)
                        .map(str::to_owned);
                }
                if matches!(name, "div" | "td" | "th" | "section" | "table" | "body")
                    && let Some(bg) = background(&tag)
                {
                    painted = Some(bg);
                    self.image(bg, hidden, &tag, true);
                }
                for a in &tag.attrs {
                    let v = a.value.as_ref();
                    match (name, a.name.local.as_ref()) {
                        ("a", "href") => {
                            let src = &mut self.sources;
                            if let Some(link) = Link::inspect(v) {
                                let slot = src
                                    .links
                                    .iter()
                                    .position(|l| l == &link)
                                    .unwrap_or(src.links.len());
                                if slot < 64 {
                                    if slot == src.links.len() {
                                        src.links.push(link);
                                    }
                                    self.builder.set_anchor(slot as u8);
                                }
                            }
                            self.anchor = self.facts.link(v).map(|h| (h, String::new()))
                        }
                        ("img" | "image" | "input", "src" | "href") | (_, "background") => {
                            if Some(v) != painted {
                                self.image(v, hidden, &tag, false);
                            }
                        }
                        ("img" | "source", "srcset") => {
                            for part in v.split(',').take(48) {
                                if let Some(url) = part.split_whitespace().next()
                                    && Some(url) != painted
                                    && !(name == "source" && self.candidate.as_deref() == Some(url))
                                {
                                    self.image(url, hidden, &tag, false);
                                }
                            }
                        }
                        (_, "href" | "src" | "action") => {
                            self.facts.link(v);
                        }
                        _ => {}
                    }
                }
                if matches!(name, "script" | "style" | "title" | "textarea") {
                    return TokenSinkResult::RawData(if name == "script" {
                        RawKind::ScriptData
                    } else {
                        RawKind::Rawtext
                    });
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// 提取不依赖界面显示的风险信号。
#[cfg(test)]
fn signals(msg: &Message<'_>) -> Option<Findings> {
    parse(msg, &super::attachment_parts(msg)).0
}
/// 汇总原信中的受控资源。
pub(super) fn sources(msg: &Message<'_>) -> Sources {
    collect(msg, &super::attachment_parts(msg), true).1
}
/// 解析并生成可阅读的正文。
pub(super) fn parse(msg: &Message<'_>, parts: &[(usize, bool)]) -> (Option<Findings>, Sources) {
    collect(msg, parts, false)
}
/// 只在回读原信时同时重建旧格式，不增加收件解析开销。
fn collect(
    msg: &Message<'_>,
    parts: &[(usize, bool)],
    verify_previous: bool,
) -> (Option<Findings>, Sources) {
    let mut sink = Collector::default();
    if verify_previous {
        let mut old = web::Builder::default();
        old.legacy = true;
        sink.previous = Some(old);
    }
    for (index, (part, _)) in parts.iter().copied().enumerate() {
        let file = &msg.parts[part];
        if let Some(cid) = file
            .content_id()
            .filter(|id| !id.is_empty() && id.len() <= 512)
            && file.content_type().is_some_and(|ty| {
                ty.ctype().eq_ignore_ascii_case("image")
                    && ty.subtype().is_some_and(|s| {
                        matches!(
                            s.to_ascii_lowercase().as_str(),
                            "jpeg" | "png" | "gif" | "webp"
                        )
                    })
            })
            && !owl_core::safety::executable(file.attachment_name().unwrap_or_default())
            && file.contents().len() <= 4 * 1024 * 1024
            && sink.embedded.len() < 12
        {
            sink.embedded.entry(cid.to_owned()).or_insert(index);
        }
    }
    let mut html = false;
    let mut remaining = 512 * 1024;
    for part in msg.html_bodies() {
        let PartType::Html(raw) = &part.body else {
            continue;
        };
        html = true;
        if raw.len() > remaining {
            sink.facts.risks.insert(Risk::Incomplete);
            break;
        }
        remaining -= raw.len();
        let mut input = BufferQueue::default();
        input.push_back(raw.as_ref().into());
        let mut parser = Tokenizer::new(sink, Default::default());
        let _ = parser.feed(&mut input);
        parser.end();
        sink = parser.sink;
        sink.close();
        sink.builder.finish_part();
        sink.candidate = None;
        sink.in_picture = false;
    }
    sink.sources.reading = if sink.facts.risks.contains(&Risk::Incomplete) {
        owl_core::model::reading::Body::Fallback
    } else {
        sink.builder.finish(&sink.sources, html)
    }
    .into();
    if matches!(
        sink.sources.reading.as_ref(),
        owl_core::model::reading::Body::Html(_)
    ) {
        sink.sources.web = sink.web.finish(&sink.sources).map(Into::into);
        if let Some(web) = &sink.sources.web
            && !web.images.is_empty()
            && let Some(old) = sink
                .previous
                .and_then(|builder| builder.finish(&sink.sources))
            && old != **web
        {
            sink.sources.previous = Sources::document_digest(&old);
        }
    }
    (
        (sink.facts != Findings::default()).then_some(sink.facts),
        sink.sources,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;

    /// 多部分邮件保留隐藏风险信号但不暴露网址。
    #[test]
    fn mime_alternative_keeps_hidden_indicators_without_urls() {
        let msg=decode(b"Content-Type: multipart/alternative; boundary=owl\r\n\r\n--owl\r\nContent-Type: text/plain\r\n\r\nHello\r\n--owl\r\nContent-Type: text/html\r\n\r\n<A HREF='https://other.example/abc'><b>https://trusted.example</b></A><img src='//images.example/pixel'><a href='https://download.example/a&#46;EXE?x=1'>get</a>\r\n--owl--\r\n").unwrap();
        assert_eq!(msg.body.trim(), "Hello");
        let f = msg.html_signals.unwrap();
        assert!(
            f.remote_images
                && f.risks.contains(&Risk::Mismatch)
                && f.risks.contains(&Risk::Download)
        );
    }
    /// 普通远程图片仅触发提示。
    #[test]
    fn ordinary_remote_image_is_an_advisory_only() {
        let m =
            decode(b"Content-Type: text/html\r\n\r\n<img src='https://images.example/photo.jpg'>")
                .unwrap();
        let f = m.html_signals.unwrap();
        assert!(f.remote_images && !f.blocked());
    }

    /// 内嵌图片与一致的主机不应误报。
    #[test]
    fn inline_images_and_matching_hosts_are_not_remote_alerts() {
        let m=decode(b"Content-Type: text/html\r\n\r\n<img src='cid:one'><a href='https://example.com/a'>https://example.com</a>").unwrap();
        assert!(m.html_signals.is_none());
    }
}

/// 追踪像素不得复用普通图片授权。
#[test]
fn pixels_never_share_authorization_with_ordinary_images() {
    let raw=b"Content-Type: text/html\r\n\r\n<img src='https://i.example/a'><img src='https://i.example/b?uid=123' width='1' height='1'><img src='https://i.example/beacon.gif'><img src='https://i.example/a' style='display:none'><a href='https://a.example/login'>b.example</a>";
    let msg = mail_parser::MessageParser::default().parse(raw).unwrap();
    let facts = signals(&msg).unwrap();
    assert_eq!(facts.resources.len(), 2);
    assert!(!format!("{facts:?}").contains("uid="));
    let src = sources(&msg);
    assert_eq!(src.domains(Kind::Image).count(), 0);
    assert_eq!(
        src.domains(Kind::Tracker).collect::<Vec<_>>(),
        [("i.example", 3)]
    );
    assert_eq!(src.links.len(), 1);
}

/// 原生布局按主机稳定编号并使用可读文字。
#[test]
fn inline_layout_uses_reading_text_and_stable_per_host_indices() {
    let raw = "Content-Type: text/html; charset=utf-8\r\n\r\n<head><style>ignore</style></head><img src='https://a.example/1'>正文<img src='https://b.example/1'><img src='https://a.example/2'>尾声<img src='https://a.example/1'><img src='https://a.example/3'><img src='https://a.example/3' width='1' height='1'>";
    let msg = mail_parser::MessageParser::default()
        .parse(raw.as_bytes())
        .unwrap();
    let src = sources(&msg);
    let body = "正文\n\n尾声";
    assert_eq!(
        src.placements(body),
        vec![
            (0, "a.example".into(), 0),
            (8, "b.example".into(), 0),
            (8, "a.example".into(), 1),
            (body.len(), "a.example".into(), 0)
        ]
    );
    assert_eq!(src.placements("译文")[1].0, "译文".len());
}

#[cfg(test)]
mod reading_tests {
    use crate::decode;
    use owl_core::{
        model::{
            Mail,
            reading::{Block, Body, Family, ImageSource, Node},
        },
        safety::{Risk, content::Kind},
    };

    /// 构造仅含网页正文的测试邮件。
    fn html(content: &str) -> Mail {
        decode(format!("Content-Type: text/html; charset=UTF-8\r\n\r\n{content}").as_bytes())
            .unwrap()
    }

    /// 检查深层布局不会把原信链接、追踪资源或排版深度带入缓存。
    #[test]
    fn deep_tables_keep_verified_button_rows_and_plain_alternative() {
        let rows = "<table cellpadding='0' width='100%'><tr><td>".repeat(10);
        let end = "</td></tr></table>".repeat(10);
        let raw = format!(
            r##"Content-Type: multipart/alternative; boundary=parts

--parts
Content-Type: text/plain

AI text
--parts
Content-Type: text/html

<html><body><style>body .go {{color:white!important}}</style>{rows}<a href="https://example.org/job?private" class="go" style="color:red;display:inline-block;background:#1f883d;padding:12px 20px;border-radius:6px">Open</a>{end}
<table><thead><tr><th>A<th>B<tbody><tr><td>1<td>2<tr><td>3<td>4</table>
<img src="https://img.example.org/icon.png" width="24"><img src="https://img.example.org/x.png" width="1" height="1"></body></html>
--parts--
"##
        );
        let (m, src) = crate::decode_indexed(raw.as_bytes()).unwrap();
        assert_eq!(m.body.trim(), "AI text");
        let web = m.web.unwrap();
        assert_eq!(web.images.len(), 1);
        assert!(!web.markup.contains("private"));
        assert!(std::sync::Arc::ptr_eq(
            m.reading.as_ref().unwrap(),
            &src.reading
        ));
        let data = serde_json::to_vec(&src.reading).unwrap();
        let Body::Html(nodes) = serde_json::from_slice(&data).unwrap() else {
            panic!()
        };
        let mut next = vec![(&nodes, 0)];
        let (mut buttons, mut rows) = (0, 0);
        while let Some((children, depth)) = next.pop() {
            assert!(depth <= 20);
            for n in children {
                if let Node::Group(k, s, c) = n {
                    if *k == Block::Row {
                        rows += 1;
                        assert_eq!(c.len(), 2);
                    }
                    if s.background == Some(0x1f883d) {
                        buttons += 1;
                        assert_eq!(s.padding, [12, 20, 12, 20]);
                        assert_eq!(s.radius, 6);
                        let [Node::Line(r)] = c.as_slice() else {
                            panic!()
                        };
                        assert_eq!(r[0].anchor, Some(0));
                        assert_eq!(r[0].font.color, 0xffffff);
                    }
                    next.push((c, depth + 1));
                }
            }
        }
        assert_eq!((buttons, rows), (1, 3));
    }

    /// 复杂度软限只丢装饰，硬限、隐藏段和不完整安全扫描仍关闭排版。
    #[test]
    fn bounded_simplification_and_security_limits() {
        let open = "<section>".repeat(40);
        let m = html(&format!(
            "<style>section .end{{color:red}}</style>{open}<b class=end>kept</b><div hidden>secret</div>"
        ));
        let data = serde_json::to_string(&m.reading).unwrap();
        assert!(data.contains("kept") && !data.contains("secret"));
        assert_eq!(data.matches("Group").count(), 20);
        assert!(matches!(
            serde_json::from_str::<Body>(&data),
            Ok(Body::Html(_))
        ));
        for text in ["<br>".repeat(2401), "x".repeat(512 * 1024 + 1)] {
            assert!(matches!(
                html(&text).reading.as_deref(),
                Some(Body::Fallback)
            ));
        }
    }

    /// 单色图形安全落入原生盒子，未知属性、外部引用和活动节点均不得绘制。
    #[test]
    fn vector_subset_drops_external_content_and_preserves_risk_signals() {
        let m = html(
            r##"<p>before</p><svg width="16" height="16"><circle cx="8" cy="8" r="8" fill="#aabbcc"/></svg>
        <svg width="12" height="10"><rect width="12" height="10" rx="3" fill="#112233"/></svg>
        <svg width="16" height="16" onload="bad"><circle cx="8" cy="8" r="8" fill="red"/></svg>
        <svg width="16" height="16"><rect width="16" height="16" fill="url(https://blocked.invalid)"/></svg>
        <svg width="16" height="16"><image href="https://blocked.invalid/x"/><script>bad</script></svg><p>after</p>"##,
        );
        let web = m.web.unwrap();
        assert!(web.images.is_empty());
        assert!(web.markup.contains("#aabbcc") && web.markup.contains("#112233"));
        assert!(
            !web.markup.contains("blocked")
                && !web.markup.contains("bad")
                && !web.markup.contains("svg")
        );
        assert!(m.html_signals.unwrap().risks.contains(&Risk::Active));
        let Body::Html(nodes) = m.reading.as_deref().unwrap() else {
            panic!()
        };
        assert_eq!(nodes.len(), 4);
        assert!(matches!(&nodes[1],Node::Group(_,s,_) if s.radius==8));
        assert!(matches!(&nodes[2],Node::Group(_,s,_) if s.radius==3));
    }

    /// 静态邮件在授权前后保持同一尺寸，装饰图没有替代文字，语义图保留转义后的说明。
    #[test]
    fn web_icons_keep_dimensions_without_duplicate_or_fabricated_alt() {
        let mail = html(
            r##"<table width="100%"><tr><td width="48PX"><img width="16px" height="16" src="https://assets.example.org/icon.png"><img width="16" height="16" alt="" src="https://assets.example.org/flag.png"></td>
        <td style='font-family:"PingFang SC",
        "Segoe UI",sans-serif;color:rgb(40,40,40) !important;background:url(https://bad.invalid/icon)'>
        状态<img alt="成功 &amp; 通过" src="https://assets.example.org/ok.png" style="width:16px;height:16px" onerror="bad()"></td></tr></table>"##,
        );
        let doc = mail.web.unwrap();
        let blocked = doc.materialize(|_, _| None).unwrap();
        let approved = doc.materialize(|_, _| Some(1)).unwrap();
        assert_eq!(blocked, approved.replace(r#" src="1.png""#, ""));
        // 背景图占用独立的授权槽位，不应作为行内图标参与排版。
        assert_eq!(doc.images.len(), 4);
        assert_eq!(blocked.matches("data-owl-bg").count(), 1);
        assert_eq!(blocked.matches(" alt=").count(), 3);
        assert_eq!(blocked.matches(r#" alt="""#).count(), 2);
        for expected in [
            r#"width="100%""#,
            r#"width="48""#,
            r#"width="16" height="16""#,
            "font-family:'PingFang SC'",
            "color:rgb(40,40,40) !important",
            "成功 &amp; 通过",
        ] {
            assert!(blocked.contains(expected), "{blocked}");
        }
        for forbidden in ["图片未加载", "url(", "https://", "onerror", "src="] {
            assert!(!blocked.contains(forbidden), "{blocked}");
        }
    }

    /// 响应式内容的每个资源都需通过访问检查。
    #[test]
    fn web_keeps_responsive_layout_but_gates_every_resource() {
        let mail = html(
            r##"<head><style>.top {display:flex;gap:12px;background:url(https://bad.example/x)} @media screen and (max-width:550px){.top{flex-direction:column}}</style></head><div class="top"><table cellspacing="0"><tr><td colspan="2">通知 🦉</td></tr></table><img src="https://cdn.example.org/logo.png" alt="图标" width="60" onerror="oops()"><img width="1" height="1" src="https://bad.example/x.png"><a href="https://bad.example/" style="color:#222;position:fixed">详情</a></div>"##,
        );
        let doc = mail.web.unwrap();
        assert_eq!(doc.images.len(), 1);
        let blocked = doc.materialize(|_, _| None).unwrap();
        for expected in [
            "display:flex;gap:12px",
            "@media screen and (max-width:550px)",
            "flex-direction:column",
            "colspan=\"2\"",
            "通知 🦉",
            "color:#222",
        ] {
            assert!(blocked.contains(expected), "{blocked}");
        }
        for forbidden in ["src=", "href=", "onerror", "example", "position:", "url("] {
            assert!(!blocked.contains(forbidden), "{blocked}");
        }
        let granted = doc
            .materialize(|source, i| {
                assert!(matches!(source, ImageSource::Remote(host) if host == "cdn.example.org"));
                assert_eq!(i, 0);
                Some(7)
            })
            .unwrap();
        assert!(granted.contains("<img src=\"7.png\""));
        assert_eq!(blocked, doc.materialize(|_, _| None).unwrap());
        let mut bad = (*doc).clone();
        bad.images[0].0 = 2;
        assert!(bad.materialize(|_, _| Some(1)).is_none());
        bad.images.clear();
        bad.version = 0;
        assert!(bad.materialize(|_, _| None).is_none());
    }

    /// 静态布局保留表格文字并排除主动内容。
    #[test]
    fn static_layout_preserves_table_runs_and_excludes_active_content() {
        let mail = html(
            r##"<head><style>.lead {color:#258; font-family:Georgia; font-size:18px} .secret {display:none}</style></head><table bgcolor="#ffffff"><tr><th colspan="2">价目</th></tr><tr><td class="lead">数量 <b>12</b></td><td>合计</td></tr></table><span class="secret">hidden-value<img src="https://i.example/report.png?private"/></span><script>script-value</script><form><button>form-value</button></form><a href="https://a.example/?secret-value" onclick="event-value">链接</a>"##,
        );
        let facts = mail.html_signals.as_ref().unwrap();
        assert!(facts.risks.contains(&Risk::Active));
        assert!(facts.resources.iter().any(|r| r.kind == Kind::Tracker));
        let Some(Body::Html(nodes)) = mail.reading.as_deref() else {
            panic!()
        };
        let Node::Group(Block::Table, style, rows) = &nodes[0] else {
            panic!()
        };
        assert_eq!(style.background, Some(0xffffff));
        let Node::Group(Block::Row, _, head) = &rows[0] else {
            panic!()
        };
        assert!(matches!(head[0], Node::Group(Block::Cell(2), _, _)));
        let Node::Group(Block::Row, _, cells) = &rows[1] else {
            panic!()
        };
        let Node::Group(Block::Cell(1), _, children) = &cells[0] else {
            panic!()
        };
        let Node::Line(runs) = &children[0] else {
            panic!()
        };
        assert_eq!(runs[0].font.color, 0x225588);
        assert_eq!(runs[0].font.family, Some(Family::Georgia));
        assert_eq!(runs[0].font.size, 18);
        assert!(runs[1].font.bold);
        let layout = format!("{nodes:?} {}", mail.web.as_ref().unwrap().markup);
        for absent in [
            "hidden-value",
            "script-value",
            "event-value",
            "form-value",
            "secret-value",
            "private",
            "https:",
        ] {
            assert!(!layout.contains(absent));
        }
    }

    /// 下载索引与原始图片顺序保持一致。
    #[test]
    fn original_image_order_and_promotion_match_download_indices() {
        let m = html(
            "A<img src='https://i.example/first?token=one'>B<img src='https://i.example/b'>C<img src='https://i.example/first?token=one' style='display:none'>D<img src='https://i.example/b'>",
        );
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            panic!()
        };
        // 隐藏图片两侧的文字可能合并为一个文本块，只校验可见内容顺序。
        let mut order = String::new();
        for node in nodes {
            match node {
                Node::Line(runs) => {
                    for run in runs {
                        order.push_str(&run.text)
                    }
                }
                Node::Image {
                    source: ImageSource::Remote(host),
                    index: 0,
                    ..
                } if host == "i.example" => order.push('▧'),
                _ => panic!("unexpected node: {node:?}"),
            }
        }
        assert_eq!(order, "AB▧CD▧");
        assert!(!format!("{nodes:?}").contains("token"));
    }

    /// 信内图片应关联本地附件且不联网。
    #[test]
    fn embedded_picture_is_bound_to_local_mime_file_and_not_a_remote_request() {
        let m=decode(b"Content-Type: multipart/related; boundary=owl\r\n\r\n--owl\r\nContent-Type: text/html\r\n\r\n<p>Logo<img src='cid:art'></p>\r\n--owl\r\nContent-Type: image/png\r\nContent-ID: <art>\r\nContent-Disposition: inline; filename=logo.png\r\n\r\nplaceholder\r\n--owl--\r\n").unwrap();
        assert!(!m.has_remote_images());
        assert_eq!(m.files.len(), 1);
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            panic!()
        };
        let Node::Group(_, _, parts) = &nodes[0] else {
            panic!()
        };
        assert!(matches!(
            parts[1],
            Node::Image {
                source: ImageSource::Embedded,
                index: 0,
                ..
            }
        ));
        assert!(crate::remote::normalize(b"placeholder").is_err());
    }

    /// 限制模板尺寸并移除主动标记。
    #[test]
    fn bounded_template_geometry_survives_without_active_html() {
        use owl_core::model::reading::Width;
        let mail = html(
            r##"<div style="display:flex;gap:8px;max-width:1200px;padding:2% 12px;margin:0 auto;border-bottom:1px solid #eee"><div style="float:left;width:20%">品牌</div><a style="display:inline-block;width:70%;line-height:150%;font-size:12px" href="https://example.org/private">产品</a></div><table cellpadding="0"><tr><td>正文</td></tr></table>"##,
        );
        let Some(Body::Html(nodes)) = mail.reading.as_deref() else {
            panic!()
        };
        let Node::Group(Block::Section, style, columns) = &nodes[0] else {
            panic!()
        };
        let l = style.layout.as_deref().unwrap();
        assert!(l.horizontal && l.centered);
        assert!(matches!(l.max_width, Some(Width::Px(1200))));
        assert_eq!(l.gap, 8);
        assert_eq!(l.padding_percent, [2, 0, 2, 0]);
        assert_eq!(style.padding, [0, 12, 0, 12]);
        assert_eq!(l.edges[2], Some(0xeeeeee));
        assert_eq!(columns.len(), 2);
        for n in columns {
            assert!(
                matches!(n,Node::Group(Block::Section,s,_) if s.layout.as_deref().unwrap().inline)
            );
        }
        assert!(!format!("{nodes:?}").contains("private"));
        let Node::Group(Block::Table, _, rows) = &nodes[1] else {
            panic!()
        };
        let Node::Group(Block::Row, _, cells) = &rows[0] else {
            panic!()
        };
        assert!(
            matches!(&cells[0],Node::Group(Block::Cell(_),s,_) if s.layout.as_deref().unwrap().flush)
        );
    }
    /// 嵌套过深或无有效内容时降级为纯文本。
    #[test]
    fn excessive_nesting_and_empty_markup_fall_back_to_text() {
        for s in [
            "<div>".repeat(50) + "safe",
            "<style>.empty{color:green}</style>".into(),
        ] {
            assert!(matches!(html(&s).reading.as_deref(), Some(Body::Fallback)));
        }
        let plain = decode(b"Content-Type: text/plain\r\n\r\n<b>plain</b>").unwrap();
        assert!(matches!(plain.reading.as_deref(), Some(Body::Plain)));
        assert_eq!(plain.body, "<b>plain</b>");
    }
}

/// 接收链接只保存稳定槽位。
#[test]
fn received_links_keep_only_stable_slots() {
    use owl_core::model::reading::{Body, Node};
    let raw=b"Content-Type: text/html\r\n\r\n<a href='https://example.org/secret'>one</a><a href='https://example.org/b'><b>two</b></a><a href='https://example.org/secret'>three</a> tail";
    let msg = mail_parser::MessageParser::default().parse(raw).unwrap();
    let src = sources(&msg);
    assert_eq!(src.links.len(), 2);
    assert!(!format!("{:?}", src.reading).contains("secret"));
    let Body::Html(nodes) = src.reading.as_ref() else {
        panic!()
    };
    let Node::Line(runs) = &nodes[0] else {
        panic!()
    };
    assert_eq!(
        runs.iter().map(|r| r.anchor).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(0), None]
    );
}
