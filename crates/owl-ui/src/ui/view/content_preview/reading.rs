//! 绑定已授权资源、邮件身份与阅读操作，排版交由 owl-render。
//! @author Andersen
use super::*;
pub(super) mod kit;
mod translation;
use model::reading::{Block, Body, ImageSource, Node, Style as LayoutStyle};
use owl_render::mail::{
    Resources, apply_layout, flow, flow::Flow, render_nodes, scale_text, translation as bilingual,
};
pub(in crate::ui) use owl_render::mail::{picture, preview_nodes};
use translation::Map;
/// 恢复图片在正文中的显示位置。
fn load_slots(
    db: Store,
    rt: &Runtime,
    m: &Mail,
    slots: Vec<usize>,
) -> tokio::task::JoinHandle<Vec<(usize, Vec<u8>)>> {
    let files = slots
        .into_iter()
        .filter_map(|idx| {
            m.files
                .get(idx)
                .filter(|f| !executable(&f.name) && f.len <= 4 * 1024 * 1024)
                .map(|f| (idx, f.clone()))
        })
        .collect::<Vec<_>>();
    rt.spawn(async move {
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
    })
}

/// 建立信内附件与图片槽位的对应关系。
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
    /// 检查当前安全策略是否允许展示内嵌图像。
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

    /// 异步解码获准的本地附件。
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
        if m.files.is_empty() || !self.local_images_allowed(m) {
            return;
        }
        let p = self.content_preview.as_ref();
        if p.is_some_and(|p| p.embedded.is_some() || p.decoding.is_some()) {
            return;
        }
        let Some(Body::Html(nodes)) = p
            .and_then(|p| p.sources.as_ref())
            .map(|s| s.reading.as_ref())
            .or(m.reading.as_deref())
        else {
            return;
        };
        let mut slots = vec![];
        local_slots(nodes, &mut slots);
        if slots.is_empty() {
            return;
        }
        let job = load_slots(self.db.clone(), &self.runtime, m, slots);
        let p = self.content_preview.get_or_insert_with(|| Preview::new(m));
        p.reader = true;
        let key = p.key.clone();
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

    /// 提供核验并查看原信的操作入口。
    fn read_original_button(
        &self,
        m: &Mail,
        waiting: bool,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Button {
        let key = (m.owner.clone(), m.id.clone());
        Button::new("read-html")
            .small()
            .outline()
            .disabled(self.busy || waiting)
            .accessibility_label("读取 HTML 原信")
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(mail) = this.selected.and_then(|i| this.mails.get(i)).filter(|m| {
                    m.owner == key.0
                        && m.id == key.1
                        && !m.restricted()
                        && !matches!(m.folder, Folder::Drafts | Folder::Spam)
                }) else {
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
            }))
            .tooltip("从邮箱只读获取原信，补齐排版和链接索引。图片仍按原有授权加载。")
    }

    /// 切换纯文本和原始排版阅读。
    fn reading_switch(
        &self,
        m: &Mail,
        preview: Option<&Preview>,
        _width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let view = cx.entity().downgrade();
        let plain = self.prefer_plain;
        let zoom = self.reading_zoom;
        let switch = Button::new("read-options")
            .ghost()
            .small()
            .h(px(26.))
            .px_1()
            .accessibility_label("阅读选项")
            .child(text(
                if plain { "纯文本" } else { "原始排版" },
                12.,
                palette().sub,
            ))
            .child(icon(G::ChevronDown, 13.))
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in ["原始排版", "纯文本", "放大正文", "缩小正文", "恢复默认字号"]
                    .into_iter()
                    .enumerate()
                {
                    if i == 2 {
                        menu = menu.separator()
                    }
                    let target = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name)
                            .checked(i == usize::from(plain))
                            .disabled(
                                (i == 2 && zoom >= 4)
                                    || (i == 3 && zoom <= -2)
                                    || (i == 4 && zoom == 0),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = target.update(cx, |this, cx| {
                                    match i {
                                        0 | 1 => this.prefer_plain = i == 1,
                                        2 => this.reading_zoom = (this.reading_zoom + 1).min(4),
                                        3 => this.reading_zoom = (this.reading_zoom - 1).max(-2),
                                        _ => this.reading_zoom = 0,
                                    }
                                    cx.notify()
                                });
                            }),
                    );
                }
                menu
            });
        let upgrade = !self.prefer_plain
            && !matches!(m.folder, Folder::Drafts | Folder::Spam)
            && m.web
                .as_ref()
                .is_none_or(|doc| doc.version < model::reading::WebDocument::VERSION)
            && preview.is_none_or(|p| p.sources.is_none())
            && (owl_app::link::Location::original(&m.id).is_some()
                || self.profiles.owner(m).is_some_and(protocol::simulated));
        let mut bar = h_flex().flex_wrap().gap_2().child(switch);
        if upgrade {
            let waiting = preview.is_some_and(|p| p.loading.is_some());
            bar = bar.child(self.read_original_button(
                m,
                waiting,
                if waiting {
                    "读取中…"
                } else if m.web.is_some() {
                    "补齐原信链接"
                } else {
                    "补齐排版"
                },
                cx,
            ));
            if let Some(p) = preview.filter(|p| p.requested_html && !p.note.is_empty() && !waiting)
            {
                bar = bar.child(text(p.note.clone(), 12., palette().sub).min_w_0());
            }
        }
        bar
    }

    /// 按可用宽度准备布局并兼容旧缓存。
    pub(in crate::ui::view) fn prepare_layout(&mut self) {
        let eligible = !self.prefer_plain && self.selected_mail().is_some();
        let cache = self.layout_cache.get_mut();
        let Some(m) = self
            .selected
            .and_then(|i| self.mails.get_mut(i))
            .filter(|m| {
                eligible && !m.restricted() && !matches!(m.folder, Folder::Spam | Folder::Drafts)
            })
        else {
            *cache = Default::default();
            return;
        };
        let (Some(doc), Some(body)) = (&m.web, &m.reading) else {
            *cache = Default::default();
            return;
        };
        if let Some(updated) = cache.upgrade(doc, body, m.layout_version) {
            m.reading = Some(updated);
            m.layout_version = model::reading::LAYOUT_VERSION;
            drop(self.db.upgrade_layout(m));
        }
    }

    /// 选择正文显示方式并组合相关资源。
    pub(in crate::ui::view) fn reader_body(
        &self,
        m: &Mail,
        width: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let preview = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m));
        let body = preview
            .and_then(|p| p.sources.as_ref())
            .filter(|s| {
                s.web.is_none()
                    || s.web != m.web
                    || m.layout_version != model::reading::LAYOUT_VERSION
            })
            .map(|s| s.reading.as_ref())
            .or(m.reading.as_deref());
        let variant = if !self.prefer_plain && !m.restricted() && m.folder != Folder::Spam {
            body.and_then(|b| {
                self.layout_cache
                    .borrow_mut()
                    .for_window(b, width as u16, palette().dark)
            })
        } else {
            None
        };
        let body = variant.as_deref().or(body);
        if m.restricted() || matches!(body, Some(Body::Plain)) {
            return self.plain_body(m, cx);
        }
        let mut area = v_flex().w_full().min_w_0().gap_2();
        match body {
            Some(Body::Html(nodes)) => {
                let mut toolbar = self.reading_switch(m, preview, width, cx);
                let mut loaders = std::collections::HashMap::new();
                if self.prefer_plain {
                    return area.child(toolbar).child(self.plain_body(m, cx));
                }
                let mut images = Vec::new();
                if let Some(p) = preview {
                    let items = p.image_items(m);
                    if !items.is_empty() {
                        let token = p.token;
                        let mut loaded = 0;
                        let mut missing = 0;
                        let mut trusted = 0;
                        let mut blocked = 0;
                        for item in &items {
                            let decision = self.content_decision(m, item);
                            if matches!(decision, Decision::Locked | Decision::Block) {
                                blocked += 1;
                                continue;
                            }
                            if !self.busy
                                && p.loading.is_none()
                                && !item.host.is_empty()
                                && (decision == Decision::Ask
                                    || p.inline.attempted.contains(&item.host))
                            {
                                let view = cx.weak_entity();
                                let request: owl_render::mail::Request =
                                    std::rc::Rc::new(move |host, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.request_inline(token, host, cx)
                                        });
                                    });
                                loaders.insert(item.host.clone(), request);
                            }
                            if decision == Decision::Allow {
                                trusted += 1;
                            }
                            let n = p
                                .pictures
                                .iter()
                                .find(|(i, _)| i.kind == item.kind && i.host == item.host)
                                .map_or(0, |(_, v)| v.len());
                            loaded += n;
                            missing += item.count.saturating_sub(n);
                        }
                        let waiting = p.loading.is_some() || p.inline.queued;
                        let failed = missing > 0
                            && !waiting
                            && items.iter().any(|i| {
                                (p.inline.attempted.contains(&i.host)
                                    || (p.inline.inspected
                                        && p.sources.is_none()
                                        && (p.requested(i)
                                            || self.content_decision(m, i) == Decision::Allow)))
                                    && !p
                                        .pictures
                                        .iter()
                                        .any(|(k, v)| k.host == i.host && v.len() >= i.count)
                            });
                        let status = if waiting {
                            format!("图片加载中 · 已加载 {loaded} 张")
                        } else if failed {
                            format!("已加载 {loaded} 张 · 部分图片未加载")
                        } else if blocked > 0 {
                            format!("已阻止 {blocked} 个来源 · 已加载 {loaded} 张")
                        } else if trusted == items.len() {
                            format!("已信任 {trusted} 个来源 · 已加载 {loaded} 张")
                        } else if loaded > 0 && p.once.is_empty() {
                            format!("已加载 {loaded} 张 · {missing} 张待授权")
                        } else if loaded > 0 {
                            format!(
                                "已加载 {loaded} 张 · 仅本次授权 {} 个来源",
                                p.once.iter().filter(|i| i.kind == Kind::Image).count()
                            )
                        } else {
                            format!("远程图片 · {} 个来源", items.len())
                        };
                        let expanded = p.image_details || p.pending.is_some();
                        let label = if expanded {
                            "收起"
                        } else if failed {
                            "查看并重试"
                        } else if !waiting && missing > 0 && trusted + blocked < items.len() {
                            "加载图片"
                        } else {
                            "管理权限"
                        };
                        let quiet = !waiting
                            && !failed
                            && missing == 0
                            && trusted == items.len()
                            && !expanded;
                        toolbar = toolbar.child(spacer()).child(
                            Button::new("image-access")
                                .small()
                                .ghost()
                                .h(px(28.))
                                .accessibility_label(format!("{status} · {label}"))
                                .tooltip(status.clone())
                                .child(icon(G::ShieldCheck, 14.).text_color(rgb(if quiet {
                                    palette().success
                                } else if blocked > 0 {
                                    palette().star
                                } else {
                                    palette().sub
                                })))
                                .when(!quiet && width > 550., |b| {
                                    b.child(text(status, 12., palette().sub).truncate().min_w_0())
                                })
                                .when(width <= 550. && blocked > 0, |b| {
                                    b.child(text(format!("已阻止 {blocked}"), 12., palette().star))
                                })
                                .when(!quiet, |b| b.child(label))
                                .child(icon(
                                    if expanded {
                                        G::ChevronUp
                                    } else {
                                        G::ChevronDown
                                    },
                                    13.,
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(p) =
                                        this.content_preview.as_mut().filter(|p| p.token == token)
                                    {
                                        p.image_details = !expanded;
                                        p.pending = None;
                                        cx.notify();
                                    }
                                })),
                        );
                        if expanded {
                            for (idx, item) in items.iter().enumerate() {
                                area = area.child(self.image_strip(m, p, item, idx, width, cx));
                            }
                        }
                    }
                    for (item, pictures) in &p.pictures {
                        if item.kind == Kind::Image
                            && p.allowed(item, self.content_decision(m, item))
                        {
                            images.push((item, pictures));
                        }
                    }
                }
                let local = preview
                    .filter(|_| self.local_images_allowed(m))
                    .and_then(|p| p.embedded.as_deref())
                    .unwrap_or_default();
                let translation = self.reading_translation().map(|(map, both)| {
                    (
                        std::rc::Rc::new(Map(map)) as std::rc::Rc<dyn bilingual::Translation>,
                        both,
                    )
                });
                let original = translation.is_none();
                let mut fold = original.then(|| bilingual::original_tail(nodes)).flatten();
                let collapse = fold.is_some() && self.outputs.collapsed_original;
                let mut reader = kit::reader(m, cx).with_window(w);
                let mut options = bilingual::Options::default();
                let mut prepared = (translation.is_some() || collapse || self.reading_zoom != 0)
                    .then(|| nodes.to_vec());
                if let Some(result) = prepared.as_mut() {
                    if let Some((map, both)) = &translation {
                        reader = reader.with_labels(bilingual::labels(nodes, map.as_ref()));
                        options.interactive = true;
                        if let Some(id) = self.paragraph_version() {
                            let view = cx.weak_entity();
                            options.retry = Some(std::rc::Rc::new(move |keys, w, cx| {
                                let _ =
                                    view.update(cx, |this, cx| this.retranslate(id, keys, w, cx));
                            }));
                        }
                        options.zoom = self.outputs.translation_zoom;
                        options.nav = Some(map.clone());
                        fold = bilingual::fold(result, self.outputs.expanded_tail);
                        if !both {
                            apply_layout(
                                result,
                                &LayoutStyle::default(),
                                map.as_ref(),
                                options.zoom,
                            );
                        }
                    }
                    if collapse {
                        bilingual::collapse_original(result);
                    }
                    if self.reading_zoom != 0 {
                        scale_text(result, self.reading_zoom);
                    }
                }
                let nodes = prepared.as_deref().unwrap_or(nodes);
                let (page_width, template) = flow::page_layout(nodes, width);
                let pad = if template && flow::has_inset(nodes) {
                    0.
                } else {
                    flow::page_inset(page_width, template)
                };
                let page = v_flex()
                    .w(px(page_width))
                    .max_w_full()
                    .flex_shrink_0()
                    .min_w_0()
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(0x202124))
                    .rounded(px(7.))
                    .px(px(pad))
                    .when(!template, |v| v.py(px(22.)));
                let content = render_nodes(
                    nodes,
                    &LayoutStyle::default(),
                    &mut Resources {
                        loaders,
                        load_id: 0,
                        pending: preview.is_some_and(|p| p.loading.is_some() || p.inline.queued),
                        images: &images,
                        local,
                        reader: Some(reader),
                        options,
                        bilingual: translation.and_then(|(map, both)| both.then_some(map)),
                    },
                    page,
                    Some((page_width - pad * 2.).max(1.)),
                    Flow::Normal,
                );
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(toolbar)
                    .child(area)
                    .child(v_flex().w_full().min_w_0().items_center().child(content))
                    .when_some(fold, |e, name| {
                        let expanded = if original {
                            !collapse
                        } else {
                            self.outputs.expanded_tail
                        };
                        e.child(h_flex().child(self.button(
                            "toggle-tail",
                            if expanded {
                                G::ChevronUp
                            } else {
                                G::ChevronDown
                            },
                            match (name, expanded) {
                                ("历史引用", true) => "收起历史引用",
                                ("历史引用", _) => "展开历史引用",
                                ("邮件签名", true) => "收起邮件签名",
                                ("邮件签名", _) => "展开邮件签名",
                                (_, true) => "收起订阅页脚",
                                _ => "展开订阅页脚",
                            },
                            A::Output(if original {
                                OutputOp::ToggleOriginalTail
                            } else {
                                OutputOp::ToggleFold
                            }),
                            cx,
                        )))
                    })
            }
            Some(Body::Fallback)
                if preview.is_some_and(|p| p.sources.is_some())
                    || m.layout_version >= model::reading::LAYOUT_VERSION
                    || matches!(m.folder, Folder::Spam | Folder::Drafts)
                    || owl_app::link::Location::original(&m.id).is_none() =>
            {
                area.child(text(
                    "排版超出安全限制或没有可显示的内容，已切换到纯文本。",
                    12.,
                    palette().sub,
                ))
                .child(self.plain_body(m, cx))
            }
            Some(Body::Fallback) | None
                if !matches!(m.folder, Folder::Spam | Folder::Drafts)
                    && owl_app::link::Location::original(&m.id).is_some() =>
            {
                let waiting = preview.is_some_and(|p| p.loading.is_some());
                let note = preview
                    .filter(|p| p.requested_html)
                    .map(|p| p.note.as_str())
                    .unwrap_or("旧缓存仅含纯文本，可从邮箱只读获取原信。");
                area.child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            text(note.to_owned(), 12., palette().sub)
                                .flex_1()
                                .min_w(px(140.)),
                        )
                        .child(self.read_original_button(
                            m,
                            waiting,
                            if waiting {
                                "读取中…"
                            } else {
                                "读取 HTML"
                            },
                            cx,
                        )),
                )
                .child(self.plain_body(m, cx))
            }
            _ => self.plain_body(m, cx),
        }
    }
}

