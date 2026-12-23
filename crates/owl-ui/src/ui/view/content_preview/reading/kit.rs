//! 只向 GPUI Kit 提交由排版树生成的文本标记。地址不进入组件，图片由宿主单独绘制。
use super::*;
use gpui_kit::base::text::TextView;
use model::reading::Font;
use std::fmt::Write;

#[derive(Clone, Debug)]
enum Target {
    Visible(String),
    Original(u8, String),
}

#[derive(Default)]
struct Paragraph {
    html: String,
    gap: f32,
    ink: Option<u32>,
    width: Option<f32>,
    used: f32,
    size: f32,
    targets: Vec<Target>,
}

impl Paragraph {
    fn runs(&mut self, runs: &[Run], prefix: usize) {
        for (i, r) in runs.iter().enumerate() {
            let text = if i == 0 { &r.text[prefix..] } else { &r.text };
            if !text.is_empty() {
                self.append(text, r.font, r.anchor, r.href.as_deref());
            }
        }
    }

    fn paragraph(&mut self, runs: &[Run]) {
        self.used = 0.;
        self.html.push_str("<p>");
        self.runs(runs, 0);
        self.html.push_str("</p>");
    }

    fn escape(&mut self, value: &str) {
        for ch in value.chars() {
            if self.width.is_some() {
                if ch == '\n' {
                    self.used = 0.
                } else {
                    self.used += document::advance(ch, self.size);
                }
            }
            match ch {
                '<' => self.html.push_str("&lt;"),
                '>' => self.html.push_str("&gt;"),
                '&' => self.html.push_str("&amp;"),
                '\n' => self.html.push_str("<br>"),
                '\r' => (),
                _ => self.html.push(ch),
            }
        }
    }

    fn link(&mut self, label: &str, target: Target) {
        // 在文字之后剩余空间仅够放协议或半个短标签时，整段链接另起一行。
        if let Some(width) = self.width
            && document::break_before_link(label, self.size, self.used, width)
        {
            self.html.push_str("<br>");
            self.used = 0.;
        }
        let _ = write!(self.html, "<a href=\"{}\">", self.targets.len());
        self.targets.push(target);
        self.escape(label);
        self.html.push_str("</a>");
    }

    fn append(&mut self, text: &str, font: Font, anchor: Option<u8>, href: Option<&str>) {
        self.size = f32::from(font.size);
        let tags = [
            (font.bold, "b"),
            (font.italic, "i"),
            // TextView 已为链接绘制细下划线，避免叠加普通文字的下划线。
            (font.underline && anchor.is_none() && href.is_none(), "u"),
            (font.strike, "s"),
        ];
        for (_, tag) in tags.iter().filter(|t| t.0) {
            let _ = write!(self.html, "<{tag}>");
        }
        if let Some(bg) = font.background {
            let _ = write!(self.html, "<mark color=\"#{bg:06x}\">");
        }
        if anchor.is_some() && font.color != 0x2563c7 && self.ink.is_none() {
            self.ink = Some(font.color);
        }
        if let Some(slot) = anchor {
            self.link(text, Target::Original(slot, text.to_owned()));
        } else if let Some(address) = href {
            self.link(text, Target::Visible(address.to_owned()));
        } else {
            let mut pos = 0;
            for range in model::reading::visible_urls(text) {
                self.escape(&text[pos..range.start]);
                pos = range.end;
                let value = &text[range];
                let address = if value.to_ascii_lowercase().starts_with("www.") {
                    format!("https://{value}")
                } else {
                    value.to_owned()
                };
                self.link(value, Target::Visible(address));
            }
            self.escape(&text[pos..]);
        }
        if font.background.is_some() {
            self.html.push_str("</mark>");
        }
        for (_, tag) in tags.iter().rev().filter(|t| t.0) {
            let _ = write!(self.html, "</{tag}>");
        }
    }
}

// 单个 Kit 文本组件共用基准字形。只在明确换行且字体不同的地方分段，保持链接完整。
fn different_lines(runs: &[Run]) -> bool {
    runs.windows(2).any(|r| {
        let (a, b) = (r[0].font, r[1].font);
        (a.size, a.family, a.color) != (b.size, b.family, b.color)
    }) && runs.iter().any(|r| r.text.contains('\n'))
        && !runs
            .iter()
            .any(|r| r.text.contains('\n') && (r.anchor.is_some() || r.href.is_some()))
        && runs
            .iter()
            .map(|r| r.text.matches('\n').count())
            .sum::<usize>()
            <= 48
}

fn representative(runs: &[Run]) -> Font {
    runs.iter()
        .filter(|r| r.anchor.is_none())
        .max_by_key(|r| r.text.len())
        .or(runs.first())
        .map(|r| r.font)
        .unwrap_or_default()
}

