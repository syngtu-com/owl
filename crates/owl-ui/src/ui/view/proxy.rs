//! 只在用户保存后提交网络选择。连接测试使用尚未提交的草稿，不发送认证信息。
//! @author Andersen
use super::*;
use crate::ui::accounts::ProxyForm;
use gpui_kit::component::checkbox::Checkbox;
use owl_app::network::{Network, ProxyMode};

impl ProxyForm {
    /// 仅保存通过校验的地址，系统模式不持久化输入框内容。
    fn snapshot(&self, cx: &App) -> anyhow::Result<Network> {
        let mut draft = self.draft.clone();
        draft.endpoint = if matches!(draft.mode, ProxyMode::Http | ProxyMode::Socks5) {
            self.address.read(cx).value().trim().to_string()
        } else {
            String::new()
        };
        draft.configured()?;
        Ok(draft)
    }
}

impl Owl {
    /// 只测试用户选择的收件服务器。切换页面后忽略原任务结果。
    fn proxy_action(&mut self, test: Option<usize>, cx: &mut Context<Self>) {
        let Some(Page::Proxy(form)) = &mut self.page else {
            return;
        };
        if self.busy || form.testing.is_some() {
            return;
        }
        cx.notify();
        let draft = match form.snapshot(cx) {
            Ok(d) => d,
            Err(e) => {
                form.message = e.to_string();
                return;
            }
        };
        let Some(index) = test else {
            let mut next = self.profiles.clone();
            next.network = draft;
            form.message = "正在保存…".into();
            self.update_accounts(next, owl_app::accounts::Change::Network, cx);
            return;
        };
        let Some(account) = self.profiles.accounts.get(index).cloned() else {
            return;
        };
        let Ok(route) = draft.route(&account) else {
            return;
        };
        let id = uuid::Uuid::new_v4();
        form.testing = Some(id);
        let server = account.imap.clone();
        form.message = format!("正在连接 {server}…");
        let task = self
            .runtime
            .spawn_blocking(move || protocol::test_imap(&account, &route));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Page::Proxy(form)) = &mut this.page
                    && form.testing == Some(id)
                {
                    form.testing = None;
                    form.message = match result {
                        Ok(Ok(())) => format!("{server} 加密连接正常，未尝试登录"),
                        Ok(Err(e)) => format!("{server} · {e}"),
                        Err(_) => "测试中断，请重试".into(),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 使用与其他设置页相同的分组、表单及滚动容器。
    pub(super) fn proxy_page(&self, form: &ProxyForm, cx: &Context<Self>) -> Div {
        use ProxyMode::*;
        let busy = self.busy || form.testing.is_some();
        let mode = form.draft.mode;
        let mut modes = h_flex().gap_2().flex_wrap();
        for (id, label, item) in [
            ("proxy-system", "系统代理", System),
            ("proxy-http", "HTTP CONNECT", Http),
            ("proxy-socks", "SOCKS5", Socks5),
            ("proxy-vpn", "系统 VPN", Vpn),
        ] {
            modes = modes.child(
                Button::new(id)
                    .small()
                    .label(label)
                    .when(mode == item, |b| b.primary())
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Page::Proxy(form)) = &mut this.page {
                            form.draft.mode = item;
                            form.message.clear();
                            cx.notify();
                        }
                    })),
            );
        }
        let detail = match mode {
            System => "使用系统静态 HTTPS 代理和环境变量。未匹配代理时直连，不解析 PAC 脚本。",
            Http | Socks5 => {
                "填入主机和端口，例如 127.0.0.1:7890。仅支持免认证代理，连接失败时不会回退到直连。"
            }
            Vpn => {
                "请先在系统中连接 VPN。所有邮箱都遵循系统路由，Owl 无法限制 VPN 只覆盖勾选的邮箱。"
            }
        };
        let mut list = surface().px_4();
        if self.profiles.accounts.is_empty() {
            list = list.child(
                text(
                    "可以先保存代理，添加邮箱时选择「共享设置」。",
                    13.,
                    palette().dim,
                )
                .py_3(),
            );
        }
        for (i, a) in self.profiles.accounts.iter().enumerate() {
            let key = a.key();
            let own = form.draft.overrides.contains_key(&key);
            let checked = form.draft.selected.contains(&key) || own;
            list = list.when(i > 0, |row| row.child(line())).child(
                h_flex()
                    .py_2()
                    .gap_3()
                    .child(
                        Checkbox::new(("proxy-account", i))
                            .checked(checked)
                            .disabled(busy || (mode == Vpn && !own))
                            .accessibility_label(a.email.clone())
                            .on_change(cx.listener(move |this, v: &bool, _, cx| {
                                if let Some(Page::Proxy(form)) = &mut this.page {
                                    if *v {
                                        form.draft.selected.insert(key.clone());
                                    } else {
                                        form.draft.clear_account(&key);
                                    }
                                    form.message.clear();
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        text(a.email.clone(), 13., palette().text)
                            .truncate()
                            .flex_1(),
                    )
                    .child(text(
                        if own {
                            "独立代理"
                        } else if mode == Vpn {
                            "系统路由"
                        } else if checked {
                            "使用代理"
                        } else {
                            "直连"
                        },
                        12.,
                        palette().dim,
                    ))
                    .when(!protocol::simulated(a), |r| {
                        r.child(
                            Button::new(("proxy-test", i))
                                .small()
                                .ghost()
                                .label("测试收件")
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.proxy_action(Some(i), cx)
                                })),
                        )
                    }),
            );
        }
        v_flex()
            .gap_3()
            .child(heading("代理设置"))
            .child(
                surface()
                    .p_4()
                    .gap_3()
                    .child(modes)
                    .when(matches!(mode, Http | Socks5), |v| {
                        v.child(self.input_row("代理地址", &form.address))
                    })
                    .child(text(detail, 12.5, palette().sub)),
            )
            .child(heading("适用邮箱").mt_3())
            .child(text(
                "共享设置适用于勾选的邮箱。独立代理请在邮箱管理中编辑，取消勾选可改为直连。",
                12.5,
                palette().dim,
            ))
            .child(list)
            .child(
                h_flex()
                    .gap_3()
                    .child(text(form.message.clone(), 12.5, palette().sub).flex_1())
                    .child(
                        Button::new("proxy-save")
                            .primary()
                            .label("保存设置")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.proxy_action(None, cx))),
                    ),
            )
    }
}
