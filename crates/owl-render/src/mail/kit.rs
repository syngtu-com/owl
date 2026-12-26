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
pub enum Target {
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

/// 仅缩短显示标签，点击时使用未经改写的目标再次核验。避免查询参数进入选区和无障碍标签。
fn short_label(label: &str) -> std::borrow::Cow<'_, str> {
    let raw = label.trim();
    if !(raw
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || raw
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || raw.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("www.")))
    {
        return label.into();
    }
    let value = raw.split(['?', '#']).next().unwrap_or_default();
    let prefix = value.find("://").map_or(0, |i| i + 3);
    let end = value[prefix..]
        .find('/')
        .map_or(value.len(), |i| prefix + i);
    let authority = &value[..end];
    if authority.contains('@') {
        return "含登录信息的链接".into();
    }
    let limit = if value.len() > 80 || value[end..].split('/').any(|s| s.len() > 32) {
        end
    } else {
        value.len()
    };
    if limit == raw.len() {
        return label.into();
    }
    format!(
        "{}{}…{}",
        &label[..label.len() - label.trim_start().len()],
        &raw[..limit],
        &label[label.trim_end().len()..]
    )
    .into()
}

/// 将连续文字划分为普通内容和链接片段。
fn segments(
    text: &str,
    anchor: Option<u8>,
    href: Option<&str>,
    mut emit: impl FnMut(&str, Option<Target>),
) {
    if let Some(slot) = anchor {
        emit(
            &short_label(text),
            Some(Target::Original(slot, text.to_owned())),
        );
    } else if let Some(address) = href {
        emit(
            &short_label(text),
            Some(Target::Visible(address.to_owned())),
        );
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
            emit(&short_label(value), Some(Target::Visible(address)));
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

/// 当前文档稳定标识，按账号、缓存编号和原信标识隔离选区。
type Message = (String, String, String);
/// 点击时交给宿主执行核验的回调。
type Activate = Arc<dyn Fn(&Target, &mut Window, &mut App) + Send + Sync>;
/// 为单封邮件组织可选择的正文与链接。
pub struct Reader {
    /// 通过宿主处理真实链接目标。
    activate: Activate,
    /// 当前窗口色板。
    colors: Colors,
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
                    // 注释计数等小图标在未授权时保留行内位置，避免把短标签挤到下一行。
                    if *width <= 24 && height.is_none_or(|h| h <= 24) {
                        parts.push(Part::label(
                            "▧ ".into(),
                            Font {
                                size: (*width as u8).clamp(10, 18),
                                color: 0x748192,
                                ..Default::default()
                            },
                        ));
                        icon = true;
                        count += 1;
                        continue;
                    }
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
    /// 绑定本地文档标识和由宿主复核的点击目标。
    pub fn new(
        key: Message,
        colors: Colors,
        activate: impl Fn(&Target, &mut Window, &mut App) + Send + Sync + 'static,
    ) -> Self {
        Self {
            key: Arc::new(key),
            colors,
            activate: Arc::new(activate),
            seq: 0,
            system: None,
        }
    }
    /// 为原始链接提供已核验的译文标签。
    pub fn with_labels(mut self, labels: std::collections::HashMap<(u8, String), String>) -> Self {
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
    pub fn with_window(mut self, w: &Window) -> Self {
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
    /// 用 Kit 无样式按钮提供键盘、焦点、无障碍和完整热区。只把稳定序号和原文交还宿主核验。
    pub(super) fn action_link(
        &mut self,
        slot: u8,
        r: &Run,
        style: &LayoutStyle,
        container: Div,
        max: f32,
    ) -> impl IntoElement + use<> {
        let mut label = r.clone();
        label.text = short_label(r.text.trim()).into_owned();
        let mut width = max;
        let layout = style.layout.as_deref();
        if style.width.is_none() && !layout.is_some_and(|l| l.block) {
            let [_, right, _, left] = style.padding;
            // 两侧保留字形边界，避免不同平台的像素取整让末字换行。
            let extra =
                f32::from(label.font.size) * 0.5 + if style.border.is_some() { 2. } else { 0. };
            width =
                width.min(self.label_width(&label) + f32::from(left) + f32::from(right) + extra);
        }
        if let Some(l) = layout {
            if let Some(min) = l.min_width {
                width = width.max(flow::extent(Some(min), max));
            }
            width = width.min(flow::extent(l.max_width, max));
        }
        let target = Target::Original(slot, r.text.clone());
        let activate = self.activate.clone();
        let mut centered = style.clone();
        centered.align = Align::Center;
        label.font.background = None;
        let inner = width - f32::from(style.padding[1]) - f32::from(style.padding[3]) - 2.;
        let text: SharedString = label.text.clone().into();
        // 双语标签优先在自然分隔处换行。各行仍用同一个按钮及原始目标。
        let content = if self.label_width(&label) > inner
            && let Some((left, right)) = label.text.split_once(" · ")
            && !left.is_empty()
            && !right.is_empty()
        {
            v_flex()
                .w_full()
                .min_w_0()
                .child(self.measured(
                    vec![Part::label(left.to_string().into(), label.font)],
                    &centered,
                ))
                .child(self.measured(
                    vec![Part::label(right.to_string().into(), label.font)],
                    &centered,
                ))
        } else {
            self.measured(vec![Part::label(text.clone(), label.font)], &centered)
        };
        gpui_kit::base::Button::new(("mail-action", self.seq))
            .role(Role::Link)
            .accessibility_label(text)
            .w(px(width))
            .max_w_full()
            .min_w_0()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|v| v.opacity(0.9))
            .active(|v| v.opacity(0.8))
            .child(container.w_full().child(content))
            .on_click(move |e, w, cx| {
                if !e.is_secondary() && !gpui_kit::base::TextSelection::has_selection(w, cx) {
                    activate(&target, w, cx);
                }
            })
    }
    /// 为视觉回归提供受控的点击计数入口。
    #[cfg(all(feature = "visual-tests", debug_assertions))]
    pub fn fixture(w: &Window, click: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        Self {
            activate: Arc::new(move |target, _, _| {
                let Target::Original(slot, label) = target else {
                    panic!("unexpected direct target")
                };
                assert!(matches!(
                    (*slot, label.as_str()),
                    (
                        0,
                        "查看完整说明"
                            | "View workflow run"
                            | "查看物流详情"
                            | "查看会议"
                            | "查看本月费用与发票明细 · View invoice details"
                    ) | (1, "阅读议程")
                ));
                if matches!(label.as_str(), "查看会议" | "阅读议程") {
                    assert_eq!(
                        *slot as usize,
                        click.load(std::sync::atomic::Ordering::Relaxed)
                    );
                }
                click.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }),
            system: None,
            colors: Colors::default(),
            key: Arc::new(("visual".into(), String::new(), String::new())),
            seq: 0,
        }
        .with_window(w)
    }
    /// 将纯文本组织为可选择的阅读区。
    pub fn plain(&mut self, s: &str, zoom: i8) -> Div {
        let mut p = Paragraph::default();
        let font = Font {
            size: Font::default().size.saturating_add_signed(zoom * 2),
            color: self.colors.text,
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
            self.colors.dark,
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
        if (style.align != Align::Left
            || measured::needs(runs)
            || style
                .effects()
                .is_some_and(|e| e.anywhere || e.tracking > 0))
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
            document::typography(self.colors, dark, font.color, link_color.or(p.ink), p.gap),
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

#[cfg(test)]
mod tests {
    use super::{Font, Paragraph, Target};
    /// 显示与复制隐藏参数，点击保留核验所需的原始文本和槽位。
    #[test]
    fn private_queries_are_not_painted() {
        let mut p = Paragraph::default();
        let url = "https://example.org/settings?token=private#part";
        p.append(url, Font::default(), None, None);
        p.append(url, Font::default(), Some(1), None);
        assert!(!p.html.contains("private") && !p.html.contains("#part"));
        assert_eq!(p.html.matches("example.org/settings…").count(), 2);
        assert!(matches!(&p.targets[0], Target::Visible(v) if v==url));
        assert!(matches!(&p.targets[1], Target::Original(1,v) if v==url));
        assert_eq!(
            super::short_label("  https://example.org/a  "),
            "  https://example.org/a  "
        );
        assert_eq!(
            super::short_label(&format!("https://example.org/{}", "x".repeat(160))),
            "https://example.org…"
        );
    }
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
