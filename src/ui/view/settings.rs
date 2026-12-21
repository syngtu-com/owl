//! 侧栏仅提供快速切换。邮箱的增删改、连接和关于信息集中在设置页。
use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
    popover::Popover,
};

impl Owl {
    pub(super) fn switcher(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let current = self.profiles.current();
        let unified = self.profiles.unified;
        let all = self.profiles.all_selected();
        let count = self.profiles.visible_count();
        let total = self.profiles.enabled().count();
        let title = if all {
            "全部邮箱".to_string()
        } else if unified {
            format!("已选 {count} 个邮箱")
        } else if current.demo() {
            "林一 · 示例邮箱".to_string()
        } else {
            current
                .email
                .split('@')
                .next()
                .unwrap_or("我的邮箱")
                .to_string()
        };
        let subtitle = if all {
            format!("{total} 个已启用邮箱")
        } else if unified {
            self.profiles
                .enabled()
                .filter(|(_, a)| self.profiles.includes(a))
                .filter_map(|(_, a)| a.email.split('@').next())
                .collect::<Vec<_>>()
                .join("、")
        } else {
            current.address().to_owned()
        };
        let trigger = h_flex()
            .w_full()
            .gap_2()
            .when(unified, |e| {
                e.child(
                    h_flex()
                        .size(px(30.))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(ACTIVE))
                        .child(icon(G::Mails, 16.)),
                )
            })
            .when(!unified, |e| {
                e.child(avatar(
                    if current.demo() {
                        "林"
                    } else {
                        current.address()
                    },
                    30.,
                ))
            })
            .when(!compact, |e| {
                e.child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(text(title, 12.5, TEXT).truncate())
                        .child(text(subtitle, 11., DIM).truncate()),
                )
                .child(icon(G::ChevronsUpDown, 13.))
            });
        let trigger = Button::new("account")
            .ghost()
            .disabled(self.busy)
            .accessibility_label("筛选邮箱")
            .w(px(if compact { 41. } else { 189. }))
            .h(px(48.))
            .px(px(if compact { 4. } else { 8. }))
            .child(trigger);

        let mut panel = v_flex().w_full().gap_1();
        if total > 0 {
            panel = panel
                .child(
                    h_flex()
                        .px_2()
                        .h(px(28.))
                        .child(text("查看邮箱", 12., SUB).font_weight(FontWeight::MEDIUM))
                        .child(spacer())
                        .child(text(format!("已选 {count} / {total}"), 11.5, DIM)),
                )
                .child(
                    Button::new("show-all")
                        .ghost()
                        .w_full()
                        .h(px(33.))
                        .px_2()
                        .accessibility_label("全部邮箱")
                        .on_click(cx.listener(|this, _, w, cx| this.act(A::All, w, cx)))
                        .child(
                            h_flex()
                                .w_full()
                                .gap_3()
                                .child(icon(G::Mails, 16.))
                                .child(text("全部邮箱", 13., TEXT))
                                .child(spacer())
                                .when(all, |e| e.child(icon(G::Check, 15.)))
                                .when(!all, |e| e.child(text("全选", 12., SUB))),
                        ),
                )
                .child(line());
            let mut rows = v_flex()
                .id("filter-rows")
                .max_h(px(184.))
                .overflow_y_scroll();
            for (i, account) in self.profiles.enabled() {
                let checked = self.profiles.includes(account);
                let last = checked && count == 1;
                let name = account.email.clone();
                let check = Checkbox::new(("include", i))
                    .accessibility_label(format!("勾选 {name}"))
                    .checked(checked)
                    .disabled(last || self.busy)
                    .when(last, |c| c.tooltip("至少保留一个邮箱"))
                    .on_change(cx.listener(move |this, _, w, cx| this.act(A::Filter(i), w, cx)));
                let only = Button::new(("only", i))
                    .ghost()
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .h(px(32.))
                    .accessibility_label(format!("只看 {name}"))
                    .tooltip(format!("只看 {name}"))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(A::Switch(i), w, cx)))
                    .child(
                        text(name, 13., if checked { TEXT } else { SUB })
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    );
                rows = rows.child(
                    h_flex()
                        .h(px(36.))
                        .flex_shrink_0()
                        .pl_2()
                        .pr_1()
                        .gap_2()
                        .child(check)
                        .child(only),
                );
            }
            panel = panel
                .child(rows)
                .child(
                    text("勾选可多选，点邮箱地址可单独查看", 11.5, DIM)
                        .px_2()
                        .pb_1(),
                )
                .child(line());
        }
        panel = panel
            .child(
                Button::new("demo")
                    .ghost()
                    .w_full()
                    .px_2()
                    .h(px(32.))
                    .accessibility_label("示例邮箱")
                    .on_click(cx.listener(|this, _, w, cx| this.act(A::Switch(0), w, cx)))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(icon(G::Mail, 16.))
                            .child(text("示例邮箱", 13., SUB))
                            .child(spacer())
                            .when(current.demo(), |e| e.child(icon(G::Check, 15.))),
                    ),
            )
            .child(line())
            .child(
                h_flex()
                    .pt_1()
                    .child(self.button("manage-accounts", G::Settings, "管理邮箱", A::Settings, cx))
                    .child(spacer())
                    .child(
                        Button::new("filter-done")
                            .small()
                            .primary()
                            .label("完成")
                            .px_3()
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.picker_open = false;
                                this.focus.focus(w, cx);
                                cx.notify()
                            })),
                    ),
            );
        Popover::new("mailbox-picker")
            .anchor(Anchor::BottomLeft)
            .w(px(288.))
            .bg(rgb(BAR))
            .p_2()
            .open(self.picker_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.picker_open = *open;
                cx.notify()
            }))
            .trigger(trigger)
            .child(panel)
    }

    pub(super) fn sender_menu(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        let target = cx.entity().downgrade();
        let sender = editor.sender;
        let options: Vec<_> = self
            .profiles
            .enabled()
            .map(|(i, a)| (i, a.email.clone()))
            .collect();
        let row = h_flex().gap_3().child(text("发件人", 13., SUB).w(px(95.)));
        if self.profiles.current().demo() {
            return row.child(text("lin@example.com  ·  仅模拟发送", 13., SUB));
        }
        row.child(
            Button::new("sender")
                .ghost()
                .disabled(self.busy)
                .accessibility_label("选择发件邮箱")
                .label(editor.mail.from.clone())
                .child(icon(G::ChevronDown, 14.))
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu
                        .min_w(px(240.))
                        .max_h(px(320.))
                        .scrollable(true)
                        .check_side(Side::Right);
                    for (i, name) in &options {
                        let index = *i;
                        let view = target.clone();
                        menu = menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(sender == index)
                                .on_click(move |_, w, cx| {
                                    let _ = view
                                        .update(cx, |this, cx| this.act(A::Sender(index), w, cx));
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    pub(super) fn settings(&self, page: &Page, cx: &Context<Self>) -> Div {
        let about = matches!(page, Page::About);
        let storage = matches!(page, Page::Storage(_));
        let mut nav = v_flex()
            .gap_1()
            .w(px(190.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(EDGE))
            .p_3();
        for (i, (label, g, a, chosen)) in [
            ("邮箱管理", G::Mail, A::Settings, !about && !storage),
            (
                "本地存储",
                G::HardDrive,
                A::Storage(StorageAction::Show),
                storage,
            ),
            ("关于 Owl", G::Info, A::About, about),
        ]
        .into_iter()
        .enumerate()
        {
            nav = nav.child(
                h_flex()
                    .id(("preferences", i))
                    .gap_3()
                    .h(px(37.))
                    .px_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(chosen, |e| e.bg(rgb(ACTIVE)))
                    .when(!chosen, |e| e.hover(|e| e.bg(rgb(HOVER))))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
                    .child(icon(g, 16.))
                    .child(label),
            )
        }
        let (id, content) = match page {
            Page::Accounts => ("accounts", self.accounts_list(cx)),
            Page::Edit(form) => ("edit-account", self.account_form(form, cx)),
            Page::Remove(i) => ("remove-account", self.confirm_removal(*i, cx)),
            Page::Storage(pending) => (
                if pending.is_some() {
                    "confirm-storage"
                } else {
                    "storage"
                },
                self.storage_page(pending.as_ref(), cx),
            ),
            Page::About => ("about", self.about()),
        };
        v_flex()
            .size_full()
            .child(
                bar()
                    .child(self.tool("back-mail", G::ChevronLeft, "返回邮件", A::Close, cx))
                    .child(heading("设置"))
                    .child(spacer())
                    .child(self.tool("close-settings", G::X, "关闭设置", A::Close, cx)),
            )
            .child(
                h_flex().flex_1().min_h_0().child(nav).child(
                    div()
                        .id(id)
                        .h_full()
                        .min_w_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .items_center()
                                .p_6()
                                .child(content.w_full().max_w(px(750.))),
                        ),
                ),
            )
    }

    fn accounts_list(&self, cx: &Context<Self>) -> Div {
        let count = self.profiles.accounts.len() - 1;
        let enabled = self.profiles.enabled().count();
        let mut list = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("邮箱管理"))
                    .child(text(format!("{enabled} / {count} 已启用"), 13., DIM))
                    .child(spacer())
                    .child(
                        self.button("new-account", G::Plus, "添加邮箱", A::Configure(None), cx)
                            .primary()
                            .h(px(30.)),
                    ),
            )
            .child(text(
                "已启用的邮箱会合并显示，每 5 分钟自动同步。停用后保留本地邮件和已保存的授权码。",
                13.,
                SUB,
            ));
        let mut rows = v_flex()
            .bg(rgb(LIST))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(EDGE));
        for (i, a) in self
            .profiles
            .accounts
            .iter()
            .enumerate()
            .skip(1)
            .chain(self.profiles.accounts.iter().enumerate().take(1))
        {
            let enabled = self.profiles.enabled().any(|(j, _)| j == i);
            let active = !self.profiles.unified && self.profiles.active == i;
            let hint = if a.demo() {
                "仅供本地体验，不会对外发信".into()
            } else if !enabled {
                "已停用 · 不参与收发".into()
            } else if self.jobs.contains_key(a) {
                "正在同步…".into()
            } else if let Some(report) = self.reports.get(a) {
                match report {
                    Ok(msg) | Err(msg) => msg.clone(),
                }
            } else if self.profiles.vault.contains_key(&a.key()) {
                "授权码已保存 · 等待同步".into()
            } else {
                "尚未保存授权码 · 仅离线浏览".into()
            };
            let row = h_flex()
                .p_4()
                .gap_2()
                .child(avatar(if a.demo() { "林" } else { a.address() }, 34.))
                .child(
                    v_flex()
                        .ml_1()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(
                            text(
                                if a.demo() {
                                    "示例邮箱".to_string()
                                } else {
                                    a.email.clone()
                                },
                                14.,
                                TEXT,
                            )
                            .truncate()
                            .font_weight(FontWeight::MEDIUM),
                        )
                        .child(text(hint, 12., DIM).truncate()),
                )
                .when(a.demo() && active, |e| e.child(text("当前", 12., SUB)))
                .when(a.demo() && !active, |e| {
                    e.child(self.button(
                        ("show-demo", i),
                        G::ArrowRight,
                        "查看示例",
                        A::Switch(i),
                        cx,
                    ))
                })
                .when(!a.demo(), |e| {
                    e.child(
                        self.button(
                            ("enable-account", i),
                            if enabled {
                                G::ToggleRight
                            } else {
                                G::ToggleLeft
                            },
                            if enabled { "已启用" } else { "已停用" },
                            A::Toggle(i),
                            cx,
                        )
                        .when(enabled, |b| b.primary())
                        .tooltip(if enabled {
                            "停用邮箱"
                        } else {
                            "启用邮箱"
                        }),
                    )
                })
                .when(!a.demo(), |e| {
                    e.child(self.button(
                        ("edit-account", i),
                        G::Pencil,
                        "编辑",
                        A::Configure(Some(i)),
                        cx,
                    ))
                    .child(self.tool(
                        ("forget-account", i),
                        G::Trash,
                        "移除邮箱",
                        A::ConfirmRemoval(i),
                        cx,
                    ))
                });
            rows = rows.child(row);
            if !a.demo() {
                rows = rows.child(line())
            }
        }
        list = list.child(rows);
        if count == 0 {
            list=list.child(v_flex().gap_3().mt_3().child(text("还没有添加个人邮箱",14.,TEXT).font_weight(FontWeight::MEDIUM))
                .child(text("准备好邮箱地址、IMAP 和 SMTP 服务器信息即可添加。你也可以先保存配置，稍后再连接。",13.,DIM)));
        } else {
            list = list.child(text(
                "左下角可勾选多个邮箱，点击邮箱地址可单独查看。写信时可选择任一已启用的邮箱，回复默认使用收到邮件的邮箱。",
                12.,
                DIM,
            ));
        }
        list
    }

    pub(super) fn credential_help(&self) -> Div {
        let vault = if cfg!(target_os = "macos") {
            "macOS 钥匙串"
        } else if cfg!(target_os = "windows") {
            "Windows 凭据管理器"
        } else {
            "系统凭据库"
        };
        let mut help = v_flex().gap_2().p_4().rounded(px(8.)).bg(rgb(LIST))
            .border_1().border_color(rgb(EDGE))
            .child(h_flex().gap_2().child(icon(G::Info,15.))
                .child(text("授权码存储说明",14.,TEXT).font_weight(FontWeight::MEDIUM)))
            .child(text(format!("授权码由本机的 {vault} 保管。Owl 在收发邮件时读取原码，邮件数据库只保存凭据编号。仅复制数据库到新设备后需要重新填写。"),12.5,SUB))
            .child(line());
        for (title, detail) in [
            (
                "清除",
                "点击「清除已保存授权码」、移除邮箱，或更改邮箱地址、IMAP / SMTP 服务器或端口并保存，都会清除本机旧码。",
            ),
            (
                "替换",
                "填写新授权码并成功保存后，新码替换旧码。地址和服务器配置不变时，留空保存会沿用原码。",
            ),
            (
                "保留",
                "停用邮箱、切换邮箱、迁移存储位置、整理空间、清除缓存或清空本地邮件，都保留授权码。",
            ),
        ] {
            help = help.child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(
                        text(title, 12.5, TEXT)
                            .flex_shrink_0()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(text(detail, 12.5, SUB).min_w_0().flex_1()),
            );
        }
        help.child(text(
            "本机清除后需重新填写才能收发邮件。如需让授权码彻底失效，请在邮箱服务商处撤销。",
            12.,
            DIM,
        ))
    }

    fn account_form(&self, f: &Login, cx: &Context<Self>) -> Div {
        let title = if f.index.is_some() {
            "编辑邮箱"
        } else {
            "添加邮箱"
        };
        let mut actions = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                self.button("connect", G::CloudDownload, "启用并同步", A::Connect, cx)
                    .primary()
                    .h(px(30.)),
            )
            .child(self.button("only-save", G::Save, "仅保存配置", A::SaveAccount, cx))
            .child(self.button("cancel", G::X, "取消", A::Settings, cx));
        if let Some(i) = f.index
            && self
                .profiles
                .vault
                .contains_key(&self.profiles.accounts[i].key())
        {
            actions = actions.child(self.button(
                "clear-secret",
                G::Trash,
                "清除已保存授权码",
                A::ClearSecret(i),
                cx,
            ));
        }
        v_flex().gap_4()
            .child(h_flex().gap_2().child(self.tool("back-accounts",G::ChevronLeft,"返回邮箱管理",A::Settings,cx)).child(heading(title)))
            .child(text("请使用邮箱服务商提供的服务器地址和客户端授权码。收发使用同一组凭据。",13.,SUB))
            .child(v_flex().p_5().gap_4().bg(rgb(LIST)).rounded(px(8.)).border_1().border_color(rgb(EDGE))
                .child(self.input_row("邮箱地址",&f.email))
                .child(self.input_row("密码 / 授权码",&f.password))
                .child(text("「仅保存配置」也会保存填入的授权码，并跳过连接验证。已启用邮箱会在下次同步时使用它。",12.,DIM))
                .child(self.input_row("IMAP 收件",&f.imap))
                .child(self.input_row("SMTP 发件",&f.smtp))
                .child(text("默认使用 TLS 端口 993 和 465。SMTP 端口 587 使用 STARTTLS。",12.,DIM)))
            .child(actions)
            .child(self.credential_help())
            .when(f.index.is_some(),|e|e.child(text("修改邮箱地址或 IMAP 主机会切换本地缓存。旧缓存可在「本地存储」中查看和清理。",12.,DIM)))
    }

    fn confirm_removal(&self, i: usize, cx: &Context<Self>) -> Div {
        let email = self.profiles.accounts[i].email.clone();
        v_flex().gap_4().child(heading("移除邮箱？")).child(text(email,15.,TEXT))
            .child(text("将移除这项邮箱配置并清除本机保存的授权码。此操作不会撤销服务商处的授权。本地邮件、草稿和附件会保留，重新添加相同地址和 IMAP 主机后可以继续查看。服务器上的邮件不受影响。",13.,SUB))
            .when(i==self.profiles.active,|e|e.child(text("移除后优先显示其他已启用邮箱。",13.,SUB)))
            .child(h_flex().gap_2().child(self.button("cancel-forget",G::X,"取消",A::Settings,cx).primary())
                .child(self.button("confirm-forget",G::Trash,"确认移除",A::Forget(i),cx)))
    }

    fn about(&self) -> Div {
        let platform = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            os => os,
        };
        let mut details = v_flex()
            .bg(rgb(LIST))
            .rounded(px(8.))
            .px_5()
            .border_1()
            .border_color(rgb(EDGE));
        for (i, (label, value)) in [
            ("版本", env!("CARGO_PKG_VERSION").into()),
            (
                "运行平台",
                format!("{} · {}", platform, std::env::consts::ARCH),
            ),
            ("版权归属", env!("CARGO_PKG_AUTHORS").into()),
            ("使用许可", "PolyForm Noncommercial 1.0.0".into()),
        ]
        .into_iter()
        .enumerate()
        {
            if i != 0 {
                details = details.child(line())
            }
            details = details.child(
                h_flex()
                    .py_3()
                    .child(text(label, 13., DIM))
                    .child(spacer())
                    .child(text(value, 13., TEXT)),
            )
        }
        v_flex()
            .gap_5()
            .child(heading("关于 Owl"))
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .py_5()
                    .child(img("owl.png").size(px(92.)))
                    .child(text("Owl", 24., TEXT).font_weight(FontWeight::BOLD))
                    .child(text("中文桌面邮件客户端", 13., SUB)),
            )
            .child(details)
            .child(
                v_flex().items_center().gap_2()
                    .child(text("© 2026 四川方寸星图科技有限公司 · 未经另行授权，禁止商业使用", 12.5, SUB))
                    .child(h_flex().justify_center().gap_3()
                        .child(Button::new("homepage")
                            .small().ghost()
                            .label(env!("CARGO_PKG_HOMEPAGE").trim_start_matches("https://"))
                            .icon(icon(G::ExternalLink, 14.))
                            .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_HOMEPAGE"))))
                        .child(Button::new("license-terms")
                            .small().ghost()
                            .label("非商业许可条款")
                            .icon(icon(G::ExternalLink, 14.))
                            .on_click(|_, _, cx| cx.open_url("https://polyformproject.org/licenses/noncommercial/1.0.0"))))
            )
    }
}
