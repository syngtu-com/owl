//! 侧栏仅提供快速切换。邮箱的增删改、连接和关于信息集中在设置页。
use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
    popover::Popover,
};

fn license_document(name: &str) -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let dir = executable.parent()?;
    let local = if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
        dir.parent()?.join("Resources").join(name)
    } else {
        dir.join(name)
    };
    if local.is_file() {
        return Some(local);
    }
    #[cfg(debug_assertions)]
    {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(name);
        if source.is_file() {
            return Some(source);
        }
    }
    None
}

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
            "示例邮箱".to_string()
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
            .when(!unified, |e| e.child(self.mailbox_avatar(current, 30.)))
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
                        .child(self.mailbox_avatar(account, 18.))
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
                    .accessibility_label(format!("示例邮箱 {}", Account::DEMO_ADDRESS))
                    .on_click(cx.listener(|this, _, w, cx| this.act(A::Switch(0), w, cx)))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(icon(G::Mail, 16.))
                            .child(text(Account::DEMO_ADDRESS, 13., TEXT))
                            .child(text("示例邮箱", 11.5, DIM))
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
                            .h(px(ACTION_HEIGHT))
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
            .map(|(i, a)| (i, a.email.clone(), self.badge(a)))
            .collect();
        if self.profiles.current().demo() {
            return form_row(
                "发件人",
                FORM_LABEL,
                text(
                    format!("{}  ·  仅模拟发送", self.profiles.current().address()),
                    13.,
                    SUB,
                )
                .pl_3(),
            );
        }
        form_row(
            "发件人",
            FORM_LABEL,
            Button::new("sender")
                .outline()
                .w_full()
                .h(px(ACTION_HEIGHT))
                .px_3()
                .disabled(self.busy)
                .accessibility_label("选择发件邮箱")
                .when_some(self.profiles.accounts.get(sender), |e, a| {
                    e.child(self.mailbox_avatar(a, 18.))
                })
                .child(
                    text(editor.mail.from.clone(), 13., TEXT)
                        .min_w_0()
                        .flex_1()
                        .truncate(),
                )
                .child(icon(G::ChevronDown, 14.))
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu
                        .min_w(px(240.))
                        .max_h(px(320.))
                        .scrollable(true)
                        .check_side(Side::Right);
                    for (i, name, badge) in &options {
                        let name = name.clone();
                        let badge = *badge;
                        let index = *i;
                        let view = target.clone();
                        menu = menu.item(
                            PopupMenuItem::element(move |_, _| {
                                h_flex()
                                    .gap_2()
                                    .child(badge.render(&name, 18.))
                                    .child(text(name.clone(), 13., TEXT).max_w(px(310.)).truncate())
                            })
                            .checked(sender == index)
                            .on_click(move |_, w, cx| {
                                let _ =
                                    view.update(cx, |this, cx| this.act(A::Sender(index), w, cx));
                            }),
                        );
                    }
                    menu
                }),
        )
    }

    pub(super) fn settings(&self, page: &Page, width: f32, cx: &Context<Self>) -> Div {
        let permissions =
            matches!(page,Page::Ai(f) if f.tab==crate::ui::assistant::Tab::Permissions);
        let assistant = matches!(page, Page::Ai(_)) && !permissions;
        let automation = matches!(page, Page::Automation(_));
        let about = matches!(page, Page::About);
        let extension = matches!(page, Page::Extension(..));
        let guard = matches!(page, Page::Guard(_));
        let logs = matches!(page, Page::Logs(_));
        let storage = matches!(page, Page::Storage(_));
        let mut nav = v_flex()
            .id("settings-nav")
            .overflow_y_scroll()
            .gap_1()
            .w(px(if width < 940. { 152. } else { 190. }))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(EDGE))
            .p_3();
        for (i, (label, g, a, chosen)) in [
            (
                "邮箱管理",
                G::Mail,
                A::Settings,
                !extension
                    && !about
                    && !guard
                    && !logs
                    && !storage
                    && !assistant
                    && !automation
                    && !permissions,
            ),
            ("AI 助手", G::Sparkles, A::Ai(Op::Settings), assistant),
            ("邮件自动化", G::Workflow, A::Ai(Op::Automation), automation),
            (
                "权限管理",
                G::ShieldCheck,
                A::Ai(Op::PermissionsPage),
                permissions,
            ),
            (
                "本地存储",
                G::HardDrive,
                A::Storage(StorageAction::Show),
                storage,
            ),
            (
                "安全中心",
                G::ShieldAlert,
                A::Guard(GuardAction::Open),
                guard,
            ),
            ("运行日志", G::ScrollText, A::Logs(LogAction::Open), logs),
            (
                &format!("关于 {}", self.product.name) as &str,
                G::Info,
                A::About,
                about,
            ),
        ]
        .into_iter()
        .chain(self.extensions.iter().enumerate().map(|(index, entry)| {
            (
                entry.page.label,
                G::Settings,
                A::Extension(index),
                matches!(page, Page::Extension(i, _) if *i == index),
            )
        }))
        .enumerate()
        {
            nav = nav.child(
                h_flex()
                    .id(("preferences", i))
                    .gap_3()
                    .h(px(37.))
                    .flex_shrink_0()
                    .px_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(chosen, |e| e.bg(rgb(ACTIVE)))
                    .when(!chosen, |e| e.hover(|e| e.bg(rgb(HOVER))))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
                    .child(icon(g, 16.))
                    .child(label.to_owned()),
            )
        }
        let (id, content) = match page {
            Page::Automation(f) => ("automation", self.automation_page(f, cx)),
            Page::Ai(form) if permissions => {
                ("permission-settings", self.permission_page(form, cx))
            }
            Page::Ai(form) => ("ai-settings", self.ai_settings(form, cx)),
            Page::Accounts => ("accounts", self.accounts_list(cx)),
            Page::Link(i, s) => ("account-link", self.link_settings(*i, *s, cx)),
            Page::Edit(form) => ("edit-account", self.account_form(form, width, cx)),
            Page::Remove(i) => ("remove-account", self.confirm_removal(*i, cx)),
            Page::Storage(pending) => (
                if pending.is_some() {
                    "confirm-storage"
                } else {
                    "storage"
                },
                self.storage_page(pending.as_ref(), cx),
            ),
            Page::Guard(panel) => ("security-center", self.security_center(panel, cx)),
            Page::Logs(panel) => ("runtime-logs", self.runtime_log_view(panel, cx)),
            Page::Extension(index, view) => (self.extensions[*index].id, div().child(view.clone())),
            Page::About => ("about", self.about()),
        };
        let main = if automation || permissions {
            content.flex_1().min_w_0().h_full()
        } else {
            div().flex_1().min_w_0().h_full().child(
                div().id(id).size_full().overflow_y_scroll().child(
                    v_flex()
                        .items_center()
                        .p_6()
                        .child(content.w_full().max_w(px(750.))),
                ),
            )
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
            .child(h_flex().flex_1().min_h_0().child(nav).child(main))
    }

    fn account_controls(&self, i: usize, enabled: bool, linked: bool, cx: &Context<Self>) -> Div {
        let toggle = self
            .button(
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
            });
        let link = self
            .button(
                ("account-link", i),
                G::RefreshCw,
                if linked {
                    "联动开启"
                } else {
                    "操作联动"
                },
                A::Link(crate::ui::link::LinkAction::Show(i)),
                cx,
            )
            .tooltip("选择哪些本地操作同步到邮箱服务商")
            .when(linked, |b| b.bg(rgb(HOVER)));
        h_flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(6.))
            .child(action_cell(toggle, 74.))
            .child(action_cell(link, 88.))
            .child(action_cell(
                self.button(
                    ("edit-account", i),
                    G::Pencil,
                    "编辑",
                    A::Configure(Some(i)),
                    cx,
                ),
                58.,
            ))
            .child(self.tool(
                ("forget-account", i),
                G::Trash,
                "移除邮箱",
                A::ConfirmRemoval(i),
                cx,
            ))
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
                            .h(px(ACTION_HEIGHT)),
                    ),
            )
            .child(text(
                "已启用的邮箱会合并显示，每 5 分钟自动同步。停用后保留本地邮件和登录凭据。",
                13.,
                SUB,
            ));
        let mut rows = v_flex()
            .bg(rgb(LIST))
            .rounded(px(11.))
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
                "示例邮箱 · 仅供本地体验，不会对外发信".into()
            } else if !enabled {
                "已停用 · 不参与收发".into()
            } else if let Some(error) = self.link_errors.get(a) {
                format!("联动异常 · {error}")
            } else if self.jobs.contains_key(a) {
                "正在同步…".into()
            } else if let Some(report) = self.reports.get(a) {
                match report {
                    Ok(msg) | Err(msg) => msg.clone(),
                }
            } else if self.profiles.vault.contains_key(&a.key()) {
                if self.profiles.vault[&a.key()].starts_with("oauth:") {
                    "OAuth 已授权 · 等待同步".into()
                } else {
                    "授权码已保存 · 等待同步".into()
                }
            } else {
                "尚未登录 · 仅离线浏览".into()
            };
            let row = h_flex()
                .w_full()
                .h(px(68.))
                .flex_shrink_0()
                .items_center()
                .px_4()
                .gap_3()
                .child(self.mailbox_avatar(a, 34.))
                .child(
                    v_flex()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .child(
                            text(a.address().to_string(), 14., TEXT)
                                .truncate()
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(text(hint, 12., DIM).truncate()),
                )
                .when(a.demo() && active, |e| {
                    e.child(text("当前", 12., SUB).flex_shrink_0())
                })
                .when(a.demo() && !active, |e| {
                    e.child(action_cell(
                        self.button(
                            ("show-demo", i),
                            G::ArrowRight,
                            "查看示例",
                            A::Switch(i),
                            cx,
                        ),
                        88.,
                    ))
                })
                .when(!a.demo(), |e| {
                    let linked = self.profiles.links.get(&a.key()).is_some_and(|s| s.enabled);
                    e.child(self.account_controls(i, enabled, linked, cx))
                });
            rows = rows.child(row);
            if !a.demo() {
                rows = rows.child(line())
            }
        }
        list = list.child(rows);
        if count == 0 {
            list = list.child(
                v_flex()
                    .gap_3()
                    .mt_3()
                    .child(text("还没有添加个人邮箱", 14., TEXT).font_weight(FontWeight::MEDIUM))
                    .child(text(
                        "选择服务商即可填入收发服务器，也可以选择「其他邮箱」手动配置。",
                        13.,
                        DIM,
                    )),
            );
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
        let mut help = v_flex().gap_2().p_4().rounded(px(11.)).bg(rgb(LIST))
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

    fn oauth_view(&self, f: &Login, o: &OAuthForm, cx: &Context<Self>) -> Div {
        let google = o.provider == owl_app::oauth::Provider::Google;
        let preset = o.provider.preset();
        let saved = f
            .index
            .and_then(|i| self.profiles.vault.get(&self.profiles.accounts[i].key()));
        let waiting = o.waiting.is_some();
        let button = if google {
            "使用 Google 登录"
        } else {
            "使用 Microsoft 登录"
        };
        let mut form = surface()
            .p_4()
            .gap_3()
            .child(text(preset.hint, 12.5, SUB))
            .child(self.input_row("邮箱地址", &f.email))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .when(!waiting, |r| {
                        r.child(
                            self.button("sign-in", G::ExternalLink, button, A::Authorize, cx)
                                .primary(),
                        )
                    })
                    .when(waiting, |r| {
                        r.child(text("请在浏览器中完成授权，5 分钟内有效。", 13., TEXT))
                            .child(
                                self.button("stop-login", G::X, "取消登录", A::CancelLogin, cx)
                                    .outline()
                                    .disabled(false),
                            )
                    })
                    .when(google && !waiting, |r| {
                        r.child(self.button(
                            "gmail-password",
                            G::KeyRound,
                            "使用应用专用密码",
                            A::LoginMethod,
                            cx,
                        ))
                    })
                    .when(!waiting, |r| {
                        r.child(self.button(
                            "offline-save",
                            G::Save,
                            "仅保存配置",
                            A::SaveAccount,
                            cx,
                        ))
                    }),
            )
            .when(!o.error.is_empty(), |r| {
                r.child(text(o.error.clone(), 12.5, STAR))
            })
            .child(line())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        text(
                            if saved.is_some_and(|id| id.starts_with("oauth:")) {
                                "已保存 OAuth 授权 · 后台自动续期"
                            } else if o.provider.client_id().is_empty() {
                                "此版本未预设客户端 ID，请先填写桌面应用配置。"
                            } else {
                                "登录后自动验证并同步邮箱。"
                            },
                            12.5,
                            SUB,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(self.button(
                        "oauth-settings",
                        if o.options {
                            G::ChevronUp
                        } else {
                            G::ChevronDown
                        },
                        "应用配置",
                        A::OAuthOptions,
                        cx,
                    )),
            );
        if o.options {
            form=form.child(self.input_row("客户端 ID",&o.id))
                .when(google,|r|r.child(self.input_row("客户端密钥",&o.secret)))
                .child(text(if google{"使用 Google Cloud 桌面应用的 OAuth 凭据。请勿填写邮箱密码或 Web 应用密钥。"}else{"使用 Microsoft Entra 应用程序 ID，选择移动和桌面应用平台，重定向 URI 为 http://localhost。"},12.,DIM));
        }
        if f.advanced {
            form = form.child(text(
                format!(
                    "授权登录将使用 {} 和 {}，会替换当前自定义服务器。",
                    preset.imap, preset.smtp
                ),
                12.,
                STAR,
            ));
        }
        v_flex().gap_3().child(form)
            .child(hint_box(if google{"Owl 将在浏览器中请求 Gmail 邮箱访问权限，用于收发和管理邮件。刷新令牌由系统凭据库保管。"}else{"Owl 将在浏览器中请求 IMAP 读写、SMTP 发信和离线访问权限。刷新令牌由系统凭据库保管。"}))
            .child(h_flex().gap_2()
                .child(self.button("cancel",G::X,"取消",A::Settings,cx))
                .when(saved.is_some(),|r|r.child(self.button("clear-secret",G::Trash,"清除本机登录凭据",A::ClearSecret(f.index.unwrap()),cx))))
            .child(text("移除邮箱、更改地址或服务器后保存会清除旧凭据。停用邮箱和清理缓存会保留授权。如需彻底撤销，请前往服务商的安全设置。",12.,DIM))
    }
    fn account_form(&self, f: &Login, width: f32, cx: &Context<Self>) -> Div {
        let title = if f.index.is_some() {
            "编辑邮箱"
        } else {
            "添加邮箱"
        };

        let columns = if width >= 940. {
            4
        } else if width >= 700. {
            3
        } else {
            2
        };
        let mut grid = v_flex().gap_2();
        for group in model::PROVIDERS.chunks(columns) {
            let mut row = h_flex().gap_2().w_full();
            for &p in group {
                let selected = f.provider == Some(p);
                let cell = h_flex()
                    .w_full()
                    .gap_2()
                    .child(provider_badge(p, 26.))
                    .child(
                        text(p.name, 13., TEXT)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                    )
                    .when(selected, |e| e.child(icon(G::Check, 15.)));
                row =
                    row.child(
                        Button::new(p.id)
                            .outline()
                            .flex_1()
                            .min_w_0()
                            .h(px(48.))
                            .px_3()
                            .rounded(px(9.))
                            .disabled(self.busy)
                            .accessibility_label(p.name)
                            .when(selected, |b| b.bg(rgb(ACTIVE)).border_color(rgb(0xc4c4c8)))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::ChooseProvider(p), w, cx)
                            }))
                            .child(cell),
                    );
            }
            grid = grid.child(row);
        }
        let page = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(self.tool(
                        "back-accounts",
                        G::ChevronLeft,
                        "返回邮箱管理",
                        A::Settings,
                        cx,
                    ))
                    .child(heading(title)),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(text("选择邮箱服务商", 13., SUB))
                    .child(grid),
            );
        let Some(p) = f.provider else {
            return page.child(hint_box("选择后将自动填写收发服务器和端口。使用自建邮箱或其他服务商时，请选择「其他邮箱」。"));
        };
        if let Some(o) = &f.oauth
            && !o.password_mode
        {
            return page.child(self.oauth_view(f, o, cx));
        }
        let mut form = surface()
            .p_4()
            .gap_3()
            .child(text(p.hint, 12.5, SUB))
            .when(p == model::CUSTOM, |r| {
                r.child(self.icon_picker(f, cx)).child(line())
            })
            .child(self.input_row("邮箱地址", &f.email))
            .child(self.input_row("密码 / 授权码", &f.password));
        if p != model::CUSTOM {
            let summary = format!(
                "{}   ·   {}",
                f.imap.read(cx).value(),
                f.smtp.read(cx).value()
            );
            form = form.child(line()).child(
                h_flex()
                    .gap_2()
                    .child(text("收发服务器", 13., SUB).w(px(FORM_LABEL)))
                    .child(text(summary, 12., DIM).flex_1().min_w_0().truncate())
                    .child(self.button(
                        "expand-servers",
                        if f.advanced {
                            G::ChevronUp
                        } else {
                            G::ChevronDown
                        },
                        if f.advanced { "收起" } else { "修改" },
                        A::ServerOptions,
                        cx,
                    )),
            );
        }
        if f.advanced {
            form = form
                .child(self.input_row("IMAP 收件", &f.imap))
                .child(self.input_row("SMTP 发件", &f.smtp))
                .child(text(
                    "默认使用 TLS 端口 993 和 465。SMTP 端口 587 使用 STARTTLS。",
                    12.,
                    DIM,
                ));
        }
        form=form.child(text("「仅保存配置」将跳过连接验证，已填写的授权码也会保存。切换服务商会清空本次输入的授权码。",12.,DIM));
        let mut actions = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                self.button("connect", G::CloudDownload, "启用并同步", A::Connect, cx)
                    .primary(),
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
        if f.oauth.is_some() {
            actions = actions.child(self.button(
                "oauth-method",
                G::ShieldCheck,
                "改用 Google 登录",
                A::LoginMethod,
                cx,
            ));
        }
        page.child(form)
            .child(actions)
            .when(f.index.is_some(), |e| {
                e.child(text(
                    "修改邮箱地址或 IMAP 主机会切换本地缓存。旧缓存可在「本地存储」中查看和清理。",
                    12.,
                    DIM,
                ))
            })
            .child(self.credential_help())
    }

    fn confirm_removal(&self, i: usize, cx: &Context<Self>) -> Div {
        let email = self.profiles.accounts[i].email.clone();
        v_flex().gap_4().child(heading("移除邮箱？")).child(text(email,15.,TEXT))
            .child(text("将移除这项邮箱配置并清除本机保存的授权码。此操作不会撤销服务商处的授权。本地邮件、草稿和附件会保留，重新添加相同地址和 IMAP 主机后可以继续查看。服务器上的邮件不受影响。",13.,SUB))
            .when(i==self.profiles.active,|e|e.child(text("移除后优先显示其他已启用邮箱。",13.,SUB)))
            .child(h_flex().gap_2().child(self.button("cancel-forget",G::X,"取消",A::Settings,cx).outline())
                .child(self.button("confirm-forget",G::Trash,"确认移除",A::Forget(i),cx).danger()))
    }

    fn about(&self) -> Div {
        let product = self.product;
        let platform = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            os => os,
        };
        let mut details = v_flex()
            .bg(rgb(LIST))
            .rounded(px(11.))
            .px_5()
            .border_1()
            .border_color(rgb(EDGE));
        for (i, (label, value)) in [
            ("版本", product.version.into()),
            (
                "运行平台",
                format!("{} · {}", platform, std::env::consts::ARCH),
            ),
            ("版权归属", env!("CARGO_PKG_AUTHORS").into()),
            (product.license.0, product.license.1.into()),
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
            .child(heading(&format!("关于 {}", product.name)))
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .py_5()
                    .child(img("owl.png").size(px(92.)))
                    .child(text(product.name, 24., TEXT).font_weight(FontWeight::BOLD))
                    .child(text("中文桌面邮件客户端", 13., SUB)),
            )
            .child(details)
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(text(product.copyright, 12.5, SUB))
                    .child(
                        h_flex()
                            .justify_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("homepage")
                                    .small()
                                    .ghost()
                                    .h(px(ACTION_HEIGHT))
                                    .label(
                                        env!("CARGO_PKG_HOMEPAGE").trim_start_matches("https://"),
                                    )
                                    .icon(icon(G::ExternalLink, 14.))
                                    .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_HOMEPAGE"))),
                            )
                            .child(
                                Button::new("license-terms")
                                    .small()
                                    .ghost()
                                    .h(px(ACTION_HEIGHT))
                                    .label(product.terms.0)
                                    .icon(icon(G::ExternalLink, 14.))
                                    .on_click(move |_, _, cx| cx.open_url(product.terms.1)),
                            )
                            .child(
                                Button::new("commercial-license")
                                    .small()
                                    .ghost()
                                    .h(px(ACTION_HEIGHT))
                                    .label("商业授权")
                                    .on_click(|_, _, cx| {
                                        if let Some(file) = license_document("COMMERCIAL.md") {
                                            cx.reveal_path(&file);
                                        } else {
                                            cx.open_url(env!("CARGO_PKG_HOMEPAGE"));
                                        }
                                    }),
                            )
                            .child(
                                Button::new("third-party-licenses")
                                    .small()
                                    .ghost()
                                    .h(px(ACTION_HEIGHT))
                                    .label("第三方许可")
                                    .on_click(|_, _, cx| {
                                        if let Some(file) =
                                            license_document("THIRD_PARTY_LICENSES.txt")
                                        {
                                            cx.reveal_path(&file);
                                        } else {
                                            cx.open_url(concat!(
                                                env!("CARGO_PKG_REPOSITORY"),
                                                "/blob/main/NOTICE"
                                            ));
                                        }
                                    }),
                            ),
                    ),
            )
    }
}
