//! 只向 GPUI Kit 提交由排版树生成的文本标记。地址不进入组件，图片由宿主单独绘制。
//! @author Andersen
use super::*;
mod measured;
mod wrap;
use gpui_kit::base::text::TextView;
use measured::Part;
use model::reading::Font;
use std::fmt::Write;
use std::rc::Rc;

/// 点击文字后需要核验的链接类型。
#[derive(Clone, Debug)]
enum Target {
    /// 可见文字本身包含的网址。
    Visible(String),
    /// 以原始槽位和标签查找真实目标。
    Original(u8, String),
}

/// 提交给只读组件的段落内容。
#[derive(Default)]
struct Paragraph {
    /// 由受控片段生成的显示标记。
    html: String,
    /// 相邻文字的间隔。
    gap: f32,
    /// 可选的正文默认色。
    ink: Option<u32>,
    /// 每个可点击位置对应的待核验目标。
    targets: Vec<Target>,
}

/// 将连续文字划分为普通内容和链接片段。
fn segments(
    text: &str,
    anchor: Option<u8>,
    href: Option<&str>,
    mut emit: impl FnMut(&str, Option<Target>),
) {
    if let Some(slot) = anchor {
        emit(text, Some(Target::Original(slot, text.to_owned())));
    } else if let Some(address) = href {
        emit(text, Some(Target::Visible(address.to_owned())));
    } else {
        let mut pos = 0;
        for range in model::reading::visible_urls(text) {
            emit(&text[pos..range.start], None);
            pos = range.end;
            let value = &text[range];
            let address = if value.to_ascii_lowercase().starts_with("www.") {
                format!("https://{value}")
            } else {
                value.to_owned()
            };
            emit(value, Some(Target::Visible(address)));
        }
        emit(&text[pos..], None);
    }
}

impl Paragraph {
    /// 追加指定前缀以后的行内片段。
    fn runs(&mut self, runs: &[Run], prefix: usize) {
        for (i, r) in runs.iter().enumerate() {
            let text = if i == 0 { &r.text[prefix..] } else { &r.text };
            if !text.is_empty() {
                self.append(text, r.font, r.anchor, r.href.as_deref());
            }
        }
    }

    /// 按顺序合并一段原信文字。
    fn paragraph(&mut self, runs: &[Run]) {
        self.html.push_str("<p>");
        self.runs(runs, 0);
        self.html.push_str("</p>");
    }

