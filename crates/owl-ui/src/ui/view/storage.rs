//! 展示本机使用量、保留策略和存储路径。
//! @author Andersen
use super::*;
use crate::{
    store::storage::{Category, Cleanup, Policy, Usage},
    ui::storage::{Pending, Tab},
};
use StorageAction as S;
use gpui_kit::component::{
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};
/// 切换本机维护选项。
fn policy_toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    next: Policy,
    cx: &Context<Owl>,
) -> impl IntoElement + use<> {
    Switch::new(id)
        .checked(on)
        .accessibility_label(label)
        .on_change(cx.listener(move |this, _, w, cx| this.act(A::Storage(S::Edit(next)), w, cx)))
}
/// 为保留策略提供受支持的选值。
fn policy_menu(
    id: &'static str,
    title: &'static str,
    current: u16,
    values: &'static [u16],
    capacity: bool,
    update: impl Fn(u16) -> Policy + Copy + 'static,
    cx: &Context<Owl>,
) -> Div {
    let label = move |n| match (n, capacity) {
        (0, true) if id == "picture-size" => "不写入磁盘".into(),
        (_, true) if id == "picture-size" => format!("{n} MiB"),
        (0, true) => "不额外限制".to_string(),
        (0, false) => "不自动清理".into(),
        (_, true) => format!("{n} KiB"),
        _ => format!("{n} 天"),
    };
    let view = cx.weak_entity();
    h_flex()
        .gap_2()
        .child(text(title, 13., palette().sub).flex_1())
        .child(
            Button::new(id)
                .outline()
                .small()
                .w(px(148.))
                .h(px(ACTION_HEIGHT))
                .px_3()
                .accessibility_label(format!("{} · {}", title, label(current)))
                .child(text(label(current), 13., palette().text))
                .child(spacer())
                .child(icon(G::ChevronDown, 14.))
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu.min_w(px(148.)).check_side(Side::Right);
                    for &v in values {
                        let handle = view.clone();
                        menu =
                            menu.item(PopupMenuItem::new(label(v)).checked(current == v).on_click(
                                move |_, w, cx| {
                                    let _ = handle.update(cx, |this, cx| {
                                        this.act(A::Storage(S::Edit(update(v))), w, cx)
                                    });
                                },
                            ));
                    }
                    menu
                }),
        )
}

/// 将字节数量换算为可读容量。
pub(in crate::ui) fn size_label(n: u64) -> String {
    let mut value = n as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if value < 1024. || unit == "TiB" {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.;
    }
    unreachable!()
}
/// 展示一类存储统计与操作。
fn card() -> Div {
    surface().p_4().gap_3()
}
/// 格式化存储项目的说明文字。
fn label(value: &'static str) -> Div {
    text(value, 14., palette().text).font_weight(FontWeight::MEDIUM)
}

