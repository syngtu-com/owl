//! 为单个邮箱配置允许同步到服务商的操作。
//! @author Andersen
use super::*;
use crate::ui::link::LinkAction;
use gpui_kit::component::switch::Switch;
use owl_app::link::LinkSettings;

impl Owl {
    /// 展示单邮箱的同步动作与确认开关。
    pub(super) fn link_settings(
        &self,
        index: usize,
        settings: LinkSettings,
        cx: &Context<Self>,
    ) -> Div {
        let account = &self.profiles.accounts[index];
        let key = account.key();
        let current = self.profiles.links.get(&key).copied().unwrap_or_default();
        let enabled = self.profiles.enabled().any(|(i, _)| i == index);
        let ready = self.profiles.vault.contains_key(&key);
        let mut page = v_flex()
            .gap_3()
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
                    .child(heading("操作联动"))
                    .child(
                        text(account.address().to_string(), 13., palette().sub)
                            .truncate()
                            .min_w_0(),
                    )
                    .child(spacer())
                    .child(
                        self.button(
                            "save-links",
                            G::Save,
                            "保存设置",
                            A::Link(LinkAction::Save),
                            cx,
                        )
                        .primary()
                        .disabled(self.busy || current == settings),
                    ),
            )
            .child(
                surface().p_4().child(
                    h_flex()
                        .gap_3()
                        .child(icon(G::RefreshCw, 19.))
                        .child(
                            v_flex()
                                .flex_1()
                                .gap_1()
                                .child(
                                    text("同步本地操作到邮箱服务商", 14., palette().text)
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(text(
                                    "仅对保存后在 Owl 中进行的操作生效，其他设备也能看到这些变更。",
                                    12.,
                                    palette().dim,
                                )),
                        )
                        .child(
                            Switch::new("enable-links")
                                .checked(settings.enabled)
                                .disabled(self.busy)
                                .accessibility_label("同步本地操作到邮箱服务商")
                                .on_change(cx.listener(move |this, on, w, cx| {
                                    this.act(
                                        A::Link(LinkAction::Set(LinkSettings {
                                            enabled: *on,
                                            ..settings
                                        })),
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                ),
            );
        if !ready || !enabled {
            page = page.child(hint_box(if !enabled {
                "此邮箱已停用。可先保存设置，启用邮箱并保存授权码后开始联动。"
            } else {
                "尚未保存授权码。可先保存设置，添加授权码后开始联动。"
            }));
        }
        if let Some(error) = self.link_errors.get(account) {
            page = page.child(hint_box(format!("最近一次联动异常 · {error}")));
        }
        let mut rows = surface().px_4();
        /// 可绑定到联动设置行的切换操作。
        type Toggle = fn(&mut LinkSettings) -> &mut bool;
        let options: [(G, &str, &str, Toggle); 5] = [
            (G::Star, "星标", "添加或取消星标。", |v| {
                &mut v.star
            }),
            (
                G::Mail,
                "已读状态",
                "包括打开邮件时自动标为已读，以及手动切换已读和未读。",
                |v| &mut v.seen,
            ),
            (
                G::Archive,
                "归档",
                "移入服务商的归档文件夹，取消归档时移回收件箱。",
                |v| &mut v.archive,
            ),
            (
                G::MailWarning,
                "垃圾邮件",
                "移入服务商垃圾邮件文件夹或移回收件箱。",
                |v| &mut v.junk,
            ),
            (
                G::Trash,
                "删除与恢复",
                "移入服务商的已删除文件夹，恢复时移回原位置。服务商可能定期清空已删除邮件。",
                |v| &mut v.trash,
            ),
        ];
        for (i, (glyph, label, detail, field)) in options.into_iter().enumerate() {
            let mut next = settings;
            let checked = *field(&mut next);
            *field(&mut next) = !checked;
            let mut confirm = settings;
            confirm.confirm[i] = !confirm.confirm[i];
            rows = rows.when(i > 0, |e| e.child(line())).child(
                h_flex()
                    .py_3()
                    .gap_3()
                    .child(
                        h_flex()
                            .size(px(30.))
                            .rounded(px(8.))
                            .bg(rgb(palette().hover))
                            .justify_center()
                            .child(icon(glyph, 16.).text_color(rgb(
                                if checked && settings.enabled {
                                    palette().text
                                } else {
                                    palette().dim
                                },
                            ))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                text(
                                    label,
                                    13.5,
                                    if settings.enabled {
                                        palette().text
                                    } else {
                                        palette().sub
                                    },
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(text(detail, 12., palette().dim)),
                    )
                    .when(checked && settings.enabled, |e| {
                        e.child(
                            gpui_kit::component::checkbox::Checkbox::new(("link-review", i))
                                .accessibility_label(format!("{label} · 手动操作需确认"))
                                .checked(settings.confirm[i])
                                .disabled(self.busy)
                                .on_change(cx.listener(move |this, _, w, cx| {
                                    this.act(A::Link(LinkAction::Set(confirm)), w, cx)
                                })),
                        )
                        .child(text("手动需确认", 12., palette().sub))
                    })
                    .child(
                        Switch::new(("link-operation", i))
                            .checked(checked && settings.enabled)
                            .accessibility_label(label)
                            .disabled(self.busy || !settings.enabled)
                            .on_change(cx.listener(move |this, _, w, cx| {
                                this.act(A::Link(LinkAction::Set(next)), w, cx)
                            })),
                    ),
            );
        }
        page.child(rows).child(hint_box("勾选「手动需确认」后先在本机生效，批准后再写回。AI 加星和垃圾邮件过滤还需在「权限管理 → 服务商联动」单独授权。关闭联动会取消未提交的操作，结果不确定时请在「执行记录」中核对。"))
    }
}
