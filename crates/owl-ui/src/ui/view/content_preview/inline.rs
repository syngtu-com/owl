//! 阅读区只自动处理普通图片。先核对原信，随后逐域重新判定授权。
//! @author Andersen
use super::*;

/// 正文内按来源调度的图片请求。
#[derive(Default)]
pub(super) struct Inline {
    /// 是否已解析原信来源。
    pub(super) inspected: bool,
    /// 是否已核对磁盘缓存。
    disk_checked: bool,
    /// 是否已检查跨信复用的图片。
    shared_checked: bool,
    /// 待分批获取的来源列表。
    pub(super) batch: Vec<String>,
    /// 是否已有排队处理任务。
    pub(super) queued: bool,
    /// 当前明确请求的来源。
    requested: Option<String>,
    /// 本次预览已尝试加载的主机。
    pub(super) attempted: Vec<String>,
    /// 正在等待结果的来源。
    pub(super) inflight: Option<String>,
    /// 原信图片序号与来源内位置。
    pub(super) slots: Option<Vec<(usize, String, usize)>>,
}

/// 判断是否为普通图片类别。
fn ordinary(m: &Mail) -> Vec<Item> {
    content::inventory(m)
        .into_iter()
        .filter(|i| i.kind == Kind::Image)
        .collect()
}

impl Preview {
    /// 筛选可供正文显示的资源项。
    pub(super) fn image_items(&self, m: &Mail) -> Vec<Item> {
        let mut items = ordinary(m);
        if let Some(src) = &self.sources {
            let verified = src
                .domains(Kind::Image)
                .map(|(host, count)| Item {
                    kind: Kind::Image,
                    host: host.to_owned(),
                    count,
                })
                .collect::<Vec<_>>();
            if !verified.is_empty() {
                items.retain(|i| !i.host.is_empty() && !verified.iter().any(|v| v.host == i.host));
                items.extend(verified);
            }
        }
        // HTML 正文若有明确的远程图片位置，只处理可展示的来源。
        // 安全中心仍保留所有来源，旧邮件缺少位置时沿用原信核对流程。
        if self.reader
            && let Some(doc) = &m.web
        {
            use model::reading::ImageSource;
            if doc
                .images
                .iter()
                .any(|(_, source, _)| matches!(source, ImageSource::Remote(_)))
            {
                items.retain(|item|item.host.is_empty() || doc.images.iter().any(|(_,src,_)|matches!(src,ImageSource::Remote(host) if host==&item.host)));
            }
        }
        items
    }

    /// 规则变化后清理对应来源的临时状态。
    pub(super) fn reset_inline_rule(&mut self, changed: Option<&Rule>) {
        let pending = self.inline.inflight.take();
        let cancelled = std::mem::take(&mut self.inline.batch);
        self.inline.attempted.retain(|h| !cancelled.contains(h));
        self.inline.requested = None;
        self.inline.inspected = self.sources.is_some();
        let affected = |host: &str| {
            changed.is_some_and(|r| r.kind == Kind::Image && (r.host.is_empty() || r.host == host))
        };
        self.inline
            .attempted
            .retain(|h| !affected(h) && Some(h) != pending.as_ref());
        self.once
            .retain(|i| i.kind == Kind::Image && !affected(&i.host));
        self.pictures
            .retain(|(i, _)| i.kind == Kind::Image && !affected(&i.host));
        self.codes.clear();
    }

    /// 检查是否已有相同来源的请求。
    pub(super) fn requested(&self, item: &Item) -> bool {
        self.inline.requested.as_ref().is_some_and(|host| {
            host == &item.host
                || (host.is_empty()
                    && self
                        .sources
                        .as_ref()
                        .is_some_and(|s| s.domains(Kind::Image).count() == 1))
        })
    }

    /// 结合当前规则判断图片是否应加载。
    fn wants_image(&self, m: &Mail, item: &Item, decision: Decision) -> bool {
        item.kind == Kind::Image
            && !self.inline.attempted.contains(&item.host)
            && match decision {
                Decision::Block | Decision::Locked => false,
                Decision::Ask => self.requested(item),
                Decision::Allow => self.requested(item) || (!m.restricted() && !m.is_junk()),
            }
    }
}