impl Owl {
    /// 组织占用概览、账号和迁移入口。
    pub(super) fn storage_page(&self, pending: Option<&Pending>, cx: &Context<Self>) -> Div {
        let mut page = v_flex().gap_4();
        let Some(u) = &self.usage else {
            return page
                .child(heading("本地存储"))
                .child(text(
                    if self.busy {
                        "正在统计存储占用…"
                    } else {
                        "无法获取存储信息，请检查目录权限。"
                    },
                    13.,
                    palette().sub,
                ))
                .child(self.button("retry-usage", G::RefreshCw, "刷新", A::Storage(S::Show), cx));
        };
        let current = match pending {
            Some(Pending::Category(Category::Runtime(_))) => u.log_home.display().to_string(),
            Some(Pending::Move(dir)) if dir == &u.home => u.log_home.display().to_string(),
            _ => u.home.display().to_string(),
        };
        if let Some(op) = pending {
            let (title,detail,confirm) = match op {
                Pending::Disposable(images) => {
                    let amount = size_label(self.update_usage.map_or(0, |c| c.reclaimable));
                    let preview = if *images {
                        format!("远程图片副本 {}（{} 张），清理后再次打开可能需要联网加载。图片占用的数据库空间可复用。", size_label(u.image_bytes), u.images)
                    } else { "保留远程图片缓存。".into() };
                    ("清理可回收的缓存？",format!("可清理的升级文件约 {amount}。{preview} 仅移除 Owl 登记的闲置安装包和过期临时下载。保留邮件、草稿、附件、会话、凭据、个人设置和手动下载的文件。"), "确认清理")
                }
                Pending::Run=>("立即执行清理策略？","按已保存的时间和容量限制清理选中项目。删除后无法恢复，不影响邮件、会话、凭据和待审批任务。".to_string(),"立即执行"),
                Pending::Category(c)=>match c{
                    Category::Pictures=>("清除全部图片缓存？","清除已信任的远程图片副本，保留邮件、附件与授权。下次打开时可能重新下载。".into(),"清除图片"),
                    Category::Orphans=>("清理未引用附件？",format!("将重新检查 {} 个未引用附件，仅删除没有任何邮件、草稿或本机发件副本引用的文件。",u.orphans),"清理附件"),
                    Category::Analyses(_)=>("清除邮件分析？",format!("永久删除所有邮箱本次统计的 {} 条译文和摘要，包括旧归档迁移的结果。保留原信、报告和会话，不会自动重新生成。",u.analyses),"清除分析"),
                    Category::Reports(_)=>("清除智能报告？",format!("永久删除所有邮箱本次统计的 {} 份报告，包括旧归档迁移的报告。保留原信、分析和会话。",u.reports),"清除报告"),
                    Category::Chats=>("清除全部 AI 会话？",format!("将永久删除全部 {} 个已保存会话及对话内容，包括置顶会话。保留原邮件、密钥和用量。",u.chats),"清除会话"),
                    Category::Calls=>("清除 AI 调用日志？","删除调用明细，保留累计用量、预算、模型配置和会话。".to_string(),"清除日志"),
                    Category::Content(_)=>("清除内容操作记录？","删除本次统计时已有的内容加载与授权操作记录。保留信任规则、风险标记和邮件。".to_string(),"清除记录"),
                    Category::Runtime(_)=>("清除运行日志？","删除本次统计时已有的运行日志，保留新事件和日志库基础空间。不会清除 AI 调用日志。".to_string(),"清除日志"),
                    Category::Tasks=>("清理已结束的任务？","删除已结束任务及其时间线，保留待审批、执行中、待同步任务，以及工作流生成的草稿和报告。".to_string(),"清理任务"),
                },
                Pending::Move(dir) if dir==&u.home=>("迁移旧版运行日志？","仅迁移运行日志，邮件库保持原位。校验通过并切换后移除旧日志库，不覆盖目标位置已有日志。".to_string(),"迁移日志"),
                Pending::Move(_) => ("迁移本地数据？",
                    "邮件、附件、设置、AI 会话、分析、报告和运行日志将一同迁移。验证通过后切换并移除已迁移的原库，不覆盖已有数据库。授权码仍由本机系统保管。请在迁移完成前保持设备连接。".to_string(),"确认迁移"),
                Pending::Clean(Cleanup::Compact) => ("整理存储空间？",
                    "移除未被任何邮件引用的附件并压缩数据库。保留所有邮件、有效附件和已保存的授权码。整理期间需要额外的临时磁盘空间。".into(),"开始整理"),
                Pending::Pictures(key)=>("清除该邮箱的图片缓存？",format!("仅清除 {} 的远程图片副本，保留邮件、附件与授权。",key.split('|').next().unwrap_or_default()),"清除图片"),
                Pending::Clean(Cleanup::Mailbox(key)) => {
                    let Some(row)=u.mailboxes.iter().find(|row|&row.key==key) else {
                        return page.child(text("邮箱信息已变化，请刷新统计。",13.,palette().sub));
                    };
                    let (email,host)=row.address();
                    page=page.child(heading("清除这个邮箱的缓存？"))
                        .child(card().child(label("仅清理以下邮箱")).child(text(email.to_owned(),16.,palette().text))
                        .child(text(format!("IMAP · {host}"),12.,palette().dim)));
                    ("",format!("将清除该邮箱从服务器下载的约 {} 封邮件及本地标记，包括已归档、已删除和已发送的缓存。保留其他邮箱的数据、本机草稿、本机发件副本及仍被引用的附件。",row.cached),"仅清除此邮箱缓存")
                }
                Pending::Clean(Cleanup::Cache) => ("清除全部邮箱的邮件缓存？",
                    format!("将清除全部邮箱中从服务器下载的约 {} 封邮件、关联的本地标记以及未被其他邮件使用的附件。保留本机草稿和本机发件副本。已归档和已删除的缓存也会清除。",u.cached),"清除全部邮箱缓存"),
                Pending::Clean(Cleanup::All) => ("清空本地邮件？",
                    format!("将永久删除所有邮箱的本地邮件（约 {} 封）和附件（约 {} 个），包括停用或已移除邮箱的缓存、本机草稿和已发送副本。同时清空审批、任务执行记录和工作流去重记录。本机独有的内容无法恢复。",u.messages,u.attachments),"确认清空本地邮件"),
            };
            let mut details = card().child(text(detail, 14., palette().text)).when(
                !matches!(op, Pending::Disposable(_)),
                |e| {
                    e.child(line())
                        .child(text("当前位置", 12., palette().dim))
                        .child(text(current, 13., palette().sub))
                },
            );
            if let Pending::Move(dir) = op {
                details = details
                    .child(text("新位置", 12., palette().dim))
                    .child(text(dir.display().to_string(), 13., palette().text));
            } else if matches!(
                op,
                Pending::Clean(Cleanup::Cache | Cleanup::All | Cleanup::Mailbox(_))
            ) {
                details=details.child(line()).child(text("保留邮箱设置、授权码、待办、四象限分类、AI 结果和会话。待办和会话可能含邮件内容，可在相应页面单独删除。不删除服务器邮件或已另存的文件。下次同步只会重新检查收件箱和已发送各最近 50 封，较早邮件可能无法恢复。",13.,palette().sub));
            }
            let destructive = matches!(
                op,
                Pending::Run
                    | Pending::Category(_)
                    | Pending::Clean(Cleanup::All | Cleanup::Cache | Cleanup::Mailbox(_))
            );
            return page
                .when(!title.is_empty(), |p| p.child(heading(title)))
                .child(details)
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            self.button("storage-cancel", G::X, "取消", A::Storage(S::Show), cx)
                                .outline(),
                        )
                        .child(
                            self.button(
                                "storage-confirm",
                                if destructive { G::Trash } else { G::Check },
                                confirm,
                                A::Storage(S::Confirm),
                                cx,
                            )
                            .when_else(
                                destructive,
                                |b| b.danger(),
                                |b| b.primary(),
                            ),
                        ),
                );
        }
        let mut tabs = section_tabs();
        for (i, (tab, name)) in [
            (Tab::Overview, "存储概览"),
            (Tab::Mailboxes, "邮箱缓存"),
            (Tab::Automatic, "自动清理"),
            (Tab::Location, "存储位置"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                Button::new(("storage-tab", i))
                    .small()
                    .ghost()
                    .h(px(ACTION_HEIGHT))
                    .px_3()
                    .child(name)
                    .accessibility_label(name)
                    .when(self.storage_tab == tab, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Storage(S::Tab(tab)), w, cx)),
                    ),
            );
        }
        page = page
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(heading("本地存储"))
                    .child(spacer())
                    .child(
                        self.button(
                            "retention",
                            G::ScrollText,
                            "日志保留",
                            A::Ai(Op::Retention),
                            cx,
                        )
                        .disabled(self.busy),
                    )
                    .child(self.button(
                        "usage-refresh",
                        G::RefreshCw,
                        "刷新统计",
                        A::Storage(S::Show),
                        cx,
                    )),
            )
            .child(tabs);
        match self.storage_tab {
            Tab::Overview => {
                return page.child(self.breakdown(u, cx)).child(
                    card()
                        .child(
                            h_flex()
                                .gap_3()
                                .child(icon(G::HardDrive, 16.))
                                .child(
                                    text(current, 13., palette().sub)
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(self.button(
                                    "go-location",
                                    G::ChevronRight,
                                    "存储位置",
                                    A::Storage(S::Tab(Tab::Location)),
                                    cx,
                                )),
                        )
                        .when(u.log_home != u.home, |c| {
                            c.child(text(
                                "运行日志仍保存在默认目录，可在「存储位置」迁移。",
                                12.,
                                palette().star,
                            ))
                        }),
                );
            }
            Tab::Automatic => return page.child(self.automatic_storage(u, cx)),
            Tab::Location => {
                let separate = u.log_home != u.home;
                let location=card().child(h_flex().child(label("邮件数据")).child(spacer())
                        .child(text(if u.root==u.home{"默认位置"}else{"自定义位置"},12.,palette().dim)))
                    .child(text(current,13.,palette().text))
                    .child(text("包含全部邮箱、邮件、附件、签名、模板、AI 会话、待办、自动化记录和偏好设置。",12.,palette().sub))
                    .child(line())
                    .child(h_flex().child(label("运行日志")).child(spacer())
                        .child(text(if u.temporary{"临时内存"}else if separate{"仍在默认位置"}else{"与邮件统一存放"},12.,if separate||u.temporary{palette().star}else{palette().dim})))
                    .when(!u.temporary,|c|c.child(text(u.log_home.display().to_string(),13.,palette().sub)))
                    .when(separate&&!u.temporary,|c|c.child(h_flex().gap_2().child(text("可单独将旧版日志迁入当前邮件目录。",12.,palette().dim).flex_1())
                        .child(self.button("unify-logs",G::HardDrive,"迁移日志",A::Storage(S::Join),cx).outline())))
                    .child(line())
                    .child(h_flex().gap_2().flex_wrap()
                        .child(self.button("choose-dir",G::HardDrive,"更改位置",A::Storage(S::Choose),cx).primary())
                        .child(self.button("open-dir",G::ExternalLink,"打开文件夹",A::Storage(S::Open),cx))
                        .when(u.root!=u.home,|e|e.child(self.button("default-dir",G::RefreshCw,"恢复默认位置",A::Storage(S::DefaultDir),cx))))
                    .child(text("更改位置会一同迁移邮件库和运行日志。目录指针、启动锁、手动备份和已另存的文件保留原处。加密凭据库保留在初始目录。",12.,palette().dim));
                return page.child(location.child(self.button(
                    "credential-info",
                    G::KeyRound,
                    "查看凭据安全",
                    A::Credentials(credentials::Operation::Show),
                    cx,
                )));
            }
            Tab::Mailboxes => (),
        }
        let mut tools = card().child(label("全部邮箱的空间管理"));
        for (id, title, hint, mode, disabled) in [
            (
                "clear-cache",
                "清除邮件缓存",
                format!(
                    "清除 {} 封服务器邮件的本地副本，保留本机草稿和发件记录。",
                    u.cached
                ),
                S::Cache,
                u.cached == 0,
            ),
            (
                "clear-local",
                "清空本地邮件",
                "包含本机草稿和附件。保留 AI 结果、邮箱设置、授权码及服务器邮件。".into(),
                S::ClearAll,
                u.messages == 0 && u.attachments == 0,
            ),
        ] {
            tools = tools.child(line()).child(
                h_flex()
                    .gap_4()
                    .child(text(hint, 12.5, palette().sub).flex_1().min_w_0())
                    .child(
                        self.button(id, G::Trash, title, A::Storage(mode), cx)
                            .w(px(116.))
                            .disabled(disabled || self.busy),
                    ),
            );
        }
        page.child(self.mailbox_storage(u, cx)).child(tools)
    }
    /// 按内容类别显示实际占用。
    fn breakdown(&self, u: &Usage, cx: &Context<Self>) -> Div {
        let cache = self.update_usage.unwrap_or_default();
        let total = u.disk + cache.packages + cache.partial;
        let hint = if !self.updater.official {
            "开发版不访问正式版缓存".into()
        } else if self.update_usage.is_none() {
            "暂时无法统计，未计入总量".into()
        } else {
            format!(
                "安装包 {} · 临时下载 {}{}",
                size_label(cache.packages),
                size_label(cache.partial),
                if cache.skipped > 0 {
                    " · 已跳过异常或占用文件"
                } else {
                    ""
                }
            )
        };
        let rows = [
            (
                "邮件及元数据",
                0x73b5ff,
                u.message_bytes,
                format!("{} 封 · {} 封服务器缓存", u.messages, u.cached),
                Some(("管理邮箱", S::Tab(Tab::Mailboxes))),
            ),
            (
                "附件",
                0x68d0b5,
                u.attachment_bytes,
                format!("{} 个 · {} 个未引用", u.attachments, u.orphans),
                Some(("清理未引用", S::Category(Category::Orphans))),
            ),
            (
                "远程图片",
                0x45bec6,
                u.image_bytes,
                format!("{} 张 · 持续信任的普通图片", u.images),
                Some(("清除图片", S::Category(Category::Pictures))),
            ),
            (
                "升级缓存",
                0x46a891,
                cache.packages + cache.partial,
                hint,
                Some(("清理升级缓存", S::Disposable(false))),
            ),
            (
                "邮件分析",
                0x6eb5f6,
                u.analysis_bytes,
                format!("{} 条 · 译文与摘要", u.analyses),
                Some(("清除分析", S::Category(Category::Analyses(u.result_seq)))),
            ),
            (
                "智能报告",
                0x89cdbb,
                u.report_bytes,
                format!("{} 份 · 日报与周报", u.reports),
                Some(("清除报告", S::Category(Category::Reports(u.result_seq)))),
            ),
            (
                "AI 会话",
                0xb09afa,
                u.chat_bytes,
                format!("{} 个会话", u.chats),
                Some(("清除会话", S::Category(Category::Chats))),
            ),
            (
                "AI 调用日志",
                0x8e9ff1,
                u.call_bytes,
                format!("{} 条 · 保留用量统计", u.calls),
                Some(("清除日志", S::Category(Category::Calls))),
            ),
            (
                "自动化任务",
                0xf2bd67,
                u.task_bytes,
                format!("{} 项可清理 · 保留未完成任务", u.finished),
                Some(("清理已结束", S::Category(Category::Tasks))),
            ),
            (
                "内容操作记录",
                0xe18f86,
                u.content_bytes,
                format!("{} 条 · 保留安全规则", u.events),
                Some(("清除记录", S::Category(Category::Content(u.event_id)))),
            ),
            (
                "运行日志",
                0x7fc8df,
                u.runtime_bytes,
                if u.temporary {
                    "只保存在内存".into()
                } else {
                    format!("{} 条 · 含日志库基础空间", u.runtime_count)
                },
                Some(("清除日志", S::Category(Category::Runtime(u.runtime_id)))),
            ),
            (
                "工作数据",
                0x99c08a,
                u.work_bytes,
                "待办、四象限、签名和模板".into(),
                None,
            ),
            (
                "系统数据",
                0x898b95,
                u.system_bytes,
                "配置、索引、其他数据及运行文件".into(),
                None,
            ),
        ];
        let mut bar = h_flex()
            .h(px(10.))
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(palette().edge));
        for (_, color, n, _, _) in &rows {
            if *n > 0 {
                bar = bar.child(
                    div()
                        .h_full()
                        .w(relative(*n as f32 / total.max(1) as f32))
                        .bg(rgb(*color)),
                );
            }
        }
        let mut summary = card()
            .child(
                h_flex()
                    .gap_2()
                    .child(icon(G::HardDrive, 17.))
                    .child(label("本机占用"))
                    .child(spacer())
                    .child(
                        text(size_label(total), 23., palette().text)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(bar)
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                text(
                                    format!(
                                        "可清理缓存 {}",
                                        size_label(u.image_bytes + cache.reclaimable)
                                    ),
                                    13.5,
                                    palette().text,
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(text(
                                "仅清理远程图片副本和闲置升级文件，保留邮件、附件与会话。",
                                12.,
                                palette().sub,
                            )),
                    )
                    .child(
                        self.button(
                            "clean-disposable",
                            G::Trash,
                            "清理缓存",
                            A::Storage(S::Disposable(true)),
                            cx,
                        )
                        .outline()
                        .disabled(self.busy || (u.images == 0 && cache.reclaimable == 0)),
                    ),
            )
            .child(line());
        if u.messages == 0 && u.attachments == 0 {
            summary = summary.child(text(
                "没有本地邮件。空数据库、索引和运行文件也会占用空间。",
                12.,
                palette().sub,
            ));
        }
        let mut fields = v_flex().gap_1();
        for (i, (name, color, n, hint, action)) in rows.into_iter().enumerate() {
            let mut row = h_flex()
                .gap_2()
                .min_h(px(31.))
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(rgb(color)),
                )
                .child(text(name, 13., palette().text).w(px(96.)).flex_shrink_0())
                .child(text(hint, 12., palette().dim).min_w_0().flex_1())
                .child(
                    text(size_label(n), 13., palette().sub)
                        .w(px(86.))
                        .text_right()
                        .flex_shrink_0(),
                );
            if let Some((title, op)) = action {
                let enabled = match op {
                    S::Disposable(_) => cache.reclaimable > 0,
                    S::Category(Category::Orphans) => u.orphans > 0,
                    S::Category(Category::Pictures) => u.images > 0,
                    S::Category(Category::Analyses(_)) => u.analyses > 0,
                    S::Category(Category::Reports(_)) => u.reports > 0,
                    S::Category(Category::Chats) => u.chats > 0,
                    S::Category(Category::Calls) => u.calls > 0,
                    S::Category(Category::Tasks) => u.finished > 0,
                    S::Category(Category::Content(_)) => u.events > 0,
                    S::Category(Category::Runtime(_)) => u.runtime_count > 0,
                    _ => true,
                };
                let action = self
                    .button(
                        ("storage-row", i),
                        if matches!(op, S::Tab(_)) {
                            G::ChevronRight
                        } else {
                            G::Trash
                        },
                        title,
                        A::Storage(op),
                        cx,
                    )
                    .accessibility_label(format!("{name} · {title}"))
                    .disabled(!enabled || self.busy);
                row = row.child(action_cell(action, 102.));
            } else {
                row = row.child(div().w(px(102.)).flex_shrink_0());
            }
            fields = fields.child(row);
        }
        summary.child(fields).child(line()).child(h_flex().gap_3().child(v_flex().gap_1().flex_1().min_w_0()
            .child(text(format!("数据库可整理约 {}",size_label(u.unused_bytes+u.orphan_bytes)),13.,palette().text).font_weight(FontWeight::MEDIUM))
            .child(text(format!("空闲页 {} · 未引用附件 {}，已包含在上方分类中。",size_label(u.unused_bytes),size_label(u.orphan_bytes)),12.,palette().dim)))
            .child(self.button("compact-db",G::RefreshCw,"整理空间",A::Storage(S::Compact),cx).outline()))
            .child(text("按邮件库、日志库与升级下载文件统计。清理后的空闲页可复用，整理后才可能缩小文件。同一邮箱内相同的图片只计一次。",12.,palette().dim))
    }

    /// 编辑自动维护的范围和保留期限。
    fn automatic_storage(&self, u: &Usage, cx: &Context<Self>) -> Div {
        let p = self.maintenance;
        let dirty = p != u.policy;
        let mut form=card().child(h_flex().gap_3().child(label("自动清理")).child(spacer())
            .child(policy_toggle("maintenance","自动清理",p.enabled,Policy{enabled:!p.enabled,..p},cx)))
            .child(text("开启后按保存的策略执行，首次在启动或保存后的空闲检查时运行，之后每隔 24 小时到期，空闲时执行。应用关闭期间不会执行。",12.,palette().dim));
        if p.enabled {
            form = form
                .child(line())
                .child(label("运行日志"))
                .child(policy_menu(
                    "runtime-days",
                    "保留时间",
                    p.log_days,
                    &[1, 7, 14, 30],
                    false,
                    move |v| Policy { log_days: v, ..p },
                    cx,
                ))
                .child(policy_menu(
                    "runtime-size",
                    "日志库容量",
                    p.log_kib,
                    &[0, 64, 128, 256],
                    true,
                    move |v| Policy { log_kib: v, ..p },
                    cx,
                ))
                .child(text(
                    "清理时先按时间删除，再从最早的日志开始回收，直到满足容量限制。",
                    12.,
                    palette().dim,
                ))
                .child(line())
                .child(label("AI 结果保留时间"))
                .child(policy_menu(
                    "analysis-days",
                    "邮件译文与摘要",
                    p.analysis_days,
                    &[0, 7, 30, 90],
                    false,
                    move |v| Policy {
                        analysis_days: v,
                        ..p
                    },
                    cx,
                ))
                .child(policy_menu(
                    "report-days",
                    "智能报告",
                    p.report_days,
                    &[0, 30, 90, 180, 365],
                    false,
                    move |v| Policy {
                        report_days: v,
                        ..p
                    },
                    cx,
                ))
                .child(text(
                    "按生成日期清理，包含旧归档迁移的结果。删除后无法恢复，保留原邮件。",
                    12.,
                    palette().dim,
                ))
                .child(line())
                .child(label("历史记录和附件"))
                .child(policy_menu(
                    "task-days",
                    "已结束的自动化任务",
                    p.task_days,
                    &[0, 7, 30, 90],
                    false,
                    move |v| Policy { task_days: v, ..p },
                    cx,
                ))
                .child(policy_menu(
                    "content-days",
                    "内容操作记录",
                    p.content_days,
                    &[0, 7, 30, 90],
                    false,
                    move |v| Policy {
                        content_days: v,
                        ..p
                    },
                    cx,
                ))
                .child(
                    h_flex()
                        .gap_3()
                        .child(text("清理未被邮件引用的附件", 13., palette().sub).flex_1())
                        .child(policy_toggle(
                            "auto-orphan",
                            "清理未引用附件",
                            p.orphans,
                            Policy {
                                orphans: !p.orphans,
                                ..p
                            },
                            cx,
                        )),
                );
        }
        form = form.child(line()).child(label("升级缓存"))
            .child(text("正式版启动后自动回收已安装的更新包。中断或取消的下载保留至少 24 小时。正在使用和归属不明的文件会保留。此项独立于上方开关。", 12., palette().dim));
        form=form.child(line()).child(label("远程图片缓存"))
            .child(text("独立于自动清理。只保存持续授权的普通图片，超限优先淘汰旧图片。关闭磁盘缓存会清除已保存的图片副本。",12.,palette().dim))
            .child(policy_menu("picture-size","磁盘容量",p.image_mib,&[0,64,128,256,512],true,move|v|Policy{image_mib:v,..p},cx))
            .when(p.image_mib>0,|f|f.child(policy_menu("picture-days","保留时间",p.image_days,&[1,7,14,30,90],false,move|v|Policy{image_days:v,..p},cx)));
        form=form.child(line()).child(text("不自动删除邮件、草稿、会话、待办、授权或待审批任务。运行日志始终最多保留 30 天、1,000 条。权限管理中的记录保留限制仍生效。",12.,palette().sub))
            .child(h_flex().gap_2().flex_wrap()
                .child(self.button("save-maintenance",G::Save,"保存设置",A::Storage(S::Save),cx).primary().disabled(!dirty||self.busy))
                .when(dirty,|b|b.child(self.button("undo-maintenance",G::X,"撤销更改",A::Storage(S::Edit(u.policy)),cx)))
                .when(u.policy.enabled&&!dirty,|b|b.child(self.button("run-policy",G::RefreshCw,"立即执行",A::Storage(S::Run),cx).outline()))
                .child(spacer()).child(text(if dirty{"尚未保存".into()}else if u.last_run>0{format!("上次执行 · {}",date(u.last_run,true))}else if p.enabled{"等待首次执行".into()}else{"已关闭".into()},12.,palette().dim)));
        form
    }
    /// 展示各邮箱独立的占用及清理操作。
    fn mailbox_storage(&self, u: &Usage, cx: &Context<Self>) -> Div {
        let mut section = card().child(
            h_flex()
                .child(label("各邮箱占用"))
                .child(spacer())
                .child(text("按邮件、附件及图片统计", 12., palette().dim)),
        );
        for (i, row) in u.mailboxes.iter().enumerate() {
            let (email, host) = row.address();
            let configured = self.profiles.accounts.iter().find(|a| a.key() == row.key);
            let tag = match configured {
                None if host.is_empty() => "仅本地".to_string(),
                Some(a) if !self.profiles.enabled().any(|(_, x)| x == a) => "已停用".into(),
                Some(_) => String::new(),
                None => format!("历史缓存 · {host}"),
            };
            let counts = format!(
                "邮件 {} 封（缓存 {} 封）· {}    附件 {} 个 · {}    图片 {} 张 · {}    AI 结果 {} 项 · {}",
                row.messages,
                row.cached,
                size_label(row.message_bytes),
                row.attachments,
                size_label(row.attachment_bytes),
                row.images,
                size_label(row.image_bytes),
                row.results,
                size_label(row.result_bytes)
            );
            let line1 = h_flex()
                .gap_2()
                .when_some(configured, |e, a| e.child(self.mailbox_avatar(a, 18.)))
                .child(
                    text(email.to_owned(), 13.5, palette().text)
                        .truncate()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM),
                )
                .when(!tag.is_empty(), |e| {
                    e.child(text(tag, 11.5, palette().dim).truncate())
                });
            let action = self
                .button(
                    ("clear-mailbox", i),
                    G::Trash,
                    "清除缓存",
                    A::Storage(S::Mailbox(i)),
                    cx,
                )
                .accessibility_label(format!("清除 {email} 的邮件缓存"))
                .tooltip(format!("只清除 {email} 从服务器下载的邮件"))
                .disabled(row.cached == 0 || self.busy);
            section = section.child(line()).child(
                h_flex()
                    .gap_3()
                    .child(v_flex().gap_1().flex_1().min_w_0().child(line1).child(text(
                        counts,
                        12.,
                        palette().dim,
                    )))
                    .child(
                        text(
                            size_label(
                                row.message_bytes
                                    + row.attachment_bytes
                                    + row.image_bytes
                                    + row.result_bytes,
                            ),
                            13.5,
                            palette().text,
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .flex_shrink_0(),
                    )
                    .child(v_flex().gap_1().child(action_cell(action, 88.)).when(
                        row.images > 0,
                        |e| {
                            e.child(action_cell(
                                self.button(
                                    ("clear-pictures", i),
                                    G::Trash,
                                    "清除图片",
                                    A::Storage(S::Pictures(i)),
                                    cx,
                                )
                                .accessibility_label(format!("清除 {email} 的图片缓存"))
                                .disabled(self.busy),
                                88.,
                            ))
                        },
                    )),
            );
        }
        if u.mailboxes.is_empty() {
            return section.child(text("暂无邮箱数据", 13., palette().dim));
        }
        section.child(text(
            "同一份附件在每个引用它的邮箱中各计一次，合计附件大小时只计一次。",
            12.,
            palette().dim,
        ))
    }
}
