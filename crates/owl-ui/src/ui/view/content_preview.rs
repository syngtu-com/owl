//! 阅读区和安全中心共用一个临时会话。仅当前预览持有地址、二维码原文与临时授权图片。
//! @author Andersen
use super::*;
use crate::ui::guard::{MailKey, Tab};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use owl_app::{
    mail::{Sources, image_sources},
    safety::{
        content::{self, Decision, Item, Kind, Link, Rule, Scope},
        executable,
    },
    skills::vision,
};
use uuid::Uuid;

mod cache;
pub(in crate::ui) use cache::PictureCache;
mod inline;
mod pipeline;
pub(in crate::ui) mod reading;

/// 保留原信索引的可绘制图片。
type Pictures = Vec<(usize, Arc<Image>)>;

/// 一次阅读期间的内容访问状态。
pub(in crate::ui) struct Preview {
    /// 是否正在阅读正文。
    reader: bool,
    /// 是否请求原信排版。
    requested_html: bool,
    /// 已解码的信内图片。
    embedded: Option<Pictures>,
    /// 可中止的本地图片解码任务。
    decoding: Option<tokio::task::AbortHandle>,
    /// 是否展开受控内容详情。
    expanded: bool,
    /// 是否显示图片来源明细。
    image_details: bool,
    /// 正文内图片的排队与定位状态。
    inline: inline::Inline,
    /// 当前预览绑定的原信身份。
    key: MailKey,
    /// 是否从风险列表进入。
    pub(in crate::ui) opened_from_risk: bool,
    /// 使旧预览的异步响应失效的标记。
    token: Uuid,
    /// 本次加载或校验结果提示。
    note: String,
    /// 从已核验原信恢复的资源集合。
    sources: Option<Arc<Sources>>,
    /// 正在执行的外部资源加载任务。
    loading: Option<tokio::task::AbortHandle>,
    /// 按资源来源保存的图片内容。
    pictures: Vec<(Item, Pictures)>,
    /// 已识别的二维码信息。
    codes: Vec<String>,
    /// 只在本次预览有效的放行记录。
    once: Vec<Item>,
    /// 等待确认的规则草案。
    pending: Option<Rule>,
}
impl Drop for Preview {
    /// 预览释放时中止尚未完成的加载。
    fn drop(&mut self) {
        if let Some(job) = self.decoding.take() {
            job.abort()
        }
        if let Some(job) = self.loading.take() {
            job.abort()
        }
    }
}

impl Preview {
    /// 判断当前预览是否仍属于指定邮件。
    pub(super) fn matches(&self, m: &Mail) -> bool {
        m.owner == self.key.0 && m.id == self.key.1
    }
    /// 为新打开的邮件创建独立临时授权域。
    fn new(m: &Mail) -> Self {
        Self {
            reader: false,
            requested_html: false,
            embedded: None,
            decoding: None,
            expanded: false,
            inline: Default::default(),
            key: (m.owner.clone(), m.id.clone()),
            opened_from_risk: false,
            token: Uuid::new_v4(),
            note: String::new(),
            sources: None,
            loading: None,
            pictures: vec![],
            image_details: false,
            codes: vec![],
            once: vec![],
            pending: None,
        }
    }
    /// 结合单次授权和固定限制检查资源。
    fn allowed(&self, item: &Item, decision: Decision) -> bool {
        decision == Decision::Allow || (decision == Decision::Ask && self.once.contains(item))
    }
}

impl Owl {
    /// 释放 GPUI 的图片解码缓存，再撤销当前预览任务，避免隐藏后继续加载远端图片。
    pub(in crate::ui) fn release_mail_view(&mut self, cx: &mut App) {
        let preview = self.content_preview.take();
        let current = preview.iter().flat_map(|p| {
            p.embedded
                .iter()
                .chain(p.pictures.iter().map(|(_, pics)| pics))
        });
        for (_, image) in current.chain(self.picture_cache.pictures()).flatten() {
            gpui_kit::ImageSource::from(image.clone()).remove_asset(cx);
        }
        self.invalidate_mail_images();
    }