impl Owl {
    /// 登记用户主动要求的正文图片。
    pub(super) fn request_inline(&mut self, token: Uuid, host: &str, cx: &mut Context<Self>) {
        let Some((p, m)) = self.current_content(token) else {
            return;
        };
        if self.busy
            || p.loading.is_some()
            || !p.reader
            || m.restricted()
            || !p.image_items(m).iter().any(|i| {
                i.host == host
                    && i.kind == Kind::Image
                    && matches!(self.content_decision(m, i), Decision::Ask | Decision::Allow)
            })
        {
            return;
        }
        if let Some(p) = self.content_preview.as_mut() {
            p.pictures.retain(|(i, _)| i.host != host);
            p.inline.requested = Some(host.to_owned());
            p.inline.attempted.retain(|h| h != host);
            p.inline.inspected = false;
            cx.notify()
        }
    }
    /// 关闭详情时保留有效的正文显示状态。
    pub(super) fn close_details(&mut self) {
        if let Some(p) = self.content_preview.as_mut().filter(|p| p.reader) {
            p.expanded = false;
            if p.inline.batch.is_empty()
                && p.inline.inflight.is_none()
                && let Some(job) = p.loading.take()
            {
                job.abort();
                p.token = Uuid::new_v4();
                p.inline.inspected = p.sources.is_some();
            }
            p.once.retain(|i| i.kind == Kind::Image);
            p.pictures.retain(|(i, _)| i.kind == Kind::Image);
            p.codes.clear();
            p.pending = None;
            p.note.clear();
        } else {
            self.content_preview = None;
        }
    }

