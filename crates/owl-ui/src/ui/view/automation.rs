//! 按触发场景呈现自动化。各分组共用编辑状态和保存动作。
//! @author Andersen
use super::*;
use crate::ai::{Capability, RuleId};
use crate::ui::assistant::{AutomationForm, Section};
use gpui_kit::component::switch::Switch;
use owl_app::automation::incoming_enabled;

/// 组织当前分区的规则列表。
fn list() -> Div {
    surface().px_4()
}
/// 展示同类规则的分组标题。
fn group_title(title: &'static str, detail: impl Into<SharedString>) -> Div {
    h_flex()
        .gap_2()
        .child(text(title, 13., palette().sub).font_weight(FontWeight::MEDIUM))
        .child(spacer())
        .child(text(detail, 12., palette().dim))
}
/// 标识当前规则的启用或限制状态。
fn badge(label: &'static str) -> Div {
    text(label, 11., palette().sub)
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(rgb(palette().hover))
        .flex_shrink_0()
}
/// 自动化规则的可见描述。
struct Rule {
    /// 对应的稳定规则编号。
    id: RuleId,
    /// 规则行使用的图标。
    glyph: G,
    /// 面向用户的规则名称。
    title: &'static str,
    /// 对执行条件与影响的简述。
    detail: &'static str,
    /// 当前规则的执行方式。
    mode: &'static str,
}
impl Owl {
    /// 组合开关、授权提示和适用邮箱。
    fn rule(&self, f: &AutomationForm, r: Rule, cx: &Context<Self>) -> Div {
        let id = r.id;
        let on = f.rules.enabled.contains(&id);
        let mut draft = self.ai.settings.clone();
        draft.access = f.access.clone();
        let settings = &draft;
        let missing = id.missing(&settings.access);
        let warning = if id == RuleId::ImageSafety && !owl_app::skills::vision::AVAILABLE {
            Some("此系统暂不支持本机图片检测".into())
        } else if !on {
            None
        } else if !missing.is_empty() {
            Some(format!("已暂停 · 需{}", missing.join("、")))
        } else if id.uses_model() && settings.current().is_none() {
            Some("已暂停 · 请启用 API Key".into())
        } else if id == RuleId::Meeting {
            let local = settings.access.can_request(Capability::Attachments);
            let model =
                settings.current().is_some() && settings.access.can_request(Capability::Analyze);
            match (local, model) {
                (true, true) => None,
                (true, false) => Some("仅本机解析 ICS，正文分析未启用".into()),
                (false, true) => Some("仅分析无 ICS 的正文，附件读取未授权".into()),
                _ => Some("已暂停 · 请授权读取附件或启用模型".into()),
            }
        } else {
            None
        };
        let warning = warning.or_else(|| {
            (on && (settings.access.check(id.required()) == crate::ai::Decision::Ask
                || (id == RuleId::Meeting
                    && [Capability::Attachments, Capability::Analyze]
                        .iter()
                        .any(|&c| settings.access.decision(c) == crate::ai::Decision::Ask))))
            .then(|| "执行前需确认 · 在「权限管理」中审批".into())
        });
        let warning = if on && !matches!(id, RuleId::Retry | RuleId::Confirm) {
            use crate::ai::{Decision, Source};
            let source = if matches!(id, RuleId::Daily | RuleId::Weekly) {
                Source::Scheduled
            } else {
                Source::Incoming
            };
            let (mut denied, mut ask) = (0, 0);
            for a in &self.profiles.accounts {
                let key = a.key();
                if self.profiles.can_process(&key) && f.rules.includes(id, &key) {
                    let access = settings.access.scoped([key.as_str()], source);
                    if !id.missing(&access).is_empty()
                        || (id.uses_model()
                            && settings
                                .current()
                                .is_some_and(|c| !access.controls.privacy.permits(c)))
                    {
                        denied += 1;
                    } else if access.check(id.required()) == Decision::Ask
                        || (id == RuleId::Meeting
                            && [Capability::Attachments, Capability::Analyze]
                                .iter()
                                .any(|&c| access.decision(c) == Decision::Ask))
                    {
                        ask += 1;
                    }
                }
            }
            if missing.is_empty()
                && (!id.uses_model() || settings.current().is_some())
                && (denied > 0 || ask > 0)
            {
                let mut details = vec![];
                if denied > 0 {
                    details.push(format!("{denied} 个邮箱受权限限制"));
                }
                if ask > 0 {
                    details.push(format!("{ask} 个邮箱执行前需审批"));
                }
                Some(details.join(" · "))
            } else {
                warning
            }
        } else {
            warning
        };
        let expanded = f.expanded == Some(id);
        let scope = f.rules.scopes.get(&id);
        let scope_title = match scope {
            None => "全部已启用邮箱".to_owned(),
            Some(s) if s.is_empty() => "请选择邮箱".into(),
            Some(s) => {
                let n = s
                    .iter()
                    .filter(|key| self.profiles.can_process(key))
                    .count();
                if n == 1 && s.len() == 1 {
                    self.profiles
                        .accounts
                        .iter()
                        .find(|a| s.contains(&a.key()))
                        .map(|a| a.address().to_string())
                        .unwrap_or_default()
                } else if n == s.len() {
                    format!("指定 {n} 个邮箱")
                } else {
                    format!("{n} 生效 · {} 暂停", s.len() - n)
                }
            }
        };
        let row = h_flex()
            .gap_3()
            .py(px(10.))
            .min_h(px(62.))
            .child(
                h_flex()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(8.))
                    .flex_shrink_0()
                    .bg(rgb(if on {
                        palette().active
                    } else {
                        palette().hover
                    }))
                    .child(icon(r.glyph, 17.).text_color(rgb(if on {
                        palette().text
                    } else {
                        palette().sub
                    }))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                text(r.title, 14., palette().text).font_weight(FontWeight::MEDIUM),
                            )
                            .when(!r.mode.is_empty(), |e| e.child(badge(r.mode))),
                    )
                    .child(text(r.detail, 12., palette().dim))
                    .when_some(warning, |e, hint| {
                        e.child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .child(text(hint, 11.5, palette().star))
                                .when(!missing.is_empty(), |el| {
                                    el.child(
                                        Button::new(("rule-grant", id as usize))
                                            .small()
                                            .ghost()
                                            .h(px(24.))
                                            .label("调整权限")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.act(A::Ai(Op::RuleAccess(id)), w, cx)
                                            })),
                                    )
                                }),
                        )
                    }),
            )
            .child(
                Button::new(("scope-open", id as usize))
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .ghost()
                    .child(
                        text(
                            scope_title,
                            12.,
                            if scope.is_some() {
                                palette().text
                            } else {
                                palette().sub
                            },
                        )
                        .max_w(px(148.))
                        .truncate(),
                    )
                    .child(icon(
                        if expanded {
                            G::ChevronUp
                        } else {
                            G::ChevronDown
                        },
                        14.,
                    ))
                    .tooltip("选择这条规则适用的邮箱")
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Ai(Op::Expand(id)), w, cx)),
                    ),
            )
            .child(
                Switch::new(("automation-switch", id as usize))
                    .checked(on)
                    .accessibility_label(r.title)
                    .disabled(
                        self.busy
                            || (!on
                                && id == RuleId::ImageSafety
                                && !owl_app::skills::vision::AVAILABLE),
                    )
                    .on_change(cx.listener(move |this, _, w, cx| {
                        this.act(A::Ai(Op::ToggleRule(id)), w, cx)
                    })),
            );
        let mut group = v_flex().child(row);
        if expanded {
            let mut choices = h_flex().gap_1().flex_wrap().child(
                Button::new(("scope-all", id as usize))
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .outline()
                    .label("全部已启用邮箱")
                    .when(scope.is_none(), |b| b.primary())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(A::Ai(Op::Scope(id, None)), w, cx)
                    })),
            );
            for (i, a) in self.profiles.accounts.iter().enumerate() {
                let key = a.key();
                let chosen = scope.is_some_and(|s| s.contains(&key));
                let usable = self.profiles.can_process(&key);
                if !usable && !chosen {
                    continue;
                }
                let label = a.address().to_owned();
                choices = choices.child(
                    Button::new(("scope-mail", i))
                        .small()
                        .h(px(ACTION_HEIGHT))
                        .outline()
                        .max_w(px(300.))
                        .tooltip(label.clone())
                        .label(if usable {
                            label
                        } else {
                            format!("{label} · 暂停")
                        })
                        .when(chosen, |b| b.primary().icon(icon(G::Check, 13.)))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.act(A::Ai(Op::Scope(id, Some(i))), w, cx)
                        })),
                );
            }
            group = group.child(
                v_flex()
                    .pl(px(44.))
                    .pb_3()
                    .gap_2()
                    .child(choices)
                    .child(text(
                        if scope.is_some_and(|s| s.is_empty()) {
                            "请选择邮箱，或恢复为全部已启用邮箱。"
                        } else {
                            "点邮箱可单选或多选。只有「全部已启用邮箱」会自动包含以后新增的邮箱。"
                        },
                        12.,
                        palette().dim,
                    )),
            );
        }
        if f.grant == Some(id) {
            use crate::ai::Decision;
            let mut box_ = v_flex()
                .gap_2()
                .py_3()
                .child(
                    h_flex()
                        .child(text("全局权限", 13., palette().text))
                        .child(spacer())
                        .child(self.button(
                            "close-grant",
                            G::ChevronUp,
                            "收起",
                            A::Ai(Op::RuleAccess(id)),
                            cx,
                        )),
                )
                .child(hint_box(
                    "与其他规则和助手共用，保存后一起生效。邮箱和来源的限制仍然有效。",
                ));
            for c in crate::ui::assistant::rule_permissions(id) {
                let mut line = h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(text(c.label(), 12., palette().text))
                    .child(spacer());
                for d in [Decision::Deny, Decision::Ask, Decision::Allow] {
                    line = line.child(
                        Button::new(("rule-decision", c as usize * 3 + d as usize))
                            .small()
                            .ghost()
                            .label(d.label())
                            .when(f.access.decision(c) == d, |b| {
                                b.bg(rgb(palette().selected))
                                    .text_color(rgb(palette().accent))
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Ai(Op::RuleDecision(id, c, d)), w, cx)
                            })),
                    );
                }
                box_ = box_.child(line);
            }
            group = group.child(box_);
        }
        group
    }

    /// 编辑客户匹配范围。
    fn customers(&self, f: &AutomationForm) -> Div {
        v_flex()
            .gap_2()
            .pl(px(44.))
            .pb_3()
            .child(text("重要客户邮箱 · 精确匹配发件地址", 12., palette().sub))
            .child(control(&f.customers).disabled(self.busy))
    }

    /// 展示收件触发的处理规则。
    fn incoming_panel(&self, f: &AutomationForm, cx: &Context<Self>) -> Div {
        let rules = [
            Rule {
                id: RuleId::Security,
                glyph: G::ShieldCheck,
                title: "邮件安全检测",
                detail: "检测钓鱼链接、危险下载和远程图片。风险邮件保留原信，屏蔽外链并跳过后续规则。",
                mode: "本机",
            },
            Rule {
                id: RuleId::ImageSafety,
                glyph: G::Paperclip,
                title: "图片与二维码检测",
                detail: "本机识别图片附件中的文字和二维码。最多 4 张，每张 5 MB，不上传图片或识别内容。",
                mode: "本机",
            },
            Rule {
                id: RuleId::Threat,
                glyph: G::ShieldAlert,
                title: "AI 增强防护",
                detail: "分析钓鱼、身份冒充和异常付款。模型置信度达到 85% 时暂停后续规则，保留原信。",
                mode: "AI",
            },
            Rule {
                id: RuleId::Spam,
                glyph: G::MailWarning,
                title: "垃圾邮件过滤",
                detail: "AI 判断为垃圾邮件且置信度达到 90% 时移入垃圾箱，跳过后续规则。",
                mode: "AI",
            },
            Rule {
                id: RuleId::Quadrant,
                glyph: G::Grid2x2,
                title: "邮件四象限分类",
                detail: "按重要性和紧急性分类，保留手动设置的象限。",
                mode: "AI",
            },
            Rule {
                id: RuleId::Extract,
                glyph: G::ListTodo,
                title: "自动提取待办",
                detail: "提取行动、负责人和截止时间，放入待办事项的「待确认」。",
                mode: "AI",
            },
            Rule {
                id: RuleId::Invoice,
                glyph: G::ReceiptText,
                title: "发票附件归档",
                detail: "识别 PDF、OFD、XML 发票附件，在归档中保存副本并保留原信。",
                mode: "本机",
            },
            Rule {
                id: RuleId::Meeting,
                glyph: G::CalendarClock,
                title: "会议提醒",
                detail: "本机解析 ICS 邀请。没有日历附件时由 AI 提取时间，创建到期提醒。",
                mode: "本机 + AI",
            },
            Rule {
                id: RuleId::Client,
                glyph: G::Star,
                title: "重要客户加星并起草回复",
                detail: "匹配客户邮箱后添加星标，回复保存在草稿箱，由你核对发送。",
                mode: "AI",
            },
            Rule {
                id: RuleId::Translate,
                glyph: G::Languages,
                title: "英文邮件翻译与总结",
                detail: "生成中文摘要和译文，在原邮件中查看。",
                mode: "AI",
            },
        ];
        let rules: Vec<_> = rules
            .into_iter()
            .filter(|r| {
                matches!(
                    r.id,
                    RuleId::Security | RuleId::ImageSafety | RuleId::Threat
                ) == (f.section == Section::Protection)
            })
            .collect();
        let total = rules.len();
        let count = rules
            .iter()
            .filter(|r| f.rules.enabled.contains(&r.id))
            .count();
        let mut card = list();
        for (i, rule) in rules.into_iter().enumerate() {
            let show_customers = rule.id == RuleId::Client
                && (f.rules.enabled.contains(&RuleId::Client)
                    || !f.customers.read(cx).value().is_empty());
            card = card
                .when(i > 0, |e| e.child(line()))
                .child(self.rule(f, rule, cx))
                .when(show_customers, |e| e.child(self.customers(f)));
        }
        let mut page=v_flex().gap_3()
            .child(group_title("按以下顺序处理新收件 · 可逐条选择邮箱",format!("已选择 {count} / {total}")))
            .child(card)
            .child(hint_box("安全防护规则优先执行。AI 处理会向当前模型发送发件地址、主题和前 3,000 字正文，部分规则附带时间，可能产生费用。附件仅在本机处理。"));
        if f.section == Section::Protection {
            return page
                .child(
                    self.button(
                        "see-guard",
                        G::ShieldCheck,
                        "查看风险与受限内容",
                        A::Guard(GuardAction::Open),
                        cx,
                    )
                    .disabled(self.busy || f.changed(&self.ai.settings, cx)),
                )
                .child(text(
                    "处理已有收件可在邮件自动化中执行，会同时应用已启用的防护规则。",
                    12.,
                    palette().dim,
                ));
        }
        let run = if self.ai.schedule.running() {
            self.button("cancel-incoming", G::X, "停止处理", A::Ai(Op::Stop), cx)
                .outline()
        } else {
            self.button(
                "run-incoming",
                G::RefreshCw,
                "处理已有收件",
                A::Ai(Op::Backfill),
                cx,
            )
            .outline()
            .disabled(
                self.busy
                    || f.changed(&self.ai.settings, cx)
                    || !incoming_enabled(&self.ai.settings),
            )
        };
        page = page.child(
            h_flex().gap_3().child(run).child(
                text(
                    "仅处理当前视图内符合各条规则邮箱范围的收件，每次最多 50 封。",
                    12.,
                    palette().dim,
                )
                .flex_1(),
            ),
        );
        page
    }

    /// 配置日报和周报的运行时刻。
    fn report_panel(&self, f: &AutomationForm, cx: &Context<Self>) -> Div {
        let card = list()
            .child(self.rule(
                f,
                Rule {
                    id: RuleId::Daily,
                    glyph: G::Clock,
                    title: "昨日重要邮件汇总",
                    detail: "汇总昨天仍在收件箱、未关联本机回复的星标、重要象限或重要客户来信。",
                    mode: "AI",
                },
                cx,
            ))
            .child(self.timing(f, 0, cx))
            .when(f.rules.enabled.contains(&RuleId::Daily), |e| {
                e.child(self.customers(f))
            })
            .child(line())
            .child(self.rule(
                f,
                Rule {
                    id: RuleId::Weekly,
                    glyph: G::CalendarDays,
                    title: "本周工作报告",
                    detail: "整理本周一至生成时的收件和已发送邮件，汇总进展、风险和后续计划。",
                    mode: "AI",
                },
                cx,
            ))
            .child(self.timing(f, 1, cx));
        v_flex().gap_3().child(group_title("按邮箱分别生成并保存到智能报告","本地时间 · 24 小时制")).child(card)
            .child(hint_box("重复周期只影响执行日期。Owl 运行时可补做当天任务。每份向模型提供最近 50 封以内的时间、联系人、主题及正文片段，合计不超过 3,000 字。无匹配项时不生成。"))
    }

    /// 展示自动化策略和执行范围。
    fn policy_panel(&self, f: &AutomationForm, cx: &Context<Self>) -> Div {
        v_flex().gap_3().child(group_title("后台任务的失败处理和人工确认",""))
            .child(list()
                .child(self.rule(f,Rule{id: RuleId::Retry,glyph:G::TimerReset,title:"临时失败自动重试",detail:"连接失败或遇到可重试的限流、服务不可用时，等待 2 秒和 4 秒，最多重试两次。",mode:"",},cx))
                .child(line())
                .child(self.rule(f,Rule{id: RuleId::Confirm,glyph:G::FilePenLine,title:"集中核对待发送草稿",detail:"在草稿箱标记重要客户的新回复，方便集中核对。关闭后仍会生成草稿。",mode:"",},cx)))
            .child(hint_box("模型请求的每次尝试都单独记账。超时和认证失败不会自动重试。邮件始终需要你点击发送，自动化不会直接投递或重发。"))
    }

    /// 组合自动化设置与分区切换。
    pub(super) fn automation_page(&self, f: &AutomationForm, cx: &Context<Self>) -> Div {
        let saved = &self.ai.settings;
        let changed = f.changed(saved, cx);
        let mut tabs = section_tabs();
        for (i, (section, label)) in [
            (Section::Incoming, "新邮件处理"),
            (Section::Reports, "定时报告"),
            (Section::Policy, "执行策略"),
        ]
        .into_iter()
        .enumerate()
        {
            let name = label;
            tabs = tabs.child(
                Button::new(("automation-tab", i))
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .ghost()
                    .label(name)
                    .disabled(self.busy)
                    .when(f.section == section, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(A::Ai(Op::Section(section)), w, cx)
                    })),
            );
        }
        if !self.ai.pending.is_empty() {
            tabs = tabs.child(self.approval_link(changed, cx));
        }
        if self
            .mails
            .iter()
            .any(|m| m.folder == Folder::Drafts && m.awaiting_confirmation)
        {
            tabs = tabs.child(
                self.button(
                    "draft-review",
                    G::FilePenLine,
                    "待核对草稿",
                    A::Ai(Op::ReviewDrafts),
                    cx,
                )
                .disabled(changed || self.busy),
            );
        }
        let status = saved
            .current()
            .map(|c| format!("{} · {}", c.name, c.model))
            .unwrap_or_else(|| "未启用模型 · 仅本机处理可用".into());
        let head = v_flex()
            .gap_3()
            .pt_5()
            .pb_4()
            .w_full()
            .max_w(px(820.))
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        heading(if f.section == Section::Protection {
                            "安全防护"
                        } else {
                            "邮件自动化"
                        })
                        .flex_shrink_0(),
                    )
                    .child(spacer())
                    .child(text(status, 12., palette().sub).truncate().min_w_0())
                    .child(
                        self.button(
                            "automation-perms",
                            G::ShieldCheck,
                            "权限管理",
                            A::Ai(Op::PermissionsPage),
                            cx,
                        )
                        .disabled(self.busy || changed)
                        .tooltip(if changed {
                            "请先保存或撤销规则更改"
                        } else {
                            "管理全局权限"
                        }),
                    )
                    .child(
                        self.button(
                            "automation-ai",
                            G::Settings,
                            "模型设置",
                            A::Ai(Op::Settings),
                            cx,
                        )
                        .outline(),
                    ),
            )
            .when(f.section != Section::Protection, |e| e.child(tabs));
        let (id, body) = match f.section {
            Section::Protection | Section::Incoming => {
                ("auto-incoming", self.incoming_panel(f, cx))
            }
            Section::Reports => ("auto-reports", self.report_panel(f, cx)),
            Section::Policy => ("auto-policy", self.policy_panel(f, cx)),
        };
        let body = if f.access != saved.access {
            let mut preview = crate::ui::assistant::Form::new(saved);
            preview.access = f.access.clone();
            v_flex()
                .gap_3()
                .child(hint_box(preview.impact(
                    saved,
                    cx,
                    &self.profiles,
                    &self.ai.pending,
                )))
                .child(body)
        } else {
            body
        };
        let footer = h_flex()
            .gap_3()
            .py_3()
            .w_full()
            .max_w(px(820.))
            .border_t_1()
            .border_color(rgb(palette().edge))
            .child(
                text(
                    if changed {
                        "有未保存的更改"
                    } else {
                        "设置已保存"
                    },
                    12.,
                    if changed {
                        palette().text
                    } else {
                        palette().dim
                    },
                )
                .flex_1(),
            )
            .when(changed, |e| {
                e.child(self.button(
                    "discard-automation",
                    G::RotateCcw,
                    "撤销更改",
                    A::Ai(Op::DiscardChanges),
                    cx,
                ))
            })
            .child(
                self.button(
                    "save-automation",
                    G::Save,
                    if f.access != saved.access {
                        "保存规则与全局权限"
                    } else {
                        "保存设置"
                    },
                    A::Ai(Op::Save),
                    cx,
                )
                .primary()
                .h(px(ACTION_HEIGHT))
                .px_3()
                .disabled(self.busy || !changed),
            );
        v_flex()
            .child(v_flex().items_center().px_6().flex_shrink_0().child(head))
            .child(
                div().id(id).flex_1().min_h_0().overflow_y_scroll().child(
                    v_flex()
                        .items_center()
                        .px_6()
                        .pb_4()
                        .child(body.w_full().max_w(px(820.))),
                ),
            )
            .when(changed, |e| {
                e.child(v_flex().items_center().px_6().flex_shrink_0().child(footer))
            })
    }
}
