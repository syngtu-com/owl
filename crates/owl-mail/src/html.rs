//! 安全信号和原生排版使用同一次分词。同步时不保存原始 HTML 和资源地址。
//! @author Andersen
mod css;
mod reading;
mod rebuild;
pub use rebuild::LayoutCache;
mod style;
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
    /// 已识别的信内资源。
    embedded: std::collections::HashMap<String, usize>,
    /// 记录图片及链接的访问来源。
    sources: Sources,
    /// 正在收集文字的链接。
    anchor: Option<(String, String)>,
}
impl Collector {
    /// 收尾当前标签并完成风险核对。
    fn close(&mut self) {
        if let Some((host, label)) = self.anchor.take() {
            self.facts.anchor(&host, &label);
        }
    }
    /// 登记图片来源与排版位置。
    fn image(&mut self, value: &str, hidden: bool, tag: &Tag) {
        let s = value.trim();
        if !hidden
            && tag.name.as_ref() == "img"
            && let Some(cid) = s.strip_prefix("cid:")
            && let Some(&index) = self.embedded.get(cid.trim_matches(['<', '>']))
        {
            self.web.image(tag, ImageSource::Embedded, index);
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
            let mark = self.sources.mark_count();
            self.sources.add(kind, s);
            if self.sources.mark_count() > mark {
                if !hidden
                    && tag.name.as_ref() == "img"
                    && let Some(src) = style::attr(tag, "src")
                    && src == s
                {
                    self.web
                        .image(tag, ImageSource::Remote(String::new()), mark);
                }
                self.builder
                    .picture(ImageSource::Remote(String::new()), mark, tag);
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
                self.web.text(&text, self.builder.hidden());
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
                if tag.kind == EndTag {
                    self.web.end(name, self.builder.hidden());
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
                self.web.open(&tag, hidden);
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
                            self.image(v, hidden, &tag)
                        }
                        ("img" | "source", "srcset") => {
                            for part in v.split(',') {
                                if let Some(url) = part.split_whitespace().next() {
                                    self.image(url, hidden, &tag);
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
    parse(msg, &super::attachment_parts(msg)).1
}
/// 解析并生成可阅读的正文。
pub(super) fn parse(msg: &Message<'_>, parts: &[(usize, bool)]) -> (Option<Findings>, Sources) {
    let mut sink = Collector::default();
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
    }
    sink.sources.reading = if sink.facts.risks.contains(&Risk::Incomplete) {
        owl_core::model::reading::Body::Fallback
    } else {
        sink.builder.finish(&sink.sources, html)
    };
    if matches!(
        sink.sources.reading,
        owl_core::model::reading::Body::Html(_)
    ) {
        sink.sources.web = sink.web.finish(&sink.sources).map(Into::into);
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
    let Body::Html(nodes) = src.reading else {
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
