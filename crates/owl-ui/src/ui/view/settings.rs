//! 侧栏仅提供快速切换。邮箱的增删改、连接和关于信息集中在设置页。
//! @author Andersen
use super::*;
use crate::ui::{oauth_apps::Op as AppOp, onboarding::Step};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
    popover::Popover,
};

/// 优先定位随包条款，只有调试模式允许回退到源码目录。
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
    /// 根据启用邮箱和选中范围构造侧栏快捷切换入口。
    pub(super) fn switcher(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let current = self.profiles.current();
        let empty = self.profiles.accounts.is_empty();
        let unified = self.profiles.unified;
        let all = self.profiles.all_selected();
        let count = self.profiles.visible_count();
        let total = self.profiles.enabled().count();
        let all = all && total > 1;
        let unified = unified && total > 1;
        let title = if all {
            "全部邮箱".to_string()
        } else if unified {
            format!("已选 {count} 个邮箱")
        } else if let Some(current) = current {
            current
                .email
                .split('@')
                .next()
                .unwrap_or("我的邮箱")
                .to_string()
        } else {
            "邮箱管理".into()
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
            current.map_or_else(
                || {
                    if empty {
                        "添加邮箱".into()
                    } else {
                        "全部已停用".into()
                    }
                },
                |a| a.address().to_owned(),
            )
        };
        let trigger = h_flex()
            .w_full()
            .gap_2()
            .when(unified || current.is_none(), |e| {
                e.child(
                    h_flex()
                        .size(px(30.))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(palette().active))
                        .child(icon(G::Mails, 16.)),
                )
            })
            .when_some(current.filter(|_| !unified), |e, a| {
                e.child(self.mailbox_avatar(a, 30.))
            })
            .when(!compact, |e| {
                e.child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(text(title, 12.5, palette().text).truncate())
                        .child(text(subtitle, 11., palette().dim).truncate()),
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
                        .child(text("查看邮箱", 12., palette().sub).font_weight(FontWeight::MEDIUM))
                        .child(spacer())
                        .child(text(format!("已选 {count} / {total}"), 11.5, palette().dim)),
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
                                .child(text("全部邮箱", 13., palette().text))
                                .child(spacer())
                                .when(all, |e| e.child(icon(G::Check, 15.)))
                                .when(!all, |e| e.child(text("全选", 12., palette().sub))),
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
                        text(
                            name,
                            13.,
                            if checked {
                                palette().text
                            } else {
                                palette().sub
                            },
                        )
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
                    text("勾选即生效，点邮箱地址可单独查看", 11.5, palette().dim)
                        .px_2()
                        .pb_1(),
                )
                .child(line());
        }
        panel = panel.child(
            self.button("manage-accounts", G::Settings, "管理邮箱", A::Settings, cx)
                .w_full()
                .child(spacer())
                .child(icon(G::ChevronRight, 13.).text_color(rgb(palette().dim))),
        );
        Popover::new("mailbox-picker")
            .anchor(Anchor::BottomLeft)
            .w(px(288.))
            .bg(rgb(palette().bar))
            .p_2()
            .open(self.picker_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.picker_open = *open;
                cx.notify()
            }))
            .trigger(trigger)
            .child(panel)
    }

    /// 为写信窗口提供可用的发件身份。
    pub(super) fn sender_menu(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        let target = cx.entity().downgrade();
        let sender = editor.sender;
        let options: Vec<_> = self
            .profiles
            .enabled()
            .map(|(i, a)| (i, a.email.clone(), self.badge(a)))
            .collect();
        form_row(
            "发件人",
            58.,
            Button::new("sender")
                .ghost()
                .w_full()
                .h(px(34.))
                .px_2()
                .disabled(self.busy)
                .accessibility_label("选择发件邮箱")
                .when_some(self.profiles.accounts.get(sender), |e, a| {
                    e.child(self.mailbox_avatar(a, 18.))
                })
                .child(
                    text(editor.mail.from.clone(), 13., palette().text)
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
                                h_flex().gap_2().child(badge.render(&name, 18.)).child(
                                    text(name.clone(), 13., palette().text)
                                        .max_w(px(310.))
                                        .truncate(),
                                )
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

    /// 根据当前选项卡呈现设置页面和扩展入口。
    pub(super) fn settings(&self, page: &Page, width: f32, cx: &Context<Self>) -> Div {
        let permissions =
            matches!(page,Page::Ai(f) if f.tab==crate::ui::assistant::Tab::Permissions);
        let retention = matches!(page,Page::Ai(f) if f.tab==crate::ui::assistant::Tab::Retention);
        let assistant = matches!(page, Page::Ai(_)) && !permissions && !retention;
        let protection = matches!(page,Page::Automation(f) if f.section==crate::ui::assistant::Section::Protection);
        let automation = matches!(page, Page::Automation(_));
        let appearance = matches!(page, Page::Appearance(_));
        let about = matches!(page, Page::About);
        let extension = matches!(page, Page::Extension(..));
        if let Page::Guard(panel) = page {
            return v_flex()
                .size_full()
                .child(bar().child(self.button(
                    "back-security",
                    G::ChevronLeft,
                    "返回工作区",
                    A::Close,
                    cx,
                )))
                .child(
                    div()
                        .id("security-center")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .items_center()
                                .p(px(if width < 900. { 16. } else { 24. }))
                                .child(self.security_center(panel, cx).w_full().max_w(px(1040.))),
                        ),
                );
        }
        let logs = matches!(page, Page::Logs(_));
        let credentials = matches!(page, Page::Credentials(_));
        let storage = retention || matches!(page, Page::Storage(_));
        let narrow = width < 900.;
        let mut nav = v_flex()
            .id("settings-nav")
            .overflow_y_scroll()
            .gap_1()
            .w(px(if narrow { 56. } else { 188. }))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(palette().side))
            .border_r_1()
            .border_color(rgb(palette().edge))
            .p_2();
        for (i, (label, g, a, chosen)) in [
            (
                "邮箱管理",
                G::Mail,
                A::Settings,
                !extension
                    && !appearance
                    && !matches!(page, Page::Notifications | Page::Proxy(_))
                    && !about
                    && !logs
                    && !storage
                    && !credentials
                    && !assistant
                    && !automation
                    && !permissions,
            ),
            ("AI 助手", G::Sparkles, A::Ai(Op::Settings), assistant),
            (
                "邮件自动化",
                G::Workflow,
                A::Ai(Op::Automation),
                automation && !protection,
            ),
            (
                "权限管理",
                G::ShieldCheck,
                A::Ai(Op::PermissionsPage),
                permissions,
            ),
            (
                "凭据安全",
                G::KeyRound,
                A::Credentials(credentials::Operation::Show),
                credentials,
            ),
            (
                "本地存储",
                G::HardDrive,
                A::Storage(StorageAction::Show),
                storage,
            ),
            (
                "安全防护",
                G::ShieldAlert,
                A::Ai(Op::Protection),
                protection,
            ),
            (
                "通知管理",
                G::Bell,
                A::Notifications,
                matches!(page, Page::Notifications),
            ),
            (
                "代理设置",
                G::Globe,
                A::Proxy,
                matches!(page, Page::Proxy(_)),
            ),
            ("外观", G::Palette, A::Appearance, appearance),
            ("活动记录", G::ScrollText, A::Logs(LogAction::Open), logs),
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
            if matches!(i, 0 | 3 | 7) {
                if !narrow {
                    let caption = match i {
                        0 => "邮箱与智能",
                        3 => "权限与数据",
                        _ => "系统",
                    };
                    nav = nav.child(
                        text(caption, 11.5, palette().dim)
                            .px_3()
                            .mt(px(if i == 0 { 8. } else { 16. }))
                            .mb_1()
                            .flex_shrink_0(),
                    );
                } else if i > 0 {
                    nav = nav.child(div().my_2().child(line()));
                }
            }
            let name = label.to_owned();
            nav = nav.child(
                h_flex()
                    .id(match &a {
                        A::Proxy => "preferences-proxy".into(),
                        A::Notifications => ElementId::from("preferences-notifications"),
                        A::About => "preferences-about".into(),
                        A::Appearance => "preferences-appearance".into(),
                        A::Storage(_) => "preferences-storage".into(),
                        _ => ("preferences", i).into(),
                    })
                    .test_support()
                    .accessibility_id(label.to_owned())
                    .when(narrow, |e| {
                        e.justify_center()
                            .tooltip(move |w, cx| tooltip::Tooltip::new(name.clone()).build(w, cx))
                    })
                    .gap_3()
                    .h(px(34.))
                    .flex_shrink_0()
                    .px_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(chosen, |e| {
                        e.bg(rgb(palette().selected))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!chosen, |e| e.hover(|e| e.bg(rgb(palette().hover))))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
                    .child(icon(g, 16.).when(chosen, |i| i.text_color(rgb(palette().accent))))
                    .when(!narrow, |e| e.child(label.to_owned())),
            )
        }
        let (id, content) = match page {
            Page::Automation(f) => ("automation", self.automation_page(f, cx)),
            Page::Ai(form) if permissions => {
                ("permission-settings", self.permission_page(form, cx))
            }
            Page::Ai(f) if retention => {
                let changed = f.edited(&self.ai.settings, cx);
                let body = v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                self.tool(
                                    "back-storage",
                                    G::ChevronLeft,
                                    "本地存储",
                                    A::Storage(StorageAction::Show),
                                    cx,
                                )
                                .disabled(changed || self.busy),
                            )
                            .child(heading("日志保留")),
                    )
                    .child(
                        surface()
                            .p_4()
                            .gap_3()
                            .child(self.retention(f, changed, cx)),
                    )
                    .when(changed, |e| {
                        e.child(
                            h_flex()
                                .gap_2()
                                .justify_end()
                                .child(
                                    self.button(
                                        "discard-days",
                                        G::RotateCcw,
                                        "撤销更改",
                                        A::Ai(Op::ResetAccess),
                                        cx,
                                    )
                                    .disabled(self.busy),
                                )
                                .child(
                                    self.button(
                                        "save-days",
                                        G::Save,
                                        "保存设置",
                                        A::Ai(Op::Save),
                                        cx,
                                    )
                                    .primary()
                                    .disabled(self.busy),
                                ),
                        )
                    })
                    .when(!f.message.is_empty(), |e| {
                        e.child(hint_box(f.message.clone()))
                    });
                ("log-retention", body)
            }
            Page::Ai(form) => ("ai-settings", self.ai_settings(form, cx)),
            Page::Connected(a) => ("connected", self.connected_view(a, cx)),
            Page::Accounts => ("accounts", self.accounts_list(cx)),
            Page::Link(i, s) => ("account-link", self.link_settings(*i, *s, cx)),
            Page::OAuthApps(o) => ("oauth-apps", self.oauth_manager(o, cx)),
            Page::Edit(form) => ("edit-account", self.account_form(form, width, cx)),
            Page::Remove(i) => ("remove-account", self.confirm_removal(*i, cx)),
            Page::Credentials(panel) => ("credentials", self.credential_page(panel, cx)),
            Page::Storage(pending) => (
                if pending.is_some() {
                    "confirm-storage"
                } else {
                    "storage"
                },
                self.storage_page(pending.as_ref(), cx),
            ),
            Page::Guard(_) => unreachable!(),
            Page::Logs(panel) => ("runtime-logs", self.runtime_log_view(panel, cx)),
            Page::Extension(index, view) => (self.extensions[*index].id, div().child(view.clone())),
            Page::Proxy(form) => ("proxy", self.proxy_page(form, cx)),
            Page::Notifications => ("notifications", self.notification_page(cx)),
            Page::Appearance(None) => ("appearance", self.appearance_page(cx)),
            Page::Appearance(Some(draft)) => ("custom-colors", self.color_editor(draft, cx)),
            Page::About => ("about", self.about(cx)),
        };
        let main = if automation || permissions {
            content.flex_1().min_w_0().h_full()
        } else {
            div().flex_1().min_w_0().h_full().child(
                div().id(id).size_full().overflow_y_scroll().child(
                    v_flex()
                        .items_center()
                        .p(px(if narrow { 16. } else { 24. }))
                        .child(content.w_full().max_w(px(820.))),
                ),
            )
        };
        v_flex()
            .size_full()
            .child(bar().child(heading("设置")).child(spacer()).child(
                if matches!(page,Page::Automation(f) if f.origin.is_some()) {
                    self.button("to-center", G::ChevronLeft, "返回安全中心", A::Close, cx)
                } else {
                    self.tool("close-settings", G::X, "关闭设置", A::Close, cx)
                },
            ))
            .child(h_flex().flex_1().min_h_0().child(nav).child(main))
    }

    /// 提供当前邮箱的配置与连接操作。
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
        let handle = cx.weak_entity();
        let account = self.profiles.accounts[i].key();
        let more = Button::new(("account-options", i))
            .small()
            .ghost()
            .h(px(ACTION_HEIGHT))
            .accessibility_label("更多邮箱操作")
            .tooltip("操作联动、移除邮箱")
            .child(icon(G::Ellipsis, 16.))
            .dropdown_menu(move |mut menu, _, _| {
                for (title, remove) in [("操作联动", false), ("移除邮箱…", true)] {
                    let view = handle.clone();
                    let owner = account.clone();
                    menu = menu.item(PopupMenuItem::new(title).on_click(move |_, w, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if let Some(index) =
                                this.profiles.accounts.iter().position(|a| a.key() == owner)
                            {
                                this.act(
                                    if remove {
                                        A::ConfirmRemoval(index)
                                    } else {
                                        A::Link(crate::ui::link::LinkAction::Show(index))
                                    },
                                    w,
                                    cx,
                                );
                            }
                        });
                    }));
                }
                menu
            });
        h_flex()
            .flex_shrink_0()
            .gap_1()
            .when(linked, |e| {
                e.child(icon(G::RefreshCw, 13.).text_color(rgb(palette().accent)))
            })
            .when(
                self.reports
                    .get(&self.profiles.accounts[i])
                    .is_some_and(Result::is_err),
                |r| {
                    r.child(self.button(
                        ("renew", i),
                        G::KeyRound,
                        "重新登录",
                        A::Setup(Step::Renew(i)),
                        cx,
                    ))
                },
            )
            .child(action_cell(toggle, 74.))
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
            .child(more)
    }

    /// 按现有配置顺序展示邮箱及其使用状态。
    fn accounts_list(&self, cx: &Context<Self>) -> Div {
        let count = self.profiles.accounts.len();
        let enabled = self.profiles.enabled().count();
        let mut list = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("邮箱管理"))
                    .child(text(format!("{enabled} / {count} 已启用"), 13., palette().dim))
                    .child(spacer())
                    .child(self.button("oauth-manager",G::KeyRound,"应用配置",A::OAuth(AppOp::Manage),cx))
                    .child(
                        self.button("new-account", G::Plus, "添加邮箱", A::Configure(None), cx)
                            .primary()
                            .h(px(ACTION_HEIGHT)),
                    ),
            )
            .child(text(
                if self.only_simulated() {
                    "当前启用的都是离线模拟邮箱，仅使用本地邮件，不会同步或向外投递。"
                } else {
                    "已启用的邮箱会合并显示，已登录的邮箱每 5 分钟自动同步。停用后保留本地邮件和登录凭据。"
                },
                13.,
                palette().sub,
            ));
        let mut rows = v_flex()
            .bg(rgb(palette().list))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(palette().edge));
        for (i, a) in self.profiles.accounts.iter().enumerate() {
            let enabled = self.profiles.enabled().any(|(j, _)| j == i);
            let hint = if !enabled {
                "已停用 · 不参与收发".into()
            } else if protocol::simulated(a) {
                "开发模拟 · 图片离线加载，发送仅写入本机".into()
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
            let hint = if self.profiles.links.get(&a.key()).is_some_and(|s| s.enabled) {
                format!("联动开启 · {hint}")
            } else {
                hint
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
                            text(a.address().to_string(), 14., palette().text)
                                .truncate()
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(text(hint, 12., palette().dim).truncate()),
                )
                .child(self.account_controls(
                    i,
                    enabled,
                    self.profiles.links.get(&a.key()).is_some_and(|s| s.enabled),
                    cx,
                ));
            rows = rows.when(i > 0, |r| r.child(line())).child(row);
        }
        list = list.when(count > 0, |l| l.child(rows));
        if count == 0 {
            list = list.child(
                v_flex()
                    .gap_3()
                    .mt_3()
                    .child(
                        text("还没有添加个人邮箱", 14., palette().text)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(text(
                        "输入邮箱地址自动识别，或选择服务商。企业邮箱可以按域名查找配置。",
                        13.,
                        palette().dim,
                    )),
            );
        } else {
            list = list.child(text(
                "左下角可勾选多个邮箱，点击邮箱地址可单独查看。写信时可选择任一已启用的邮箱，回复默认使用收到邮件的邮箱。",
                12.,
                palette().dim,
            ));
        }
        list
    }

    /// 展示浏览器授权进度及当前可用操作。
    fn oauth_view(&self, f: &Login, o: &OAuthForm, cx: &Context<Self>) -> Div {
        let google = o.provider == owl_app::oauth::Provider::Google;
        let preset = f.provider.unwrap_or_else(|| o.provider.preset());
        let saved = f
            .index
            .and_then(|i| self.profiles.vault.get(&self.profiles.accounts[i].key()));
        let waiting = o.waiting.is_some();
        let saved_oauth = saved.is_some_and(|id| id.starts_with("oauth:"));
        let ready = (!o.id.read(cx).value().trim().is_empty()
            && (!google
                || !o.secret.read(cx).value().trim().is_empty()
                || (o.provider.configured()
                    && o.id.read(cx).value().trim() == o.provider.client_id())))
            || (saved_oauth && !o.options);
        let button = if saved_oauth && !o.options {
            "重新授权"
        } else if google {
            "使用 Google 登录"
        } else {
            "使用 Microsoft 登录"
        };
        let mut form = surface()
            .p_4()
            .gap_3()
            .child(text(preset.hint, 12.5, palette().sub))
            .child(self.input_row(
                if f.index.is_none() {
                    "邮箱（可选）"
                } else {
                    "邮箱地址"
                },
                &f.email,
            ))
            .when_some(o.challenge.as_ref(), |r, (code, seconds)| {
                r.child(text(
                    format!("请在 microsoft.com/devicelogin 输入以下代码，约 {seconds} 秒内有效"),
                    13.,
                    palette().sub,
                ))
                .child(heading(code))
            })
            .when(!waiting, |r| {
                r.child(line()).child(
                    h_flex()
                        .gap_2()
                        .child(
                            text(
                                if saved.is_some_and(|id| id.starts_with("oauth:")) {
                                    if o.options {
                                        "重新授权将使用下方配置，验证成功后替换原授权。"
                                    } else {
                                        "已保存授权 · 重新授权沿用原应用，展开配置可更换。"
                                    }
                                } else if !google && !ready {
                                    "请在「应用配置」中填写 Microsoft 桌面应用 ID。"
                                } else if google && !ready {
                                    "未配置官方登录。如有自己的桌面应用，请在「应用配置」中填写。"
                                } else {
                                    "登录后自动验证并同步邮箱。"
                                },
                                12.5,
                                palette().sub,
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
                )
            });
        if !waiting && o.options {
            form = if google {
                form.child(self.input_row("客户端 ID",&o.id))
                    .child(self.input_row("客户端密钥",&o.secret))
                    .child(text("使用 Google Cloud 桌面应用的 OAuth 凭据。请勿填写邮箱密码或 Web 应用密钥。",12.,palette().dim))
            } else {
                form.child(self.microsoft_apps(o, false, cx))
            };
        }
        form = form
            .when(!o.error.is_empty(), |r| {
                r.child(text(o.error.clone(), 12.5, palette().star))
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .when(!waiting, |r| {
                        r.child(
                            self.button("sign-in", G::ExternalLink, button, A::Authorize, cx)
                                .primary()
                                .disabled(self.busy || !ready),
                        )
                    })
                    .when(
                        !waiting
                            && !google
                            && owl_app::oauth::Policy::current().is_ok_and(|p| !p.block_device),
                        |r| {
                            r.child(
                                self.button(
                                    "device-login",
                                    G::KeyRound,
                                    "设备代码登录",
                                    A::OAuth(AppOp::Device),
                                    cx,
                                )
                                .outline()
                                .disabled(self.busy || !ready),
                            )
                        },
                    )
                    .when(waiting, |r| {
                        r.child(text(
                            if o.challenge.is_some() {
                                "请只确认自己发起的登录，不要分享短码。".to_owned()
                            } else if f.setup.url.is_some() {
                                "请在浏览器中完成授权，5 分钟内有效。".to_owned()
                            } else {
                                "正在准备授权…".to_owned()
                            },
                            13.,
                            palette().text,
                        ))
                        .when(f.setup.url.is_some(), |r| {
                            r.child(
                                Button::new("reopen-login")
                                    .small()
                                    .label(if o.challenge.is_some() {
                                        "打开验证页"
                                    } else {
                                        "重新打开浏览器"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(Page::Edit(f)) = &this.page
                                            && let Some(url) = &f.setup.url
                                        {
                                            cx.open_url(url);
                                        }
                                    })),
                            )
                        })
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
            );
        if saved_oauth && !waiting {
            form = form.child(line()).child(text(
                "检查已保存邮箱及代理的权限，不下载正文或发送邮件。",
                12.5,
                palette().sub,
            ));
            for (idx, (task, result)) in f.setup.checks.iter().enumerate() {
                let label = if idx == 0 {
                    "检查 IMAP 收件"
                } else {
                    "检查 SMTP 发件"
                };
                form = form.child(
                    h_flex()
                        .gap_2()
                        .child(
                            self.button(
                                ("oauth-verify", idx),
                                G::Check,
                                label,
                                A::Setup(Step::Verify(idx == 1)),
                                cx,
                            )
                            .outline()
                            .disabled(self.busy || task.is_some()),
                        )
                        .child(text(result.clone(), 12.5, palette().sub).flex_1()),
                );
            }
        }
        if f.advanced {
            form = form.child(text(
                format!(
                    "授权登录将使用 {} 和 {}，会替换当前自定义服务器。",
                    preset.imap, preset.smtp
                ),
                12.,
                palette().star,
            ));
        }
        v_flex().gap_3().child(form)
            .child(hint_box(if google{"Owl 将在浏览器中请求 Gmail 邮箱访问权限，用于收发和管理邮件。刷新令牌在本机加密保存。"}else{"地址留空时会请求 Microsoft 基本资料以预填邮箱。收发邮件和后台同步需要 IMAP、SMTP 与离线访问权限。"}))
            .child(h_flex().gap_2()
                .child(self.button("cancel",G::X,"取消",A::Settings,cx))
                .when(saved.is_some(),|r|r.child(self.button("clear-secret",G::Trash,"清除本机登录凭据",A::ClearSecret(f.index.unwrap()),cx))))
            .child(text("移除邮箱、更改地址或服务器后保存会清除旧凭据。停用邮箱和清理缓存会保留授权。如需彻底撤销，请前往服务商的安全设置。",12.,palette().dim))
    }
    /// 编辑邮箱连接参数，保留登录方式差异。
    fn account_form(&self, f: &Login, width: f32, cx: &Context<Self>) -> Div {
        let title = if f.index.is_some() {
            "编辑邮箱"
        } else {
            "添加邮箱"
        };

        let mut page = v_flex().gap_3().child(
            h_flex()
                .gap_2()
                .child(self.tool(
                    "back-accounts",
                    G::ChevronLeft,
                    "返回邮箱管理",
                    A::Settings,
                    cx,
                ))
                .child(heading(title))
                .child(spacer())
                .when_some(f.provider, |r, p| {
                    r.child(provider_badge(p, 24.))
                        .child(text(p.name, 14., palette().text))
                        .child(self.button(
                            "change-provider",
                            G::ChevronDown,
                            "更换",
                            A::Setup(Step::Back),
                            cx,
                        ))
                }),
        );
        if !f.setup.message.is_empty() {
            page = page.child(hint_box(f.setup.message.clone()));
        }
        let Some(p) = f.provider else {
            return page.child(self.provider_picker(f, width, cx));
        };
        if let Some(grant) = &f.setup.pending {
            let mut panel = surface().p_4().gap_3();
            if grant.account().email.is_empty() {
                panel = panel
                    .child(text(
                        "已收到授权，请补充邮箱地址以验证收件箱。",
                        14.,
                        palette().text,
                    ))
                    .child(self.input_row("邮箱地址", &f.email));
            }
            let duplicate = f.duplicate(&self.profiles, cx);
            if duplicate.is_some() {
                panel = panel.child(hint_box(format!(
                    "{} 已添加。确认后将更新原账号的授权，保留其网络设置、草稿及自动化规则。",
                    f.address(cx)
                )));
            }
            return page.child(
                panel.child(
                    h_flex()
                        .gap_2()
                        .child(
                            self.button(
                                "confirm-account",
                                G::Check,
                                if duplicate.is_some() {
                                    "更新授权"
                                } else {
                                    "验证邮箱"
                                },
                                A::Setup(Step::Confirm),
                                cx,
                            )
                            .primary(),
                        )
                        .child(self.button("cancel-confirm", G::X, "取消", A::Settings, cx)),
                ),
            );
        }
        if let Some(i) = f.duplicate(&self.profiles, cx) {
            return page.child(
                surface()
                    .p_4()
                    .gap_3()
                    .child(self.input_row("邮箱地址", &f.email))
                    .child(text(
                        format!("{} 已添加", self.profiles.accounts[i].email),
                        15.,
                        palette().text,
                    ))
                    .child(text(
                        "可在原邮箱上重新登录。邮件、草稿、规则和代理选择将保留。",
                        13.,
                        palette().sub,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                self.button(
                                    "renew-existing",
                                    G::KeyRound,
                                    "更新授权",
                                    A::Setup(Step::Renew(i)),
                                    cx,
                                )
                                .primary(),
                            )
                            .child(self.button(
                                "edit-address",
                                G::ChevronLeft,
                                "换个地址",
                                A::Setup(Step::Back),
                                cx,
                            )),
                    ),
            );
        }
        page = page.child(self.login_network(f, cx));
        if self.busy && f.oauth.as_ref().is_none_or(|o| o.waiting.is_none()) {
            return page.child(hint_box(self.status.clone()));
        }
        if let Some(o) = &f.oauth
            && !o.password_mode
        {
            return page.child(self.oauth_view(f, o, cx));
        }
        let mut form = surface()
            .p_4()
            .gap_3()
            .child(text(p.hint, 12.5, palette().sub))
            .when(p == model::CUSTOM, |r| {
                r.child(self.icon_picker(f, cx)).child(line())
            })
            .child(self.input_row("邮箱地址", &f.email))
            .child(self.input_row(
                if p == model::CUSTOM {
                    "密码 / 授权码"
                } else {
                    match p.id {
                        "gmail" | "icloud" | "yahoo" => "应用专用密码",
                        _ => "客户端授权码",
                    }
                },
                &f.password,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .when_some(p.help_url(), |row, url| {
                        row.child(
                            Button::new("get-app-password")
                                .small()
                                .ghost()
                                .child(icon(G::ExternalLink, 14.))
                                .child("前往官网获取授权码")
                                .on_click(move |_, _, cx| cx.open_url(url)),
                        )
                    })
                    .child(self.button(
                        "paste-code",
                        G::KeyRound,
                        "粘贴授权码",
                        A::Setup(Step::Paste),
                        cx,
                    )),
            );
        if p != model::CUSTOM {
            let summary = format!(
                "{}   ·   {}",
                f.imap.read(cx).value(),
                f.smtp.read(cx).value()
            );
            form = form.child(line()).child(
                h_flex()
                    .gap_2()
                    .child(text("收发服务器", 13., palette().sub).w(px(FORM_LABEL)))
                    .child(
                        text(summary, 12., palette().dim)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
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
                    palette().dim,
                ));
        }
        form=form.child(text("「仅保存配置」将跳过连接验证，已填写的授权码也会保存。切换服务商会清空本次输入的授权码。",12.,palette().dim));
        let mut actions = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                self.button(
                    "connect",
                    G::CloudDownload,
                    if f.index.is_some() {
                        "验证并保存"
                    } else {
                        "添加邮箱"
                    },
                    A::Connect,
                    cx,
                )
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
                if owl_app::oauth::Provider::Google.configured() {
                    "改用 Google 登录"
                } else {
                    "配置 Google 授权"
                },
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
                    palette().dim,
                ))
            })
            .child(text("授权码在本机加密保存。邮箱和服务器不变时，留空沿用原码。更改地址或服务器后保存会清除旧码。详见「凭据安全」。",12.,palette().dim))
    }

    /// 删除邮箱前显示影响范围并等待明确确认。
    fn confirm_removal(&self, i: usize, cx: &Context<Self>) -> Div {
        let email = self.profiles.accounts[i].email.clone();
        v_flex().gap_4().child(heading("移除邮箱？")).child(text(email,15.,palette().text))
            .child(text("将移除这项邮箱配置并清除本机保存的授权码。此操作不会撤销服务商处的授权。本地邮件、草稿和附件会保留，重新添加相同地址和 IMAP 主机后可以继续查看。服务器上的邮件不受影响。",13.,palette().sub))
            .when(i==self.profiles.active,|e|e.child(text("移除后优先显示其他已启用邮箱。",13.,palette().sub)))
            .child(h_flex().gap_2().child(self.button("cancel-forget",G::X,"取消",A::Settings,cx).outline())
                .child(self.button("confirm-forget",G::Trash,"确认移除",A::Forget(i),cx).danger()))
    }

    /// 展示版本、权利声明和本地许可文档入口。
    fn about(&self, cx: &Context<Self>) -> Div {
        let product = self.product;
        let platform = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            os => os,
        };
        let mut details = v_flex()
            .bg(rgb(palette().list))
            .rounded(px(11.))
            .px_5()
            .border_1()
            .border_color(rgb(palette().edge));
        for (i, (label, value)) in [
            ("版本", product.version.into()),
            (
                "运行平台",
                format!("{} · {}", platform, std::env::consts::ARCH),
            ),
            // 对外展示软件品牌，包元数据保留源码作者署名。
            ("软件作者", "方寸星图".into()),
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
                    .child(text(label, 13., palette().dim))
                    .child(spacer())
                    .child(text(value, 13., palette().text)),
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
                    .child(text(product.name, 24., palette().text).font_weight(FontWeight::BOLD))
                    .child(text(
                        "桌面邮件客户端 · 简体中文 / English",
                        13.,
                        palette().sub,
                    )),
            )
            .child(self.update_panel(cx))
            .child(details)
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(text(product.copyright, 12.5, palette().sub))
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
                                    .on_click(move |_, _, cx| {
                                        if let Some(file) = license_document("LICENSE") {
                                            cx.reveal_path(&file);
                                        } else {
                                            cx.open_url(product.terms.1);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("source-repository")
                                    .small()
                                    .ghost()
                                    .h(px(ACTION_HEIGHT))
                                    .label("查看源码")
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://github.com/syngtu-com/owl")
                                    }),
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