    /// 转义禁止解释为布局标记的字符。
    fn escape(&mut self, value: &str) {
        for ch in value.chars() {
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

    /// 仅以内部编号关联链接标签与目标。
    fn link(&mut self, label: &str, target: Target) {
        let _ = write!(self.html, "<a href=\"{}\">", self.targets.len());
        self.targets.push(target);
        self.escape(label);
        self.html.push_str("</a>");
    }

    /// 添加文字及必要的字形和链接信息。
    fn append(&mut self, text: &str, font: Font, anchor: Option<u8>, href: Option<&str>) {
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
        segments(text, anchor, href, |s, target| match target {
            Some(t) => self.link(s, t),
            None => self.escape(s),
        });
        if font.background.is_some() {
            self.html.push_str("</mark>");
        }
        for (_, tag) in tags.iter().rev().filter(|t| t.0) {
            let _ = write!(self.html, "</{tag}>");
        }
    }
}

/// 单个 Kit 文本组件共用基准字形。只在明确换行且字体不同的地方分段，保持链接完整。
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

/// 选出决定主要排版尺寸的代表字体。
fn representative(runs: &[Run]) -> Font {
    runs.iter()
        .filter(|r| r.anchor.is_none())
        .max_by_key(|r| r.text.len())
        .or(runs.first())
        .map(|r| r.font)
        .unwrap_or_default()
}

/// 同一 TextView 共享正文的字体、颜色与行高。只合并无需独立盒模型的相邻同类段落。
/// 仍在各段内部编码强调、换行与链接，整组使用一张目标表。
fn prose(node: &Node) -> Option<(Block, &LayoutStyle, &[Run])> {
    let Node::Group(kind @ (Block::Paragraph | Block::Section), s, children) = node else {
        return None;
    };
    let [Node::Line(runs)] = children.as_slice() else {
        return None;
    };
    (s.align == Align::Left
        && !different_lines(runs)
        && !measured::needs(runs)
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

/// 合并可连续选择的相邻段落。
fn continuous(nodes: &[Node]) -> Option<(usize, Paragraph, Font, &LayoutStyle)> {
    let (kind, style, first) = prose(nodes.first()?)?;
    let font = representative(first);
    let mut p = Paragraph {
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

/// 阅读器按所属账号、本地邮件标识和邮件头 Message-ID 核对原信。
#[derive(Clone)]
struct Message(String, String, String);
impl Message {
    /// 确认阅读器仍指向同一邮件。
    fn current<'a>(&self, owl: &'a Owl) -> Option<&'a Mail> {
        owl.selected_mail().filter(|m| {
            m.owner == self.0
                && m.id == self.1
                && m.message_id == self.2
                && !m.restricted()
                && m.folder != Folder::Spam
        })
    }
    /// 复核链接当前是否允许访问。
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

/// 点击时交给宿主执行核验的回调。
type Activate = Arc<dyn Fn(&Target, &mut Window, &mut App) + Send + Sync>;
/// 为单封邮件组织可选择的正文与链接。
pub(in super::super) struct Reader {
    /// 通过宿主处理真实链接目标。
    activate: Activate,
    /// 当前窗口的文本测量上下文。
    system: Option<(Rc<WindowTextSystem>, TextStyle)>,
    /// 防止切换邮件后执行旧点击的身份键。
    key: Arc<Message>,
    /// 为同一原信中的文字区域分配独立序号。
    seq: usize,
}

/// 显式尺寸的小图随相邻文字排版。未加载时沿用原来的受限图片占位。
pub(super) fn mixed(
    nodes: &[Node],
    res: &mut Resources,
    style: &LayoutStyle,
) -> Option<(usize, Div)> {
    if !matches!(
        nodes,
        [Node::Image { .. }, Node::Line(_), ..] | [Node::Line(_), Node::Image { .. }, ..]
    ) {
        return None;
    }
    let mut parts = Vec::new();
    let (mut count, mut total, mut text, mut icon) = (0, 0, false, false);
    for node in nodes.iter().take(32) {
        match node {
            Node::Line(runs) if !runs.iter().any(|r| r.text.contains('\n')) => {
                total += runs.iter().map(|r| r.text.len()).sum::<usize>();
                if total > 16384 {
                    break;
                }
                for r in runs {
                    Part::append(&mut parts, r, &r.text);
                }
                text = true;
            }
            Node::Image {
                source,
                index,
                width: Some(Width::Px(width @ 2..=72)),
                height,
                ..
            } => {
                let Some(image) = res.picture(source, *index) else {
                    break;
                };
                let (x, y) = dimensions(image);
                let w = f32::from(*width);
                let h = height.map(f32::from).unwrap_or(w * y / x);
                if !(2.0..=72.).contains(&h) {
                    break;
                }
                parts.push(Part::icon(image.clone(), w, h));
                icon = true;
            }
            _ => break,
        }
        count += 1;
    }
    if !(text && icon) {
        return None;
    }
    Some((count, res.reader.as_mut()?.measured(parts, style)))
}

impl Reader {
    /// 绑定原信身份及点击处理入口。
    pub(in super::super) fn new(m: &Mail, cx: &Context<Owl>) -> Self {
        let owner = cx.weak_entity();
        let key = Arc::new(Message(m.owner.clone(), m.id.clone(), m.message_id.clone()));
        Self {
            key: key.clone(),
            activate: Arc::new(move |target, w, cx| {
                let _ = owner.update(cx, |this, cx| {
                    this.follow_mail_link(key.clone(), target, w, cx)
                });
            }),
            system: None,
            seq: 0,
        }
    }

    /// 为原始链接提供已核验的译文标签。
    pub(super) fn with_labels(
        mut self,
        labels: std::collections::HashMap<(u8, String), String>,
    ) -> Self {
        if labels.is_empty() {
            return self;
        }
        let original = self.activate;
        self.activate = Arc::new(move |target, w, cx| {
            if let Target::Original(slot, text) = target
                && let Some(source) = labels.get(&(*slot, text.clone()))
            {
                original(&Target::Original(*slot, source.clone()), w, cx)
            } else {
                original(target, w, cx)
            }
        });
        self
    }
    /// 接入当前窗口的文本系统。
    pub(super) fn with_window(mut self, w: &Window) -> Self {
        self.system = Some((w.text_system().clone(), w.text_style()));
        self
    }
    /// 测量单个导航标签的实际显示宽度。
    pub(super) fn label_width(&self, r: &Run) -> f32 {
        let (sys, base) = self
            .system
            .as_ref()
            .expect("navigation is part of HTML reading");
        measured::measure(sys, base, r).ceil() + 2.
    }
    /// 为视觉回归提供受控的点击计数入口。
    #[cfg(all(feature = "visual-tests", debug_assertions))]
    pub(super) fn fixture(w: &Window, click: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        Self {
            activate: Arc::new(move |target, _, _| {
                assert!(matches!(target,Target::Original(0,label) if label=="查看完整说明"));
                click.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }),
            system: None,
            key: Arc::new(Message("visual".into(), String::new(), String::new())),
            seq: 0,
        }
        .with_window(w)
    }
    /// 将纯文本组织为可选择的阅读区。
    pub(in super::super) fn plain(&mut self, s: &str, zoom: i8) -> Div {
        let mut p = Paragraph::default();
        let font = Font {
            size: Font::default().size.saturating_add_signed(zoom * 2),
            color: palette().text,
            ..Default::default()
        };
        p.append(s, font, None, None);
        self.view(
            p,
            font,
            &LayoutStyle {
                line_height: 25u8.saturating_add_signed(zoom * 2),
                ..Default::default()
            },
            palette().dark,
            None,
        )
    }
    /// 绘制独立可核验的导航标签。
    pub(super) fn nav_item(&mut self, run: &Run, style: &LayoutStyle) -> Div {
        let mut p = Paragraph::default();
        p.append(&run.text, run.font, run.anchor, run.href.as_deref());
        self.view(p, run.font, style, false, Some(run.font.color))
    }

    /// 合并适合连续阅读的原信段落。
    pub(super) fn paragraphs(&mut self, nodes: &[Node]) -> Option<(usize, Div)> {
        let (count, p, font, style) = continuous(nodes)?;
        let padded = p.gap > 0.;
        let view = self
            .view(p, font, style, false, None)
            .when(padded, |v| v.py_1());
        Some((count, view))
    }

    /// 跳过已单独绘制的行首标记。
    pub(super) fn line_after(&mut self, runs: &[Run], style: &LayoutStyle, prefix: usize) -> Div {
        if (style.align != Align::Left || measured::needs(runs))
            && runs.iter().map(|r| r.text.len()).sum::<usize>() <= 32768
            && !runs
                .iter()
                .any(|r| r.text.contains('\n') && (r.anchor.is_some() || r.href.is_some()))
            && runs
                .iter()
                .map(|r| r.text.matches('\n').count())
                .sum::<usize>()
                <= 48
        {
            let mut view = v_flex().w_full().min_w_0().flex_shrink_0();
            let mut parts = Vec::new();
            for (index, r) in runs.iter().enumerate() {
                let text = if index == 0 {
                    &r.text[prefix..]
                } else {
                    &r.text
                };
                for (i, s) in text.split('\n').enumerate() {
                    if i > 0 {
                        view = view.child(if parts.is_empty() {
                            div().h(px(prose::line_height(r.font.size as f32, style)))
                        } else {
                            self.measured(std::mem::take(&mut parts), style)
                        });
                    }
                    if !s.is_empty() {
                        Part::append(&mut parts, r, s);
                    }
                }
            }
            if !parts.is_empty() {
                view = view.child(self.measured(parts, style));
            }
            return view;
        }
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
        let mut p = Paragraph::default();
        p.runs(runs, prefix);
        self.view(p, representative(runs), style, false, None)
    }

    /// 构造具有稳定身份和交互回调的只读视图。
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
        let activate = self.activate.clone();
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
            activate(target, w, cx);
        });
        document::frame(size, height)
            .text_color(rgb(font.color))
            .when_some(font.family, |d, f| d.font_family(family(f)))
            .when(style.align == Align::Right, |d| d.text_right())
            .when(style.align == Align::Center, |d| d.text_center())
            .child(view)
    }
}

/// 根据原始编号和可见文字定位真实链接。
fn original(src: &Sources, index: u8, label: &str) -> Option<Link> {
    /// 递归检查编号与标签确实来自原信。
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
    /// 在当前授权范围下准备打开外部链接。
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

    /// 用户确认后再次核对目标再交给系统。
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
    /// 链接样式不得改动校验使用的标签。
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

    /// 隐藏目标的链接须同时匹配文字和槽位。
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
    /// 原始不可信标记与网址不得直接传给组件。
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

    /// 构造用于选区和链接测试的段落。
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

    /// 同一文档的各段链接必须有独立核验位置。
    #[test]
    fn one_kit_document_uses_distinct_verified_slots_across_paragraphs() {
        let nodes = [
            paragraph("<img>", None),
            paragraph("详情", Some(5)),
            paragraph("详情", Some(1)),
            Node::Divider,
            paragraph("后记", None),
        ];
        let (count, p, ..) = continuous(&nodes).unwrap();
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

    /// 合并文档时保留间距、字形和容器边界。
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
                continuous(&[first.clone(), boundary, first.clone()])
                    .unwrap()
                    .0,
                1
            );
        }
    }
}