// 同一 TextView 共享正文的字体、颜色与行高。只合并无需独立盒模型的相邻同类段落。
// 仍在各段内部编码强调、换行与链接，整组使用一张目标表。
fn prose(node: &Node) -> Option<(Block, &LayoutStyle, &[Run])> {
    let Node::Group(kind @ (Block::Paragraph | Block::Section), s, children) = node else {
        return None;
    };
    let [Node::Line(runs)] = children.as_slice() else {
        return None;
    };
    (!different_lines(runs)
        && s.layout.is_none()
        && s.padding == [0; 4]
        && s.background.is_none()
        && s.border.is_none()
        && s.left_accent.is_none()
        && s.width.is_none()
        && s.radius == 0
        && runs.iter().any(|r| !r.text.trim().is_empty()))
    .then_some((*kind, s, runs))
}

fn continuous(
    nodes: &[Node],
    width: Option<f32>,
) -> Option<(usize, Paragraph, Font, &LayoutStyle)> {
    let (kind, style, first) = prose(nodes.first()?)?;
    let font = representative(first);
    let mut p = Paragraph {
        width,
        gap: if kind == Block::Paragraph && style.line_height == 0 {
            0.5
        } else {
            0.
        },
        ..Default::default()
    };
    p.paragraph(first);
    let mut count = 1;
    for node in &nodes[1..] {
        let Some((next, s, runs)) = prose(node) else {
            break;
        };
        let f = representative(runs);
        if kind != next
            || s.line_height != style.line_height
            || s.align != style.align
            || (font.family, font.size, font.color) != (f.family, f.size, f.color)
        {
            break;
        }
        p.paragraph(runs);
        count += 1;
    }
    Some((count, p, font, style))
}

#[derive(Clone)]
struct Message(String, String, String);
impl Message {
    fn current<'a>(&self, owl: &'a Owl) -> Option<&'a Mail> {
        owl.selected_mail().filter(|m| {
            m.owner == self.0
                && m.id == self.1
                && m.message_id == self.2
                && !m.restricted()
                && m.folder != Folder::Spam
        })
    }
    fn allowed(&self, owl: &Owl, l: &Link) -> bool {
        l.visit
            && self.current(owl).is_some_and(|m| {
                !matches!(
                    owl.content_decision(m, &Item::new(Kind::Link, &l.host)),
                    Decision::Locked | Decision::Block
                )
            })
    }
}

pub(in super::super) struct Reader {
    owner: WeakEntity<Owl>,
    key: Arc<Message>,
    seq: usize,
    pub(super) width: Option<f32>,
}

impl Reader {
    pub(in super::super) fn new(m: &Mail, cx: &Context<Owl>) -> Self {
        Self {
            owner: cx.weak_entity(),
            key: Arc::new(Message(m.owner.clone(), m.id.clone(), m.message_id.clone())),
            seq: 0,
            width: None,
        }
    }

    pub(in super::super) fn plain(&mut self, s: &str) -> Div {
        let mut p = Paragraph::default();
        let font = Font {
            color: 0xe8e8ea,
            ..Default::default()
        };
        p.append(s, font, None, None);
        self.view(
            p,
            font,
            &LayoutStyle {
                line_height: 25,
                ..Default::default()
            },
            true,
            None,
        )
    }
    pub(super) fn nav_item(&mut self, run: &Run, style: &LayoutStyle) -> Div {
        let mut p = Paragraph::default();
        p.append(&run.text, run.font, run.anchor, run.href.as_deref());
        self.view(p, run.font, style, false, Some(run.font.color))
    }

    pub(super) fn paragraphs(&mut self, nodes: &[Node]) -> Option<(usize, Div)> {
        let (count, p, font, style) = continuous(nodes, self.width)?;
        let padded = p.gap > 0.;
        let view = self
            .view(p, font, style, false, None)
            .when(padded, |v| v.py_1());
        Some((count, view))
    }

    pub(super) fn line_after(&mut self, runs: &[Run], style: &LayoutStyle, prefix: usize) -> Div {
        if prefix == 0 && different_lines(runs) {
            let mut view = v_flex().min_w_0().w_full();
            let mut line = Vec::new();
            for r in runs {
                for (i, part) in r.text.split('\n').enumerate() {
                    if i != 0 {
                        view = view.child(if line.is_empty() {
                            div().h(px(prose::line_height(r.font.size as f32, style)))
                        } else {
                            self.line_after(&line, style, 0)
                        });
                        line.clear();
                    }
                    if !part.is_empty() {
                        line.push(Run {
                            text: part.to_owned(),
                            font: r.font,
                            anchor: r.anchor,
                            href: r.href.clone(),
                        });
                    }
                }
            }
            return view.when(!line.is_empty(), |v| {
                v.child(self.line_after(&line, style, 0))
            });
        }
        let mut p = Paragraph {
            width: self.width,
            ..Default::default()
        };
        p.runs(runs, prefix);
        self.view(p, representative(runs), style, false, None)
    }

