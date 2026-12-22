//! 远程图片只在当前预览中按来源授权，不修改原信、风险判定或名单。
use super::*;
use crate::ui::guard::{Guard, MailKey, Tab};
use owl_app::mail::{Sources, image_sources};
use uuid::Uuid;

pub(in crate::ui) struct RemotePanel {
    key: MailKey,
    token: Uuid,
    note: String,
    sources: Option<Arc<Sources>>,
    loading: Option<tokio::task::AbortHandle>,
    pictures: Vec<(String, Vec<Arc<Image>>)>,
}

impl Drop for RemotePanel {
    fn drop(&mut self) {
        if let Some(job) = self.loading.take() {
            job.abort();
        }
    }
}

impl RemotePanel {
    fn matches(&self, m: &Mail) -> bool {
        m.owner == self.key.0 && m.id == self.key.1 && m.has_remote_images()
    }
}

impl Owl {
    pub(super) fn retain_remote_preview(&mut self) {
        let Some(panel) = &self.remote_images else {
            return;
        };
        let visible = match &self.page {
            Some(Page::Guard(g)) if g.tab == Tab::Remote => {
                self.mails.iter().any(|m| panel.matches(m))
            }
            None if self.editor.is_none() && !self.planner.visible => self
                .selected
                .and_then(|i| self.mails.get(i))
                .is_some_and(|m| panel.matches(m)),
            _ => false,
        };
        if !visible {
            self.remote_images = None;
        }
    }

    fn inspect_images(&mut self, key: MailKey, cx: &mut Context<Self>) {
        let Some(mail) = self
            .mails
            .iter()
            .find(|m| m.owner == key.0 && m.id == key.1 && m.has_remote_images())
        else {
            return;
        };
        let Some(account) = self.profiles.owner(mail).cloned() else {
            return;
        };
        let message_id = mail.message_id.clone();
        let id = key.1.clone();
        let token = Uuid::new_v4();
        let offline = !self.profiles.vault.contains_key(&key.0)
            || owl_app::link::Location::original(&id).is_none();
        self.remote_images = Some(RemotePanel {
            key,
            token,
            sources: None,
            loading: None,
            pictures: Vec::new(),
            note: if offline {
                "仅有本地检测记录，缺少服务器原信或邮箱授权，无法获取图片来源。"
            } else {
                "正在从邮箱只读获取原信，尚未连接图片网站…"
            }
            .into(),
        });
        cx.notify();
        if offline {
            return;
        }
        let task = image_sources(
            self.db.clone(),
            self.runtime.clone(),
            account,
            id,
            message_id,
        );
        cx.spawn(async move |this,cx| {
            let result = task.await;
            let _ = this.update(cx, |this,cx| {
                let Some(panel) = this.remote_images.as_mut().filter(|p| p.token == token) else {return};
                panel.note = match result {
                    Ok(sources) if sources.domains().next().is_some() => {
                        let skipped = sources.omitted;
                        panel.sources = Some(Arc::new(sources));
                        let mut note = "选择要加载的来源。对方可能获知你的 IP 地址和阅读时间，也可能通过专属链接识别收件人。仅本次查看有效。".to_string();
                        if skipped {note.push_str("部分地址不受支持或超出数量限制。");}
                        note
                    }
                    Ok(_) => "原信中没有可加载的 HTTPS 图片地址。".into(),
                    Err(_) => "无法读取原信。请检查邮箱授权、网络或服务器上是否仍保留此邮件。".into(),
                };
                cx.notify();
            });
        }).detach();
    }

