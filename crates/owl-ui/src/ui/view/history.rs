//! 展示会话历史及原信关联操作。
//! @author Andersen
use super::*;
use crate::ui::sessions::{Chat, HistoryAction as H, Manage};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

/// 将用户选择绑定到指定历史会话。
fn action(op: H) -> A {
    A::Ai(Op::History(op))
}
impl Owl {
    /// 展示已保存对话及管理操作。
    pub(super) fn history_panel(&self, chat: &Chat, bottom: bool, cx: &Context<Self>) -> Div {
        let search = chat.search.read(cx).value().trim().to_lowercase();
        let mut items: Vec<_> = self
            .ai
            .sessions
            .iter()
            .filter(|s| s.title().to_lowercase().contains(&search))
            .collect();
        items.sort_by_key(|s| std::cmp::Reverse((s.pinned, s.updated == 0, s.updated)));
        let mut list = v_flex()
            .id("history-list")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .px_2()
            .gap_1();
        let mut group = None;
        if items.is_empty() {
            list = list.child(text("没有匹配的会话", 12., palette().dim).p_3());
        }
        for (i, s) in items.iter().enumerate() {
            let id = s.id;
            let active = id == chat.id;
            let pinned = s.pinned;
            if group != Some(pinned) {
                group = Some(pinned);
                list = list.child(
                    text(
                        if pinned { "置顶" } else { "最近会话" },
                        11.5,
                        palette().dim,
                    )
                    .px_2()
                    .pt_2()
                    .pb_1()
                    .flex_shrink_0(),
                );
            }
            let target = cx.entity().downgrade();
            let menu = Button::new(("session-more", i))
                .ghost()
                .small()
                .size(px(26.))
                .p_0()
                .accessibility_label(format!("管理会话 {}", s.title()))
                .child(icon(G::Ellipsis, 15.).text_color(rgb(palette().sub)))
                .dropdown_menu(move |mut menu, _, _| {
                    for (label, g, op) in [
                        (
                            if pinned { "取消置顶" } else { "置顶" },
                            if pinned { G::PinOff } else { G::Pin },
                            H::Pin(id),
                        ),
                        ("重命名", G::Pencil, H::Rename(id)),
                        ("删除会话", G::Trash, H::Delete(Some(id))),
                    ] {
                        let view = target.clone();
                        menu = menu.item(PopupMenuItem::new(label).icon(icon(g, 15.)).on_click(
                            move |_, w, cx| {
                                let _ = view.update(cx, |this, cx| this.act(action(op), w, cx));
                            },
                        ));
                    }
                    menu
                });
            let detail = if s.pending {
                "正在生成…".into()
            } else if !s.draft.is_empty() {
                "草稿".into()
            } else if s.updated == 0 {
                "尚未提问".into()
            } else {
                date(s.updated / 1000, false)
            };
            list = list.child(
                h_flex()
                    .flex_shrink_0()
                    .rounded(px(7.))
                    .pr_1()
                    .when(active, |e| e.bg(rgb(palette().active)))
                    .when(!active, |e| e.hover(|e| e.bg(rgb(palette().hover))))
                    .child(
                        v_flex()
                            .id(("session-select", i))
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .p_2()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(action(H::Select(id)), w, cx)
                            }))
                            .child(
                                text(
                                    s.title().to_owned(),
                                    13.,
                                    if active {
                                        palette().text
                                    } else {
                                        palette().sub
                                    },
                                )
                                .font_weight(FontWeight::MEDIUM)
                                .truncate(),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .text_color(rgb(palette().dim))
                                    .child(icon(
                                        if pinned {
                                            G::Pin
                                        } else if !s.mails.is_empty() {
                                            G::Mail
                                        } else {
                                            G::MessageSquare
                                        },
                                        12.,
                                    ))
                                    .child(text(
                                        detail,
                                        11.,
                                        if active { palette().sub } else { palette().dim },
                                    )),
                            ),
                    )
                    .child(menu),
            );
        }
        let head = v_flex().p_3().flex_shrink_0().child(control(&chat.search));
        let mut footer = v_flex()
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(palette().edge))
            .p_3()
            .gap_2();
        if let Some(manage) = &chat.manage {
            let label = match manage {
                Manage::Rename(_, field) => {
                    footer = footer
                        .child(text("重命名会话", 12., palette().sub))
                        .child(control(field));
                    "保存"
                }
                Manage::Delete(target) => {
                    let title = if let Some(s) = target.and_then(|id| self.ai.session(id)) {
                        format!("删除「{}」？", s.title())
                    } else {
                        "清空全部会话？".into()
                    };
                    footer = footer
                        .child(text(title, 13., palette().text).truncate())
                        .child(text(
                            "本机对话记录将永久删除。邮件和消耗统计会保留。",
                            12.,
                            palette().sub,
                        ));
                    "确认删除"
                }
            };
            footer = footer.child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(self.button("session-cancel", G::X, "取消", action(H::Cancel), cx))
                    .child(
                        self.button("session-confirm", G::Check, label, action(H::Confirm), cx)
                            .when_else(
                                matches!(manage, Manage::Delete(_)),
                                |b| b.danger(),
                                |b| b.primary(),
                            ),
                    ),
            );
        } else {
            footer = footer.child(
                h_flex()
                    .child(icon(G::HardDrive, 14.).text_color(rgb(palette().dim)))
                    .child(text("仅保存到本机", 11.5, palette().dim).ml_2())
                    .child(spacer())
                    .child(
                        self.tool(
                            "session-clear",
                            G::Trash,
                            "清空会话历史",
                            action(H::Delete(None)),
                            cx,
                        )
                        .disabled(
                            self.busy
                                || self
                                    .ai
                                    .sessions
                                    .iter()
                                    .all(|s| s.updated == 0 && s.draft.is_empty()),
                        ),
                    ),
            );
        }
        let panel = v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(rgb(palette().side))
            .child(head)
            .child(list);
        if !chat.error.is_empty() {
            footer = footer.child(text(chat.error.clone(), 12., palette().sub));
        }
        if bottom {
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(panel)
                .child(
                    v_flex()
                        .id("history-controls")
                        .w(px(284.))
                        .overflow_y_scroll()
                        .child(footer),
                )
        } else {
            panel.child(footer)
        }
    }
}