    fn view(
        &mut self,
        p: Paragraph,
        font: Font,
        style: &LayoutStyle,
        dark: bool,
        link_color: Option<u32>,
    ) -> Div {
        self.seq += 1;
        let key = self.key.clone();
        let owner = self.owner.clone();
        let size = font.size.clamp(10, 42) as f32;
        let height = prose::line_height(size, style);

        let id = SharedString::from(format!(
            "mail-{:?}",
            (&key.0, &key.1, &key.2, self.seq, dark)
        ));
        let view = document::read_only(
            TextView::html(id, p.html),
            document::typography(dark, font.color, link_color.or(p.ink), p.gap),
        )
        .on_link_click(move |slot, event, w, cx| {
            if event.is_secondary() {
                return;
            }
            let Some(target) = slot.parse::<usize>().ok().and_then(|n| p.targets.get(n)) else {
                return;
            };
            let _ = owner.update(cx, |this, cx| {
                this.follow_mail_link(key.clone(), target, w, cx)
            });
        });
        document::frame(size, height)
            .text_color(rgb(font.color))
            .when_some(font.family, |d, f| d.font_family(family(f)))
            .when(style.align == Align::Right, |d| d.text_right())
            .when(style.align == Align::Center, |d| d.text_center())
            .child(view)
    }
}

