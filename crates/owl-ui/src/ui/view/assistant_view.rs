use super::*;
mod answer;
use crate::{
    ai::{Kind, PRESETS, Totals},
    ui::assistant::{Form, KeyForm, Tab},
    ui::sessions::{AssistantTab, Chat, HistoryAction as H},
};
use gpui_kit::component::{
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};

fn panel() -> Div {
    surface().p_4().gap_3()
}
fn subtitle(label: impl Into<SharedString>) -> Div {
    text(label, 14., TEXT).font_weight(FontWeight::MEDIUM)
}

fn provider_icon(provider: &str, size: f32) -> Icon {
    let svg: &[u8] = match provider {
        "OpenAI" => include_bytes!("../../../../../assets/providers/openai.svg"),
        "DeepSeek" => include_bytes!("../../../../../assets/providers/deepseek.svg"),
        "豆包" => include_bytes!("../../../../../assets/providers/doubao.svg"),
        "通义千问" => include_bytes!("../../../../../assets/providers/qwen.svg"),
        _ => return icon(G::PlugZap, size),
    };
    Icon::default().data(svg).size(px(size))
}

fn usage_row(name: &str, provider: &str, active: bool, totals: &Totals) -> Div {
    h_flex()
        .gap_3()
        .child(provider_icon(provider, 22.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(subtitle(name.to_owned()).truncate().min_w_0())
                        .when(name != provider, |r| {
                            r.child(text(provider.to_owned(), 12., DIM).flex_shrink_0())
                        })
                        .when(active, |r| {
                            r.child(
                                text("使用中", 11., BAR)
                                    .bg(rgb(TEXT))
                                    .flex_shrink_0()
                                    .rounded(px(4.))
                                    .px_2()
                                    .py(px(1.)),
                            )
                        }),
                )
                .child(text(
                    format!(
                        "调用 {} 次  ·  失败 {} 次  ·  未报用量 {} 次",
                        totals.calls, totals.errors, totals.missing
                    ),
                    12.,
                    DIM,
                )),
        )
        .child(
            v_flex()
                .items_end()
                .gap_1()
                .child(subtitle(format!("{} Token", totals.tokens())))
                .child(text(
                    format!("输入 {}  /  输出 {}", totals.input, totals.output),
                    12.,
                    SUB,
                )),
        )
}

