//! 邮件选择器仅查本机当前邮箱视图。选中顺序就是发送给模型的编号顺序。
//! @author Andersen
use super::*;
use crate::{
    ai::{Kind, MAX_CHAT_MAILS},
    store::chats::Session,
    ui::sessions::{Chat, HistoryAction as H},
};
use gpui_kit::component::switch::Switch;

/// 将邮件选择操作转交会话处理。
fn act(action: H) -> A {
    A::Ai(Op::History(action))
}

/// 以选中状态绘制复选标记。
pub(super) fn check_mark(checked: bool) -> Div {
    h_flex()
        .justify_center()
        .size(px(17.))
        .flex_shrink_0()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if checked {
            palette().text
        } else {
            palette().dim
        }))
        .when(checked, |e| {
            e.bg(rgb(palette().text))
                .child(icon(G::Check, 13.).text_color(rgb(palette().bar)))
        })
}

impl Owl {
    /// 按当前范围检索可附加邮件。
    pub(super) fn mail_picker(
        &self,
        chat: &Chat,
        search: &Field,
        session: &Session,
        cx: &Context<Self>,
    ) -> Div {
        let q = search.read(cx).value().trim().to_lowercase();
        let mut rows: Vec<_> = self
            .mails
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                self.profiles
                    .owner(m)
                    .is_some_and(|a| self.profiles.includes(a))
                    && m.contains(&q)
            })
            .collect();
        rows.sort_by_key(|(_, m)| std::cmp::Reverse(m.time));
        let total = rows.len();
        let mut list = v_flex()
            .id("chat-picker-results")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px_2();
        if rows.is_empty() {
            list = list.child(text("当前邮箱范围内没有匹配的邮件", 12., palette().dim).p_3());
        }
        for (i, m) in rows.into_iter().take(100) {
            let checked = session.linked(m);
            let label = format!("{} · {}", m.contact(), m.title());
            let account = self
                .profiles
                .owner(m)
                .map(Account::address)
                .unwrap_or_default();
            let row = h_flex().w_full().gap_2().child(check_mark(checked)).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(text(m.title().to_string(), 13., palette().text).truncate())
                    .child(
                        text(
                            format!("{} · {} · {}", m.contact(), account, date(m.time, false)),
                            11.5,
                            palette().dim,
                        )
                        .truncate(),
                    ),
            );
            list = list.child(
                Button::new(("pick-mail", i))
                    .ghost()
                    .w_full()
                    .h(px(54.))
                    .px_2()
                    .accessibility_label(format!(
                        "{} {label}",
                        if checked { "移除" } else { "附带" }
                    ))
                    .tooltip(label)
                    .child(row)
                    .when(checked, |b| b.bg(rgb(palette().active)))
                    .disabled(
                        self.busy
                            || session.pending
                            || (!checked && session.mails.len() >= MAX_CHAT_MAILS),
                    )
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(act(H::ToggleMail(i)), w, cx)),
                    ),
            );
        }
        if total > 100 {
            list = list.child(
                text(
                    "仅显示最近 100 封匹配邮件，请细化搜索。",
                    12.,
                    palette().dim,
                )
                .p_2(),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .p_2()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(control(search).cleanable(true)),
                    )
                    .child(text(
                        format!("{}/{MAX_CHAT_MAILS}", session.mails.len()),
                        12.,
                        palette().sub,
                    ))
                    .child(
                        self.button("pick-done", G::Check, "完成", act(H::Picker(false)), cx)
                            .primary(),
                    ),
            )
            .when(!chat.error.is_empty(), |e| {
                e.child(text(chat.error.clone(), 12., palette().sub).px_3())
            })
            .child(
                h_flex()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(palette().edge))
                    .child(
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(text("按需读取 · 所有会话", 13., palette().text))
                            .child(text(
                                if self.ai.settings.access.on_demand {
                                    "普通提问由模型按需请求邮件，仍需读取授权。"
                                } else {
                                    "普通提问直接附带已获授权的邮件内容。"
                                },
                                12.,
                                palette().dim,
                            )),
                    )
                    .child(
                        Switch::new("on-demand")
                            .checked(self.ai.settings.access.on_demand)
                            .disabled(!self.can_change_read_mode())
                            .accessibility_label("对话按需读取")
                            .on_change(
                                cx.listener(|this, _, w, cx| this.act(A::Ai(Op::OnDemand), w, cx)),
                            ),
                    ),
            )
            .child(list)
    }

    /// 展示本轮会话关联的原信和移除入口。
    pub(super) fn mail_context(
        &self,
        session: &Session,
        bottom: bool,
        waiting: bool,
        cx: &Context<Self>,
    ) -> Div {
        let count = session.mails.len();
        let settings = &self.ai.settings.scoped(
            session.mails.iter().map(|m| m.0.as_str()),
            crate::ai::Source::Assistant,
        );
        let status = if count == 0 {
            if session.turns().iter().any(|t| t.used_mail) {
                "本轮未附带 · 历史仅供查看"
            } else {
                "未附带邮件"
            }
            .to_owned()
        } else if session
            .mails
            .iter()
            .any(|key| self.resolve_mail(key).is_none())
        {
            "请移除不可用邮件".into()
        } else if settings.current().is_none() {
            format!("本地关联 {count} 封 · 未启用密钥")
        } else if !settings.available(Kind::Summary) {
            format!("本地关联 {count} 封 · 未授权读取")
        } else if !settings.permits(Kind::Summary) {
            format!("已关联 {count} 封 · 提问时确认")
        } else if settings.access.on_demand {
            format!("按需读取 · {count} 封")
        } else {
            format!("已附带 {count} 封邮件")
        };
        let current = self
            .selected_mail()
            .filter(|m| !session.linked(m))
            .and(self.selected);
        let mut content = v_flex()
            .px_3()
            .py_1()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(palette().edge))
            .when(!bottom, |e| {
                e.child(
                    text(session.title().to_owned(), 14., palette().text)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .pt_1(),
                )
            })
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        text(status, 12., palette().sub)
                            .truncate()
                            .min_w_0()
                            .flex_1(),
                    )
                    .when_some(current, |e, i| {
                        e.child(
                            self.tool(
                                "add-current",
                                G::Mail,
                                "附带当前邮件",
                                act(H::ToggleMail(i)),
                                cx,
                            )
                            .disabled(waiting || count >= MAX_CHAT_MAILS),
                        )
                    })
                    .child(
                        self.button(
                            "choose-mails",
                            G::Paperclip,
                            "添加邮件",
                            act(H::Picker(true)),
                            cx,
                        )
                        .disabled(waiting),
                    ),
            );
        if count > 0 {
            let mut rows = v_flex()
                .id("attached-mails")
                .max_h(px(if !bottom {
                    90.
                } else if settings.available(Kind::Summary) {
                    ACTION_HEIGHT
                } else {
                    60.
                }))
                .overflow_y_scroll();
            for (i, key) in session.mails.iter().enumerate() {
                let mail = self.resolve_mail(key);
                let label = mail
                    .map(|m| m.title())
                    .unwrap_or("邮件不可用，请检查邮箱范围")
                    .to_owned();
                let detail = mail
                    .map(|m| {
                        format!(
                            "{} · {} · {} · {}",
                            m.title(),
                            m.from,
                            self.profiles
                                .owner(m)
                                .map(Account::address)
                                .unwrap_or_default(),
                            date(m.time, true)
                        )
                    })
                    .unwrap_or_else(|| label.clone());
                rows = rows.child(
                    h_flex()
                        .gap_1()
                        .h(px(ACTION_HEIGHT))
                        .flex_shrink_0()
                        .rounded(px(6.))
                        .bg(rgb(palette().list))
                        .pl_2()
                        .child(text(format!("{:02}", i + 1), 11., palette().dim).w(px(18.)))
                        .child(
                            text(
                                label.clone(),
                                12.,
                                if mail.is_some() {
                                    palette().text
                                } else {
                                    palette().star
                                },
                            )
                            .truncate()
                            .flex_1()
                            .min_w_0()
                            .id(("attached-subject", i))
                            .tooltip(move |w, cx| {
                                tooltip::Tooltip::new(detail.clone()).build(w, cx)
                            }),
                        )
                        .child(
                            self.tool(
                                ("remove-mail", i),
                                G::X,
                                "移除邮件",
                                act(H::RemoveMail(i)),
                                cx,
                            )
                            .accessibility_label(format!("移除邮件 {}", label))
                            .disabled(waiting),
                        ),
                );
            }
            content = content.child(rows);
        }
        content
    }
}
