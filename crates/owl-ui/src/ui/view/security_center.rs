//! 组织风险邮件、受控资源和发件人规则的审阅页面。
//! @author Andersen
use super::*;
use crate::ui::guard::MailKey;
use crate::ui::guard::{Guard, GuardAction as Act, Tab};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use owl_app::safety::content::{Kind, inventory};
use owl_app::{
    ai::RuleId,
    safety::{RiskReview, SenderRule, Stage},
};
/// 将审阅命令绑定到交互控件。
fn action(a: Act) -> A {
    A::Guard(a)
}
/// 统一安全中心的内容分组样式。
fn card(title: &'static str, value: usize, c: u32) -> Div {
    surface()
        .flex_1()
        .min_w_0()
        .px_3()
        .py_2()
        .gap_1()
        .child(
            h_flex()
                .gap_2()
                .child(div().size(px(6.)).rounded_full().bg(rgb(c)))
                .child(text(title, 12., palette().sub)),
        )
        .child(text(value.to_string(), 22., c).font_weight(FontWeight::SEMIBOLD))
}
impl Owl {
    /// 提供仅确认提醒的操作。
    pub(super) fn acknowledge_button(
        &self,
        id: impl Into<ElementId>,
        mail: &Mail,
        cx: &Context<Self>,
    ) -> Button {
        let (owner, key) = (mail.owner.clone(), mail.id.clone());
        let (label, tip, glyph, change) = if mail.needs_security_review() {
            (
                "我知道了",
                "仅收起本封提醒，继续拦截风险，不更改已读状态或名单",
                G::Check,
                RiskReview::Acknowledge,
            )
        } else {
            (
                "重新提醒",
                "将本封邮件移回待复核列表",
                G::RotateCcw,
                RiskReview::Reopen,
            )
        };
        Button::new(id)
            .small()
            .outline()
            .h(px(ACTION_HEIGHT))
            .px_2()
            .accessibility_label(label)
            .tooltip(tip)
            .child(icon(glyph, 15.))
            .child(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, _, cx| this.save_review(&owner, &key, change, cx)))
    }

    /// 处理当前选择范围的批量确认。
    fn batch_bar(&self, p: &Guard, scope: Vec<MailKey>, cx: &Context<Self>) -> Div {
        let count = scope.iter().filter(|key| p.selected.contains(*key)).count();
        let total = scope.len();
        let all = count == total;
        let (glyph, label) = if p.tab == Tab::Risk {
            (G::Check, "标为已知晓")
        } else {
            (G::RotateCcw, "重新提醒")
        };
        let scope = std::rc::Rc::new(scope);
        let check = scope.clone();
        let clear = scope.clone();
        h_flex()
            .gap_2()
            .flex_wrap()
            .py_2()
            .min_h(px(44.))
            .child(
                Checkbox::new("guard-all")
                    .checked(all)
                    .disabled(self.busy)
                    .label("全选")
                    .tooltip("选择当前邮箱和搜索条件下的全部结果，包含尚未展开的邮件")
                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                        this.select_risks(&check, *on, cx)
                    })),
            )
            .child(text(
                format!("已选 {count} / {total} 封"),
                12.,
                palette().sub,
            ))
            .child(spacer())
            .when(count > 0, |e| {
                e.child(
                    Button::new("guard-clear")
                        .small()
                        .ghost()
                        .h(px(ACTION_HEIGHT))
                        .child("取消选择")
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_risks(&clear, false, cx)),
                        ),
                )
            })
            .child(
                Button::new("guard-batch")
                    .small()
                    .primary()
                    .h(px(ACTION_HEIGHT))
                    .child(icon(glyph, 15.))
                    .child(label)
                    .accessibility_label(label)
                    .disabled(count == 0 || self.busy)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.save_selected_risks(&scope, cx)),
                    ),
            )
    }

    /// 设置安全记录的搜索与过滤条件。
    fn guard_filter(&self, p: &Guard, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let selected = p.filter;
        let options = std::iter::once((None, "当前邮箱视图".to_owned()))
            .chain(
                self.profiles
                    .accounts
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| self.profiles.includes(a))
                    .map(|(i, a)| (Some(i), a.address().to_string())),
            )
            .collect::<Vec<_>>();
        let name = options
            .iter()
            .find(|(i, _)| *i == selected)
            .unwrap_or(&options[0])
            .1
            .clone();
        Button::new("guard-owner")
            .small()
            .outline()
            .h(px(30.))
            .accessibility_label("筛选安全中心邮箱")
            .child(text(name, 12., palette().text).max_w(px(150.)).truncate())
            .child(icon(G::ChevronDown, 14.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(180.)).check_side(Side::Right);
                for (i, label) in options.clone() {
                    let handle = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(i == selected).on_click(
                        move |_, w, cx| {
                            let _ = handle
                                .update(cx, |this, cx| this.act(action(Act::Filter(i)), w, cx));
                        },
                    ));
                }
                menu
            })
    }
    /// 组合邮件风险、受控内容和审阅历史。
    pub(super) fn security_center(&self, p: &Guard, cx: &Context<Self>) -> Div {
        let owner = p
            .filter
            .and_then(|i| self.profiles.accounts.get(i))
            .map(Account::key);
        let mut mails = self
            .mails
            .iter()
            .enumerate()
            .filter(|(_, m)| owner.as_ref().is_none_or(|s| s == &m.owner))
            .filter_map(|(i, m)| Some((i, m, m.security.as_ref()?)))
            .collect::<Vec<_>>();
        mails.sort_by_key(|(_, m, _)| std::cmp::Reverse(m.time));
        let risk = mails.iter().filter(|(_, _, s)| s.needs_review()).count();
        let restored = mails.iter().filter(|(_, _, s)| s.released).count();
        let contents = self.content_rows(owner.as_deref());
        let acknowledged = mails
            .iter()
            .filter(|(_, _, s)| s.blocked() && s.acknowledged_at.is_some())
            .count();
        let mut tabs = section_tabs();
        for (i, (tab, name)) in [
            (Tab::Risk, "风险邮件"),
            (Tab::Content, "受限内容"),
            (Tab::History, "拦截记录"),
            (Tab::Lists, "信任管理"),
            (Tab::Stats, "安全统计"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                Button::new(("guard-tab", i))
                    .small()
                    .ghost()
                    .h(px(30.))
                    .px_3()
                    .accessibility_label(name)
                    .when(p.tab == tab || (p.tab.risk() && tab == Tab::Risk), |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .child(name)
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(action(Act::Tab(tab)), w, cx)),
                    ),
            );
        }
        let cfg = &self.ai.settings;
        let mut page = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(heading("安全中心"))
                    .child(spacer())
                    .when(p.tab != Tab::Lists, |r| r.child(self.guard_filter(p, cx)))
                    .child(
                        self.button(
                            "guard-auto",
                            G::Settings,
                            "防护设置",
                            A::Ai(Op::Protection),
                            cx,
                        )
                        .outline(),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_stretch()
                    .child(card("已检测邮件", mails.len(), palette().text))
                    .child(card(
                        "待复核",
                        risk,
                        if risk > 0 {
                            palette().warning
                        } else {
                            palette().text
                        },
                    ))
                    .child(card("含受限内容", contents.len(), palette().info))
                    .child(card("已恢复", restored, palette().success)),
            )
            .child(tabs);
        if !p.message.is_empty() && !p.tab.risk() {
            page = page.child(hint_box(p.message.clone()));
        }
        if self.content_book.is_none() {
            page = page.child(hint_box(
                "内容授权不可用，已暂停访问。请检查本地存储后重新打开安全中心。",
            ));
        }
        if p.tab.risk() {
            page = page.child(self.guard_choices(
                "risk-status",
                vec![
                    (
                        format!("待复核  {risk}"),
                        p.tab == Tab::Risk,
                        Act::Tab(Tab::Risk),
                    ),
                    (
                        format!("已知晓  {acknowledged}"),
                        p.tab == Tab::Acknowledged,
                        Act::Tab(Tab::Acknowledged),
                    ),
                    (
                        format!("已恢复  {restored}"),
                        p.tab == Tab::Restored,
                        Act::Tab(Tab::Restored),
                    ),
                ],
                cx,
            ));
        }
        if p.tab == Tab::Content {
            return page.child(self.content_list(p, contents, cx));
        }
        if p.tab == Tab::History {
            page = page.child(self.guard_choices(
                "guard-history",
                vec![
                    ("风险拦截".into(), !p.events, Act::Events(false)),
                    ("内容操作".into(), p.events, Act::Events(true)),
                ],
                cx,
            ));
            if p.events {
                return page.child(self.content_history(p, owner.as_deref(), cx));
            }
        }
        if p.tab == Tab::Lists {
            page = page.child(self.guard_choices(
                "guard-trust",
                vec![
                    ("黑白名单".into(), !p.grants, Act::Grants(false)),
                    ("内容授权".into(), p.grants, Act::Grants(true)),
                ],
                cx,
            ));
            return page.child(if p.grants {
                self.content_rules(p, cx)
            } else {
                self.sender_lists(p, cx)
            });
        }
        if p.tab == Tab::Stats {
            let mut panel =
                surface()
                    .p_4()
                    .gap_3()
                    .child(text("防护覆盖 · 按邮件计数", 14., palette().text));
            for (label, n) in [
                (
                    "已知晓 · 仍拦截",
                    mails
                        .iter()
                        .filter(|(_, _, s)| s.blocked() && s.acknowledged_at.is_some())
                        .count(),
                ),
                ("本机规则", mails.iter().filter(|(_, _, s)| s.local).count()),
                (
                    "图片检测",
                    mails.iter().filter(|(_, _, s)| s.images).count(),
                ),
                ("发现二维码", mails.iter().filter(|(_, _, s)| s.qr).count()),
                (
                    "AI 增强防护",
                    mails
                        .iter()
                        .filter(|(_, _, s)| s.ai_score.is_some())
                        .count(),
                ),
                (
                    "白名单匹配",
                    mails.iter().filter(|(_, _, s)| s.trusted).count(),
                ),
            ] {
                panel = panel.child(
                    h_flex()
                        .gap_3()
                        .child(text(label, 13., palette().sub).w(px(108.)))
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.))
                                .rounded_full()
                                .bg(rgb(palette().hover))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(palette().info))
                                        .w(relative(n as f32 / mails.len().max(1) as f32)),
                                ),
                        )
                        .child(
                            text(format!("{n} 封"), 12., palette().text)
                                .w(px(60.))
                                .text_right(),
                        ),
                );
            }
            panel = panel
                .child(line())
                .child(text("受限内容 · 按邮件计数", 14., palette().text));
            for k in Kind::ALL {
                let count = contents
                    .iter()
                    .filter(|(_, items)| items.iter().any(|i| i.kind == k))
                    .count();
                let allowed = contents
                    .iter()
                    .filter(|(idx, items)| {
                        items.iter().any(|i| {
                            i.kind == k
                                && self.content_decision(&self.mails[*idx], i)
                                    == owl_app::safety::content::Decision::Allow
                        })
                    })
                    .count();
                panel = panel.child(
                    h_flex()
                        .gap_2()
                        .child(text(k.label(), 13., palette().sub).flex_1())
                        .child(text(
                            format!("{count} 封   ·   含已授权来源 {allowed} 封"),
                            12.,
                            palette().text,
                        )),
                );
            }
            let mut groups = std::collections::BTreeMap::new();
            for (_, _, s) in &mails {
                if s.needs_review() {
                    for r in &s.risks {
                        *groups.entry(r.label()).or_insert(0usize) += 1;
                    }
                }
            }
            panel = panel
                .child(line())
                .child(text("待复核原因", 14., palette().text))
                .when(groups.is_empty(), |q| {
                    q.child(text("当前范围没有待复核风险", 13., palette().dim))
                });
            for (name, n) in groups {
                panel = panel.child(
                    h_flex()
                        .gap_2()
                        .child(text(name, 13., palette().sub).flex_1())
                        .child(text(format!("{n} 封"), 13., palette().warning)),
                );
            }
            return page.child(panel).child(hint_box(
                "统计当前所选邮箱的本机缓存。一封邮件可命中多项，清除缓存会同时移除对应记录。",
            ));
        }
        if let Some((owner, id, release)) = &p.pending
            && let Some(m) = self.mails.iter().find(|m| &m.owner == owner && &m.id == id)
        {
            page=page.child(surface().p_3().gap_2().child(text(m.filtered(m.title()).into_owned(),14.,palette().text).truncate())
                .child(text(if *release{"确认误报后，原信外链将恢复显示，邮件可重新参与报告。不会信任发件人或自动重跑规则。"}else{"重新屏蔽外链，后续收件规则和报告将跳过这封邮件。"},12.,palette().sub))
                .child(h_flex().gap_2().child(spacer()).child(self.button("guard-cancel",G::X,"取消",action(Act::Cancel),cx))
                    .child(self.button("guard-ok",G::Check,if *release{"确认恢复"}else{"确认拦截"},action(Act::Confirm),cx).primary())));
        }
        let q = p.query.read(cx).value().trim().to_lowercase();
        let mut rows = Vec::new();
        for (i, m, f) in mails {
            if !q.is_empty()
                && ![m.title(), m.from.as_str(), m.sender(), &f.reason()]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
            {
                continue;
            }
            if p.tab == Tab::Risk {
                if f.needs_review() {
                    rows.push((m.time, i, None));
                }
            } else if p.tab == Tab::Restored {
                if f.released {
                    rows.push((f.history.last().map_or(m.time, |e| e.at), i, None));
                }
            } else if p.tab == Tab::Acknowledged {
                if let Some(at) = f.acknowledged_at.filter(|_| f.blocked()) {
                    rows.push((at, i, None));
                }
            } else {
                for e in &f.history {
                    if e.stopped
                        || e.stage == Stage::Release
                        || (e.stage == Stage::Local && f.remote_images)
                    {
                        rows.push((e.at, i, Some(*e)));
                    }
                }
                if (f.remote_images || !f.risks.is_empty())
                    && !f
                        .history
                        .iter()
                        .any(|e| matches!(e.stage, Stage::Local | Stage::Images | Stage::Model))
                {
                    rows.push((m.time, i, None));
                }
            }
        }
        if matches!(p.tab, Tab::History | Tab::Acknowledged | Tab::Restored) {
            rows.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
        }
        page = page.child(
            h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(control(&p.query)))
                .child(text(format!("{} 条", rows.len()), 12., palette().dim)),
        );
        if rows.is_empty() {
            page = page.child(
                surface()
                    .py_6()
                    .gap_2()
                    .items_center()
                    .child(icon(G::ShieldCheck, 26.).text_color(rgb(palette().sub)))
                    .child(text(
                        if !q.is_empty() {
                            "没有匹配的记录"
                        } else if p.tab == Tab::History {
                            "暂无拦截记录"
                        } else if p.tab == Tab::Acknowledged {
                            "暂无已知晓的邮件"
                        } else if p.tab == Tab::Restored {
                            "暂无已恢复的邮件"
                        } else {
                            "暂无待复核的邮件"
                        },
                        14.,
                        palette().text,
                    )),
            );
        } else {
            let mut list = surface().px_3();
            let selectable = matches!(p.tab, Tab::Risk | Tab::Acknowledged);
            if selectable {
                // 全选范围与实际列表共用筛选结果，分页只限制渲染。
                let scope = rows
                    .iter()
                    .map(|(_, i, _)| {
                        let mail = &self.mails[*i];
                        (mail.owner.clone(), mail.id.clone())
                    })
                    .collect();
                list = list.child(self.batch_bar(p, scope, cx)).child(line());
            }
            for (idx, (at, i, event)) in rows.iter().take(p.limit).copied().enumerate() {
                let m = &self.mails[i];
                // 移出一行后，其余邮件仍使用原有控件标识，避免继承上一行的按下和悬停状态。
                // 拦截记录可能包含同封信的多个事件，保留按事件行区分。
                let row_id = if selectable { i } else { idx };
                let f = m.security.as_ref().unwrap();
                let label = event.map_or_else(
                    || {
                        if p.tab == Tab::Risk {
                            "待复核"
                        } else if p.tab == Tab::Acknowledged {
                            "已知晓 · 仍拦截"
                        } else if p.tab == Tab::Restored {
                            "已恢复"
                        } else {
                            "历史检测"
                        }
                    },
                    |e| e.stage.label(),
                );
                let color = if p.tab == Tab::Restored {
                    palette().success
                } else if p.tab == Tab::Acknowledged {
                    palette().sub
                } else if event.map_or(f.blocked(), |e| e.stopped) {
                    palette().warning
                } else if event.is_some_and(|e| e.stage == Stage::Release) {
                    palette().success
                } else {
                    palette().info
                };
                let mut reason = if f.risks.is_empty()
                    || event.is_some_and(|e| !e.stopped && e.stage == Stage::Local)
                {
                    "已阻止加载远程图片".to_string()
                } else {
                    f.reason()
                };
                if let Some(score) = f.ai_score
                    && f.risks.iter().any(|r| {
                        matches!(
                            r,
                            owl_app::safety::Risk::Phishing
                                | owl_app::safety::Risk::Impersonation
                                | owl_app::safety::Risk::Payment
                        )
                    })
                {
                    reason.push_str(&format!(" · 置信度 {score}%"));
                }
                let address = self.profiles.owner(m).map_or("", Account::address);
                let info = v_flex()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                text(m.filtered(m.title()).into_owned(), 13.5, palette().text)
                                    .font_weight(FontWeight::MEDIUM)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(text(date(at, true), 11.5, palette().dim).flex_shrink_0()),
                    )
                    .child(text(format!("{}  →  {address}", m.from), 12., palette().dim).truncate())
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(text(label, 12., color))
                            .child(text(reason, 12., palette().sub).flex_1().min_w_0()),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .justify_end()
                            .child(self.button(
                                ("guard-view", row_id),
                                G::Mail,
                                "查看",
                                action(Act::View(i)),
                                cx,
                            ))
                            .when(p.tab == Tab::Risk, |el| {
                                el.child(
                                    self.button(
                                        ("guard-sender", row_id),
                                        G::Plus,
                                        "名单",
                                        action(Act::Prefill(i)),
                                        cx,
                                    )
                                    .tooltip("将发件地址填入黑白名单"),
                                )
                            })
                            .when(!inventory(m).is_empty(), |el| {
                                el.child(self.button(
                                    ("guard-remote", row_id),
                                    G::ShieldCheck,
                                    "受限内容",
                                    action(Act::Details(i)),
                                    cx,
                                ))
                            })
                            .when(selectable, |el| {
                                el.child(self.acknowledge_button(("guard-ack", row_id), m, cx))
                            })
                            .when(!f.risks.is_empty(), |el| {
                                el.child(self.button(
                                    ("guard-review", row_id),
                                    G::RotateCcw,
                                    if f.released {
                                        "重新拦截"
                                    } else {
                                        "恢复误报"
                                    },
                                    action(Act::Review(i)),
                                    cx,
                                ))
                            }),
                    );
                list = list.when(idx > 0, |el| el.child(line())).child(
                    h_flex()
                        .items_start()
                        .py_3()
                        .gap_3()
                        .when(selectable, |row| {
                            let key = (m.owner.clone(), m.id.clone());
                            let checked = p.selected.contains(&key);
                            row.when(checked, |r| r.bg(rgb(palette().hover))).child(
                                Checkbox::new(("guard-select", row_id))
                                    .accessibility_label(format!("选择 {}", m.filtered(m.title())))
                                    .checked(checked)
                                    .disabled(self.busy)
                                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                        this.select_risks(std::slice::from_ref(&key), *on, cx)
                                    })),
                            )
                        })
                        .when(!selectable, |r| {
                            r.child(icon(G::ShieldAlert, 16.).text_color(rgb(color)))
                        })
                        .child(info),
                );
            }
            page = page.child(list).when(rows.len() > p.limit, |el| {
                el.child(self.button(
                    "guard-more",
                    G::ChevronDown,
                    "加载更多",
                    action(Act::More),
                    cx,
                ))
            });
        }
        if !p.message.is_empty() && p.tab.risk() {
            page = page.child(hint_box(p.message.clone()));
        }
        let mut status = h_flex().flex_wrap().gap_3();
        for (r, name) in [
            (RuleId::Security, "本机"),
            (RuleId::ImageSafety, "图片"),
            (RuleId::Threat, "AI 增强"),
        ] {
            let state = if !cfg.automation.enabled.contains(&r) {
                "未开启"
            } else if !r.missing(&cfg.access).is_empty() {
                "待授权"
            } else if r.uses_model() && cfg.current().is_none() {
                "缺少密钥"
            } else {
                "已开启"
            };
            status = status.child(text(format!("{name} · {state}"), 12., palette().dim));
        }
        page.child(status).child(text(
            "本机缓存范围 · 实际执行取决于每条规则的邮箱范围与权限。可在邮件自动化中处理已有收件。",
            12.,
            palette().dim,
        ))
    }
    /// 管理发件人信任和阻止条目。
    fn sender_lists(&self, p: &Guard, cx: &Context<Self>) -> Div {
        let mut panel=v_flex().gap_3()
            .child(hint_box("名单对开启「邮件安全检测」的所有邮箱生效。按完整地址或域名精确匹配，不含子域名。黑名单优先。白名单只跳过垃圾邮件分类，仍检查链接、图片和诈骗风险。"))
            .child(h_flex().flex_wrap().gap_2().child(div().flex_1().min_w(px(168.)).child(control(&p.input)))
                .child(self.button("guard-deny",G::ShieldAlert,"加入黑名单",action(Act::Add(SenderRule::Block)),cx).primary().disabled(self.busy||p.rules.is_none()))
                .child(self.button("guard-trust",G::ShieldCheck,"加入白名单",action(Act::Add(SenderRule::Trust)),cx).outline().disabled(self.busy||p.rules.is_none())));
        if let Some(rules) = &p.rules {
            for (rule, title, color) in [
                (SenderRule::Block, "黑名单", palette().warning),
                (SenderRule::Trust, "白名单", palette().success),
            ] {
                let mut list = surface().px_3().child(text(title, 13., color).py_3());
                let mut n = 0;
                for (i, (name, &entry)) in rules.0.iter().enumerate() {
                    if entry != rule {
                        continue;
                    }
                    n += 1;
                    list = list.child(line()).child(
                        h_flex()
                            .gap_3()
                            .py_2()
                            .child(text(
                                if name.starts_with('@') {
                                    "域名"
                                } else {
                                    "邮箱"
                                },
                                12.,
                                palette().dim,
                            ))
                            .child(text(name.clone(), 13., palette().text).flex_1().truncate())
                            .child(self.button(
                                ("guard-remove", i),
                                G::X,
                                "移除",
                                action(Act::Remove(i)),
                                cx,
                            )),
                    );
                }
                panel = panel.child(list.when(n == 0, |e| {
                    e.child(text("尚未添加地址或域名", 12., palette().dim).pb_3())
                }));
            }
        }
        panel
    }
}