/// 只从已成功解析的图片准备引用副本。
fn quote_images(
    nodes: &mut [Node],
    lookup: &impl Fn(&ImageSource, usize) -> Option<Arc<Image>>,
    files: &mut Vec<File>,
    used: &mut usize,
    ids: &mut HashMap<usize, usize>,
) -> bool {
    let mut missing = false;
    for n in nodes {
        match n {
            Node::Group(_, _, children) => {
                missing |= quote_images(children, lookup, files, used, ids)
            }
            Node::Image {
                source, index, alt, ..
            } => {
                let slot = lookup(source, *index).and_then(|pic| {
                    let id = Arc::as_ptr(&pic) as usize;
                    if let Some(index) = ids.get(&id) {
                        return Some(*index);
                    }
                    if ids.len() >= 12
                        || pic.bytes().len() > protocol::MAX_BYTES.saturating_sub(*used)
                    {
                        return None;
                    }
                    *used += pic.bytes().len();
                    let pos = files.len();
                    files.push(File::new(
                        &format!(
                            "image-{}.{}",
                            pos + 1,
                            if pic.bytes().starts_with(b"GIF8") {
                                "gif"
                            } else {
                                "png"
                            }
                        ),
                        pic.bytes().to_vec(),
                    ));
                    ids.insert(id, pos);
                    Some(pos)
                });
                if let Some(slot) = slot {
                    *source = ImageSource::Embedded;
                    *index = slot;
                } else {
                    missing = true;
                    *n = rich::line(if alt.is_empty() {
                        "[原图未附带]".into()
                    } else {
                        format!("[原图未附带 · {alt}]")
                    });
                }
            }
            _ => (),
        }
    }
    missing
}

