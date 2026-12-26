//! 邮箱接入助手，入口、网络和完成页共用设置窗口及主题。
//! @author Andersen
use super::*;
use crate::ui::onboarding::{Choice, Step};
use owl_app::network::ProxyMode;

impl Owl {
    /// 先提供地址识别及常用服务商，企业与手动设置始终可达。
    pub(super) fn provider_picker(&self, f: &Login, width: f32, cx: &Context<Self>) -> Div {
        let address = f.address(cx);
        let local = model::MailProvider::suggest(&address);
        let duplicate = f.duplicate(&self.profiles, cx);
        let mut entry = surface().p_4().gap_3().child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(control(&f.email).disabled(self.busy)),
                )
                .child(
                    self.button(
                        "detect-provider",
                        G::Search,
                        if duplicate.is_some() {
                            "更新授权"
                        } else if local.is_some() {
                            "继续"
                        } else {
                            "查找配置"
                        },
                        A::Setup(duplicate.map_or(Step::Detect, Step::Renew)),
                        cx,
                    )
                    .primary()
                    .disabled(self.busy || address.is_empty() || f.setup.discovering.is_some()),
                ),
        );
        if duplicate.is_some() {
            entry = entry.child(text(
                "该邮箱已添加，可更新原账号的授权并保留本地数据。",
                13.,
                palette().sub,
            ));
        } else if let Some(p) = local {
            entry = entry.child(h_flex().gap_2().child(provider_badge(p, 20.)).child(text(
                format!("已识别为 {}，收发设置将自动填入。", p.name),
                13.,
                palette().sub,
            )));
        } else if !address.contains('@') {
            entry = entry.child(text(
                "输入邮箱地址自动识别，或在下方选择服务商。",
                13.,
                palette().sub,
            ));
        } else {
            entry=entry.child(text("常用邮箱在本机识别。点击「查找配置」会将企业邮箱域名发送给 Cloudflare DNS 和 Thunderbird，不发送完整地址或密码。",12.5,palette().dim));
        }
        if let Some(s) = &f.setup.suggestion {
            let microsoft = owl_app::oauth::Provider::from_preset(s.provider)
                == Some(owl_app::oauth::Provider::Microsoft)
                && owl_app::oauth::Provider::Microsoft.configured();
            entry = entry
                .child(line())
                .child(text(
                    format!(
                        "{} 建议 · {}",
                        s.source,
                        if s.provider == model::CUSTOM {
                            "自定义服务器"
                        } else {
                            s.provider.name
                        }
                    ),
                    14.,
                    palette().text,
                ))
                .child(text(
                    format!("收件 {}    发件 {}", s.imap, s.smtp),
                    13.,
                    palette().sub,
                ))
                .child(text(
                    if microsoft {
                        "确认后将在系统浏览器中打开 Microsoft 登录页。"
                    } else {
                        "请与管理员核对服务器后再继续。"
                    },
                    12.5,
                    palette().dim,
                ))
                .child(
                    self.button(
                        "accept-discovery",
                        G::Check,
                        if microsoft {
                            "使用 Microsoft 登录"
                        } else {
                            "使用此配置"
                        },
                        A::Setup(Step::Accept),
                        cx,
                    )
                    .outline(),
                );
        }
        let mut body = v_flex().gap_3().child(entry);
        let columns = if width >= 1050. { 4 } else { 2 };
        for (title, ids) in [
            (
                "常用邮箱",
                &[
                    "gmail", "outlook", "icloud", "qq", "163", "126", "yeah", "yahoo",
                ][..],
            ),
            ("企业邮箱", &["m365", "tencent", "aliyun", "feishu"][..]),
        ] {
            body = body.child(text(title, 13., palette().sub).mt_1());
            for group in ids.chunks(columns) {
                let mut row = h_flex().gap_2().w_full();
                for id in group {
                    let p = model::MailProvider::by_id(id).expect("内置服务商");
                    let label = match p.id {
                        "gmail" => "Google · Gmail",
                        "outlook" => "Outlook / Hotmail",
                        _ => p.name,
                    };
                    let detail = match p.id {
                        "outlook" | "m365" if !owl_app::oauth::Provider::Microsoft.configured() => {
                            "需配置应用 ID"
                        }
                        "gmail" if !owl_app::oauth::Provider::Google.configured() => "应用专用密码",
                        "outlook" => "个人账号 · 一键登录",
                        "m365" => "工作或学校 · 一键登录",
                        "gmail" => "浏览器授权",
                        "qq" => "含 Foxmail",
                        "icloud" | "yahoo" => "应用专用密码",
                        _ => "客户端授权码",
                    };
                    row = row.child(
                        Button::new(p.id)
                            .outline()
                            .flex_1()
                            .min_w_0()
                            .h(px(58.))
                            .rounded(px(10.))
                            .px_3()
                            .accessibility_label(label)
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Setup(Step::Pick(p)), w, cx)
                            }))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .w_full()
                                    .child(provider_badge(p, 28.))
                                    .child(
                                        v_flex()
                                            .gap_1()
                                            .min_w_0()
                                            .flex_1()
                                            .items_start()
                                            .child(
                                                text(label, 13.5, palette().text)
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .truncate(),
                                            )
                                            .child(text(detail, 12., palette().dim).truncate()),
                                    ),
                            ),
                    );
                }
                for _ in group.len()..columns {
                    row = row.child(div().flex_1().px_3());
                }
                body = body.child(row);
            }
        }
        body.child(self.login_network(f, cx)).child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    self.button(
                        "custom",
                        G::Pencil,
                        "手动配置 IMAP / SMTP",
                        A::Setup(Step::Pick(model::CUSTOM)),
                        cx,
                    )
                    .outline(),
                )
                .child(spacer())
                .child(text(
                    "授权码和刷新令牌仅在本机加密保存。",
                    12.5,
                    palette().dim,
                )),
        )
    }

    /// 此处的独立设置不会更改其他账号。两项诊断均不读取凭据。
    pub(super) fn login_network(&self, f: &Login, cx: &Context<Self>) -> Div {
        use ProxyMode::*;
        let mode = f.setup.mode;
        let label = match mode {
            Choice::Direct => "直连 / 系统 VPN",
            Choice::Shared => "共享代理设置",
            Choice::Own(System) => "系统代理",
            Choice::Own(Http) => "HTTP CONNECT",
            Choice::Own(Socks5) => "SOCKS5",
            Choice::Own(Vpn) => "系统 VPN",
        };
        let mut panel = surface().p_3().gap_2().child(
            h_flex()
                .gap_2()
                .child(icon(G::Globe, 16.))
                .child(text("网络与代理", 13., palette().text))
                .child(spacer())
                .child(self.button(
                    "login-network",
                    if f.setup.expanded {
                        G::ChevronUp
                    } else {
                        G::ChevronDown
                    },
                    label,
                    A::Setup(Step::Expand),
                    cx,
                )),
        );
        if !f.setup.expanded {
            return panel;
        }
        let mut row = h_flex().gap_2().flex_wrap();
        for (i, (name, choice)) in [
            ("直连 / VPN", Choice::Direct),
            ("共享设置", Choice::Shared),
            ("系统代理", Choice::Own(System)),
            ("HTTP", Choice::Own(Http)),
            ("SOCKS5", Choice::Own(Socks5)),
        ]
        .into_iter()
        .enumerate()
        {
            row = row.child(
                Button::new(("login-route", i))
                    .small()
                    .label(name)
                    .disabled(self.busy)
                    .when(mode == choice, |b| b.primary())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(A::Setup(Step::Network(choice)), w, cx)
                    })),
            );
        }
        panel = panel
            .child(row)
            .when(matches!(mode, Choice::Own(Http | Socks5)), |r| {
                r.child(self.input_row("主机与端口", &f.setup.endpoint))
            })
            .child(text(
                "仅用于这个邮箱。授权网页使用浏览器网络，VPN 需在系统中连接。",
                12.5,
                palette().dim,
            ));
        if f.provider.is_some() {
            for (i, title) in ["测试收件 · IMAP", "测试发件 · SMTP"]
                .into_iter()
                .enumerate()
            {
                let (task, result) = &f.setup.probes[i];
                panel = panel.child(
                    h_flex()
                        .gap_2()
                        .child(
                            self.button(
                                ("probe", i),
                                G::RefreshCw,
                                title,
                                A::Setup(Step::Probe(i == 1)),
                                cx,
                            )
                            .outline()
                            .disabled(self.busy || task.is_some()),
                        )
                        .child(text(result.clone(), 12.5, palette().sub).flex_1()),
                );
            }
            panel = panel.child(text(
                "仅测试加密连接，不登录、不发送邮件。",
                12.,
                palette().dim,
            ));
        }
        panel
    }

    /// 已提交的账号可以继续同步，下一次添加使用全新的空表单。
    pub(super) fn connected_view(&self, a: &Account, cx: &Context<Self>) -> Div {
        let note = if self.jobs.contains_key(a) {
            "正在后台同步，可以继续添加其他邮箱。".into()
        } else if let Some(Ok(s) | Err(s)) = self.reports.get(a) {
            s.clone()
        } else if !self.profiles.enabled().any(|(_, enabled)| enabled == a) {
            "邮箱仍处于停用状态，启用后开始同步。".into()
        } else {
            "已保存登录凭据。".into()
        };
        surface()
            .p_4()
            .gap_3()
            .items_center()
            .child(self.mailbox_avatar(a, 48.))
            .child(heading("邮箱已连接"))
            .child(text(a.email.clone(), 15., palette().text))
            .child(text(note, 13., palette().sub))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        self.button("open-inbox", G::Mail, "进入收件箱", A::Close, cx)
                            .primary(),
                    )
                    .child(
                        self.button("add-more", G::Plus, "继续添加邮箱", A::Configure(None), cx)
                            .outline(),
                    )
                    .child(self.button("manage-mail", G::ChevronLeft, "邮箱管理", A::Settings, cx)),
            )
    }
}