    fn load_images(&mut self, token: Uuid, host: String, cx: &mut Context<Self>) {
        let Some(panel) = self
            .remote_images
            .as_mut()
            .filter(|p| p.token == token && p.loading.is_none())
        else {
            return;
        };
        let Some(sources) = panel.sources.clone() else {
            return;
        };
        let Some((_, count)) = sources.domains().find(|(domain, _)| *domain == host) else {
            return;
        };
        let domain = host.clone();
        let job = self
            .runtime
            .spawn(async move { sources.load(&domain).await });
        panel.loading = Some(job.abort_handle());
        panel.note = format!("正在从 {host} 加载图片…");
        cx.notify();
        cx.spawn(async move |this,cx| {
            let result = job.await;
            let _ = this.update(cx, |this,cx| {
                let Some(panel) = this.remote_images.as_mut().filter(|p| p.token==token) else {return};
                panel.loading = None;
                panel.note = match result {
                    Ok(Ok(images)) => {
                        let n = images.len();
                        let pictures = images.into_iter().map(|b| Arc::new(Image::from_bytes(ImageFormat::Png,b))).collect();
                        panel.pictures.push((host,pictures));
                        format!("本次已加载 {n} / {count} 张。重新阻止会隐藏图片，无法撤回已发出的请求。")
                    }
                    _ => "加载失败。来源受限、网络超时或图片不受支持，仍保持拦截。".into(),
                };
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn remote_controls(&self, i: usize, m: &Mail, cx: &Context<Self>) -> Div {
        let base = surface().p_3().gap_2();
        let Some(panel) = self.remote_images.as_ref().filter(|p| p.matches(m)) else {
            let key = (m.owner.clone(), m.id.clone());
            return base.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(text("已阻止加载远程图片", 12.5, SUB))
                    .child(spacer())
                    .child(
                        Button::new(("remote-inspect", i))
                            .small()
                            .outline()
                            .h(px(ACTION_HEIGHT))
                            .child("查看图片来源")
                            .tooltip("从邮箱只读获取原信，确认前不会访问图片网站")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.inspect_images(key.clone(), cx)
                            })),
                    ),
            );
        };
        let token = panel.token;
        let close = if !panel.pictures.is_empty() {
            "重新阻止"
        } else if panel.loading.is_some() {
            "取消加载"
        } else {
            "保持阻止"
        };
        let mut block = base.child(
            h_flex()
                .gap_2()
                .items_start()
                .flex_wrap()
                .child(text(panel.note.clone(), 12.5, SUB).flex_1().min_w_0())
                .child(
                    Button::new(("remote-hide", i))
                        .small()
                        .outline()
                        .h(px(ACTION_HEIGHT))
                        .child(close)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remote_images = None;
                            cx.notify()
                        })),
                ),
        );
        if let Some(sources) = &panel.sources {
            for (idx, (domain, n)) in sources.domains().enumerate() {
                let host = domain.to_owned();
                let mut row = h_flex().gap_2().flex_wrap().child(
                    text(format!("{domain} · {n} 张"), 12., TEXT)
                        .flex_1()
                        .min_w_0(),
                );
                if let Some((_, images)) = panel.pictures.iter().find(|(name, _)| name == domain) {
                    block = block.child(row);
                    for image in images {
                        block =
                            block.child(img(image.clone()).w_full().h(px(245.)).flex_shrink_0());
                    }
                } else {
                    row = row.child(
                        Button::new(("remote-load", idx))
                            .small()
                            .outline()
                            .h(px(ACTION_HEIGHT))
                            .child("仅本次加载")
                            .disabled(panel.loading.is_some())
                            .tooltip("访问该网站可能暴露 IP、阅读时间和收件人身份")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load_images(token, host.clone(), cx)
                            })),
                    );
                    block = block.child(row);
                }
            }
        }
        block
    }

    pub(super) fn remote_list(&self, p: &Guard, owner: Option<&str>, cx: &Context<Self>) -> Div {
        let q = p.query.read(cx).value().trim().to_lowercase();
        let mut rows = self
            .mails
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.has_remote_images()
                    && owner.is_none_or(|a| a == m.owner)
                    && (q.is_empty()
                        || [m.title(), m.from.as_str(), m.sender(), "远程图片"]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&q)))
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|(_, m)| std::cmp::Reverse(m.time));
        let mut page=v_flex().gap_3()
            .child(hint_box("默认阻止远程图片。查看来源只联系邮箱服务器，选择来源后才访问图片网站。不会解除本封邮件的其他防护。"))
            .child(h_flex().gap_2().child(div().flex_1().min_w_0().child(control(&p.query))).child(text(format!("{} 封",rows.len()),12.,DIM)));
        if rows.is_empty() {
            return page.child(text("没有匹配的远程图片记录", 13., SUB));
        }
        for &(i, m) in rows.iter().take(p.limit) {
            let address = self.profiles.owner(m).map_or("", Account::address);
            page = page.child(
                surface()
                    .p_3()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                text(m.filtered(m.title()).into_owned(), 14., TEXT)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(self.button(
                                ("remote-view", i),
                                G::Mail,
                                "查看原信",
                                A::Guard(GuardAction::View(i)),
                                cx,
                            )),
                    )
                    .child(text(format!("{}  →  {address}", m.from), 12., DIM).truncate())
                    .when(m.restricted(), |e| {
                        e.child(text("本封邮件存在风险，请谨慎加载图片。", 12., 0xffac80))
                    })
                    .child(self.remote_controls(i, m, cx)),
            );
        }
        page.when(rows.len() > p.limit, |e| {
            e.child(self.button(
                "remote-more",
                G::ChevronDown,
                "加载更多",
                A::Guard(GuardAction::More),
                cx,
            ))
        })
    }
}