impl Owl {
    /// 创建保留原信结构的回复或转发。
    pub(in crate::ui) fn respond_with_layout(
        &mut self,
        m: Mail,
        forward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(&m));
        let mut slots = vec![];
        if self.local_images_allowed(&m)
            && p.is_none_or(|p| p.embedded.is_none())
            && let Some(Body::Html(nodes)) = p
                .and_then(|p| p.sources.as_ref())
                .map(|s| s.reading.as_ref())
                .or(m.reading.as_deref())
        {
            local_slots(nodes, &mut slots);
        }
        // 在纯文本模式或预览尚未完成时，仅从本地读取内嵌图，不触发网络加载。
        if slots.is_empty() {
            self.finish_response(&m, forward, &[], w, cx);
            return;
        }
        let job = load_slots(self.db.clone(), &self.runtime, &m, slots);
        self.busy = true;
        self.status = "正在准备原信内嵌图片…".into();
        cx.spawn_in(w, async move |this, cx| {
            let pics = job
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(i, b)| (i, Arc::new(Image::from_bytes(ImageFormat::Png, b))))
                .collect::<Vec<_>>();
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                if let Some(current) = this
                    .mails
                    .iter()
                    .find(|x| x.id == m.id && x.owner == m.owner)
                    .cloned()
                {
                    this.finish_response(&current, forward, &pics, w, cx);
                } else {
                    this.status = "原邮件已不可用".into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// 完成引用准备后进入写信状态。
    fn finish_response(
        &mut self,
        m: &Mail,
        forward: bool,
        pics: &[(usize, Arc<Image>)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(a) = self.profiles.owner(m) else {
            return;
        };
        let mut draft = owl_app::tools::respond(m, a, forward);
        let missing = self.quote_original(m, &mut draft, pics);
        self.start_edit(draft, w, cx);
        if missing {
            self.status = "部分原图未加载、受限或超出上限，将仅发送占位文字。".into();
        }
    }
    /// 从已确认的原始内容构造引文。
    fn quote_original(&self, m: &Mail, draft: &mut Mail, local: &[(usize, Arc<Image>)]) -> bool {
        if m.restricted() || m.folder == Folder::Spam {
            return false;
        }
        let p = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m));
        let body = p
            .and_then(|p| p.sources.as_ref())
            .map(|s| s.reading.as_ref())
            .or(m.reading.as_deref());
        let Some(Body::Html(nodes)) = body else {
            return false;
        };
        let mut nodes = nodes.clone();
        // 转发保留普通附件，原始 CID 不再重复作为附件发出。
        let mut slots = vec![];
        local_slots(&nodes, &mut slots);
        draft.files.retain(|f| {
            !slots
                .iter()
                .any(|&i| m.files.get(i).is_some_and(|x| x.id == f.id))
        });
        let mut used = draft.files.iter().map(|f| f.len).sum();
        let lookup = |source: &ImageSource, index: usize| {
            let pics = match source {
                ImageSource::Embedded if self.local_images_allowed(m) => {
                    p.and_then(|p| p.embedded.as_deref()).unwrap_or(local)
                }
                ImageSource::Remote(host) => {
                    let p = p?;
                    &p.pictures
                        .iter()
                        .find(|(item, _)| {
                            item.kind == Kind::Image
                                && &item.host == host
                                && p.allowed(item, self.content_decision(m, item))
                        })?
                        .1
                }
                _ => return None,
            };
            pics.iter()
                .find(|(i, _)| *i == index)
                .map(|(_, pic)| pic.clone())
        };
        let missing = quote_images(
            &mut nodes,
            &lookup,
            &mut draft.files,
            &mut used,
            &mut HashMap::new(),
        );
        let header = format!(
            "-------- 原邮件 --------\n发件人：{}\n主题：{}\n\n",
            m.from,
            m.title()
        );
        nodes.insert(0, rich::line(header));
        draft.reading = Some(Arc::new(Body::Html(vec![Node::Group(
            Block::Quote,
            LayoutStyle::default(),
            nodes,
        )])));
        missing
    }
}

/// 为排版回归构造可控的邮件内容。
#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub fn visual_mail(
    html: &str,
    width: f32,
    window: &Window,
    click: Arc<std::sync::atomic::AtomicUsize>,
) -> Div {
    use gpui_kit::base::ElementExt;
    let raw = format!(
        "Message-ID: <visual@example.invalid>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    let doc = Sources::local(raw.as_bytes(), "visual@example.invalid", |_| None).unwrap();
    let base = doc.reading;
    let active = doc
        .web
        .and_then(|web| {
            let mut cache = protocol::LayoutCache::default();
            cache.upgrade(&web, &base, model::reading::LAYOUT_VERSION);
            cache.responsive(&base, width as u16)
        })
        .unwrap_or(base);
    let Body::Html(nodes) = active.as_ref() else {
        panic!("invalid fixture")
    };
    let icon = Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../../../../assets/owl-icon.png").to_vec(),
    ));
    let source = Item::new(Kind::Image, "example.invalid");
    let pictures = vec![(0, icon.clone()), (1, icon)];
    let mut resources = Resources {
        loaders: Default::default(),
        load_id: 0,
        pending: false,
        images: if html.contains("<!-- blocked -->") {
            &[]
        } else {
            &[(&source, &pictures)]
        },
        local: &[],
        reader: Some(owl_render::mail::kit::Reader::fixture(window, click)),
        options: Default::default(),
        bilingual: html.contains("<!-- paired -->").then(|| {
            std::rc::Rc::new(Map(crate::ai::TranslatedLayout::new([
                ("产品更新", "Product update"),
                (
                    "请在下周五前核对账单。",
                    "Please check the invoice by next Friday.",
                ),
                ("项目", "Item"),
                ("发货时间", "Delivery date"),
                ("明天上午", "Tomorrow morning"),
            ]))) as std::rc::Rc<dyn bilingual::Translation>
        }),
    };
    let body = render_nodes(
        nodes,
        &LayoutStyle::default(),
        &mut resources,
        v_flex().w_full().min_w_0(),
        Some(width),
        Flow::Normal,
    );
    div()
        .w_full()
        .child(body.contain_text_selection("test-reader"))
}

