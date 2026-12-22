//! HTML 阅读只消费受限的排版树。控件和图片授权始终由 Owl 绘制。
use super::*;
use model::reading::ImageSource;
use model::reading::{Align, Block, Body, Family, Node, Run, Style as LayoutStyle, Width};

fn family(f: Family) -> &'static str {
    match f {
        Family::Sans => "Arial",
        Family::Serif => "Times New Roman",
        Family::Georgia => "Georgia",
        Family::Verdana => "Verdana",
        Family::Tahoma => "Tahoma",
        Family::Mono => {
            if cfg!(target_os = "macos") {
                "Menlo"
            } else {
                "Consolas"
            }
        }
        Family::CjkSans => {
            if cfg!(target_os = "macos") {
                "PingFang SC"
            } else {
                "Microsoft YaHei"
            }
        }
        Family::CjkSerif => {
            if cfg!(target_os = "macos") {
                "Songti SC"
            } else {
                "SimSun"
            }
        }
    }
}

fn paragraph(runs: &[Run], style: &LayoutStyle) -> Div {
    let mut content = String::new();
    let mut highlights = vec![];
    let mut families = vec![];
    let mut size = 10;
    for run in runs {
        let start = content.len();
        content.push_str(&run.text);
        let range = start..content.len();
        let f = run.font;
        size = size.max(f.size);
        if let Some(name) = f.family {
            families.push((range.clone(), family(name).into()));
        }
        highlights.push((
            range,
            HighlightStyle {
                color: Some(rgb(f.color).into()),
                background_color: f.background.map(|c| rgb(c).into()),
                font_weight: f.bold.then_some(FontWeight::BOLD),
                font_style: f.italic.then_some(FontStyle::Italic),
                underline: f.underline.then(|| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: f.strike.then(|| StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ));
    }
    let size = size.clamp(10, 42) as f32;
    let height = if style.line_height == 0 {
        size * 1.55
    } else {
        (style.line_height as f32).clamp(size * 1.12, 80.)
    };
    div()
        .min_w_0()
        .w_full()
        .text_size(px(size))
        .line_height(px(height))
        .when(style.align == Align::Right, |d| d.text_right())
        .when(style.align == Align::Center, |d| d.text_center())
        .child(
            StyledText::new(content)
                .with_highlights(highlights)
                .with_font_family_overrides(families),
        )
}

fn group(kind: Block, s: &LayoutStyle) -> Div {
    let mut view = if kind == Block::Row {
        h_flex().items_stretch()
    } else {
        v_flex()
    };
    view = view.min_w_0().flex_shrink_0();
    if !matches!(kind, Block::Cell(_)) {
        view = match s.width {
            Some(Width::Px(w)) => view.w_full().max_w(px(w as f32)),
            Some(Width::Percent(w)) => view.w(relative(w as f32 / 100.)),
            None => view.w_full(),
        };
    }
    match kind {
        Block::Paragraph => view = view.py_1(),
        Block::Quote => view = view.border_l_2().border_color(rgb(0xb1b8c4)).pl_3().my_1(),
        Block::List => view = view.pl_4(),
        Block::Cell(_) if s.padding == [0; 4] => view = view.p_1(),
        _ => {}
    }
    if s.padding != [0; 4] {
        let [t, r, b, l] = s.padding.map(|n| px(n.min(40) as f32));
        view = view.pt(t).pr(r).pb(b).pl(l);
    }
    view.when_some(s.background, |v, c| v.bg(rgb(c)))
        .when_some(s.border, |v, c| v.border_1().border_color(rgb(c)))
        .when(s.radius > 0, |v| v.rounded(px(s.radius as f32)))
        .when(s.align == Align::Center && kind != Block::Row, |v| {
            v.items_center()
        })
        .when(s.align == Align::Right && kind != Block::Row, |v| {
            v.items_end()
        })
}

fn span(node: &Node) -> usize {
    if let Node::Group(Block::Cell(n), _, _) = node {
        (*n).clamp(1, 32) as usize
    } else {
        1
    }
}

fn picture(image: &Arc<Image>, width: Option<Width>, height: Option<u16>) -> Div {
    // 输入仅为受限解码并转码后的静态 PNG。按实际像素比例缩放，限制占用高度。
    let dimensions = image
        .bytes()
        .get(16..24)
        .map(|n| {
            let w = u32::from_be_bytes(n[..4].try_into().unwrap());
            let h = u32::from_be_bytes(n[4..].try_into().unwrap());
            (w.max(1) as f32, h.max(1) as f32)
        })
        .unwrap_or((600., 240.));
    let ratio = dimensions.0 / dimensions.1;
    let cap = match width {
        Some(Width::Px(n)) => n as f32,
        Some(Width::Percent(_)) => 1600.,
        None => height.map_or(dimensions.0, |h| h as f32 * ratio),
    };
    let fraction = if let Some(Width::Percent(n)) = width {
        n as f32 / 100.
    } else {
        1.
    };
    div()
        .w(relative(fraction))
        .max_w(px(cap.min(900. * ratio)))
        .aspect_ratio(ratio)
        .flex_shrink_0()
        .child(img(image.clone()).size_full())
}

fn render_nodes(
    nodes: &[Node],
    style: &LayoutStyle,
    images: &[(&Item, &Pictures)],
    local: &[(usize, Arc<Image>)],
    mut parent: Div,
    row: bool,
) -> Div {
    let columns = nodes.iter().map(span).sum::<usize>().max(1);
    for node in nodes {
        let child = match node {
            Node::Line(runs) => paragraph(runs, style),
            Node::Divider => div().w_full().my_2().h(px(1.)).bg(rgb(0xd4d8de)),
            Node::Group(kind, format, children) => {
                let mut container = group(*kind, format);
                if row {
                    let basis = match format.width {
                        Some(Width::Percent(n)) => relative(n as f32 / 100.),
                        Some(Width::Px(n)) => px(n as f32).into(),
                        None => relative(span(node) as f32 / columns as f32),
                    };
                    container = container.flex_1().flex_basis(basis).overflow_hidden();
                }
                render_nodes(
                    children,
                    format,
                    images,
                    local,
                    container,
                    *kind == Block::Row,
                )
            }
            Node::Image {
                source,
                index,
                width,
                height,
                alt,
            } => {
                let image = match source {
                    ImageSource::Remote(host) => images
                        .iter()
                        .find(|(item, _)| item.host == *host)
                        .and_then(|(_, pics)| pics.iter().find(|(n, _)| n == index)),
                    ImageSource::Embedded => local.iter().find(|(n, _)| n == index),
                };
                if let Some((_, image)) = image {
                    picture(image, *width, *height)
                } else {
                    text(
                        if alt.is_empty() {
                            "图片未加载".into()
                        } else {
                            format!("图片未加载 · {alt}")
                        },
                        12.,
                        0x5c6774,
                    )
                    .w_full()
                    .truncate()
                    .bg(rgb(0xf0f2f5))
                    .rounded_md()
                    .px_2()
                    .py_2()
                }
            }
        };
        parent = parent.child(child);
    }
    parent
}

fn local_slots(nodes: &[Node], slots: &mut Vec<usize>) {
    for node in nodes {
        match node {
            Node::Group(_, _, children) => local_slots(children, slots),
            Node::Image {
                source: ImageSource::Embedded,
                index,
                ..
            } if slots.len() < 12 && !slots.contains(index) => slots.push(*index),
            _ => {}
        }
    }
}

impl Owl {
    fn local_images_allowed(&self, m: &Mail) -> bool {
        !m.restricted()
            && m.folder != Folder::Spam
            && [Kind::Attachment, Kind::Image].into_iter().all(|kind| {
                !matches!(
                    self.content_decision(m, &Item::new(kind, "")),
                    Decision::Locked | Decision::Block
                )
            })
    }

    pub(in crate::ui::view) fn prepare_embedded(&mut self, cx: &mut Context<Self>) {
        if self.prefer_plain
            || self.page.is_some()
            || self.editor.is_some()
            || self.planner.visible
            || self.planner.mail_board
        {
            return;
        }
        let Some(m) = self.selected.and_then(|i| self.mails.get(i)) else {
            return;
        };
        if m.files.is_empty() || m.folder == Folder::Drafts || !self.local_images_allowed(m) {
            return;
        }
        let p = self.content_preview.as_ref();
        if p.is_some_and(|p| p.embedded.is_some() || p.decoding.is_some()) {
            return;
        }
        let Some(Body::Html(nodes)) = p
            .and_then(|p| p.sources.as_ref())
            .map(|s| &s.reading)
            .or(m.reading.as_deref())
        else {
            return;
        };
        let mut slots = vec![];
        local_slots(nodes, &mut slots);
        if slots.is_empty() {
            return;
        }
        let files = slots
            .into_iter()
            .filter_map(|idx| {
                m.files
                    .get(idx)
                    .filter(|f| !executable(&f.name) && f.len <= 4 * 1024 * 1024)
                    .map(|f| (idx, f.clone()))
            })
            .collect::<Vec<_>>();
        let p = self.content_preview.get_or_insert_with(|| Preview::new(m));
        p.reader = true;
        let key = p.key.clone();
        let db = self.db.clone();
        let job = self.runtime.spawn(async move {
            let mut out = Vec::new();
            for (index, file) in files {
                if let Ok(Ok(data)) = db.data(file).await
                    && let Ok(Ok(bytes)) =
                        tokio::task::spawn_blocking(move || owl_app::mail::inline_png(&data)).await
                {
                    out.push((index, bytes))
                }
            }
            out
        });
        let handle = job.abort_handle();
        let id = handle.id();
        p.decoding = Some(handle);
        cx.spawn(async move |this, cx| {
            let data = job.await.unwrap_or_default();
            let _ =
                this.update(cx, |this, cx| {
                    if let Some(p) = this.content_preview.as_mut().filter(|p| {
                        p.key == key && p.decoding.as_ref().is_some_and(|j| j.id() == id)
                    }) {
                        p.decoding = None;
                        p.embedded = Some(
                            data.into_iter()
                                .map(|(i, b)| (i, Arc::new(Image::from_bytes(ImageFormat::Png, b))))
                                .collect(),
                        );
                        cx.notify()
                    }
                });
        })
        .detach();
    }

    fn reading_switch(&self, cx: &Context<Self>) -> Div {
        let mut switch = h_flex().gap_1().p(px(2.)).bg(rgb(LIST)).rounded_md();
        for (plain, label) in [(false, "HTML"), (true, "纯文本")] {
            let selected = self.prefer_plain == plain;
            switch = switch.child(
                Button::new(("reading-mode", usize::from(plain)))
                    .small()
                    .ghost()
                    .h(px(26.))
                    .px_2()
                    .when(selected, |b| b.bg(rgb(HOVER)))
                    .child(text(label, 12., if selected { TEXT } else { SUB }))
                    .accessibility_label(format!(
                        "{}{}阅读",
                        if selected { "已选择" } else { "切换到" },
                        label
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.prefer_plain = plain;
                        cx.notify()
                    })),
            );
        }
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(switch)
            .child(spacer())
            .when(!self.prefer_plain, |d| {
                d.child(icon(G::ShieldCheck, 14.).text_color(rgb(SUB)))
                    .child(text("安全渲染", 12., SUB))
            })
    }

    pub(in crate::ui::view) fn reader_body(&self, m: &Mail, cx: &Context<Self>) -> Div {
        let preview = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m));
        let body = preview
            .and_then(|p| p.sources.as_ref())
            .map(|s| &s.reading)
            .or(m.reading.as_deref());
        if m.restricted() || m.folder == Folder::Drafts || matches!(body, Some(Body::Plain)) {
            return self.plain_body(m, cx);
        }
        let mut area = v_flex().w_full().min_w_0().gap_2();
        match body {
            Some(Body::Html(nodes)) => {
                area = area.child(self.reading_switch(cx));
                if self.prefer_plain {
                    return area.child(self.plain_body(m, cx));
                }
                let mut images = Vec::new();
                if let Some(p) = preview {
                    for (idx, item) in p.image_items(m).iter().enumerate() {
                        area = area.child(self.image_strip(m, p, item, idx, cx));
                    }
                    for (item, pictures) in &p.pictures {
                        if item.kind == Kind::Image
                            && p.allowed(item, self.content_decision(m, item))
                        {
                            images.push((item, pictures));
                        }
                    }
                }
                let page = v_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(0x202124))
                    .rounded(px(9.))
                    .p_3();
                area.child(render_nodes(
                    nodes,
                    &LayoutStyle::default(),
                    &images,
                    preview
                        .filter(|_| self.local_images_allowed(m))
                        .and_then(|p| p.embedded.as_deref())
                        .unwrap_or_default(),
                    page,
                    false,
                ))
            }
            Some(Body::Fallback) => area
                .child(text("无法安全还原排版，已显示纯文本。", 12., SUB))
                .child(self.plain_body(m, cx)),
            None if owl_app::link::Location::original(&m.id).is_some() => {
                let key = (m.owner.clone(), m.id.clone());
                let waiting = preview.is_some_and(|p| p.loading.is_some());
                let note = preview
                    .filter(|p| p.requested_html)
                    .map(|p| p.note.as_str())
                    .unwrap_or("旧缓存仅含纯文本，可从邮箱只读获取原信。");
                area.child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(text(note.to_owned(), 12., SUB).flex_1().min_w(px(140.)))
                        .child(
                            Button::new("read-html")
                                .small()
                                .outline()
                                .disabled(self.busy || waiting)
                                .accessibility_label("读取 HTML 原信")
                                .child(if waiting {
                                    "读取中…"
                                } else {
                                    "读取 HTML"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let Some(mail) =
                                        this.selected.and_then(|i| this.mails.get(i)).filter(|m| {
                                            m.owner == key.0 && m.id == key.1 && !m.restricted()
                                        })
                                    else {
                                        return;
                                    };
                                    let p = this
                                        .content_preview
                                        .get_or_insert_with(|| Preview::new(mail));
                                    if !p.matches(mail) {
                                        return;
                                    }
                                    p.reader = true;
                                    p.requested_html = true;
                                    let token = p.token;
                                    this.prefer_plain = false;
                                    this.inspect_sources(token, cx)
                                })),
                        ),
                )
                .child(self.plain_body(m, cx))
            }
            _ => self.plain_body(m, cx),
        }
    }
}