    /// 按权限和缓存状态准备内联加载。
    pub(in crate::ui::view) fn prepare_inline(&mut self, cx: &mut Context<Self>) {
        if self.page.is_some()
            || self.editor.is_some()
            || self.planner.visible
            || self.planner.mail_board
        {
            return;
        }
        let Some(m) = self.selected.and_then(|i| self.mails.get(i)) else {
            return;
        };
        if m.folder == Folder::Drafts
            || (!m.has_remote_images()
                && !self
                    .content_preview
                    .as_ref()
                    .is_some_and(|p| p.sources.is_some()))
        {
            return;
        }
        if self.content_preview.is_none() {
            let mut p = Preview::new(m);
            p.reader = true;
            // 只在 HTML 阅读模式尝试用已核对的缓存，逐域复查当前授权。
            if !self.prefer_plain && m.web.is_some() {
                let allowed = ordinary(m)
                    .into_iter()
                    .filter(|i| self.content_decision(m, i) == Decision::Allow)
                    .collect::<Vec<_>>();
                self.picture_cache.restore(m, &allowed, &mut p);
                if !m.restricted() && !m.is_junk() && !allowed.is_empty() {
                    p.sources = self.picture_cache.recent(m);
                }
            }
            self.content_preview = Some(p);
        }
        let p = self.content_preview.as_mut().unwrap();
        p.inline.queued = false;
        if let Some(src) = &p.sources
            && p.inline.slots.is_none()
        {
            p.inline.slots = Some(src.placements(&m.display_body()));
        }
        if self.busy || p.loading.is_some() || self.content_book.is_none() {
            return;
        }
        let token = p.token;
        let p = self.content_preview.as_ref().unwrap();
        let items = p.image_items(m);
        if !self.prefer_plain
            && (!p.inline.disk_checked || p.sources.is_some() && !p.inline.shared_checked)
            && let Some(doc) = crate::store::pictures::Document::new(m)
        {
            let shared = p.sources.is_some();
            let lookups = items
                .iter()
                .filter(|i| {
                    self.content_decision(m, i) == Decision::Allow
                        && !p.inline.attempted.contains(&i.host)
                })
                .filter_map(|i| {
                    let keys = p
                        .sources
                        .as_ref()
                        .filter(|s| !s.is_local() && s.web == m.web)
                        .map(|s| s.static_keys(&i.host))
                        .unwrap_or_default();
                    (!shared || keys.iter().any(Option::is_some)).then(|| (i.clone(), keys))
                })
                .collect::<Vec<_>>();
            let state = &mut self.content_preview.as_mut().unwrap().inline;
            state.disk_checked = true;
            state.shared_checked = shared;
            if !lookups.is_empty() {
                self.restore_pictures(token, doc, lookups, cx);
                return;
            }
        }
        let p = self.content_preview.as_ref().unwrap();
        if p.sources.is_none() {
            if p.inline.inspected {
                return;
            }
            let wanted = items
                .iter()
                .any(|item| p.wants_image(m, item, self.content_decision(m, item)));
            // 老缓存只有图片标记。仅在存在可能匹配的授权时预读邮箱原信。
            let legacy = items.iter().any(|item| {
                item.host.is_empty() && self.content_decision(m, item) == Decision::Ask
            }) && self.content_book.as_ref().is_some_and(|book| {
                book.rules.iter().any(|r| {
                    let item = Item::new(Kind::Image, &r.host);
                    r.matches(m, &item) && p.wants_image(m, &item, self.content_decision(m, &item))
                })
            });
            if wanted || legacy {
                // 首次布局早于 defer 启动的原信请求，合并首批图片时也要覆盖这一帧。
                self.content_preview.as_mut().unwrap().inline.queued = true;
                // 读原信可能立即返回（例如邮箱离线）。等渲染结束后再启动，
                // 避免同一帧内的通知被合并而丢失下一步加载。
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.retain_content_preview();
                        if !this.busy
                            && let Some(p) = this.content_preview.as_mut().filter(|p| {
                                p.token == token
                                    && !p.inline.inspected
                                    && p.loading.is_none()
                                    && p.sources.is_none()
                            })
                        {
                            p.inline.inspected = true;
                            this.inspect_sources(token, cx);
                        }
                    });
                });
            }
            return;
        }
        let src = p.sources.as_ref().unwrap();
        let trusted = items
            .iter()
            .filter(|i| {
                self.content_decision(m, i) == Decision::Allow
                    && p.wants_image(m, i, Decision::Allow)
                    && src.domains(Kind::Image).any(|(h, _)| h == i.host)
            })
            .cloned()
            .collect::<Vec<_>>();
        if !trusted.is_empty() {
            if trusted.iter().any(|i| p.requested(i)) {
                self.content_preview.as_mut().unwrap().inline.requested = None;
            }
            self.load_trusted(token, trusted, cx);
            return;
        }
        for item in items {
            let decision = self.content_decision(m, &item);
            if !p.wants_image(m, &item, decision)
                || !src.domains(Kind::Image).any(|(h, _)| h == item.host)
            {
                continue;
            }
            let p = self.content_preview.as_mut().unwrap();
            if p.requested(&item) {
                p.inline.requested = None
            }
            p.inline.attempted.push(item.host.clone());
            p.inline.inflight = Some(item.host.clone());
            if decision == Decision::Ask && !p.once.contains(&item) {
                p.once.push(item.clone());
                self.log_content(Kind::Image, "仅本次允许", cx);
            }
            self.load_images(token, item, cx);
            return;
        }
    }

    /// 生成当前来源的图片展示区。
    pub(super) fn image_strip(
        &self,
        m: &Mail,
        p: &Preview,
        item: &Item,
        idx: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let token = p.token;
        let d = self.content_decision(m, item);
        let authorized = d == Decision::Allow;
        let blocked = matches!(d, Decision::Locked | Decision::Block);
        let host = item.host.clone();
        let unavailable = p
            .sources
            .as_ref()
            .is_some_and(|s| !s.domains(Kind::Image).any(|(h, _)| h == host));
        let loaded = p
            .pictures
            .iter()
            .find(|(r, _)| r == item)
            .map_or(0, |(_, v)| v.len());
        let waiting = p.inline.batch.contains(&host)
            || p.inline.inflight.as_ref() == Some(&host)
            || (p.sources.is_none() && p.loading.is_some() && (p.requested(item) || authorized));
        let failed = p.inline.attempted.contains(&host)
            || (p.sources.is_none()
                && p.inline.inspected
                && !waiting
                && (p.requested(item) || authorized));
        let auto = authorized && !m.restricted() && !m.is_junk() && !unavailable;
        let status = if blocked {
            d.label()
        } else if waiting || (auto && !failed && loaded == 0) {
            "加载中…"
        } else if unavailable {
            "无可用图片"
        } else if loaded > 0 && loaded < item.count {
            "部分已加载"
        } else if loaded > 0 && authorized {
            "已信任"
        } else if loaded > 0 {
            "仅本次"
        } else if failed {
            "加载失败"
        } else if authorized {
            "已授权"
        } else {
            "远程图片"
        };
        let mut row = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                icon(if authorized { G::ShieldCheck } else { G::Mail }, 15.).text_color(rgb(
                    if authorized {
                        palette().success
                    } else {
                        palette().sub
                    },
                )),
            )
            .child(text(status, 12., palette().text))
            .child(
                text(host.clone(), 12., palette().sub)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            );
        if !blocked && !unavailable && loaded < item.count && (!auto || (failed && !waiting)) {
            let name = if waiting {
                "加载中…"
            } else if failed {
                "重试"
            } else {
                "加载图片"
            };
            let target = host.clone();
            row = row.child(
                Button::new(("inline-load", idx))
                    .small()
                    .primary()
                    .h(px(28.))
                    .child(name)
                    .accessibility_label(format!("{name} {host}"))
                    .disabled(self.busy || p.loading.is_some())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request_inline(token, &target, cx);
                    })),
            );
        }
        if loaded > 0 && !authorized && !blocked {
            let target = item.clone();
            row = row.child(
                Button::new(("inline-hide", idx))
                    .small()
                    .outline()
                    .h(px(28.))
                    .child("隐藏图片")
                    .accessibility_label("隐藏图片")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.content_preview.as_mut().filter(|p| p.token == token)
                        {
                            p.once.retain(|i| i != &target);
                            p.pictures.retain(|(i, _)| i != &target);
                            p.inline.attempted.retain(|h| h != &target.host);
                            this.log_content(Kind::Image, "结束临时授权", cx);
                            cx.notify()
                        }
                    })),
            );
        }
        if d != Decision::Locked && !host.is_empty() {
            row = row.child(self.grant_menu(m, item, 1000 + idx, token, cx));
        }
        let compact = auto
            && width >= 510.
            && self.content_book.as_ref().is_some_and(|b| {
                b.rules
                    .iter()
                    .filter(|r| !r.block && r.matches(m, item))
                    .count()
                    == 1
            });
        let mut line = h_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(row.flex_1().min_w_0().min_h(px(28.)));
        let mut details = Vec::new();
        if !blocked && !unavailable && loaded == 0 && (!auto || (failed && !waiting)) {
            let note = if failed && p.sources.is_none() {
                p.note.as_str()
            } else if failed {
                "未能加载图片，请检查来源或网络。"
            } else if authorized && (m.restricted() || m.is_junk()) {
                "此邮件已被拦截或位于垃圾箱，需手动加载。"
            } else if authorized {
                "正在加载…"
            } else {
                if self.profiles.owner(m).is_some_and(protocol::simulated) {
                    "仅本次加载本地样图，不会访问外部网站。"
                } else {
                    "仅本次加载，可能向图片来源透露 IP 和阅读时间。"
                }
            };
            details.push(text(note.to_owned(), 11.5, palette().sub));
        }
        if let Some(book) = &self.content_book {
            for (n, r) in book
                .rules
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.block && r.matches(m, item))
            {
                let rule = r.clone();
                let scope = match r.scope {
                    Scope::Message(_) => "此邮件",
                    Scope::Sender(_) => "此发件人",
                    Scope::Domain => "此域名",
                };
                let scope = if r.owner.is_none() {
                    format!("{scope} · 全部邮箱")
                } else {
                    format!("{scope} · 当前邮箱")
                };
                let controls = h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(text(scope, 12., palette().sub))
                    .when(!compact, |e| e.child(spacer()))
                    .child(
                        Button::new(("inline-revoke", idx * book.rules.len() + n))
                            .small()
                            .ghost()
                            .h(px(26.))
                            .child("撤销授权")
                            .accessibility_label(format!("撤销授权 {host}"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.current_content(token).is_some() {
                                    this.change_content_rule(Some(rule.clone()), None, cx)
                                }
                            })),
                    );
                if compact {
                    line = line.child(controls)
                } else {
                    details.push(controls)
                }
            }
        }
        let mut strip = surface()
            .px_2()
            .py_1()
            .gap_1()
            .child(line)
            .children(details);
        if let Some(r) = p
            .pending
            .as_ref()
            .filter(|r| r.kind == Kind::Image && r.host == host)
        {
            strip = strip.child(self.grant_editor(m, r, cx))
        }
        strip
    }

    /// 把已获准图片定位到纯文本正文。
    pub(super) fn plain_body(&self, m: &Mail, cx: &Context<Self>) -> Div {
        let body = m.display_body();
        let mut reader = reading::kit::reader(m, cx);
        let mut paragraph = |s: &str| reader.plain(s, self.reading_zoom);
        let Some(p) = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m))
        else {
            return paragraph(&body);
        };
        let items = p.image_items(m);
        if items.is_empty() {
            return paragraph(&body);
        }
        let slots = p.inline.slots.as_deref().unwrap_or_default();
        let mut block = v_flex().w_full().gap_2();
        for (idx, item) in items.iter().enumerate() {
            if !slots.iter().any(|(_, h, _)| h == &item.host) {
                block = block.child(self.image_strip(m, p, item, idx, 0., cx));
            }
        }
        let mut start = 0;
        for (n, (at, host, index)) in slots.iter().enumerate() {
            let Some((idx, item)) = items.iter().enumerate().find(|(_, i)| &i.host == host) else {
                continue;
            };
            let first = !slots[..n].iter().any(|(_, h, _)| h == host);
            let image = p
                .pictures
                .iter()
                .find(|(i, _)| i == item && p.allowed(i, self.content_decision(m, i)))
                .and_then(|(_, v)| v.iter().find(|(j, _)| j == index));
            if !first && image.is_none() {
                continue;
            }
            let at = if *at >= start && body.is_char_boundary(*at) {
                *at
            } else {
                body.len()
            };
            let part = body[start..at].trim_end_matches(['\n', '\r']);
            if !part.is_empty() {
                block = block.child(paragraph(part))
            }
            start = at;
            if first {
                block = block.child(self.image_strip(m, p, item, idx, 0., cx));
            }
            if let Some((_, picture)) = image {
                block = block.child(img(picture.clone()).w_full().h(px(245.)).flex_shrink_0());
            }
        }
        if start < body.len() {
            block = block.child(paragraph(&body[start..]))
        }
        block
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision, Folder, Item, Kind, Mail, Preview, Rule};

    /// 同一次阅读只自动载入受信任的普通图片。
    #[test]
    fn auto_load_only_trusted_ordinary_images_once_per_view() {
        let mut m = Mail::default();
        let mut p = Preview::new(&m);
        let item = Item::new(Kind::Image, "a.example");
        assert!(p.wants_image(&m, &item, Decision::Allow));
        assert!(!p.wants_image(&m, &item, Decision::Ask));
        assert!(!p.wants_image(&m, &Item::new(Kind::Tracker, &item.host), Decision::Allow));
        p.inline.attempted.push(item.host.clone());
        assert!(!p.wants_image(&m, &item, Decision::Allow));
        p.inline.attempted.clear();
        m.folder = Folder::Spam;
        assert!(!p.wants_image(&m, &item, Decision::Allow));
        m.trash_or_restore();
        assert!(!p.wants_image(&m, &item, Decision::Allow));
        m.trash_or_restore();
        p.inline.requested = Some(item.host.clone());
        assert!(p.wants_image(&m, &item, Decision::Allow));
        assert!(p.wants_image(&m, &item, Decision::Ask));
        assert!(!p.wants_image(&m, &item, Decision::Block));
        assert!(!p.wants_image(&m, &item, Decision::Locked));
        assert!(!p.wants_image(&m, &Item::new(Kind::Image, "b.example"), Decision::Ask));
    }

    /// 撤权仅隐藏目标来源，不重置其他来源。
    #[test]
    fn revocation_hides_target_without_resetting_another_origin() {
        let m = Mail::default();
        let mut p = Preview::new(&m);
        let a = Item::new(Kind::Image, "a.example");
        let b = Item::new(Kind::Image, "b.example");
        for i in [&a, &b] {
            p.inline.attempted.push(i.host.clone());
            p.pictures.push((i.clone(), vec![]));
            p.once.push(i.clone());
        }
        p.reset_inline_rule(Some(&Rule::message(&m, &a)));
        assert!(!p.allowed(&a, Decision::Ask));
        assert!(!p.wants_image(&m, &a, Decision::Ask));
        assert!(p.allowed(&b, Decision::Ask));
        assert_eq!(p.pictures.len(), 1);
        assert_eq!(p.pictures[0].0, b);
        assert_eq!(p.inline.attempted, [b.host]);
    }
}