    /// 在模拟窗口验证隐藏和恢复期间的资源与选区，不接入操作系统通知。
    #[cfg(all(debug_assertions, feature = "visual-tests"))]
    #[doc(hidden)]
    pub fn visual_tray(&mut self, hide: bool, w: &mut Window, cx: &mut Context<Self>) {
        if hide {
            let selected = self.selected;
            let mut preview = Preview::new(&self.mails[0]);
            let image = Arc::new(Image::from_bytes(ImageFormat::Png, vec![0; 1024]));
            let weak = Arc::downgrade(&image);
            preview.embedded = Some(vec![(0, image)]);
            self.content_preview = Some(preview);
            // 使用与正文相同的本地回放入口，验证隐藏后释放当前宽度的重排树。
            let sample = Sources::local(b"Message-ID: <layout@example.invalid>\r\nContent-Type: text/html\r\n\r\n<style>@media (max-width:480px){p{font-size:12px}}</style><p>text</p>", "layout@example.invalid", |_| None).unwrap();
            let cache = self.layout_cache.get_mut();
            cache.upgrade(
                sample.web.as_ref().unwrap(),
                &sample.reading,
                model::reading::LAYOUT_VERSION,
            );
            let layout = Arc::downgrade(&cache.responsive(&sample.reading, 360).unwrap());
            assert!(layout.upgrade().is_some());
            self.suspend_view(cx);
            assert!(layout.upgrade().is_none());
            assert!(weak.upgrade().is_none());
            assert_eq!(self.selected, selected);
        } else {
            self.desktop_action(desktop::DesktopAction::Show, w, cx);
        }
    }

    /// 使当前邮件已失效的图片结果退出展示。
    pub(in crate::ui) fn invalidate_mail_images(&mut self) {
        self.picture_cache = PictureCache::default();
    }

