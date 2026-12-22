//! HTML 转纯文本时只保留非敏感的结构特征，避免保存 HTML 或加载外部资源。
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
};
use mail_parser::{Message, PartType};
use owl_core::safety::{Findings, Risk};

#[derive(Default)]
struct Collector {
    facts: Findings,
    sources: Option<crate::remote::Sources>,
    anchor: Option<(String, String)>,
}
impl Collector {
    fn close(&mut self) {
        if let Some((host, label)) = self.anchor.take() {
            self.facts.anchor(&host, &label);
        }
    }
    fn image(&mut self, value: &str) {
        let s = value.trim();
        if s.starts_with("//")
            || ["https:", "http:"].iter().any(|prefix| {
                s.get(..prefix.len())
                    .is_some_and(|v| v.eq_ignore_ascii_case(prefix))
            })
        {
            self.facts.remote_images = true;
            if let Some(sources) = &mut self.sources {
                sources.add(s);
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
    type Handle = ();
    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            CharacterTokens(text) => {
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
                    return TokenSinkResult::Continue;
                }
                if matches!(name, "script" | "iframe" | "object" | "embed" | "form") {
                    self.facts.risks.insert(Risk::Active);
                }
                for a in tag.attrs {
                    let v = a.value.as_ref();
                    match (name, a.name.local.as_ref()) {
                        ("a", "href") => {
                            self.anchor = self.facts.link(v).map(|h| (h, String::new()))
                        }
                        ("img" | "image" | "input", "src" | "href") | (_, "background") => {
                            self.image(v)
                        }
                        ("img" | "source", "srcset") => {
                            for part in v.split(',') {
                                if let Some(url) = part.split_whitespace().next() {
                                    self.image(url);
                                }
                            }
                        }
                        (_, "href" | "src" | "action") => {
                            self.facts.link(v);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

pub fn signals(msg: &Message<'_>) -> Option<Findings> {
    let facts = collect(msg, Collector::default()).facts;
    (facts != Findings::default()).then_some(facts)
}

/// 只在用户主动查看来源时收集地址。常规同步不保存地址。
pub(super) fn sources(msg: &Message<'_>) -> crate::remote::Sources {
    collect(
        msg,
        Collector {
            sources: Some(Default::default()),
            ..Default::default()
        },
    )
    .sources
    .unwrap_or_default()
}

fn collect(msg: &Message<'_>, mut sink: Collector) -> Collector {
    let mut remaining = 512 * 1024;
    for part in msg.html_bodies() {
        let PartType::Html(raw) = &part.body else {
            continue;
        };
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
    }
    sink
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;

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
    #[test]
    fn ordinary_remote_image_is_an_advisory_only() {
        let m =
            decode(b"Content-Type: text/html\r\n\r\n<img src='https://images.example/photo.jpg'>")
                .unwrap();
        let f = m.html_signals.unwrap();
        assert!(f.remote_images && !f.blocked());
    }

    #[test]
    fn inline_images_and_matching_hosts_are_not_remote_alerts() {
        let m=decode(b"Content-Type: text/html\r\n\r\n<img src='cid:one'><a href='https://example.com/a'>https://example.com</a>").unwrap();
        assert!(m.html_signals.is_none());
    }
}