fn original(src: &Sources, index: u8, label: &str) -> Option<Link> {
    fn contains(nodes: &[Node], index: u8, label: &str) -> bool {
        nodes.iter().any(|n| match n {
            Node::Line(runs) => runs
                .iter()
                .any(|r| r.anchor == Some(index) && r.text == label),
            Node::Group(_, _, children) => contains(children, index, label),
            _ => false,
        })
    }
    let Body::Html(nodes) = &src.reading else {
        return None;
    };
    if !contains(nodes, index, label) {
        return None;
    }
    src.links.get(index as usize).cloned()
}
impl Owl {
    fn follow_mail_link(
        &mut self,
        key: Arc<Message>,
        target: &Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = key.current(self) else { return };
        let (slot, label) = match target {
            Target::Visible(url) => {
                self.confirm_mail_link(key, Link::inspect(url), w, cx);
                return;
            }
            Target::Original(slot, label) => (*slot, label),
        };
        if let Some(src) = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m))
            .and_then(|p| p.sources.as_ref())
        {
            self.confirm_mail_link(key, original(src, slot, label), w, cx);
            return;
        }
        let Some(account) = self
            .profiles
            .owner(m)
            .filter(|a| {
                protocol::simulated(a)
                    || (self.profiles.vault.contains_key(&m.owner)
                        && owl_app::link::Location::original(&m.id).is_some())
            })
            .cloned()
        else {
            self.status = "无法核对原信中的链接，请检查邮箱授权".into();
            cx.notify();
            return;
        };
        if self.busy {
            return;
        }
        // 复用当前阅读会话，换信即取消。来源查找不得引发重复的邮箱授权提示。
        let mut preview = Preview::new(m);
        preview.reader = true;
        let panel = self.content_preview.get_or_insert(preview);
        if !panel.reader || panel.key.0 != key.0 || panel.key.1 != key.1 || panel.loading.is_some()
        {
            self.status = "正在核对邮件来源，请稍后再试".into();
            cx.notify();
            return;
        }
        let token = panel.token;
        let job = self.runtime.spawn(image_sources(
            self.db.clone(),
            self.runtime.clone(),
            account,
            key.1.clone(),
            key.2.clone(),
        ));
        panel.loading = Some(job.abort_handle());
        let label = label.clone();
        self.status = "正在核对原信链接…".into();
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let source = job.await.ok().and_then(Result::ok);
            let _ = this.update_in(cx, |this, w, cx| {
                let Some(panel) = this.content_preview.as_mut().filter(|p| p.token == token) else {
                    return;
                };
                panel.loading = None;
                let Some(mail) = key.current(this) else {
                    return;
                };
                let link = source.as_ref().and_then(|s| original(s, slot, &label));
                // 只有排版与缓存一致时才能复用来源，避免将已授权的图片套到另一份排版上。
                if let Some(src) = source.filter(|s| s.web.is_some() && s.web == mail.web)
                    && let Some(p) = this.content_preview.as_mut()
                {
                    p.sources = Some(Arc::new(src));
                }
                this.confirm_mail_link(key, link, w, cx);
            });
        })
        .detach();
    }

    fn confirm_mail_link(
        &mut self,
        key: Arc<Message>,
        link: Option<Link>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = link.filter(|l| key.allowed(self, l)) else {
            self.status = "链接受限或无法核对，请在安全中心查看".into();
            cx.notify();
            return;
        };
        self.status = "请核对实际链接地址".into();
        cx.notify();
        let result = w.prompt(
            PromptLevel::Info,
            &format!("在浏览器中打开 {}？", link.host),
            Some(&link.address),
            &["取消", "打开链接"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let confirmed = matches!(result.await, Ok(1));
            let _ = this.update(cx, |this, cx| {
                if key.current(this).is_none() {
                    return;
                }
                this.status = if confirmed && key.allowed(this, &link) {
                    this.record_content(
                        (key.0.clone(), key.1.clone()),
                        Kind::Link,
                        "确认打开外部链接",
                        cx,
                    );
                    cx.open_url(&link.address);
                    "已请求浏览器打开链接"
                } else {
                    "未打开链接"
                }
                .into();
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Body, Font, Link, Node, Paragraph, Run, Sources, Target, original};
    #[test]
    fn links_use_kit_decoration_without_changing_the_verification_label() {
        let mut p = Paragraph::default();
        let font = Font {
            underline: true,
            ..Default::default()
        };
        p.append("正文", font, None, None);
        p.append("查看详情", font, Some(3), None);
        assert_eq!(p.html, r#"<u>正文</u><a href="0">查看详情</a>"#);
        assert!(matches!(&p.targets[0], Target::Original(3, label) if label == "查看详情"));
    }

    #[test]
    fn hidden_links_require_matching_label_and_slot() {
        let mut src = Sources::default();
        src.links
            .push(Link::inspect("https://example.org/docs").unwrap());
        src.reading = Body::Html(vec![Node::Line(vec![Run {
            font: Font::default(),
            text: "详情".into(),
            anchor: Some(0),
            href: None,
        }])]);
        assert!(original(&src, 0, "详情").unwrap().visit);
        assert!(original(&src, 0, "其他内容").is_none());
        assert!(original(&src, 1, "详情").is_none());
    }
    #[test]
    fn kit_never_receives_untrusted_tags_or_urls_as_destinations() {
        let mut p = Paragraph::default();
        p.append(
            "<img src='x'> &\nwww.example.org",
            Font::default(),
            None,
            None,
        );
        p.append("详情", Font::default(), Some(3), None);
        assert_eq!(
            p.html,
            "&lt;img src='x'&gt; &amp;<br><a href=\"0\">www.example.org</a><a href=\"1\">详情</a>"
        );
        assert!(matches!(&p.targets[0],Target::Visible(u) if u=="https://www.example.org"));
        assert!(matches!(&p.targets[1], Target::Original(3, _)));
    }
}

#[cfg(test)]
mod document_tests {
    use super::{Block, Font, LayoutStyle, Node, Run, Target, continuous};

    fn paragraph(text: &str, anchor: Option<u8>) -> Node {
        Node::Group(
            Block::Paragraph,
            LayoutStyle::default(),
            vec![Node::Line(vec![Run {
                text: text.into(),
                anchor,
                href: None,
                font: Font::default(),
            }])],
        )
    }

    #[test]
    fn one_kit_document_uses_distinct_verified_slots_across_paragraphs() {
        let nodes = [
            paragraph("<img>", None),
            paragraph("详情", Some(5)),
            paragraph("详情", Some(1)),
            Node::Divider,
            paragraph("后记", None),
        ];
        let (count, p, ..) = continuous(&nodes, None).unwrap();
        assert_eq!(count, 3);
        assert_eq!(
            p.html,
            r#"<p>&lt;img&gt;</p><p><a href="0">详情</a></p><p><a href="1">详情</a></p>"#
        );
        assert!(matches!(
            &p.targets[..],
            [Target::Original(5, _), Target::Original(1, _)]
        ));
        assert_eq!(p.gap, 0.5);
    }

    #[test]
    fn spacing_typography_and_box_boundaries_are_not_flattened() {
        let first = paragraph("甲", None);
        let mut second = paragraph("乙", None);
        let mut decorated = second.clone();
        if let Node::Group(_, style, _) = &mut decorated {
            style.layout_mut().margin[0] = 10;
        }
        if let Node::Group(_, _, children) = &mut second
            && let Node::Line(runs) = &mut children[0]
        {
            runs[0].font.size = 20;
        }
        for boundary in [second, decorated, paragraph(" ", None), Node::Divider] {
            assert_eq!(
                continuous(&[first.clone(), boundary, first.clone()], None)
                    .unwrap()
                    .0,
                1
            );
        }
    }
}