    /// 从本机存储刷新内容授权和事件。
    pub(in crate::ui) fn refresh_content(&mut self, cx: &mut Context<Self>) {
        self.invalidate_mail_images();
        self.content_preview = None;
        self.content_book = None;
        let task = self.db.content_book();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.content_book = result.ok().and_then(Result::ok);
                cx.notify();
            });
        })
        .detach();
    }

    /// 保存规则变化并重新核对可见资源。
    pub(super) fn change_content_rule(
        &mut self,
        old: Option<Rule>,
        next: Option<Rule>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.content_book.is_none() {
            return;
        }
        self.invalidate_mail_images();
        let changed = next.as_ref().or(old.as_ref()).cloned();
        let task = self.db.set_content_rule(old, next);
        self.busy = true;
        if let Some(p) = &mut self.content_preview {
            if let Some(job) = p.loading.take() {
                job.abort()
            }
            p.token = Uuid::new_v4();
            p.pending = None;
            if p.reader {
                p.reset_inline_rule(changed.as_ref());
            } else {
                p.pictures.clear();
                p.once.clear();
                p.codes.clear();
            }
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                let note = if let Ok(Ok(book)) = result {
                    this.content_book = Some(book);
                    "规则已更新。具体状态取决于全部匹配规则，阻止优先。"
                } else {
                    this.refresh_content(cx);
                    "规则保存失败，请核对邮件及本地存储。"
                };
                if let Some(p) = &mut this.content_preview {
                    p.note = note.into()
                } else if let Some(Page::Guard(p)) = &mut this.page {
                    p.message = note.into()
                }
                this.status = note.into();
                cx.notify();
            });
        })
        .detach();
    }

    /// 为当前预览记录处置动作。
    fn log_content(&mut self, kind: Kind, action: &'static str, cx: &mut Context<Self>) {
        let Some(p) = &self.content_preview else {
            return;
        };
        self.record_content(p.key.clone(), kind, action, cx);
    }

    /// 按原信身份提交受控访问历史。
    fn record_content(
        &mut self,
        key: MailKey,
        kind: Kind,
        action: &'static str,
        cx: &mut Context<Self>,
    ) {
        let task = self.db.content_event(key.0, key.1, kind, action);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(Ok(book)) = result {
                    if let Some(b) = &mut this.content_book {
                        b.events = book.events
                    }
                } else {
                    this.status = "内容操作记录写入失败".into()
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 仅保留仍符合当前阅读范围的预览。
    pub(super) fn retain_content_preview(&mut self) {
        let Some(p) = &self.content_preview else {
            return;
        };
        let visible = match &self.page {
            Some(Page::Guard(g)) if !p.reader && g.tab == Tab::Content => {
                self.mails.iter().any(|m| p.matches(m))
            }
            None if p.reader
                && self.editor.is_none()
                && !self.outputs.library
                && !self.planner.visible
                && !self.planner.mail_board =>
            {
                self.selected
                    .and_then(|i| self.mails.get(i))
                    .is_some_and(|m| p.matches(m))
            }
            _ => false,
        };
        if !visible
            && let Some(p) = self.content_preview.take()
            && p.reader
            && !p.pictures.is_empty()
            && let Some(m) = self.mails.iter().find(|m| p.matches(m))
        {
            let mut cache = std::mem::take(&mut self.picture_cache);
            cache.remember(m, &p, |item| self.content_decision(m, item));
            self.picture_cache = cache;
        }
    }

    /// 展开指定原信的受控资源详情。
    pub(in crate::ui) fn expand_content(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(m) = self.mails.get(i) {
            if let Some(p) = &mut self.content_preview
                && p.reader
                && p.matches(m)
            {
                p.expanded = true;
            } else {
                let mut p = Preview::new(m);
                p.reader = self.page.is_none();
                p.expanded = true;
                self.content_preview = Some(p);
            }
            cx.notify()
        }
    }

    /// 按展开状态提供收起或查看入口。
    pub(super) fn expand_button(&self, i: usize, open: bool, cx: &Context<Self>) -> Button {
        Button::new(("content-details", i))
            .small()
            .outline()
            .h(px(ACTION_HEIGHT))
            .accessibility_label(if open {
                "收起受限内容"
            } else {
                "查看受限内容详情"
            })
            .child(if open { "收起" } else { "查看详情" })
            .child(icon(if open { G::ChevronUp } else { G::ChevronDown }, 14.))
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, _, cx| {
                if open {
                    this.close_details();
                    cx.notify()
                } else {
                    this.expand_content(i, cx)
                }
            }))
    }

    /// 生成阅读区中的内容安全提示。
    pub(super) fn reader_content(&self, i: usize, m: &Mail, cx: &Context<Self>) -> Option<Div> {
        let mut items = content::inventory(m);
        items.retain(|i| i.kind != Kind::Image);
        if let Some(src) = self
            .content_preview
            .as_ref()
            .and_then(|p| p.sources.as_ref())
        {
            for (host, _) in src.domains(Kind::Tracker) {
                if !items
                    .iter()
                    .any(|i| i.kind == Kind::Tracker && i.host == host)
                {
                    items.push(Item::new(Kind::Tracker, host));
                }
            }
        }
        if items.is_empty() {
            return None;
        }
        let open = self
            .content_preview
            .as_ref()
            .is_some_and(|p| p.matches(m) && p.expanded);
        let labels = Kind::ALL
            .into_iter()
            .filter(|k| items.iter().any(|i| i.kind == *k))
            .map(Kind::label)
            .collect::<Vec<_>>()
            .join(" · ");
        Some(
            surface()
                .p_3()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(icon(G::ShieldAlert, 16.).text_color(rgb(if m.restricted() {
                            palette().warning
                        } else {
                            palette().sub
                        })))
                        .child(
                            text(format!("受限内容 · {labels}"), 12.5, palette().sub)
                                .flex_1()
                                .min_w(px(110.)),
                        )
                        .child(self.expand_button(i, open, cx)),
                )
                .when(open, |e| e.child(self.content_details(m, &items, cx))),
        )
    }

    /// 核对异步结果的预览标记和原信。
    fn current_content(&self, token: Uuid) -> Option<(&Preview, &Mail)> {
        let p = self.content_preview.as_ref().filter(|p| p.token == token)?;
        Some((p, self.mails.iter().find(|m| p.matches(m))?))
    }

    /// 从原信提取可复核的资源来源。
    fn inspect_sources(&mut self, token: Uuid, cx: &mut Context<Self>) {
        let Some((p, m)) = self.current_content(token) else {
            return;
        };
        if p.loading.is_some() || self.busy {
            return;
        }
        let Some(account) = self.profiles.owner(m).cloned() else {
            self.content_preview.as_mut().unwrap().note = "缺少邮箱配置，无法核对原信。".into();
            cx.notify();
            return;
        };
        if !protocol::simulated(&account)
            && (!self.profiles.vault.contains_key(&m.owner)
                || owl_app::link::Location::original(&m.id).is_none())
        {
            self.content_preview.as_mut().unwrap().note =
                "仅有本地记录，缺少服务器原信或邮箱授权。仍可查看已保存的检测结果。".into();
            cx.notify();
            return;
        }
        let job = self.runtime.spawn(image_sources(
            self.db.clone(),
            self.runtime.clone(),
            account,
            m.id.clone(),
            m.message_id.clone(),
        ));
        let panel = self.content_preview.as_mut().unwrap();
        panel.loading = Some(job.abort_handle());
        panel.note = "正在只读获取原信，不会访问图片或链接网站…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let Some(p) = this.content_preview.as_mut().filter(|p| p.token == token) else {
                    return;
                };
                p.loading = None;
                p.note = match result {
                    Ok(Ok(src)) => {
                        // 再次核对原信时，禁止把旧缓存图片套在另一份排版上。
                        if !p.pictures.is_empty()
                            && !this.mails.iter().any(|m| p.matches(m) && m.web == src.web)
                        {
                            p.pictures.clear();
                            p.inline.attempted.clear();
                        }
                        if p.reader
                            && let Some(web) = src.web.as_ref()
                            && let Some(m) = this.mails.iter_mut().find(|m| p.matches(m))
                            && !m.restricted()
                            && !m.is_junk()
                            && m.folder != Folder::Drafts
                            && m.web
                                .as_ref()
                                .is_none_or(|cached| cached.version < web.version)
                        {
                            m.reading = Some(src.reading.clone());
                            m.web = Some(web.clone());
                            m.layout_version = model::reading::LAYOUT_VERSION;
                            // 串行写入，失败仅影响下次是否还需读原信。
                            drop(this.db.cache_reading(m));
                        }
                        let omitted = src.omitted;
                        let local = src.is_local();
                        p.sources = Some(Arc::new(src));
                        if local {
                            "已核对离线原信，仅从本机加载图片。"
                        } else if omitted {
                            "已核对原信。部分图片地址不受支持或超出限制。"
                        } else {
                            "已核对原信，尚未访问外部网站。"
                        }
                    }
                    _ => "无法读取原信。请检查授权、网络或邮件是否仍在服务器上。",
                }
                .into();
                cx.notify();
            });
        })
        .detach();
    }

    /// 加载获准来源中的图片并核对当前上下文。
    fn load_images(&mut self, token: Uuid, item: Item, cx: &mut Context<Self>) {
        let Some((p, m)) = self.current_content(token) else {
            return;
        };
        if self.busy || p.loading.is_some() || !p.allowed(&item, self.content_decision(m, &item)) {
            return;
        }
        let Some(src) = p.sources.clone() else { return };
        if !src.domains(item.kind).any(|(d, _)| d == item.host) {
            return;
        }
        let local = src.is_local();
        let kind = item.kind;
        let host = item.host.clone();
        // 自动预取、减少动态效果及同一封信已播放其他动画时只用静态首帧。
        let play = p.inline.inflight.is_none()
            && !cx.reduce_motion()
            && !p
                .pictures
                .iter()
                .flat_map(|(_, pictures)| pictures)
                .any(|(_, image)| image.bytes().starts_with(b"GIF8"));
        let job = self.runtime.spawn(async move {
            if play {
                src.load_manual(kind, &host).await
            } else {
                src.load_indexed(kind, &host).await
            }
        });
        let p = self.content_preview.as_mut().unwrap();
        p.loading = Some(job.abort_handle());
        p.note = format!("正在从 {} 加载…", item.host);
        self.log_content(kind, "请求图片", cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let Some(p) = this.content_preview.as_mut().filter(|p| p.token == token) else {
                    return;
                };
                p.loading = None;
                let inline = p.inline.inflight.take().is_some();
                p.note = match result {
                    Ok(Ok(images)) => {
                        let n = images.len();
                        let pictures = images
                            .into_iter()
                            .map(|(index, b)| {
                                let format = if b.starts_with(b"GIF8") {
                                    ImageFormat::Gif
                                } else {
                                    ImageFormat::Png
                                };
                                (index, Arc::new(Image::from_bytes(format, b)))
                            })
                            .collect();
                        p.pictures.push((item, pictures));
                        if inline {
                            String::new()
                        } else if local {
                            format!("已加载 {n} 张本地图片，未访问外部网站。")
                        } else {
                            format!("已加载 {n} 张。收起会清除预览，已发出的请求无法撤回。")
                        }
                    }
                    _ => "未能加载图片，请检查来源或网络。".into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// 对选中资源进行本机二维码识别。
    fn read_codes(&mut self, token: Uuid, item: Item, cx: &mut Context<Self>) {
        let Some((p, m)) = self.current_content(token) else {
            return;
        };
        if self.busy || p.loading.is_some() || !p.allowed(&item, self.content_decision(m, &item)) {
            return;
        }
        let files = m
            .files
            .iter()
            .filter(|f| vision::supported(f) && f.len <= 5 * 1024 * 1024)
            .take(4)
            .cloned()
            .collect::<Vec<_>>();
        let db = self.db.clone();
        let job = self.runtime.spawn(async move {
            let mut values = vec![];
            for file in files {
                if let Ok(Ok(bytes)) = db.data(file).await
                    && let Ok(Some(list)) =
                        tokio::task::spawn_blocking(move || vision::preview_codes(&bytes)).await
                {
                    values.extend(list);
                }
            }
            values
        });
        let p = self.content_preview.as_mut().unwrap();
        p.loading = Some(job.abort_handle());
        p.note = "正在本机重新解析二维码…".into();
        self.log_content(Kind::Qr, "本机解析二维码", cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let Some(p) = this.content_preview.as_mut().filter(|p| p.token == token) else {
                    return;
                };
                p.loading = None;
                p.codes = result.unwrap_or_default();
                p.note = if p.codes.is_empty() {
                    "当前设备无法重新解析，或附件已不在本机。"
                } else {
                    "仅展示解析结果，未访问网址或调用外部应用。"
                }
                .into();
                cx.notify();
            });
        })
        .detach();
    }

    /// 提供按邮件、发件人或域名授权的菜单。
    fn grant_menu(
        &self,
        m: &Mail,
        item: &Item,
        idx: usize,
        token: Uuid,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut options = vec![];
        let rule = Rule::message(m, item);
        if item.can_allow() {
            options.push(("允许此邮件", rule.clone()));
            if let Some(sender) = Rule::sender(m, item) {
                options.push(("信任此发件人", sender))
            }
            if !item.host.is_empty() {
                options.push((
                    "信任此域名",
                    Rule {
                        scope: Scope::Domain,
                        ..rule.clone()
                    },
                ));
            }
        }
        options.push((
            "阻止此邮件的此类内容",
            Rule {
                block: true,
                ..rule.clone()
            },
        ));
        if !item.host.is_empty() {
            options.push((
                "始终阻止此域名",
                Rule {
                    scope: Scope::Domain,
                    block: true,
                    ..rule
                },
            ));
        }
        let view = cx.weak_entity();
        Button::new(("content-grant", idx))
            .small()
            .outline()
            .h(px(28.))
            .accessibility_label(format!("设置{}规则", item.kind.label()))
            .child(if item.kind == Kind::Image && self.page.is_none() {
                "权限"
            } else {
                "规则"
            })
            .child(icon(G::ChevronDown, 14.))
            .disabled(self.busy || self.content_book.is_none())
            .dropdown_menu(move |mut menu, _, _| {
                for (label, r) in options.clone() {
                    let weak = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(p) =
                                this.content_preview.as_mut().filter(|p| p.token == token)
                            {
                                p.pending = Some(r.clone());
                                cx.notify()
                            }
                        });
                    }));
                }
                menu
            })
    }

    /// 编辑待提交的访问条件。
    fn grant_editor(&self, m: &Mail, r: &Rule, cx: &Context<Self>) -> Div {
        let next = r.clone();
        let old = self
            .content_book
            .as_ref()
            .and_then(|b| b.rules.iter().find(|x| x.same_target(r)))
            .cloned();
        let mut row = h_flex().flex_wrap().gap_2();
        if !matches!(r.scope, Scope::Message(_)) {
            for (n, label) in ["仅当前邮箱", "全部邮箱"].into_iter().enumerate() {
                let key = (n == 0).then(|| m.owner.clone());
                row = row.child(
                    Button::new(("grant-owner", n))
                        .small()
                        .ghost()
                        .when(key == r.owner, |b| b.bg(rgb(palette().hover)))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(r) = this
                                .content_preview
                                .as_mut()
                                .and_then(|p| p.pending.as_mut())
                            {
                                r.owner = key.clone();
                                cx.notify()
                            }
                        })),
                );
            }
        }
        let title = format!(
            "{} · {}",
            if r.block {
                "持续阻止"
            } else {
                "持续允许"
            },
            self.scope_label(r)
        );
        let cancel = Button::new("grant-cancel")
            .small()
            .ghost()
            .child("取消")
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(p) = &mut this.content_preview {
                    p.pending = None;
                    cx.notify()
                }
            }));
        let label = if old.is_some() {
            "更新规则"
        } else {
            "保存规则"
        };
        let save = Button::new("grant-save")
            .small()
            .primary()
            .disabled(self.busy)
            .accessibility_label(label)
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_content_rule(old.clone(), Some(next.clone()), cx)
            }));
        surface().p_3().gap_2().child(text(title,13.,palette().text))
            .child(text(if r.kind==Kind::Image && !r.block {"阅读匹配的邮件时将自动加载此来源的普通图片，可能暴露 IP 和阅读时间。发件地址可能被冒用。"} else {"发件地址可能被冒用。可在信任管理中暂停或撤销。"},12.,palette().sub))
            .child(row.child(spacer()).child(cancel).child(save))
    }

    /// 展示链接的真实来源和核对入口。
    fn link_row(
        &self,
        idx: usize,
        token: Uuid,
        item: &Item,
        link: &Link,
        cx: &Context<Self>,
    ) -> Div {
        let target = link.clone();
        let item = item.clone();
        let check = Item::new(Kind::Link, &link.host);
        let visit = link.visit
            && self.current_content(token).is_some_and(|(_, mail)| {
                !matches!(
                    self.content_decision(mail, &check),
                    Decision::Locked | Decision::Block
                )
            });
        v_flex()
            .gap_1()
            .child(text(link.address.clone(), 12., palette().sub).w_full())
            .when(!visit, |e| {
                e.child(text(
                    "仅供核对，禁止直接打开此目标。",
                    12.,
                    palette().warning,
                ))
            })
            .when(visit, |e| {
                e.child(
                    h_flex().child(spacer()).child(
                        Button::new(("visit-link", idx))
                            .small()
                            .outline()
                            .child("确认在浏览器打开")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let Some((p, m)) = this.current_content(token) else {
                                    return;
                                };
                                if !target.visit
                                    || (item.kind == Kind::Link && target.host != item.host)
                                    || matches!(
                                        this.content_decision(m, &check),
                                        Decision::Locked | Decision::Block
                                    )
                                    || !p.allowed(&item, this.content_decision(m, &item))
                                {
                                    return;
                                }
                                this.log_content(item.kind, "确认打开外部链接", cx);
                                cx.open_url(&target.address);
                            })),
                    ),
                )
            })
    }

    /// 展开原信资源及其有效授权。
    pub(super) fn content_details(&self, m: &Mail, items: &[Item], cx: &Context<Self>) -> Div {
        let Some(p) = self.content_preview.as_ref().filter(|p| p.matches(m)) else {
            return div();
        };
        let token = p.token;
        let mut groups = items.to_vec();
        let has_links = groups.iter().any(|i| i.kind == Kind::Link);
        let mut links = if has_links { content::links(m) } else { vec![] };
        let inspect = groups.iter().any(|i| {
            i.kind.image()
                || (i.kind == Kind::Link && (i.host.is_empty() || m.html_signals.is_some()))
        });
        if let Some(src) = &p.sources {
            if src.domains(Kind::Image).next().is_some()
                || src.domains(Kind::Tracker).next().is_some()
            {
                groups.retain(|i| !i.kind.image() || !i.host.is_empty());
            }
            for k in [Kind::Image, Kind::Tracker] {
                if p.reader && k == Kind::Image {
                    continue;
                }
                for (domain, count) in src.domains(k) {
                    if let Some(i) = groups.iter_mut().find(|i| i.kind == k && i.host == domain) {
                        i.count = count
                    } else {
                        groups.push(Item {
                            kind: k,
                            host: domain.into(),
                            count,
                        })
                    }
                }
            }
            if has_links && !src.links.is_empty() {
                groups.retain(|i| i.kind != Kind::Link || !i.host.is_empty());
                for l in &src.links {
                    if !links.contains(l) {
                        Item::group(&mut groups, Kind::Link, &l.host);
                        links.push(l.clone())
                    }
                }
            }
        }
        let mut panel = v_flex().gap_2().pt_2().child(line());
        if inspect {
            panel = panel.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        text(
                            if self.profiles.owner(m).is_some_and(protocol::simulated) {
                                "从本机读取原信与图片，不会访问外部网站。"
                            } else {
                                "读取原信仅联系邮箱。加载远程图片可能暴露 IP 和阅读时间。"
                            },
                            12.,
                            palette().sub,
                        )
                        .flex_1()
                        .min_w(px(150.)),
                    )
                    .when(p.sources.is_none(), |e| {
                        e.child(
                            Button::new("read-origins")
                                .small()
                                .outline()
                                .h(px(28.))
                                .accessibility_label("查看原信来源")
                                .child("查看原信来源")
                                .disabled(self.busy || p.loading.is_some())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.inspect_sources(token, cx)
                                })),
                        )
                    }),
            );
        }
        if !p.note.is_empty() && p.inline.inflight.is_none() {
            panel = panel.child(text(p.note.clone(), 12., palette().sub))
        }
        if p.once
            .iter()
            .any(|item| !p.reader || item.kind != Kind::Image)
            || (p.loading.is_some() && p.inline.inflight.is_none())
            || p.pictures
                .iter()
                .any(|(item, _)| !p.reader || item.kind != Kind::Image)
            || !p.codes.is_empty()
        {
            panel = panel.child(
                h_flex().child(spacer()).child(
                    Button::new("close-preview")
                        .small()
                        .outline()
                        .child(if p.loading.is_some() {
                            "取消加载"
                        } else {
                            "结束本次预览"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((p, _)) = this.current_content(token) {
                                for kind in p
                                    .once
                                    .iter()
                                    .filter(|i| !p.reader || i.kind != Kind::Image)
                                    .map(|i| i.kind)
                                    .collect::<Vec<_>>()
                                {
                                    this.log_content(kind, "结束临时授权", cx)
                                }
                                this.close_details();
                                cx.notify();
                            }
                        })),
                ),
            );
        }
        for (idx, item) in groups.iter().enumerate() {
            let kind = item.kind;
            let d = self.content_decision(m, item);
            let allowed = p.allowed(item, d);
            let status = if allowed && d == Decision::Ask {
                "仅本次允许"
            } else {
                d.label()
            };
            let mut row = v_flex().gap_2().py_1().child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(text(kind.label(), 13., palette().text).font_weight(FontWeight::MEDIUM))
                    .when(!item.host.is_empty(), |e| {
                        e.child(text(item.host.clone(), 12., palette().sub))
                    })
                    .when(item.count > 1, |e| {
                        e.child(text(format!("{} 项", item.count), 12., palette().dim))
                    })
                    .child(spacer())
                    .child(text(
                        status,
                        12.,
                        if allowed {
                            palette().success
                        } else {
                            palette().sub
                        },
                    )),
            );
            if d == Decision::Locked {
                row = row.child(text(
                    "当前策略不允许访问。脚本、表单等活动内容不会在 Owl 中执行。",
                    12.,
                    palette().sub,
                ));
            } else {
                let mut buttons = h_flex().flex_wrap().gap_2().justify_end();
                let loadable = p
                    .sources
                    .as_ref()
                    .is_some_and(|src| src.domains(kind).any(|(h, _)| h == item.host));
                let loaded = p
                    .pictures
                    .iter()
                    .find(|(r, _)| r.kind == kind && r.host == item.host);
                if kind == Kind::Attachment {
                    row = row.child(text(
                        format!(
                            "{} · 仅保存到本机，切勿运行未知附件。",
                            m.files
                                .iter()
                                .filter(|f| executable(&f.name))
                                .map(|f| f.name.as_str())
                                .collect::<Vec<_>>()
                                .join("、")
                        ),
                        12.,
                        palette().warning,
                    ))
                }
                if kind == Kind::Tracker {
                    row = row.child(text(
                        "尺寸、隐藏样式或路径疑似用于跟踪，无法据此确认用途。",
                        12.,
                        palette().warning,
                    ))
                }
                if d == Decision::Block {
                    row = row.child(text(
                        "命中阻止规则。可在「信任管理 → 内容授权」中调整。",
                        12.,
                        palette().sub,
                    ));
                } else if kind.image() && !loadable {
                    row = row.child(text(
                        if p.sources.is_some() {
                            "原信中没有该来源的可用 HTTPS 图片。"
                        } else {
                            "请先查看原信来源，核对后可选择加载。"
                        },
                        12.,
                        palette().dim,
                    ));
                } else if kind == Kind::Link && !links.iter().any(|l| l.host == item.host) {
                    row = row.child(text(
                        "本地仅有检测记录。若原信仍可用，可尝试读取隐藏链接。",
                        12.,
                        palette().sub,
                    ));
                } else if kind == Kind::Qr && !vision::AVAILABLE {
                    row = row.child(text("当前平台暂不支持本机二维码解析。", 12., palette().sub));
                } else if loaded.is_none()
                    && (!allowed || kind.image() || (kind == Kind::Qr && p.codes.is_empty()))
                {
                    let target = item.clone();
                    let label = match kind {
                        Kind::Image | Kind::Tracker if !allowed => "仅本次加载",
                        Kind::Image | Kind::Tracker => "加载图片",
                        Kind::Qr => "本机解析",
                        Kind::Attachment => "本次允许保存",
                        _ => "本次查看地址",
                    };
                    buttons = buttons.child(
                        Button::new(("allow-once", idx))
                            .small()
                            .outline()
                            .h(px(28.))
                            .accessibility_label(label)
                            .child(label)
                            .disabled(self.busy || p.loading.is_some())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let Some((_, m)) = this.current_content(token) else {
                                    return;
                                };
                                let decision = this.content_decision(m, &target);
                                if decision == Decision::Ask {
                                    let p = this.content_preview.as_mut().unwrap();
                                    if !p.once.contains(&target) {
                                        p.once.push(target.clone());
                                        this.log_content(kind, "仅本次允许", cx)
                                    }
                                } else if decision != Decision::Allow {
                                    return;
                                }
                                if kind.image() {
                                    this.load_images(token, target.clone(), cx)
                                } else if kind == Kind::Qr {
                                    this.read_codes(token, target.clone(), cx)
                                }
                                cx.notify()
                            })),
                    );
                }
                if allowed {
                    if let Some((_, images)) = loaded {
                        for (_, image) in images {
                            row = row.child(img(image.clone()).w_full().h(px(245.)).flex_shrink_0())
                        }
                    }
                    if kind == Kind::Link {
                        for (n, l) in links
                            .iter()
                            .enumerate()
                            .filter(|(_, l)| l.host == item.host)
                        {
                            row = row.child(self.link_row(n, token, item, l, cx))
                        }
                    }
                    if kind == Kind::Qr {
                        for (n, code) in p.codes.iter().enumerate() {
                            if let Some(l) = Link::inspect(code) {
                                let qr = Item::new(Kind::Qr, "");
                                row = row.child(self.link_row(200 + n, token, &qr, &l, cx));
                            } else {
                                row = row.child(text(
                                    code.chars().filter(|c| !c.is_control()).collect::<String>(),
                                    12.,
                                    palette().sub,
                                ));
                            }
                        }
                    }
                    if kind == Kind::Attachment {
                        for (j, f) in m
                            .files
                            .iter()
                            .enumerate()
                            .filter(|(_, f)| executable(&f.name))
                        {
                            let id = f.id.clone();
                            let target = item.clone();
                            row = row.child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        text(f.name.clone(), 12., palette().text)
                                            .flex_1()
                                            .min_w_0()
                                            .truncate(),
                                    )
                                    .child(
                                        Button::new(("file-confirm", j))
                                            .small()
                                            .outline()
                                            .child("确认另存为")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let Some((p, m)) = this.current_content(token)
                                                else {
                                                    return;
                                                };
                                                if !p.allowed(
                                                    &target,
                                                    this.content_decision(m, &target),
                                                ) {
                                                    return;
                                                }
                                                if let Some(file) = m
                                                    .files
                                                    .iter()
                                                    .find(|f| f.id == id && executable(&f.name))
                                                    .cloned()
                                                {
                                                    this.log_content(
                                                        Kind::Attachment,
                                                        "请求另存为",
                                                        cx,
                                                    );
                                                    this.download(file, cx);
                                                }
                                            })),
                                    ),
                            );
                        }
                    }
                }
                buttons = buttons.child(self.grant_menu(m, item, idx, token, cx));
                row = row.child(buttons);
            }
            if let Some(r) = p
                .pending
                .as_ref()
                .filter(|r| r.kind == item.kind && r.host == item.host)
            {
                row = row.child(self.grant_editor(m, r, cx));
            }
            panel = panel.when(idx > 0, |e| e.child(line())).child(row);
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision, Item, Kind, Mail, Preview};
    /// 本次放行仅限当前预览且不能绕过阻止规则。
    #[test]
    fn one_time_access_is_bound_to_the_preview_and_cannot_override_blocks() {
        let mut m = Mail {
            owner: "work".into(),
            id: "1".into(),
            ..Default::default()
        };
        let mut p = Preview::new(&m);
        let i = Item::new(Kind::Image, "cdn.example.com");
        p.once.push(i.clone());
        assert!(p.allowed(&i, Decision::Ask));
        assert!(!p.allowed(&i, Decision::Locked));
        assert!(!p.allowed(&i, Decision::Block));
        assert!(!p.allowed(&Item::new(Kind::Tracker, &i.host), Decision::Ask));
        assert!(!Preview::new(&m).allowed(&i, Decision::Ask));
        m.owner = "life".into();
        assert!(!p.matches(&m));
    }
}
