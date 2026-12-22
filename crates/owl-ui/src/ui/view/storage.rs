use super::*;
use crate::{
    store::storage::{Cleanup, Usage},
    ui::storage::Pending,
};
use StorageAction as S;

fn size_label(n: u64) -> String {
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
fn card() -> Div {
    surface().p_4().gap_3()
}
fn label(value: &'static str) -> Div {
    text(value, 14., TEXT).font_weight(FontWeight::MEDIUM)
}

impl Owl {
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
                    SUB,
                ))
                .child(self.button("retry-usage", G::RefreshCw, "刷新", A::Storage(S::Show), cx));
        };
        let current = u.home.display().to_string();
        if let Some(op) = pending {
            let (title,detail,confirm) = match op {
                Pending::Move(_) => ("迁移本地数据？",
                    "校验通过后立即切换并移除原数据库，不覆盖已有数据库。授权码仍由本机系统保管。请在迁移完成前保持设备连接。".to_string(),"确认迁移"),
                Pending::Clean(Cleanup::Compact) => ("整理存储空间？",
                    "移除未被任何邮件引用的附件并压缩数据库。保留所有邮件、有效附件和已保存的授权码。整理期间需要额外的临时磁盘空间。".into(),"开始整理"),
                Pending::Clean(Cleanup::Mailbox(key)) => {
                    let Some(row)=u.mailboxes.iter().find(|row|&row.key==key) else {
                        return page.child(text("邮箱信息已变化，请刷新统计。",13.,SUB));
                    };
                    let (email,host)=row.address();
                    page=page.child(heading("清除这个邮箱的缓存？"))
                        .child(card().child(label("仅清理以下邮箱")).child(text(email.to_owned(),16.,TEXT))
                        .child(text(format!("IMAP · {host}"),12.,DIM)));
                    ("",format!("将清除该邮箱从服务器下载的约 {} 封邮件及本地标记，包括已归档、已删除和已发送的缓存。保留其他邮箱的数据、本机草稿、本机发件副本及仍被引用的附件。",row.cached),"仅清除此邮箱缓存")
                }
                Pending::Clean(Cleanup::Cache) => ("清除全部邮箱的缓存？",
                    format!("将清除全部邮箱中从服务器下载的约 {} 封邮件、关联的本地标记以及未被其他邮件使用的附件。保留本机草稿和本机发件副本。已归档和已删除的缓存也会清除。",u.cached),"清除全部邮箱缓存"),
                Pending::Clean(Cleanup::All) => ("清空本地邮件？",
                    format!("将永久删除所有邮箱的本地邮件（约 {} 封）和附件（约 {} 个），包括停用或已移除邮箱的缓存、本机草稿、已发送副本及示例邮件。本机独有的内容无法恢复。",u.messages,u.attachments),"确认清空本地邮件"),
            };
            let mut details = card()
                .child(text(detail, 14., TEXT))
                .child(line())
                .child(text("当前位置", 12., DIM))
                .child(text(current, 13., SUB));
            if let Pending::Move(dir) = op {
                details = details.child(text("新位置", 12., DIM)).child(text(
                    dir.display().to_string(),
                    13.,
                    TEXT,
                ));
            } else if !matches!(op, Pending::Clean(Cleanup::Compact)) {
                details=details.child(line()).child(text("保留邮箱设置、授权码、待办、四象限分类和 AI 会话。待办和会话可能含邮件内容，可在相应页面单独删除。不删除服务器邮件或已另存的文件。下次同步只会重新检查收件箱和已发送各最近 50 封，较早邮件可能无法恢复。",13.,SUB));
            }
            let destructive = matches!(
                op,
                Pending::Clean(Cleanup::All | Cleanup::Cache | Cleanup::Mailbox(_))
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
        let metrics = [
            (
                "邮件及元数据",
                u.message_bytes,
                format!("{} 封", u.messages),
            ),
            (
                "附件内容",
                u.attachment_bytes,
                format!("{} 个", u.attachments),
            ),
            ("数据库空闲页", u.unused_bytes, "可通过整理回收".into()),
        ];
        let mut summary = card()
            .child(
                h_flex()
                    .gap_2()
                    .child(icon(G::HardDrive, 17.))
                    .child(label("本机占用"))
                    .child(spacer())
                    .child(text(size_label(u.disk), 23., TEXT).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(line());
        for (name, bytes, count) in metrics {
            summary = summary.child(
                h_flex()
                    .gap_3()
                    .child(text(name, 13., SUB).w(px(96.)).flex_shrink_0())
                    .child(text(count, 12., DIM))
                    .child(spacer())
                    .child(text(size_label(bytes), 13., TEXT)),
            );
        }
        summary = summary.child(text(
            "统计所有邮箱。总占用包含数据库、索引和日志，邮件与附件按内容大小统计。",
            12.,
            DIM,
        ));
        let location = card()
            .child(
                h_flex()
                    .child(label("存储位置"))
                    .child(spacer())
                    .when(u.root == u.home, |e| e.child(text("默认位置", 12., DIM))),
            )
            .child(text(current, 13., SUB))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        self.button(
                            "choose-dir",
                            G::HardDrive,
                            "更改位置",
                            A::Storage(S::Choose),
                            cx,
                        )
                        .primary(),
                    )
                    .child(self.button(
                        "open-dir",
                        G::ExternalLink,
                        "打开文件夹",
                        A::Storage(S::Open),
                        cx,
                    ))
                    .when(u.root != u.home, |e| {
                        e.child(self.button(
                            "default-dir",
                            G::RefreshCw,
                            "恢复默认位置",
                            A::Storage(S::DefaultDir),
                            cx,
                        ))
                    }),
            );
        let mut tools = card().child(label("全部邮箱的空间管理"));
        for (id, title, hint, mode, disabled) in [
            (
                "compact-db",
                "整理空间",
                "清理未引用的附件并压缩数据库，保留全部邮件。".into(),
                S::Compact,
                false,
            ),
            (
                "clear-cache",
                "清除全部缓存",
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
                "包含本机草稿和附件。保留邮箱设置、授权码及服务器邮件。".into(),
                S::ClearAll,
                u.messages == 0 && u.attachments == 0,
            ),
        ] {
            tools = tools.child(line()).child(
                h_flex()
                    .gap_4()
                    .child(text(hint, 12.5, SUB).flex_1().min_w_0())
                    .child(
                        self.button(
                            id,
                            if matches!(mode, S::Compact) {
                                G::RefreshCw
                            } else {
                                G::Trash
                            },
                            title,
                            A::Storage(mode),
                            cx,
                        )
                        .w(px(116.))
                        .disabled(disabled || self.busy),
                    ),
            );
        }
        page = page.child(
            h_flex()
                .child(heading("本地存储"))
                .child(spacer())
                .child(self.button(
                    "usage-refresh",
                    G::RefreshCw,
                    "刷新统计",
                    A::Storage(S::Show),
                    cx,
                )),
        );
        page.child(summary)
            .child(self.mailbox_storage(u, cx))
            .child(location)
            .child(tools)
            .child(self.credential_help())
    }

    fn mailbox_storage(&self, u: &Usage, cx: &Context<Self>) -> Div {
        let mut section = card().child(
            h_flex()
                .child(label("各邮箱占用"))
                .child(spacer())
                .child(text("按邮件和附件内容统计", 12., DIM)),
        );
        for (i, row) in u.mailboxes.iter().enumerate() {
            let (email, host) = row.address();
            let configured = self.profiles.accounts.iter().find(|a| a.key() == row.key);
            let tag = match configured {
                Some(a) if a.demo() => "仅本地".to_string(),
                Some(a) if !self.profiles.enabled().any(|(_, x)| x == a) => "已停用".into(),
                Some(_) => String::new(),
                None => format!("历史缓存 · {host}"),
            };
            let counts = format!(
                "邮件 {} 封 · {}    附件 {} 个 · {}    缓存 {} 封",
                row.messages,
                size_label(row.message_bytes),
                row.attachments,
                size_label(row.attachment_bytes),
                row.cached
            );
            let line1 = h_flex()
                .gap_2()
                .when_some(configured, |e, a| e.child(self.mailbox_avatar(a, 18.)))
                .child(
                    text(email.to_owned(), 13.5, TEXT)
                        .truncate()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM),
                )
                .when(!tag.is_empty(), |e| {
                    e.child(text(tag, 11.5, DIM).truncate())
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
                    .child(
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(line1)
                            .child(text(counts, 12., DIM)),
                    )
                    .child(
                        text(
                            size_label(row.message_bytes + row.attachment_bytes),
                            13.5,
                            TEXT,
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .flex_shrink_0(),
                    )
                    .child(action_cell(action, 88.)),
            );
        }
        if u.mailboxes.is_empty() {
            return section.child(text("暂无邮箱数据", 13., DIM));
        }
        section.child(text(
            "同一份附件在每个引用它的邮箱中各计一次，合计附件大小时只计一次。",
            12.,
            DIM,
        ))
    }
}
