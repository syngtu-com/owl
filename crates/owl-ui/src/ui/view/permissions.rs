//! 设置一级页。操作方案从不增加模型可访问的数据。
//! @author Andersen
use super::*;
use crate::ai::{Capability, Decision, Preset, Resource};
use crate::ui::{
    assistant::{AccessScope, Form},
    permissions::{ChatReview, Panel},
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

/// 生成与当前授权操作关联的命令入口。
fn action(op: Op) -> A {
    A::Ai(op)
}
/// 用紧凑标记显示当前判定。
fn chip(d: Decision) -> Div {
    div()
        .size(px(7.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(match d {
            Decision::Allow => palette().success,
            Decision::Ask => palette().star,
            Decision::Deny => palette().dim,
        }))
}
impl Owl {
    /// 选择全局、邮箱或调用来源。
    fn scope_bar(&self, f: &Form, cx: &Context<Self>) -> Div {
        use AccessScope::*;
        let mut options = vec![(Global, "全局权限".to_owned())];
        for (i, a) in self.profiles.accounts.iter().enumerate().rev() {
            options.push((Mailbox(i), a.address().to_string()));
        }
        options.extend(
            crate::ai::Source::ALL.map(|src| (Origin(src), format!("来源 · {}", src.label()))),
        );
        let scope = f.scope;
        let title = options
            .iter()
            .find(|(s, _)| *s == scope)
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let view = cx.weak_entity();
        let count = f.limits(&self.profiles).map_or(0, |l| l.len());
        h_flex()
            .gap_2()
            .flex_wrap()
            .child(text("设置范围", 12., palette().sub))
            .child(
                Button::new("access-scope")
                    .outline()
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .disabled(self.busy)
                    .accessibility_label("选择权限范围")
                    .child(text(title, 13., palette().text).truncate().max_w(px(240.)))
                    .child(icon(G::ChevronDown, 14.))
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.min_w(px(228.)).check_side(Side::Right);
                        for (s, label) in options.clone() {
                            let handle = view.clone();
                            menu =
                                menu.item(PopupMenuItem::new(label).checked(s == scope).on_click(
                                    move |_, w, cx| {
                                        let _ = handle.update(cx, |this, cx| {
                                            this.act(action(Op::ScopeAccess(s)), w, cx)
                                        });
                                    },
                                ));
                        }
                        menu
                    }),
            )
            .child(spacer())
            .child(text(
                if scope == Global {
                    format!("{} 个邮箱单独设置", f.access.mailboxes.len())
                } else if count == 0 {
                    "全部继承全局".into()
                } else {
                    format!("{count} 项单独设置")
                },
                12.,
                palette().dim,
            ))
            .when(count > 0, |e| {
                e.child(
                    self.button(
                        "inherit-all",
                        G::RotateCcw,
                        "全部继承",
                        action(Op::Inherit(None)),
                        cx,
                    )
                    .disabled(self.busy),
                )
            })
    }
    /// 显示单个操作的有效授权和限制。
    fn permission_row(&self, f: &Form, c: Capability, cx: &Context<Self>) -> Div {
        let d = f.level(&self.profiles, c);
        let scoped = f.scope != AccessScope::Global;
        let base = f.access.decision(c);
        let custom = f.limits(&self.profiles).and_then(|l| l.get(&c).copied());
        let handle = cx.weak_entity();
        let label = h_flex()
            .gap_2()
            .child(chip(d))
            .child(text(d.label(), 12.5, palette().sub));
        h_flex()
            .gap_4()
            .py_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(text(c.label(), 13.5, palette().text).font_weight(FontWeight::MEDIUM))
                    .child(text(c.detail(), 12., palette().dim)),
            )
            .when(scoped && c.fixed().is_none(), |e| {
                e.child(text(
                    match custom {
                        None => "继承全局".into(),
                        Some(value) if value > base => format!("{} · 全局限制", value.label()),
                        Some(_) => "单独设置".into(),
                    },
                    12.,
                    palette().dim,
                ))
            })
            .child(if c.fixed().is_some() {
                h_flex()
                    .w(px(118.))
                    .flex_shrink_0()
                    .px_3()
                    .child(label)
                    .child(spacer())
                    .child(icon(G::ShieldCheck, 14.).text_color(rgb(palette().dim)))
            } else {
                div().w(px(118.)).flex_shrink_0().child(
                    Button::new(("policy-value", c as usize))
                        .small()
                        .outline()
                        .h(px(ACTION_HEIGHT))
                        .w_full()
                        .px_3()
                        .accessibility_label(format!("{} · {}", c.label(), d.label()))
                        .disabled(self.busy)
                        .child(label)
                        .child(spacer())
                        .child(icon(G::ChevronDown, 14.))
                        .dropdown_menu(move |mut menu, _, _| {
                            menu = menu.min_w(px(148.)).check_side(Side::Right);
                            if scoped {
                                let view = handle.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!("继承全局 · {}", base.label()))
                                        .checked(custom.is_none())
                                        .on_click(move |_, w, cx| {
                                            let _ = view.update(cx, |this, cx| {
                                                this.act(action(Op::Inherit(Some(c))), w, cx)
                                            });
                                        }),
                                );
                            }
                            for mode in [Decision::Allow, Decision::Ask, Decision::Deny] {
                                if scoped && mode == Decision::Allow {
                                    continue;
                                }
                                let view = handle.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(mode.label())
                                        .checked(if scoped {
                                            custom == Some(mode)
                                        } else {
                                            mode == d
                                        })
                                        .on_click(move |_, w, cx| {
                                            let _ = view.update(cx, |this, cx| {
                                                this.act(action(Op::SetAccess(c, mode)), w, cx)
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                )
            })
    }
    /// 按资源组织可以展开的控制项。
    fn resource_group(&self, f: &Form, r: Resource, cx: &Context<Self>) -> Div {
        let (title, g) = match r {
            Resource::Provider => ("服务商联动", G::RefreshCw),
            Resource::Mail => ("邮件管理", G::Mail),
            Resource::Attachment => ("附件管理", G::Paperclip),
            Resource::Todo => ("待办事项", G::ListTodo),
            Resource::Model => ("提供给模型的数据", G::Sparkles),
        };
        let caps = Capability::group(r);
        let open = f.expanded.contains(&r) || r == Resource::Model;
        let count = |d| {
            caps.iter()
                .filter(|&&c| c.fixed().is_none() && f.level(&self.profiles, c) == d)
                .count()
        };
        let head = h_flex()
            .w_full()
            .gap_2()
            .child(icon(g, 17.))
            .child(text(title, 14., palette().text).font_weight(FontWeight::SEMIBOLD))
            .child(spacer())
            .child(text(
                format!(
                    "允许 {}  ·  询问 {}",
                    count(Decision::Allow),
                    count(Decision::Ask)
                ),
                12.,
                palette().dim,
            ))
            .when(r != Resource::Model, |e| {
                e.child(icon(if open { G::ChevronUp } else { G::ChevronDown }, 15.))
            });
        let mut group = surface().overflow_hidden().flex_shrink_0();
        group = if r == Resource::Model {
            group.child(head.px_4().h(px(48.)))
        } else {
            group.child(
                Button::new(("policy-resource", r as usize))
                    .ghost()
                    .w_full()
                    .px_4()
                    .rounded(px(10.))
                    .h(px(48.))
                    .accessibility_label(title)
                    .child(head)
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(action(Op::Group(r)), w, cx)),
                    ),
            )
        };
        if open {
            for &cap in caps {
                group = group.child(
                    v_flex()
                        .px_4()
                        .child(line())
                        .child(self.permission_row(f, cap, cx)),
                );
            }
        }
        group
    }
    /// 组合权限模板和独立操作设置。
    fn operation_settings(&self, f: &Form, cx: &Context<Self>) -> Div {
        let current = f.access.preset();
        let mut presets = h_flex().gap_1().flex_wrap();
        for preset in Preset::ALL {
            presets = presets.child(
                Button::new(("access-preset", preset as usize))
                    .small()
                    .ghost()
                    .h(px(ACTION_HEIGHT))
                    .label(preset.label())
                    .when(current == Some(preset), |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(action(Op::Preset(preset)), w, cx)
                    })),
            );
        }
        let hint = match current {
            Some(Preset::Off) => "所有可选权限均已关闭。手动收发、管理邮件不受影响。",
            Some(Preset::View) => {
                "仅允许读取邮件。请在「数据访问」中单独选择可以提供给模型的内容。"
            }
            Some(Preset::Assist) => "允许读取和起草，整理邮件、处理附件和创建提醒前会询问你。",
            Some(Preset::Auto) => "自动执行已开放的本机操作。发送仍需核对，数据访问需单独授权。",
            None => "已自定义操作权限。切换方案会替换下方选项，「全部关闭」也会撤销模型数据访问。",
        };
        let mut page = v_flex().gap_3().when(f.scope == AccessScope::Global, |e| {
            e.child(
                surface()
                    .p_4()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                text("权限方案", 14., palette().text)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(spacer())
                            .child(presets)
                            .when(current.is_none(), |e| {
                                e.child(
                                    text("自定义", 12., palette().sub)
                                        .px_2()
                                        .py_1()
                                        .bg(rgb(palette().active))
                                        .rounded_md(),
                                )
                            }),
                    )
                    .child(text(hint, 12., palette().dim)),
            )
        });
        for r in [
            Resource::Provider,
            Resource::Mail,
            Resource::Attachment,
            Resource::Todo,
        ] {
            page = page.child(self.resource_group(f, r, cx))
        }
        page.child(hint_box("服务商联动仅影响自动化，还需要开启对应邮箱的操作联动。手动操作的确认方式在邮箱管理中设置。"))
    }
    /// 提供关联审批详情的入口。
    pub(super) fn approval_link(&self, disabled: bool, cx: &Context<Self>) -> Div {
        let n = self.ai.pending.len();
        h_flex().gap_2().flex_wrap().when(n > 0, |e| {
            e.child(
                self.button(
                    "pending-approvals",
                    G::ShieldCheck,
                    "待审批",
                    action(Op::AuditPage),
                    cx,
                )
                .disabled(disabled || self.busy || self.editor.is_some()),
            )
            .child(text(format!("{n} 项等待决定"), 12., palette().star))
        })
    }
    /// 展示待用户答复的操作集合。
    fn approvals(&self, disabled: bool, cx: &Context<Self>) -> Div {
        let disabled = disabled || self.ai.resolving || self.busy;
        let selected = self.ai.checked.len();
        let first = self
            .ai
            .pending
            .iter()
            .find(|p| self.ai.checked.contains(&p.id));
        let mut cards = v_flex().gap_2().flex_shrink_0().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(text(
                    if selected == 0 {
                        "可勾选同一邮箱的同类请求，批量处理。待审批任务保留 7 天。".to_string()
                    } else {
                        format!("已选 {selected} 项")
                    },
                    12.,
                    palette().sub,
                ))
                .when(selected > 0, |e| {
                    e.child(spacer())
                        .child(
                            self.button(
                                "reject-selected",
                                G::X,
                                "拒绝所选",
                                action(Op::AnswerSelected(false)),
                                cx,
                            )
                            .disabled(disabled),
                        )
                        .child(
                            self.button(
                                "approve-selected",
                                G::Check,
                                "仅本次允许所选",
                                action(Op::AnswerSelected(true)),
                                cx,
                            )
                            .primary()
                            .disabled(disabled),
                        )
                }),
        );
        for (i, p) in self.ai.pending.iter().enumerate() {
            let r = p;
            let id = p.id;
            let same = first.is_none_or(|a| {
                a.owner == p.owner
                    && a.remote.as_ref().map(|r| (r.op, r.automatic))
                        == p.remote.as_ref().map(|r| (r.op, r.automatic))
                    && a.rule == p.rule
                    && a.uses_model == p.uses_model
                    && a.requested == p.requested
                    && a.origin() == p.origin()
            });
            let account = self
                .profiles
                .accounts
                .iter()
                .find(|a| a.key() == r.owner)
                .map(Account::address)
                .unwrap_or_default();
            let provider = self
                .ai
                .settings
                .current()
                .filter(|_| r.uses_model)
                .map(|c| format!("{} · {}", c.provider, c.model))
                .unwrap_or_else(|| "仅本机".into());
            cards =
                cards.child(
                    surface()
                        .p_3()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    gpui_kit::component::checkbox::Checkbox::new((
                                        "select-approval",
                                        i,
                                    ))
                                    .accessibility_label(format!("选择 {}", r.target))
                                    .checked(self.ai.checked.contains(&id))
                                    .disabled(disabled || !same)
                                    .on_change(cx.listener(move |this, _, w, cx| {
                                        this.act(action(Op::CheckStep(id)), w, cx)
                                    })),
                                )
                                .child(text(
                                    format!("待审批 · {}", r.label()),
                                    13.5,
                                    palette().star,
                                ))
                                .child(spacer())
                                .child(text(
                                    r.remote.as_ref().map_or_else(
                                        || r.origin().label(),
                                        |v| {
                                            if v.automatic {
                                                "自动联动"
                                            } else {
                                                "手动联动"
                                            }
                                        },
                                    ),
                                    12.,
                                    palette().dim,
                                )),
                        )
                        .child(text(
                            format!("{account} · {}", r.target),
                            13.,
                            palette().text,
                        ))
                        .child(text(format!("运行编号 {}", r.run), 11.5, palette().dim))
                        .child(text(
                            if let Some(remote) = &r.remote {
                                let host = self
                                    .profiles
                                    .accounts
                                    .iter()
                                    .find(|a| a.key() == r.owner)
                                    .map(|a| a.imap.as_str())
                                    .unwrap_or("未知服务商");
                                format!(
                                    "本机已完成 · {host} · {} 1 封 · {}",
                                    remote.op.label(),
                                    remote.op.impact()
                                )
                            } else {
                                format!("{} · 本次请求{}", provider, r.requested)
                            },
                            12.,
                            palette().sub,
                        ))
                        .child(
                            h_flex()
                                .gap_2()
                                .justify_end()
                                .child(
                                    self.button(
                                        ("reject-step", i),
                                        G::X,
                                        "拒绝",
                                        action(Op::AnswerStep(p.id, false)),
                                        cx,
                                    )
                                    .disabled(disabled || self.busy),
                                )
                                .child(
                                    self.button(
                                        ("allow-step", i),
                                        G::Check,
                                        "仅允许本次",
                                        action(Op::AnswerStep(p.id, true)),
                                        cx,
                                    )
                                    .primary()
                                    .disabled(disabled || self.busy),
                                ),
                        ),
                );
        }
        cards
    }
    /// 说明本次会话请求涉及的邮件范围。
    pub(super) fn chat_confirmation(&self, r: &ChatReview, cx: &Context<Self>) -> impl IntoElement {
        let draft = r.draft.is_some();
        let access = self.ai.settings.access.scoped(
            r.mails.iter().map(|m| m.0.as_str()),
            crate::ai::Source::Assistant,
        );
        let needs = if draft {
            &[Capability::MailRead, Capability::Reply][..]
        } else {
            r.kind.assistant_needs(r.mails.len(), &access)
        };
        let provider = self
            .ai
            .settings
            .current()
            .filter(|_| !draft)
            .map(|c| format!("{} · {}", c.provider, c.model))
            .unwrap_or_else(|| "本机编辑器".to_owned());
        let title = if draft {
            "创建回复草稿"
        } else {
            r.kind.label()
        };
        let mut content = surface()
            .p_3()
            .gap_2()
            .child(text(format!("确认本次操作 · {title}"), 14., palette().text))
            .child(text(
                format!("{} · {} 封邮件", provider, r.mails.len()),
                12.,
                palette().sub,
            ));
        for key in &r.mails {
            if let Some(mail) = self.resolve_mail(key) {
                let owner = self
                    .profiles
                    .owner(mail)
                    .map(Account::address)
                    .unwrap_or_default();
                content = content.child(
                    text(format!("{owner} · {}", mail.title()), 12., palette().dim).truncate(),
                );
            }
        }
        content = content.child(text(
            format!(
                "请求{}。{}",
                access.requested(needs),
                if draft {
                    "只打开编辑器，不会发送。"
                } else if needs.contains(&Capability::Archive) {
                    "本次可能向模型提供邮件内容和对话历史，生成的结果会保存在原邮件下。"
                } else {
                    "本次可能向模型提供邮件内容和对话历史。"
                }
            ),
            12.,
            palette().sub,
        ));
        if !draft {
            content=content.child(text("临时允许仅用于本会话的相同操作和相同邮件。切换会话、增减邮件或关闭助手后失效。",12.,palette().dim))
                .child(self.button("allow-session",G::Clock,"本会话允许 15 分钟",action(Op::AllowSession(r.id)),cx));
        }
        v_flex()
            .id("inline-approval")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .p_2()
            .child(
                content.child(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(self.button(
                            "reject-chat",
                            G::X,
                            "拒绝",
                            action(Op::AnswerChat(r.id, false, draft)),
                            cx,
                        ))
                        .child(
                            self.button(
                                "allow-chat",
                                G::Check,
                                "仅允许本次",
                                action(Op::AnswerChat(r.id, true, draft)),
                                cx,
                            )
                            .primary(),
                        ),
                ),
            )
    }
    /// 查看本机保留的授权变更。
    fn access_history(&self, changed: bool, cx: &Context<Self>) -> Div {
        let mut log = surface().px_4();
        if self.ai.audit.is_empty() {
            log = log.child(
                text("暂无权限操作记录", 13., palette().dim)
                    .text_center()
                    .py_6(),
            );
        }
        for (i, item) in self.ai.audit.iter().enumerate() {
            log = log.when(i > 0, |e| e.child(line())).child(
                h_flex()
                    .gap_3()
                    .py_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(text(item.action.clone(), 13., palette().text))
                            .child(text(item.result.clone(), 12., palette().sub)),
                    )
                    .child(text(date(item.time, true), 12., palette().dim)),
            );
        }
        v_flex().gap_3().when(!self.ai.pending.is_empty(),|e|e.child(self.approvals(changed,cx)))
            .child(text("最近 200 条授权决策和设置变更，仅保存在本机。模型执行结果可在 AI 助手的调用日志查看。",12.,palette().dim)).child(log)
    }
    /// 组合访问控制和审阅区域。
    pub(super) fn permission_page(&self, f: &Form, cx: &Context<Self>) -> Div {
        let changed = f.edited(&self.ai.settings, cx);
        let mut tabs = section_tabs();
        for (p, label) in [
            (Panel::Operations, "操作权限"),
            (Panel::Data, "数据访问"),
            (Panel::Protection, "数据保护"),
            (Panel::Simulation, "权限检查"),
            (Panel::History, "审批记录"),
            (Panel::Runs, "执行记录"),
        ] {
            let n = self.ai.pending.len();
            let name = if p == Panel::History && n > 0 {
                format!("{label} · {n}")
            } else {
                label.to_owned()
            };
            tabs = tabs.child(
                Button::new(("access-panel", p as usize))
                    .ghost()
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .label(name)
                    .when(p == f.panel, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(action(Op::AccessPanel(p)), w, cx)
                    })),
            );
        }
        let blocked = self
            .ai
            .settings
            .automation
            .enabled
            .iter()
            .filter(|id| !id.missing(&f.access).is_empty())
            .count();
        let header = v_flex()
            .w_full()
            .max_w(px(820.))
            .pt_5()
            .pb_3()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("权限管理"))
                    .child(spacer())
                    .child(
                        self.button(
                            "policy-rules",
                            G::Workflow,
                            "邮件自动化",
                            action(Op::Automation),
                            cx,
                        )
                        .disabled(changed || self.busy),
                    ),
            )
            .child(tabs)
            .when(matches!(f.panel, Panel::Operations | Panel::Data), |e| {
                e.child(self.scope_bar(f, cx))
            });
        let (id,body)=match f.panel{
            Panel::Operations=>("operation-access",self.operation_settings(f,cx)),
            Panel::Data=>("model-access",v_flex().gap_3()
                .child(hint_box("所有 API Key 共用。选择操作方案不会扩大模型可访问的数据。切换服务商前，请确认你信任目标服务。"))
                .child(self.resource_group(f,Resource::Model,cx))
                .child(text("需要同时开启「操作权限 → 读取邮件」。附件、授权码和 API Key 不作为邮件内容提供给模型。撤销权限无法收回已发送的数据。",12.,palette().dim))),
            Panel::Protection=>("privacy-panel",self.protection_page(f,cx)),
 Panel::Simulation=>("simulation-panel",self.simulation_page(f,cx)),

 Panel::History=>("permission-history",self.access_history(changed,cx)),Panel::Runs=>("task-runs",self.execution_page(f,changed,cx)),
        };
        let body = if f.scope != AccessScope::Global
            && matches!(f.panel, Panel::Operations | Panel::Data)
        {
            v_flex().gap_3().child(hint_box("未单独设置的项目跟随全局。邮箱和来源可进一步限制权限，执行时取三者中最严格的结果。")).child(body)
        } else {
            body
        };
        let info = if !f.message.is_empty() && changed {
            &f.message
        } else if changed {
            "有未保存的更改"
        } else if !f.message.is_empty() {
            &f.message
        } else {
            "所有模型共用"
        };
        let footer = h_flex()
            .w_full()
            .max_w(px(820.))
            .gap_2()
            .border_t_1()
            .border_color(rgb(palette().edge))
            .py_3()
            .child(
                text(info.to_string(), 12., palette().sub)
                    .truncate()
                    .flex_1()
                    .min_w_0(),
            )
            .when(blocked > 0, |e| {
                e.child(text(
                    format!("{blocked} 条规则缺少权限"),
                    12.,
                    palette().star,
                ))
            })
            .when(changed, |e| {
                e.child(self.button(
                    "reset-policy",
                    G::RotateCcw,
                    "撤销更改",
                    action(Op::ResetAccess),
                    cx,
                ))
            })
            .child(
                self.button("save-policy", G::Save, "保存设置", action(Op::Save), cx)
                    .primary()
                    .disabled(self.busy || !changed),
            );
        v_flex()
            .child(v_flex().px_6().items_center().flex_shrink_0().child(header))
            .child(
                div().id(id).overflow_y_scroll().min_h_0().flex_1().child(
                    v_flex()
                        .items_center()
                        .px_6()
                        .pb_4()
                        .child(v_flex().w_full().max_w(px(820.)).gap_3().child(body)),
                ),
            )
            .when(changed, |e| {
                e.child(
                    v_flex().px_6().items_center().child(
                        div()
                            .w_full()
                            .max_w(px(820.))
                            .pb_2()
                            .child(hint_box(f.impact(
                                &self.ai.settings,
                                cx,
                                &self.profiles,
                                &self.ai.pending,
                            ))),
                    ),
                )
            })
            .when(changed, |e| {
                e.child(v_flex().px_6().items_center().flex_shrink_0().child(footer))
            })
    }
}
