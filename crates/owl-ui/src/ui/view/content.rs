//! 按邮件聚合，筛选只决定列表范围，详情和授权始终绑定真实邮箱与邮件。
//! @author Andersen
use super::*;
use crate::ui::guard::{Guard, GuardAction as Act};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use owl_app::{
    automation::Dispatcher,
    safety::content::{Decision, Item, Kind, Rule, Scope, decide, inventory},
};

/// 供安全中心展示的受控资源记录。
type Rows = Vec<(usize, Vec<Item>)>;

impl Owl {
    /// 生成内容类型与授权状态选项。
    pub(super) fn guard_choices(
        &self,
        id: &'static str,
        options: Vec<(String, bool, Act)>,
        cx: &Context<Self>,
    ) -> Div {
        let mut row = h_flex().gap_1().flex_wrap();
        for (i, (label, on, act)) in options.into_iter().enumerate() {
            row = row.child(
                Button::new((id, i))
                    .small()
                    .ghost()
                    .h(px(28.))
                    .px_2()
                    .accessibility_label(label.clone())
                    .when(on, |b| b.bg(rgb(palette().hover)))
                    .child(text(
                        label,
                        12.5,
                        if on { palette().text } else { palette().sub },
                    ))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(A::Guard(act), w, cx))),
            );
        }
        row
    }
    /// 按当前邮件和策略判断可访问程度。
    pub(super) fn content_decision(&self, m: &Mail, item: &Item) -> Decision {
        let Some(book) = &self.content_book else {
            return Decision::Locked;
        };
        decide(
            &book.rules,
            m,
            item,
            self.assistant
                .enterprise_protection()
                .is_some_and(|p| p.blocks_content(item.kind)),
        )
    }
    /// 收集符合当前条件的内容条目。
    pub(super) fn content_rows(&self, owner: Option<&str>) -> Rows {
        self.mails
            .iter()
            .enumerate()
            .filter(|(_, m)| owner.is_none_or(|a| a == m.owner))
            .filter_map(|(i, m)| {
                let items = inventory(m);
                (!items.is_empty()).then_some((i, items))
            })
            .collect()
    }

    /// 构造有效访问状态的筛选入口。
    fn state_filter(&self, p: &Guard, cx: &Context<Self>) -> impl IntoElement + use<> {
        let states = [
            None,
            Some(Decision::Ask),
            Some(Decision::Allow),
            Some(Decision::Block),
            Some(Decision::Locked),
        ];
        let selected = p.state;
        let view = cx.weak_entity();
        Button::new("content-state")
            .small()
            .outline()
            .h(px(ACTION_HEIGHT))
            .accessibility_label("筛选内容授权状态")
            .child(selected.map_or("全部状态", Decision::label))
            .child(icon(G::ChevronDown, 14.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(145.)).check_side(Side::Right);
                for state in states {
                    let weak = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(state.map_or("全部状态", Decision::label))
                            .checked(selected == state)
                            .on_click(move |_, w, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.act(A::Guard(Act::State(state)), w, cx)
                                });
                            }),
                    );
                }
                menu
            })
    }

    /// 列出按来源分组的资源与操作。
    pub(super) fn content_list(&self, p: &Guard, mut rows: Rows, cx: &Context<Self>) -> Div {
        let q = p.query.read(cx).value().trim().to_lowercase();
        let mut choices = vec![("全部".into(), p.kind.is_none(), Act::Kind(None))];
        for k in Kind::ALL {
            choices.push((k.label().into(), p.kind == Some(k), Act::Kind(Some(k))));
        }
        rows.retain(|(idx, items)| {
            let m = &self.mails[*idx];
            let matched = q.is_empty()
                || [m.title(), &m.from, m.sender()]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
                || m.files.iter().any(|f| f.name.to_lowercase().contains(&q))
                || m.security.as_ref().is_some_and(|f| f.reason().contains(&q));
            items.iter().any(|i| {
                p.kind.is_none_or(|k| k == i.kind)
                    && p.state.is_none_or(|s| s == self.content_decision(m, i))
                    && (matched || i.host.contains(&q) || i.kind.label().contains(&q))
            })
        });
        rows.sort_by_key(|(i, _)| std::cmp::Reverse(self.mails[*i].time));
        if let Some(preview) = &self.content_preview
            && let Some(index) = rows
                .iter()
                .position(|(i, _)| preview.matches(&self.mails[*i]))
            && (preview.opened_from_risk || index >= p.limit)
        {
            let entry = rows.remove(index);
            rows.insert(0, entry);
        }
        let mut page = v_flex()
            .gap_3()
            .child(self.guard_choices("content-types", choices, cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(control(&p.query)))
                    .child(self.state_filter(p, cx))
                    .child(text(format!("{} 封", rows.len()), 12., palette().dim)),
            );
        if rows.is_empty() {
            return page.child(surface().py_6().items_center().child(text(
                "当前范围没有匹配的受限内容",
                13.,
                palette().sub,
            )));
        }
        let mut list = surface().px_3();
        for (pos, (idx, items)) in rows.iter().take(p.limit).enumerate() {
            let i = *idx;
            let m = &self.mails[i];
            let address = self.profiles.owner(m).map_or("", Account::address);
            let open = self.content_preview.as_ref().is_some_and(|v| v.matches(m));
            let mut tags = h_flex().gap_2().flex_wrap();
            for k in Kind::ALL {
                let n: usize = items.iter().filter(|r| r.kind == k).map(|r| r.count).sum();
                if n == 0 {
                    continue;
                }
                let name = if n > 1 {
                    format!("{} × {n}", k.label())
                } else {
                    k.label().to_string()
                };
                tags = tags.child(
                    text(
                        name,
                        11.5,
                        if k == Kind::Image {
                            palette().info
                        } else {
                            palette().warning
                        },
                    )
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(rgb(palette().hover)),
                );
            }
            let mut states = Vec::new();
            for item in items {
                let s = self.content_decision(m, item).label();
                if !states.contains(&s) {
                    states.push(s)
                }
            }
            let row = v_flex()
                .gap_1()
                .py_3()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            text(m.filtered(m.title()).into_owned(), 14., palette().text)
                                .font_weight(FontWeight::MEDIUM)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(text(date(m.time, true), 11.5, palette().dim)),
                )
                .child(text(format!("{}  →  {address}", m.from), 12., palette().sub).truncate())
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(tags)
                        .child(text(states.join(" · "), 12., palette().sub))
                        .child(spacer())
                        .child(self.button(
                            ("content-mail", i),
                            G::Mail,
                            "原信",
                            A::Guard(Act::View(i)),
                            cx,
                        ))
                        .child(self.expand_button(i, open, cx)),
                )
                .when(open, |el| el.child(self.content_details(m, items, cx)));
            list = list.when(pos > 0, |e| e.child(line())).child(row);
        }
        page = page.child(list);
        page.when(rows.len() > p.limit, |e| {
            e.child(self.button(
                "content-more",
                G::ChevronDown,
                "加载更多",
                A::Guard(Act::More),
                cx,
            ))
        })
        .child(text(
            "按邮件汇总。授权只适用于所选内容，不会恢复误报或更改黑白名单。",
            12.,
            palette().dim,
        ))
    }
    /// 显示规则所属邮箱。
    fn owner_label(&self, owner: Option<&str>) -> String {
        owner.map_or_else(
            || "全部邮箱".into(),
            |o| {
                self.profiles
                    .accounts
                    .iter()
                    .find(|a| a.key() == o)
                    .map_or_else(
                        || o.split('|').next().unwrap_or("").to_string(),
                        |a| a.address().into(),
                    )
            },
        )
    }
    /// 描述规则允许作用的对象。
    pub(super) fn scope_label(&self, r: &Rule) -> String {
        let who = match &r.scope {
            Scope::Domain => "域名".into(),
            Scope::Sender(s) => format!("发件人 {s}"),
            Scope::Message(id) => self
                .mails
                .iter()
                .find(|m| Some(&m.owner) == r.owner.as_ref() && &m.id == id)
                .map_or_else(
                    || "单封邮件".into(),
                    |m| format!("单封 · {}", m.filtered(m.title())),
                ),
        };
        format!(
            "{} · {who}{} · {}",
            r.kind.label(),
            if r.host.is_empty() {
                String::new()
            } else {
                format!(" · {}", r.host)
            },
            self.owner_label(r.owner.as_deref())
        )
    }
    /// 管理已经保存的访问授权。
    pub(super) fn content_rules(&self, p: &Guard, cx: &Context<Self>) -> Div {
        let mut page=v_flex().gap_3().child(hint_box("阅读邮件时自动加载已允许的普通图片，可能暴露 IP 和阅读时间。疑似追踪需另行确认。发件人规则仅匹配完整地址，指定域名不含子域名。阻止优先，暂停后沿用其他匹配规则。"))
            .child(control(&p.query));
        let Some(book) = &self.content_book else {
            return page;
        };
        let q = p.query.read(cx).value().trim().to_lowercase();
        let mut list = surface().px_3();
        let mut n = 0;
        for (idx, r) in book.rules.iter().enumerate() {
            let label = self.scope_label(r);
            if !label.to_lowercase().contains(&q) {
                continue;
            }
            n += 1;
            if n > p.limit {
                continue;
            }
            let (status, color) = if r.paused {
                ("已暂停", palette().dim)
            } else if r.block {
                ("阻止", palette().warning)
            } else {
                ("允许", palette().success)
            };
            let mut buttons = h_flex().gap_1().flex_wrap().justify_end();
            for (op, name) in [
                (0, if r.paused { "启用" } else { "暂停" }),
                (
                    1,
                    if r.block {
                        "改为允许"
                    } else {
                        "改为阻止"
                    },
                ),
                (2, "撤销"),
            ] {
                let mut next = r.clone();
                match op {
                    0 => next.paused = !r.paused,
                    1 => {
                        next.block = !r.block;
                        next.paused = false
                    }
                    _ => {}
                }
                if !next.valid() {
                    continue;
                }
                let old = r.clone();
                buttons = buttons.child(
                    Button::new(("rule-action", idx * 3 + op))
                        .small()
                        .ghost()
                        .h(px(28.))
                        .child(name)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_content_rule(
                                Some(old.clone()),
                                (op != 2).then(|| next.clone()),
                                cx,
                            )
                        })),
                );
            }
            list = list.when(n > 1, |e| e.child(line())).child(
                v_flex()
                    .gap_1()
                    .py_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(text(status, 12., color))
                            .child(text(label, 13., palette().text).flex_1().min_w_0()),
                    )
                    .child(buttons),
            );
        }
        page = page.child(list.when(n == 0, |e| {
            e.child(text("暂无匹配的内容授权", 13., palette().sub).py_4())
        }));
        page.when(n > p.limit, |e| {
            e.child(self.button(
                "more-grants",
                G::ChevronDown,
                "加载更多",
                A::Guard(Act::More),
                cx,
            ))
        })
    }
    /// 展示受控内容的处理历史。
    pub(super) fn content_history(
        &self,
        p: &Guard,
        owner: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let Some(book) = &self.content_book else {
            return div();
        };
        let q = p.query.read(cx).value().trim().to_lowercase();
        let mut list = surface().px_3();
        let mut n = 0;
        for ev in &book.events {
            if let Some(o) = ev.owner.as_deref()
                && (owner.is_some_and(|key| key != o)
                    || !self
                        .profiles
                        .accounts
                        .iter()
                        .any(|a| a.key() == o && self.profiles.includes(a)))
            {
                continue;
            }
            let mail = ev.mail_id.as_ref().and_then(|id| {
                self.mails
                    .iter()
                    .find(|m| &m.id == id && Some(&m.owner) == ev.owner.as_ref())
            });
            let label = format!(
                "{} · {} · {}",
                ev.kind.label(),
                ev.action,
                self.owner_label(ev.owner.as_deref())
            );
            if !q.is_empty()
                && !label.to_lowercase().contains(&q)
                && !mail.is_some_and(|m| m.contains(&q))
            {
                continue;
            }
            n += 1;
            if n > p.limit {
                continue;
            }
            list = list.when(n > 1, |e| e.child(line())).child(
                v_flex()
                    .gap_1()
                    .py_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(text(label, 13., palette().text).flex_1().min_w_0())
                            .child(text(date(ev.at, true), 12., palette().dim)),
                    )
                    .when_some(mail, |e, m| {
                        e.child(
                            text(m.filtered(m.title()).into_owned(), 12., palette().sub).truncate(),
                        )
                    }),
            );
        }
        v_flex()
            .gap_3()
            .child(control(&p.query))
            .child(list.when(n == 0, |e| {
                e.child(text("暂无匹配的内容操作", 13., palette().sub).py_4())
            }))
            .when(n > p.limit, |e| {
                e.child(self.button(
                    "more-events",
                    G::ChevronDown,
                    "加载更多",
                    A::Guard(Act::More),
                    cx,
                ))
            })
            .child(text(
                "本机保留最近 500 条内容操作。授权记录不保存链接参数、图片或二维码原文。",
                12.,
                palette().dim,
            ))
    }
}
