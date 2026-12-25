//! 展示邮件数据保护、预算限制和授权预演。
//! @author Andersen
use super::*;
use crate::{
    ai::{self, Capability as C, Decision, Kind, RuleId, Source},
    ui::{assistant::Form, control::Pick},
};
use gpui_kit::component::{
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};
/// 策略选择器允许展示的选项集合。
type Options = Vec<(Pick, String)>;

/// 统一隐私控制面板的分组样式。
fn card(title: &str) -> Div {
    surface()
        .p_4()
        .gap_3()
        .flex_shrink_0()
        .child(text(title.to_string(), 14., palette().text).font_weight(FontWeight::SEMIBOLD))
        .child(line())
}
/// 绑定布尔保护条件的交互控件。
fn toggle(
    id: impl Into<ElementId>,
    label: &str,
    on: bool,
    pick: Pick,
    busy: bool,
    cx: &Context<Owl>,
) -> Div {
    h_flex()
        .gap_3()
        .child(
            text(label.to_string(), 13., palette().sub)
                .truncate()
                .flex_1()
                .min_w_0(),
        )
        .child(
            Switch::new(id)
                .checked(on)
                .accessibility_label(label.to_string())
                .disabled(busy)
                .on_change(
                    cx.listener(move |this, _, w, cx| this.act(A::Ai(Op::Control(pick)), w, cx)),
                ),
        )
}
impl Owl {
    /// 提供策略范围与模式的选择。
    pub(super) fn select_policy(
        &self,
        id: &'static str,
        current: Pick,
        options: Options,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = options
            .iter()
            .find(|(op, _)| *op == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| "未选择".into());
        let view = cx.weak_entity();
        let wide = matches!(
            current,
            Pick::Mode(_)
                | Pick::Account(_)
                | Pick::Source(_)
                | Pick::Action(_)
                | Pick::Model(_)
                | Pick::Budget(_)
        );
        let fixed = wide || matches!(current, Pick::Overflow(_) | Pick::Warn(_));
        Button::new(id)
            .outline()
            .small()
            .h(px(ACTION_HEIGHT))
            .disabled(self.busy || options.len() < 2)
            .when(fixed, |b| {
                b.w(px(if wide { 256. } else { 148. })).max_w_full().px_3()
            })
            .accessibility_label(label.clone())
            .child(
                text(label, 13., palette().text)
                    .truncate()
                    .max_w(px(232.))
                    .min_w_0(),
            )
            .when(fixed, |b| b.child(spacer()))
            .child(icon(G::ChevronDown, 14.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(200.)).check_side(Side::Right);
                for (op, label) in options.clone() {
                    let handle = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(op == current).on_click(
                        move |_, w, cx| {
                            let _ = handle
                                .update(cx, |this, cx| this.act(A::Ai(Op::Control(op)), w, cx));
                        },
                    ));
                }
                menu
            })
    }
    /// 配置允许传输的字段和目标。
    pub(super) fn protection_page(&self, f: &Form, cx: &Context<Self>) -> Div {
        let controls = &f.access.controls;
        let owner = f.protect.owner;
        let mut options = vec![(Pick::Privacy(None), "全局默认".into())];
        options.extend(
            self.profiles
                .accounts
                .iter()
                .enumerate()
                .rev()
                .map(|(i, a)| (Pick::Privacy(Some(i)), a.address().to_string())),
        );
        let mut header = h_flex()
            .gap_2()
            .flex_wrap()
            .child(text("设置范围", 12., palette().sub))
            .child(self.select_policy("protect-owner", Pick::Privacy(owner), options, cx));
        let empty = ai::Privacy::default();
        let p = if let Some(i) = owner {
            let extra = controls.owners.get(&self.profiles.accounts[i].key());
            header = header
                .child(spacer())
                .child(text(
                    if extra.is_none() {
                        "继承全局"
                    } else {
                        "与全局取更严格的限制"
                    },
                    12.,
                    palette().dim,
                ))
                .when(extra.is_some(), |e| {
                    e.child(self.button(
                        "inherit-data",
                        G::RotateCcw,
                        "恢复继承",
                        A::Ai(Op::Control(Pick::Mode(4))),
                        cx,
                    ))
                });
            extra.unwrap_or(&empty)
        } else {
            &controls.privacy
        };
        let mode = if p.blocked {
            3
        } else if p.local {
            1
        } else if p.targets.is_some() {
            2
        } else {
            0
        };
        let modes = [
            if owner.is_some() {
                "跟随全局"
            } else {
                "所有已配置模型"
            },
            "仅本机模型",
            "仅选定配置",
            "禁止提供邮件",
        ];
        let mut dest = card("模型范围").child(form_row(
            "邮件数据",
            95.,
            self.select_policy(
                "protect-mode",
                Pick::Mode(mode),
                modes
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (Pick::Mode(i), t.into()))
                    .collect(),
                cx,
            ),
        ));
        if let Some(set) = &p.targets {
            if self.ai.settings.keys.is_empty() {
                dest = dest.child(text(
                    "暂无模型配置。未选中配置时禁止提供邮件。",
                    12.,
                    palette().star,
                ));
            }
            for (i, c) in self.ai.settings.keys.iter().enumerate() {
                let label = format!(
                    "{} · {} · {}",
                    c.name,
                    c.model,
                    c.url().map(|u| u.to_string()).unwrap_or_default()
                );
                dest = dest.child(toggle(
                    ("protect-key", i),
                    &label,
                    set.contains(&c.target()),
                    Pick::Target(i),
                    self.busy,
                    cx,
                ));
            }
            dest = dest.child(text(
                "同时绑定配置、服务商、接口地址和模型。变更后需重新选择。",
                12.,
                palette().dim,
            ));
        }
        if mode == 1 {
            dest = dest.child(text(
                "仅允许 localhost、127.0.0.1 和 [::1]。请确认本机服务不会转发数据。",
                12.,
                palette().dim,
            ));
        }
        let mut hidden = h_flex().gap_2().flex_wrap();
        for field in ai::Field::ALL {
            let on = p.hidden.contains(&field);
            hidden = hidden.child(
                Button::new(("hide-field", field as usize))
                    .small()
                    .outline()
                    .h(px(30.))
                    .disabled(self.busy)
                    .w(px(if matches!(field, ai::Field::From | ai::Field::To) {
                        72.
                    } else {
                        62.
                    }))
                    .when(on, |b| b.primary().child(icon(G::Check, 13.)))
                    .label(field.label())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(A::Ai(Op::Control(Pick::Hide(field))), w, cx)
                    })),
            );
        }
        let mut effective = controls.privacy.clone();
        effective.restrict(p);
        let fields = effective
            .hidden
            .iter()
            .map(|f| f.label())
            .collect::<Vec<_>>()
            .join("、");
        let target = self.ai.settings.current().map_or_else(
            || "尚未启用模型".into(),
            |k| {
                format!(
                    "{} · {}",
                    k.name,
                    if effective.permits(k) {
                        "符合模型范围"
                    } else {
                        "已限制"
                    }
                )
            },
        );
        v_flex().gap_3().child(header).child(dest)
        .child(card("隐藏邮件字段").child(text("选中即隐藏。只会裁剪当前操作本来就能读取的字段。",12.,palette().dim)).child(hidden)
            .child(text(format!("当前隐藏   {}   ·   {target}",if fields.is_empty(){"无"}else{&fields}),12.,palette().sub)))
        .child(card("本机脱敏").child(text("默认遮盖常见验证码、重置链接、密钥、身份证号和银行卡号。",12.,palette().sub))
            .child(toggle("protect-phone","遮盖电话号码",p.mask_phone,Pick::Phone,self.busy,cx))
            .child(toggle("protect-email","遮盖邮箱地址",p.mask_email,Pick::Email,self.busy,cx)))
        .child(hint_box("适用于对话、按需读信、收件规则和报告。多邮箱采用共同允许的范围。签名、引用和敏感信息按格式识别，可能误判或遗漏。仅限制邮件数据时仍可进行纯文字对话。"))
    }
    /// 预演指定操作的授权结论。
    pub(super) fn simulation_page(&self, f: &Form, cx: &Context<Self>) -> Div {
        let state = &f.protect;
        let index = state
            .account
            .filter(|&i| i < self.profiles.accounts.len())
            .unwrap_or(self.profiles.active);
        let Some(a) = self.profiles.accounts.get(index) else {
            return hint_box("请先在邮箱管理中添加邮箱，再模拟检查权限。");
        };
        let owner = a.key();
        let src = state.source.unwrap_or(Source::Assistant);
        let mut next = f.preview(&self.ai.settings, cx);

        if let Some(i) = state.model {
            next.active = next.keys.get(i).map(|k| k.id.clone());
        }
        let mut options = vec![(Pick::Model(None), "当前启用项".into())];
        options.extend(
            next.keys
                .iter()
                .enumerate()
                .map(|(i, k)| (Pick::Model(Some(i)), format!("{} · {}", k.name, k.model))),
        );
        let scope = next.scoped([owner.as_str()], src);
        let actions = match src {
            Source::Assistant => vec![
                "总结邮件",
                "起草回复",
                "提取待办",
                "发送邮件",
                "删除邮件",
                "永久删除",
            ],
            Source::Incoming => vec![
                "垃圾邮件过滤",
                "邮件四象限分类",
                "自动提取待办",
                "英文邮件翻译与总结",
                "发票附件归档",
                "会议提醒 · ICS",
                "会议提醒 · 正文",
                "重要客户加星并起草回复",
                "同步星标",
                "同步垃圾邮件",
                "邮件安全检测",
                "图片与二维码检测",
                "AI 增强防护",
            ],
            _ => vec!["昨日重要邮件汇总", "本周工作报告"],
        };
        let i = state.action;
        let automatic = matches!(src, Source::Scheduled | Source::Incoming);
        let (rule, kind, needs): (Option<RuleId>, Option<Kind>, &[C]) = match src {
            Source::Assistant => match i {
                0 => (
                    None,
                    Some(Kind::Summary),
                    Kind::Summary.conversation_needs(),
                ),
                1 => (None, Some(Kind::Reply), Kind::Reply.conversation_needs()),
                2 => (None, Some(Kind::Tasks), Kind::Tasks.conversation_needs()),
                3 => (None, None, &[C::Send]),
                4 => (None, None, &[C::Delete]),
                _ => (None, None, &[C::Purge]),
            },
            Source::Incoming => {
                let r = [
                    RuleId::Spam,
                    RuleId::Quadrant,
                    RuleId::Extract,
                    RuleId::Translate,
                    RuleId::Invoice,
                    RuleId::Meeting,
                    RuleId::Meeting,
                    RuleId::Client,
                    RuleId::Client,
                    RuleId::Spam,
                    RuleId::Security,
                    RuleId::ImageSafety,
                    RuleId::Threat,
                ][i];
                let k = [
                    Some(Kind::Spam),
                    Some(Kind::Prioritize),
                    Some(Kind::AutoTasks),
                    Some(Kind::Translate),
                    None,
                    None,
                    Some(Kind::Meeting),
                    Some(Kind::ClientReply),
                    None,
                    None,
                    None,
                    None,
                    Some(Kind::Threat),
                ][i];
                (Some(r), k, r.needs(i == 5))
            }
            _ => {
                let (r, k) = if i == 0 {
                    (RuleId::Daily, Kind::Daily)
                } else {
                    (RuleId::Weekly, Kind::Weekly)
                };
                (Some(r), Some(k), r.required())
            }
        };
        let mut result = if let Some(r) = rule {
            let mut simulated = scope.clone();
            if src == Source::ManualReport {
                simulated.automation.enabled.insert(r);
            }
            simulated.evaluate_rule(&owner, r, i == 5)
        } else {
            scope.evaluate(needs)
        };
        if !self.profiles.can_process(&owner) {
            result.restrict(Decision::Deny, "请先启用此邮箱");
        }
        if src == Source::Incoming && matches!(i, 8 | 9) {
            let (op, c) = if i == 8 {
                (owl_app::link::Operation::Star(true), C::ProviderStar)
            } else {
                (owl_app::link::Operation::Junk(true), C::ProviderJunk)
            };
            let extra = scope.evaluate(&[c]);
            result.restrict(extra.decision, extra.reasons.join("，"));
            if !self
                .profiles
                .links
                .get(&owner)
                .is_some_and(|l| l.allows(op))
                || !self.profiles.vault.contains_key(&owner)
            {
                result.restrict(Decision::Deny, "请在邮箱管理保存授权码并开启对应联动");
            }
        }
        if let Some(k) = kind {
            if !self.assistant.allows(k) {
                result.restrict(Decision::Deny, "当前产品权益未开放该能力");
            }
            if let Some(key) = next.current() {
                let status = self.ai.ledger.status(
                    &next.access.controls,
                    key.usage_id(),
                    automatic,
                    &ai::day(Local::now().timestamp()),
                );
                if !status.message.is_empty() {
                    result.restrict(
                        if status.paused {
                            Decision::Deny
                        } else {
                            Decision::Allow
                        },
                        status.message,
                    );
                }
            }
        }
        for &cap in needs {
            for (name, limits) in [
                ("邮箱", next.access.mailboxes.get(&owner)),
                ("来源", next.access.sources.get(&src)),
            ] {
                if let Some(v) = limits.and_then(|l| l.get(&cap)) {
                    result.reasons.push(format!(
                        "{name}限制 · {} {}（全局{}）",
                        cap.label(),
                        v.label(),
                        next.access.decision(cap).label()
                    ));
                }
            }
        }
        let mut panel = card("模拟执行")
            .child(form_row(
                "邮箱",
                84.,
                self.select_policy(
                    "check-owner",
                    Pick::Account(index),
                    self.profiles
                        .accounts
                        .iter()
                        .enumerate()
                        .rev()
                        .map(|(i, a)| (Pick::Account(i), a.address().into()))
                        .collect(),
                    cx,
                ),
            ))
            .child(form_row(
                "来源",
                84.,
                self.select_policy(
                    "check-source",
                    Pick::Source(src),
                    Source::ALL
                        .map(|s| (Pick::Source(s), s.label().into()))
                        .to_vec(),
                    cx,
                ),
            ))
            .child(form_row(
                "操作",
                84.,
                self.select_policy(
                    "check-action",
                    Pick::Action(i),
                    actions
                        .iter()
                        .enumerate()
                        .map(|(i, &t)| (Pick::Action(i), t.into()))
                        .collect(),
                    cx,
                ),
            ));
        if needs.contains(&C::Read) || needs.contains(&C::Analyze) {
            panel = panel.child(form_row(
                "模型",
                84.,
                self.select_policy("check-model", Pick::Model(state.model), options, cx),
            ));
        }
        let mut details = surface()
            .p_4()
            .gap_2()
            .child(
                text(
                    format!("预计结果 · {}", result.decision.label()),
                    15.,
                    match result.decision {
                        Decision::Allow => palette().success,
                        Decision::Ask => palette().star,
                        Decision::Deny => palette().error,
                    },
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(line());
        for reason in result.reasons {
            details = details.child(text(reason, 12.5, palette().sub));
        }
        if needs.contains(&C::Read) || needs.contains(&C::Analyze) {
            let privacy = &scope.access.controls.privacy;
            let mut hidden: Vec<_> = privacy.hidden.iter().map(|f| f.label()).collect();
            if privacy.mask_email {
                hidden.push("邮箱地址");
            }
            if privacy.mask_phone {
                hidden.push("电话");
            }
            if !hidden.is_empty() {
                details = details.child(text(
                    format!("隐藏或遮盖 · {}", hidden.join("、")),
                    12.,
                    palette().dim,
                ));
            }
        }
        if needs.contains(&C::Send) {
            details = details.child(text("必须由你在写信窗口核对并发送。", 12., palette().star));
        }
        v_flex().gap_3().child(hint_box("按当前编辑中的权限即时检查。不会读取邮件、切换密钥或调用模型。实际执行时还会核对邮件内容、任务状态及授权。")).child(panel).child(details)
    }
}

impl Owl {
    /// 设定分连接及全局调用上限。
    pub(super) fn budget_page(&self, f: &Form, cx: &Context<Self>) -> Div {
        let s = &self.ai.settings;
        let key = f
            .protect
            .budget
            .and_then(|i| s.keys.get(i))
            .map(ai::Config::usage_id);
        let b = f.budget(s);
        let mut opts = vec![(Pick::Budget(None), "全局 · 所有密钥".to_string())];
        opts.extend(
            s.keys
                .iter()
                .enumerate()
                .map(|(i, k)| (Pick::Budget(Some(i)), format!("{} · {}", k.name, k.model))),
        );
        let today = ai::day(Local::now().timestamp());
        let totals = self.ai.ledger.totals(key, &today);
        let mut panel = card("调用与用量").child(form_row(
            "统计范围",
            95.,
            self.select_policy("cost-key", Pick::Budget(f.protect.budget), opts, cx),
        ));
        if let Some(fields) = &f.protect.fields {
            let limits = f.limits_input(cx).ok().flatten().unwrap_or(b.limits);
            for i in 0..4 {
                let max = limits[i];
                let used = totals[i];
                let tint = if max > 0
                    && used.saturating_mul(100) >= max.saturating_mul(b.warning.into())
                {
                    palette().star
                } else {
                    palette().dim
                };
                panel = panel.child(form_row(
                    ai::METRICS[i],
                    95.,
                    h_flex()
                        .gap_3()
                        .flex_wrap()
                        .child(div().w(px(148.)).child(control(&fields[i])))
                        .child(text(format!("已用 {used}"), 12., tint)),
                ));
            }
        }
        panel = panel
            .child(line())
            .child(form_row(
                "预警比例",
                95.,
                self.select_policy(
                    "cost-warn",
                    Pick::Warn(b.warning),
                    [50, 70, 80, 90, 100]
                        .map(|n| (Pick::Warn(n), format!("{n}%")))
                        .to_vec(),
                    cx,
                ),
            ))
            .child(form_row(
                "达到上限",
                95.,
                self.select_policy(
                    "cost-over",
                    Pick::Overflow(b.overflow),
                    [
                        ai::Overflow::Alert,
                        ai::Overflow::Automation,
                        ai::Overflow::All,
                    ]
                    .map(|o| (Pick::Overflow(o), o.label().into()))
                    .to_vec(),
                    cx,
                ),
            ));
        v_flex().gap_3().child(panel).child(hint_box("留空或填 0 表示不限。全局和密钥限额同时生效，按本机日期重置。暂停自动化仅限制收件规则和定时报告。连接测试、重试及按需读取的后续请求分别计次。Token 以返回用量为准，在途请求可能超过上限。"))
    }
    /// 设置本机记录的保留周期。
    pub(super) fn retention(&self, f: &Form, changed: bool, cx: &Context<Self>) -> Div {
        let mut row = h_flex()
            .gap_2()
            .flex_wrap()
            .child(text("日志保留", 12., palette().sub))
            .child(
                self.select_policy(
                    "log-days",
                    Pick::Days(f.access.controls.days),
                    [0, 7, 30, 90, 180, 365]
                        .map(|n| {
                            (
                                Pick::Days(n),
                                if n == 0 {
                                    "仅按条数".into()
                                } else {
                                    format!("{n} 天")
                                },
                            )
                        })
                        .to_vec(),
                    cx,
                ),
            )
            .child(text(
                format!("约 {:.1} KB", self.ai.log_bytes as f64 / 1024.),
                12.,
                palette().dim,
            ))
            .child(spacer())
            .child(
                self.button(
                    "clear-records",
                    G::Trash,
                    if f.protect.clear {
                        "取消"
                    } else {
                        "清理已结束记录"
                    },
                    A::Ai(Op::Control(Pick::Clear)),
                    cx,
                )
                .disabled(changed || self.busy),
            );
        if f.protect.clear {
            row = row.child(
                self.button(
                    "clear-confirm",
                    G::Check,
                    "确认清理",
                    A::Ai(Op::Control(Pick::Confirm)),
                    cx,
                )
                .disabled(changed || self.busy),
            );
        }
        v_flex().gap_2().child(row).child(text("执行、审批和模型日志在保存设置和启动时按保留期清理。运行日志在「自动清理」设置。",12.,palette().dim)).when(f.protect.clear,|e|e.child(hint_box("确认后将永久清除全部已结束的执行、审批及模型调用记录，保留未完成任务、对话和用量。")))
    }
}