impl Owl {
    fn key_list(&self, f: &Form, cx: &Context<Self>) -> Div {
        let keys = &self.ai.settings.keys;
        let locked = self.busy || self.ai.testing;
        let mut content = v_flex().gap_3();
        let add = self
            .button("key-add", G::Plus, "添加 API Key", A::Ai(Op::Add), cx)
            .primary()
            .h(px(ACTION_HEIGHT))
            .px_3()
            .disabled(locked);
        if keys.is_empty() {
            return content.child(
                panel()
                    .items_center()
                    .py_8()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_center()
                            .size(px(44.))
                            .rounded_full()
                            .bg(rgb(HOVER))
                            .child(icon(G::KeyRound, 21.)),
                    )
                    .child(subtitle("添加第一条 API Key"))
                    .child(text(
                        "同一供应商可添加多条密钥，每次只启用一条。",
                        12.5,
                        SUB,
                    ))
                    .child(add),
            );
        }
        content = content
            .child(
                h_flex()
                    .gap_2()
                    .child(subtitle(format!("已保存的密钥  ·  {}", keys.len())))
                    .child(spacer())
                    .child(add),
            )
            .child(text(
                "切换成功后沿用全局模型权限。验证失败时，原密钥继续使用。",
                12.,
                DIM,
            ));
        let mut rows = panel().p_0().gap_0();
        for (i, c) in keys.iter().enumerate() {
            let active = self.ai.settings.selected(c);
            let removing = f.remove == Some(i);
            if i > 0 {
                rows = rows.child(line());
            }
            let info = v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(subtitle(c.name.clone()).truncate())
                        .when(active, |e| {
                            e.child(
                                text("使用中", 11., BAR)
                                    .bg(rgb(TEXT))
                                    .flex_shrink_0()
                                    .rounded(px(4.))
                                    .px_2()
                                    .py(px(1.)),
                            )
                        }),
                )
                .child(
                    text(
                        format!(
                            "{}   ·   {}{}",
                            c.provider,
                            c.model,
                            if active && self.ai.settings.effective().spam {
                                "   ·   自动分析"
                            } else {
                                ""
                            }
                        ),
                        12.,
                        DIM,
                    )
                    .truncate(),
                );
            let action = if active {
                self.button(("disable-key", i), G::Power, "停用", A::Ai(Op::Disable), cx)
            } else {
                self.button(
                    ("activate-key", i),
                    G::CircleCheck,
                    "验证并启用",
                    A::Ai(Op::Switch(i)),
                    cx,
                )
            };
            rows = rows.child(
                h_flex()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .child(provider_icon(&c.provider, 22.))
                    .child(info)
                    .child(action_cell(action.disabled(locked), 100.))
                    .child(
                        self.tool(
                            ("edit-key", i),
                            G::Pencil,
                            "编辑密钥",
                            A::Ai(Op::Edit(i)),
                            cx,
                        )
                        .disabled(locked),
                    )
                    .child(
                        self.tool(
                            ("remove-key", i),
                            G::Trash,
                            "删除密钥",
                            A::Ai(Op::RemoveKey(i)),
                            cx,
                        )
                        .disabled(locked),
                    ),
            );
            if removing {
                rows = rows.child(
                    h_flex()
                        .px_4()
                        .pb_3()
                        .gap_2()
                        .child(
                            text(
                                if active {
                                    "删除后将停用 AI，并清除这条本机密钥。"
                                } else {
                                    "同时清除这条本机密钥，不影响其他配置。"
                                },
                                12.,
                                SUB,
                            )
                            .flex_1(),
                        )
                        .child(self.button("keep-key", G::X, "取消", A::Ai(Op::Back), cx))
                        .child(
                            self.button(
                                "delete-key",
                                G::Trash,
                                "确认删除",
                                A::Ai(Op::ConfirmRemove),
                                cx,
                            )
                            .danger(),
                        ),
                );
            }
        }
        content.child(rows).child(text(
            "密钥由系统凭据库保管。验证仅发送测试文本，可能产生少量费用。",
            12.,
            DIM,
        ))
    }
    fn models_panel(&self, edit: &KeyForm, cx: &Context<Self>) -> Div {
        const SIZE: usize = 5;
        let query = edit.model_filter.read(cx).value().trim().to_lowercase();
        let items: Vec<_> = edit
            .models
            .iter()
            .enumerate()
            .filter(|(_, m)| m.to_lowercase().contains(&query))
            .collect();
        let n = items.len();
        let start = edit.offset.min(n.saturating_sub(1) / SIZE * SIZE);
        let mut panel = surface().p_2().gap_1().child(
            h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(control(&edit.model_filter)))
                .child(text(format!("{} 个模型", n), 12., SUB))
                .child(
                    self.tool(
                        "models-prev",
                        G::ChevronLeft,
                        "上一页模型",
                        A::Ai(Op::ModelPage(start.saturating_sub(SIZE))),
                        cx,
                    )
                    .disabled(start == 0),
                )
                .child(
                    self.tool(
                        "models-next",
                        G::ChevronRight,
                        "下一页模型",
                        A::Ai(Op::ModelPage(start + SIZE)),
                        cx,
                    )
                    .disabled(start + SIZE >= n),
                )
                .child(self.tool(
                    "models-hide",
                    G::X,
                    "收起模型列表",
                    A::Ai(Op::BrowseModels(false)),
                    cx,
                )),
        );
        for (i, id) in items.into_iter().skip(start).take(SIZE) {
            let checked = edit.model.read(cx).value().as_ref() == id.as_str();
            panel = panel.child(
                Button::new(("model-item", i))
                    .ghost()
                    .w_full()
                    .h(px(ACTION_HEIGHT))
                    .accessibility_label(id.clone())
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Ai(Op::PickModel(i)), w, cx)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(text(id.clone(), 13., TEXT).flex_1().min_w_0().truncate())
                            .when(checked, |r| r.child(icon(G::Check, 14.))),
                    ),
            );
        }
        panel.child(text(
            if n == 0 {
                "没有匹配的模型，可以手动填写模型 ID。"
            } else {
                "列表可能包含非对话模型，请选择支持 Chat Completions 的模型。"
            },
            12.,
            DIM,
        ))
    }
    fn key_editor(&self, edit: &KeyForm, cx: &Context<Self>) -> Div {
        let c = &edit.config;
        let exists = self.ai.settings.keys.iter().any(|p| p.id == c.id);
        let active = self.ai.settings.selected(c);
        let target = cx.entity().downgrade();
        let selected = c.provider.clone();
        let busy = self.busy || self.ai.testing;
        let picker = Button::new("key-template")
            .outline()
            .disabled(busy)
            .w_full()
            .h(px(ACTION_HEIGHT))
            .px_3()
            .accessibility_label("选择接入供应商")
            .child(provider_icon(&c.provider, 16.))
            .child(text(c.provider.clone(), 13., TEXT))
            .child(spacer())
            .child(icon(G::ChevronDown, 15.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(216.)).check_side(Side::Right);
                for (i, &(name, _, _)) in PRESETS.iter().enumerate() {
                    let view = target.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name)
                            .icon(provider_icon(name, 16.))
                            .checked(selected == name)
                            .on_click(move |_, w, cx| {
                                let _ = view
                                    .update(cx, |this, cx| this.act(A::Ai(Op::Provider(i)), w, cx));
                            }),
                    );
                }
                menu
            });
        let row = |title: &'static str, input: &Field| {
            form_row(title, FORM_LABEL, control(input).disabled(busy))
        };
        let card = panel()
            .child(row("密钥名称", &edit.alias))
            .child(form_row("接入供应商", FORM_LABEL, picker))
            .child(row("API 地址", &edit.endpoint))
            .child(row("API Key", &edit.key))
            .child(form_row(
                "模型 ID",
                FORM_LABEL,
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(control(&edit.model).disabled(busy)),
                    )
                    .when(!edit.models.is_empty(), |r| {
                        r.child(
                            self.tool(
                                "models-toggle",
                                G::ChevronDown,
                                "选择模型",
                                A::Ai(Op::BrowseModels(!edit.browsing)),
                                cx,
                            )
                            .disabled(busy),
                        )
                    })
                    .child(
                        self.button(
                            "fetch-models",
                            G::RefreshCw,
                            if edit.loading.is_some() {
                                "拉取中…"
                            } else if edit.models.is_empty() {
                                "拉取模型"
                            } else {
                                "刷新列表"
                            },
                            A::Ai(Op::FetchModels),
                            cx,
                        )
                        .outline()
                        .disabled(busy || edit.loading.is_some()),
                    ),
            ))
            .when(edit.browsing && !busy, |r| {
                r.child(form_row("", FORM_LABEL, self.models_panel(edit, cx)))
            })
            .child(text(
                match c.provider.as_str() {
                    "豆包" => "可填写火山方舟模型 ID 或接入点 ID（ep-…）。",
                    "通义千问" => "可使用百炼工作空间的兼容接口地址。",
                    _ => "支持 OpenAI Chat Completions 协议，基础地址和完整接口地址均可。",
                },
                12.,
                DIM,
            ))
            .child(text(
                if exists {
                    "更换供应商或 API 地址需重新填写密钥。启用后沿用全局模型权限。"
                } else {
                    "启用后沿用全局模型权限。验证只发送测试文本，可能产生少量费用。"
                },
                12.,
                DIM,
            ));
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        self.tool(
                            "key-back",
                            G::ChevronLeft,
                            "返回密钥列表",
                            A::Ai(Op::Back),
                            cx,
                        )
                        .disabled(busy),
                    )
                    .child(subtitle(if exists {
                        "编辑 API Key"
                    } else {
                        "添加 API Key"
                    })),
            )
            .child(card)
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        self.button(
                            "save-use",
                            G::CircleCheck,
                            if active {
                                "验证并保存"
                            } else {
                                "保存并启用"
                            },
                            A::Ai(Op::SaveActive),
                            cx,
                        )
                        .primary()
                        .h(px(ACTION_HEIGHT))
                        .disabled(busy),
                    )
                    .when(!active, |e| {
                        e.child(
                            self.button("save-standby", G::Save, "仅保存", A::Ai(Op::Save), cx)
                                .disabled(busy),
                        )
                    })
                    .child(
                        self.button("test-key", G::PlugZap, "测试连接", A::Ai(Op::Test), cx)
                            .disabled(busy),
                    )
                    .child(
                        self.button("cancel-key", G::X, "取消", A::Ai(Op::Back), cx)
                            .disabled(busy),
                    ),
            )
    }
    fn preferences_panel(&self, f: &Form, cx: &Context<Self>) -> Div {
        let changed = f.access != self.ai.settings.access;
        v_flex().gap_3().child(panel().child(subtitle("对话偏好")).child(line())
            .child(h_flex().gap_3().child(v_flex().gap_1().flex_1().min_w_0()
                .child(text("对话按需读取",13.5,TEXT))
                .child(text("普通提问时由模型请求读取已关联的邮件。总结和起草会直接提供已授权的内容。已有对话仍可能包含邮件信息。",12.,DIM)))
                .child(Switch::new("on-demand").checked(f.access.on_demand).disabled(self.busy).accessibility_label("对话按需读取")
                    .on_change(cx.listener(|this,_,w,cx|this.act(A::Ai(Op::OnDemand),w,cx))))))
        .child(hint_box("此选项不授予读取权限。请在「权限管理」中分别设置本机操作和模型数据访问。"))
        .child(h_flex().gap_2().child(self.button("prefs-policy",G::ShieldCheck,"权限管理",A::Ai(Op::PermissionsPage),cx).disabled(self.busy||changed))
            .child(spacer()).when(changed,|e|e.child(self.button("reset-pref",G::RotateCcw,"撤销更改",A::Ai(Op::ResetAccess),cx)))
            .child(self.button("save-pref",G::Save,"保存设置",A::Ai(Op::Save),cx).primary().disabled(self.busy||!changed)))
    }

    fn usage_panel(&self) -> Div {
        let settings = &self.ai.settings;
        let stats = &self.ai.stats;
        let mut card = panel().child(text("在「权限管理 → 消耗限制」设置每日和每月额度。",12.,DIM))
 .child(text("累计 Token", 12., DIM))
            .child(text(stats.tokens().to_string(), 28., TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(text("按 API Key 分别统计，包含连接测试。只计入服务返回的用量，实际费用以供应商账单为准。", 12., SUB));
        if settings.keys.is_empty() && stats.keys.is_empty() {
            card = card.child(line()).child(
                text(
                    "暂无密钥。添加 API Key 后，可在这里查看每条密钥的用量。",
                    13.,
                    DIM,
                )
                .py_3(),
            );
        }
        let zero = Totals::default();
        for key in &settings.keys {
            let totals = stats
                .keys
                .get(key.usage_id())
                .map(|u| &u.totals)
                .unwrap_or(&zero);
            card = card.child(line()).child(usage_row(
                &key.name,
                &key.provider,
                settings.selected(key),
                totals,
            ));
        }
        let mut other = panel().child(subtitle("已删除、已替换或未保存的密钥"));
        let mut has_other = false;
        for (id, usage) in &stats.keys {
            if !settings.keys.iter().any(|key| key.usage_id() == id) {
                has_other = true;
                other = other.child(line()).child(usage_row(
                    &usage.name,
                    &usage.provider,
                    false,
                    &usage.totals,
                ));
            }
        }
        let mut page = v_flex()
            .gap_3()
            .child(card)
            .when(has_other, |p| p.child(other));
        if !stats.legacy.is_empty() {
            let mut history = panel().child(subtitle("历史用量")).child(text(
                "旧版仅记录了供应商合计。这部分用量已计入累计 Token，无法拆分到具体密钥。",
                12.,
                SUB,
            ));
            for (provider, totals) in &stats.legacy {
                history = history
                    .child(line())
                    .child(usage_row(provider, provider, false, totals));
            }
            page = page.child(history);
        }
        page
    }

    pub(super) fn ai_settings(&self, f: &Form, cx: &Context<Self>) -> Div {
        let active = self.ai.settings.current();
        let mut tabs = h_flex().gap_1().flex_wrap();
        for (index, (tab, label)) in [
            (Tab::Model, "API Key 管理"),
            (Tab::Preferences, "偏好设置"),
            (Tab::Usage, "消耗统计"),
            (Tab::Logs, "调用日志"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                Button::new(("ai-tab", index))
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .ghost()
                    .label(label)
                    .disabled(self.busy || self.ai.testing)
                    .when(f.tab == tab, |b| b.primary())
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Ai(Op::Tab(tab)), w, cx)),
                    ),
            );
        }
        let current = active
            .map(|p| format!("使用中 · {}  /  {}", p.name, p.model))
            .unwrap_or_else(|| "未启用 API Key".into());
        let mut page = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(heading("AI 助手"))
                    .child(spacer())
                    .child(text(current, 12., SUB).truncate().max_w(px(380.))),
            )
            .child(tabs);
        match f.tab {
            Tab::Model => {
                page = page.child(if let Some(edit) = &f.edit {
                    self.key_editor(edit, cx)
                } else {
                    self.key_list(f, cx)
                });
            }
            Tab::Preferences => page = page.child(self.preferences_panel(f, cx)),
            Tab::Permissions => unreachable!(),
            Tab::Usage => page = page.child(self.usage_panel()),
            Tab::Logs => {
                let mut logs=panel().child(h_flex().gap_2().child(subtitle("最近 100 次调用")).child(spacer())
                    .child(self.button("clear-log",G::Trash,if f.confirm{"取消"}else{"清空日志"},A::Ai(Op::ClearLog),cx).disabled(self.ai.stats.logs.is_empty()))
                    .when(f.confirm,|e|e.child(self.button("do-clear",G::Check,"确认清空",A::Ai(Op::ConfirmClear),cx).danger())))
                    .child(text("仅保留本地调用信息，不记录邮件、对话、模型输出或密钥。清空日志不影响累计统计。",12.,SUB));
                if self.ai.stats.logs.is_empty() {
                    logs = logs.child(text("暂无调用记录", 13., DIM).py_4());
                }
                for log in &self.ai.stats.logs {
                    let count =
                        |v: Option<u64>| v.map(|x| x.to_string()).unwrap_or_else(|| "—".into());
                    logs = logs
                        .child(line())
                        .child(
                            h_flex()
                                .gap_2()
                                .child(provider_icon(&log.provider, 16.))
                                .child(subtitle(log.task.clone()))
                                .child(
                                    text(
                                        format!(
                                            "{}{} · {}",
                                            if log.key_name.is_empty() {
                                                String::new()
                                            } else {
                                                format!("{} · ", log.key_name)
                                            },
                                            log.provider,
                                            log.model
                                        ),
                                        12.,
                                        SUB,
                                    )
                                    .truncate()
                                    .flex_1()
                                    .min_w_0(),
                                )
                                .child(text(date(log.time, true), 11., DIM)),
                        )
                        .child(text(
                            format!(
                                "{}   ·   {} ms   ·   输入 {} / 输出 {} Token",
                                log.error.as_deref().unwrap_or("成功"),
                                log.ms,
                                count(log.input),
                                count(log.output)
                            ),
                            12.,
                            SUB,
                        ))
                        .when(!log.trace.run.is_empty(), |e| {
                            e.child(text(
                                format!(
                                    "{} · 第 {} 次 · 运行编号 {}",
                                    log.trace.source.map_or("调用", crate::ai::Source::label),
                                    log.trace.attempt,
                                    log.trace.run
                                ),
                                11.5,
                                DIM,
                            ))
                        })
                        .when(!log.trace.notice.is_empty(), |e| {
                            e.child(text(log.trace.notice.clone(), 12., STAR))
                        });
                }
                page = page.child(logs);
            }
        }
        if !f.message.is_empty() {
            page = page.child(
                h_flex()
                    .gap_2()
                    .child(text(f.message.clone(), 12.5, SUB).min_w_0().flex_1())
                    .when(self.ai.testing, |e| {
                        e.child(self.button(
                            "cancel-test",
                            G::X,
                            "取消验证",
                            A::Ai(Op::CancelTest),
                            cx,
                        ))
                    }),
            );
        }
        page
    }
    fn toolbox(&self, cx: &Context<Self>) -> impl IntoElement {
        use owl_app::automation::ReportType;
        let mut body=v_flex().id("toolbox").overflow_y_scroll().flex_1().min_h_0().p_4().gap_3()
            .child(h_flex().gap_2().child(heading("即时报告")).child(spacer())
                .child(self.button("tool-archive",G::Archive,"查看归档",A::Ai(Op::Archives),cx).outline().disabled(self.busy || self.editor.is_some())))
            .child(text("按当前视图和报告规则共同选中的邮箱分别生成。每份最多向当前模型发送 50 封邮件的时间、联系人、主题和正文片段，共 3,000 字以内，可能产生费用。仅运行本次，不改变定时设置。",12.,SUB));
        if self.ai.settings.current().is_none() {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(text("请先启用一条 API Key", 13., SUB))
                    .child(
                        self.button(
                            "tool-model",
                            G::Settings,
                            "模型设置",
                            A::Ai(Op::Settings),
                            cx,
                        )
                        .outline()
                        .disabled(self.busy || self.editor.is_some()),
                    ),
            );
        }
        if !self.ai.pending.is_empty() {
            body = body.child(self.approvals(false, cx));
        }
        let missing = ReportType::ThisWeek
            .rule()
            .missing(&self.ai.settings.access);
        if !missing.is_empty() {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(
                        text(format!("需要权限 · {}", missing.join("、")), 12., STAR)
                            .min_w_0()
                            .flex_1(),
                    )
                    .child(
                        self.button(
                            "tool-permissions",
                            G::ShieldCheck,
                            "权限管理",
                            A::Ai(Op::PermissionsPage),
                            cx,
                        )
                        .disabled(self.busy || self.editor.is_some()),
                    ),
            );
        }
        for (i, (ty, glyph, detail)) in [
            (
                ReportType::ThisWeek,
                G::CalendarDays,
                "本周一至今的收发邮件，整理进展、风险和后续计划。",
            ),
            (
                ReportType::Yesterday,
                G::Clock,
                "昨日未关联本机回复的星标、重要象限及重要客户来信。",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let accounts = self.report_accounts(ty);
            let label = if accounts.is_empty() {
                "当前视图没有符合报告范围的邮箱".into()
            } else {
                accounts
                    .iter()
                    .map(|a| a.address())
                    .collect::<Vec<_>>()
                    .join("、")
            };
            body = body.child(
                panel()
                    .bg(rgb(PAGE))
                    .p_3()
                    .flex_shrink_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(icon(glyph, 18.))
                            .child(subtitle(ty.kind().label()))
                            .child(spacer())
                            .child(
                                self.button(
                                    ("manual-report", i),
                                    G::Sparkles,
                                    "立即生成",
                                    A::Ai(Op::Report(ty)),
                                    cx,
                                )
                                .primary()
                                .disabled(
                                    self.busy
                                        || self.ai.reports_running
                                        || self.ai.testing
                                        || !missing.is_empty()
                                        || accounts.is_empty()
                                        || self.ai.settings.current().is_none(),
                                ),
                            ),
                    )
                    .child(text(detail, 13., SUB))
                    .child(text(label, 12., DIM)),
            );
        }
        body.when(!self.ai.report_message.is_empty(), |el| {
            el.child(text(self.ai.report_message.clone(), 13., TEXT))
        })
        .child(
            h_flex()
                .gap_2()
                .child(text("调整邮箱范围和定时计划", 12., DIM))
                .child(
                    self.button(
                        "tool-schedule",
                        G::Workflow,
                        "定时报告",
                        A::Ai(Op::ReportSettings),
                        cx,
                    )
                    .outline()
                    .disabled(self.busy || self.editor.is_some()),
                ),
        )
    }
    pub(super) fn chat_panel(&self, chat: &Chat, bottom: bool, cx: &Context<Self>) -> Div {
        let settings = &self.ai.settings;
        let active = settings.current();
        let Some(session) = self.ai.session(chat.id) else {
            return div();
        };
        let settings = &settings.scoped(
            session.mails.iter().map(|m| m.0.as_str()),
            crate::ai::Source::Assistant,
        );
        let waiting = session.pending || session.turns.is_none() || self.ai.testing || self.busy;
        let linked = !session.mails.is_empty();
        let multiple = session.mails.len() > 1;
        let unavailable = session
            .mails
            .iter()
            .any(|key| self.resolve_mail(key).is_none());
        let restricted =
            linked && active.is_some_and(|k| !settings.access.controls.privacy.permits(k));
        let attached = linked && !restricted && !unavailable && settings.available(Kind::Summary);
        let turns = session.turns();
        let reply = self.editor.is_none()
            && self
                .session_mail(session)
                .is_some_and(|m| !matches!(m.folder, Folder::Drafts | Folder::Trash))
            && settings.available(Kind::Reply);
        let items: Vec<_> = settings
            .keys
            .iter()
            .map(|c| {
                (
                    format!(
                        "{}  ·  {}  /  {}{}",
                        c.name,
                        c.provider,
                        c.model,
                        if settings.selected(c) && settings.effective().spam {
                            "  ·  自动分析"
                        } else {
                            ""
                        }
                    ),
                    settings.selected(c),
                    c.provider.clone(),
                )
            })
            .collect();
        let editing = self.editor.is_some();
        let target = cx.entity().downgrade();
        let picker = Button::new("chat-key")
            .small()
            .ghost()
            .h(px(ACTION_HEIGHT))
            .px_1()
            .disabled(waiting || (editing && items.is_empty()))
            .tooltip("验证并切换 API Key，沿用全局模型权限并开始新对话")
            .when_some(active, |b, c| b.child(provider_icon(&c.provider, 15.)))
            .child(
                text(
                    active
                        .map(|c| format!("{}  ·  {}", c.name, c.model))
                        .unwrap_or_else(|| "选择 API Key".into()),
                    12.,
                    SUB,
                )
                .max_w(px(if bottom {
                    155.
                } else if active.is_some() {
                    54.
                } else {
                    78.
                }))
                .truncate(),
            )
            .child(icon(G::ChevronDown, 14.))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu
                    .min_w(px(240.))
                    .max_h(px(320.))
                    .scrollable(true)
                    .check_side(Side::Right);
                for (i, (label, checked, provider)) in items.iter().enumerate() {
                    let view = target.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .icon(provider_icon(provider, 16.))
                            .checked(*checked)
                            .on_click(move |_, w, cx| {
                                let _ = view
                                    .update(cx, |this, cx| this.act(A::Ai(Op::Switch(i)), w, cx));
                            }),
                    );
                }
                if editing {
                    return menu;
                }
                if !items.is_empty() {
                    menu = menu.separator();
                }
                let view = target.clone();
                menu.item(
                    PopupMenuItem::new("管理 API Key…").on_click(move |_, w, cx| {
                        let _ = view.update(cx, |this, cx| this.act(A::Ai(Op::Settings), w, cx));
                    }),
                )
            });
        let tabs = || {
            let mut row = h_flex().gap_1();
            for (i, (tab, glyph, title)) in [
                (AssistantTab::Chat, G::MessageSquare, "对话"),
                (AssistantTab::History, G::Clock, "历史"),
                (AssistantTab::Toolbox, G::Grid2x2, "工具箱"),
            ]
            .into_iter()
            .enumerate()
            {
                row = row.child(
                    self.button(
                        ("assistant-tab", i),
                        glyph,
                        title,
                        A::Ai(Op::Panel(tab)),
                        cx,
                    )
                    .when(chat.tab == tab, |b| b.bg(rgb(ACTIVE)))
                    .disabled(self.busy || self.ai.testing),
                );
            }
            row
        };
        let top = bar()
            .px_2()
            .gap_1()
            .h(px(if bottom { 44. } else { 54. }))
            .child(icon(G::Sparkles, 16.))
            .child(
                text("AI 助手", 15., TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_shrink_0(),
            )
            .when(bottom, |e| e.child(tabs().ml_3()))
            .child(spacer())
            .child(picker)
            .child(self.tool(
                "chat-create",
                G::Plus,
                "新会话",
                A::Ai(Op::History(H::New)),
                cx,
            ))
            .when(!editing, |e| {
                e.child(self.tool(
                    "chat-settings",
                    G::Settings,
                    "管理 API Key 和权限",
                    A::Ai(Op::Settings),
                    cx,
                ))
            })
            .child(
                if self.ai.window.is_some() {
                    self.tool(
                        "dock-chat",
                        G::PanelLeft,
                        "停靠到邮件工作区",
                        A::Ai(Op::Dock),
                        cx,
                    )
                } else {
                    self.tool(
                        "detach-chat",
                        G::ExternalLink,
                        "在独立窗口打开",
                        A::Ai(Op::Detach),
                        cx,
                    )
                }
                .disabled(self.busy || self.ai.testing || chat.manage.is_some()),
            )
            .when(self.ai.window.is_none(), |e| {
                e.child(self.tool("close-chat", G::X, "收起 AI 助手", A::Ai(Op::Hide), cx))
            });
        let mut panel = v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(top)
            .when(!bottom, |e| {
                e.child(
                    tabs()
                        .px_3()
                        .py_2()
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(rgb(EDGE)),
                )
            });
        match chat.tab {
            AssistantTab::History => return panel.child(self.history_panel(chat, bottom, cx)),
            AssistantTab::Toolbox => return panel.child(self.toolbox(cx)),
            AssistantTab::Chat => {}
        }
        if let Some(review) = self
            .ai
            .chat_review
            .as_ref()
            .filter(|r| r.session == chat.id)
        {
            return panel.child(self.chat_confirmation(review, cx));
        }
        if let Some(search) = &chat.picker {
            return panel.child(self.mail_picker(chat, search, session, cx));
        }
        let mut context = self.mail_context(session, bottom, waiting, cx);
        if let Some(grant) = &self.ai.grant
            && grant.applies(session.id, &session.mails, grant.kind, self.ai.epoch)
        {
            context = context.child(
                h_flex()
                    .gap_1()
                    .child(text(format!("{} · 临时允许", grant.kind.label()), 12., SUB))
                    .child(spacer())
                    .child(self.button(
                        "revoke-session",
                        G::X,
                        "撤销",
                        A::Ai(Op::RevokeSession),
                        cx,
                    )),
            );
        }
        let mut feed = v_flex()
            .id("ai-conversation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&chat.scroll)
            .p_4()
            .when(bottom, |e| e.py_2())
            .gap_4();
        if session.turns.is_none() && chat.error.is_empty() {
            feed = feed.child(text("正在读取会话…", 13., DIM));
        }
        if turns.is_empty() && !waiting {
            let hint = if unavailable {
                "请先移除不可用邮件，或切换回原邮箱范围。"
            } else if linked && active.is_none() {
                "邮件已在本机关联。请先启用 API Key，并在权限管理中允许「读取邮件」和「对话邮件数据」。"
            } else if linked && !attached {
                "尚未授权读取邮件。现在提问只会发送对话内容。"
            } else if active.is_none() {
                "请先添加并启用一条 API Key。你可以单独授权读取邮件和起草回复。"
            } else if !settings.available(Kind::Summary) {
                "可以直接提问。要总结当前邮件，请在权限管理中允许读取邮件和对话邮件数据。"
            } else if !attached {
                "直接提问，或附带当前邮件后开始分析。"
            } else if multiple {
                "可以综合总结、对比各封邮件，或按编号提问。正文合计最多 12,000 字，不含附件。"
            } else {
                "总结邮件、整理待办，或告诉我你想怎样回复。"
            };
            feed = feed.child(
                v_flex()
                    .items_center()
                    .gap_3()
                    .flex_shrink_0()
                    .when(bottom, |e| e.gap_1())
                    .when(!bottom, |e| e.py_4().child(img("owl.png").size(px(44.))))
                    .child(heading("需要我帮你处理什么？"))
                    .child(text(hint, 13., SUB).max_w(px(410.)).text_center())
                    .when(!editing && !settings.available(Kind::Summary), |e| {
                        e.child(
                            self.button(
                                "setup-chat",
                                G::Settings,
                                if active.is_none() {
                                    "设置 API Key"
                                } else {
                                    "设置读取权限"
                                },
                                A::Ai(if active.is_none() {
                                    Op::Settings
                                } else {
                                    Op::PermissionsPage
                                }),
                                cx,
                            )
                            .outline(),
                        )
                    }),
            );
        }
        // 仅在当前会话内复用排版。输入和窗口调整时无需反复解析整个历史。
        let mut answers = chat.answers.borrow_mut();
        answers.resize_with(turns.len(), Default::default);
        for (i, t) in turns.iter().enumerate() {
            let (source, nodes) = &mut answers[i];
            if source != &t.answer {
                *nodes = answer::format_answer(&t.answer);
                source.clone_from(&t.answer);
            }
            let mut row = v_flex()
                .min_w_0()
                .w_full()
                .flex_shrink_0()
                .gap_2()
                .child(
                    h_flex().justify_end().child(
                        text(t.ask.clone(), 13., TEXT)
                            .max_w(px(460.))
                            .min_w_0()
                            .bg(rgb(ACTIVE))
                            .rounded_lg()
                            .p_3(),
                    ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(icon(G::Sparkles, 14.).text_color(rgb(SUB)))
                        .child(
                            text(format!("{}  ·  {}", t.key_name, t.model), 12., DIM)
                                .flex_1()
                                .truncate()
                                .min_w_0(),
                        )
                        .child(text(date(t.time, true), 11., DIM)),
                );
            if let Some(items) = &t.proposals {
                row = row.child(content_preview::reading::answer_nodes(nodes));
                if !items.is_empty() {
                    row = row.child(self.suggestions(i, items, cx));
                }
            } else if !t.answer.is_empty() {
                row = row
                    .child(content_preview::reading::answer_nodes(nodes))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(self.button(
                                ("copy-answer", i),
                                G::Copy,
                                "复制",
                                A::Ai(Op::Copy(i)),
                                cx,
                            ))
                            .when(reply && session.can_reply_to(i), |e| {
                                e.child(
                                    self.button(
                                        ("draft-answer", i),
                                        G::Reply,
                                        "放入回复草稿",
                                        A::Ai(Op::Draft(i)),
                                        cx,
                                    )
                                    .outline(),
                                )
                            }),
                    );
            } else if session.pending && i + 1 == turns.len() {
                row = row.child(text("正在生成…", 13., DIM));
            } else {
                row = row.child(
                    h_flex()
                        .gap_2()
                        .child(text(
                            t.error.clone().unwrap_or_else(|| "上次请求已中断".into()),
                            12.,
                            SUB,
                        ))
                        .child(
                            self.button(
                                ("reuse", i),
                                G::RotateCcw,
                                "重新编辑",
                                A::Ai(Op::History(H::Reuse(i))),
                                cx,
                            )
                            .disabled(waiting || active.is_none()),
                        ),
                );
            }
            feed = feed.child(row);
        }
        if let (Some(last), Some(key)) = (turns.last(), active)
            && (session.context_turns().is_empty() || !last.compatible(key, attached))
        {
            feed = feed.child(
                text(
                    "模型、密钥或邮件上下文已变更。上方历史仅供查阅，不会随下一次提问发送。",
                    12.,
                    DIM,
                )
                .text_center()
                .py_2(),
            );
        }
        let mut input = v_flex()
            .p_3()
            .gap_2()
            .when(bottom, |e| e.py_2().gap_1())
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(EDGE));
        if restricted {
            input = input.child(text(
                "数据保护禁止向此模型提供邮件。请切换模型或移除关联邮件。",
                12.,
                STAR,
            ));
        }
        if let Some(k) = active {
            let status = self.ai.ledger.status(
                &settings.access.controls,
                k.usage_id(),
                false,
                &crate::ai::day(Local::now().timestamp()),
            );
            if !status.message.is_empty() {
                input = input.child(text(status.message, 12., STAR));
            }
        }
        if !chat.error.is_empty() {
            input = input.child(text(chat.error.clone(), 12., SUB));
        }
        if attached {
            input = input.child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        self.button(
                            "summary",
                            G::FileText,
                            if multiple {
                                "综合总结"
                            } else {
                                "总结邮件"
                            },
                            A::Ai(Op::Ask(Kind::Summary)),
                            cx,
                        )
                        .outline()
                        .disabled(waiting),
                    )
                    .when(!multiple, |e| {
                        e.child(
                            self.button(
                                "tasks",
                                G::Check,
                                "提取待办",
                                A::Ai(Op::Ask(Kind::Tasks)),
                                cx,
                            )
                            .outline()
                            .disabled(waiting),
                        )
                    })
                    .when(reply, |e| {
                        e.child(
                            self.button(
                                "reply-ai",
                                G::Reply,
                                "起草回复",
                                A::Ai(Op::Ask(Kind::Reply)),
                                cx,
                            )
                            .outline()
                            .disabled(waiting),
                        )
                    }),
            );
        }
        input = input.child(
            h_flex()
                .gap_2()
                .child(
                    div().min_w_0().flex_1().child(
                        control(&chat.input)
                            .disabled(waiting || active.is_none() || unavailable || restricted),
                    ),
                )
                .child(
                    self.button("send-chat", G::Send, "提问", A::Ai(Op::Ask(Kind::Chat)), cx)
                        .primary()
                        .disabled(waiting || active.is_none() || unavailable || restricted),
                ),
        );
        if bottom {
            panel = panel.child(
                h_flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(feed.min_w_0())
                    .child(
                        v_flex()
                            .id("bottom-chat-actions")
                            .w(px(352.))
                            .min_h_0()
                            .overflow_y_scroll()
                            .border_l_1()
                            .border_color(rgb(EDGE))
                            .child(context)
                            .child(input),
                    ),
            );
        } else {
            panel = panel.child(context).child(feed).child(input);
        }
        panel
    }
}