#[cfg(test)]
mod tests {
    use super::{Arc, File, HashMap, Image, ImageFormat, ImageSource, Node, quote_images};
    /// 仅已解析的图片生成独立内嵌副本。
    #[test]
    fn only_resolved_images_become_unique_inline_copies() {
        let make = |index| Node::Image {
            source: ImageSource::Remote("example.invalid".into()),
            index,
            width: None,
            height: None,
            alt: String::new(),
        };
        let mut nodes = vec![make(0), make(1), make(0)];
        let mut files = vec![File::new("regular", vec![1])];
        let pic = Arc::new(Image::from_bytes(ImageFormat::Png, vec![2, 3]));
        let mut used = 1;
        assert!(quote_images(
            &mut nodes,
            &|_, i| (i == 0).then(|| pic.clone()),
            &mut files,
            &mut used,
            &mut HashMap::new()
        ));
        assert_eq!(used, 3);
        assert_eq!(files.len(), 2);
        assert!(matches!(
            nodes[0],
            Node::Image {
                source: ImageSource::Embedded,
                index: 1,
                ..
            }
        ));
        assert!(matches!(nodes[1], Node::Line(_)));
        assert!(matches!(
            nodes[2],
            Node::Image {
                source: ImageSource::Embedded,
                index: 1,
                ..
            }
        ));
    }
}
