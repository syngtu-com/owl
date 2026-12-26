//! 组织模型配置、用量统计与助手对话界面。
//! @author Andersen
use super::*;
use crate::{
    ai::{Kind, PRESETS, Totals},
    ui::assistant::{Form, KeyForm, Tab},
    ui::sessions::{AssistantTab, Chat, HistoryAction as H},
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
pub(super) use owl_render::markdown as answer;

/// 构造助手面板的统一容器。
fn panel() -> Div {
    surface().p_4().gap_3()
}
/// 提供分组标题和补充说明。
fn subtitle(label: impl Into<SharedString>) -> Div {
    text(label, 14., palette().text).font_weight(FontWeight::MEDIUM)
}

/// 按模型服务商选择图标。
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

/// 显示单个连接的计量摘要。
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
                            r.child(text(provider.to_owned(), 12., palette().dim).flex_shrink_0())
                        })
                        .when(active, |r| {
                            r.child(
                                text("使用中", 11., palette().bar)
                                    .bg(rgb(palette().text))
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
                    palette().dim,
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
                    palette().sub,
                )),
        )
}

impl Owl {
    /// 列出已配置的模型连接。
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
                            .bg(rgb(palette().hover))
                            .child(icon(G::KeyRound, 21.)),
                    )
                    .child(subtitle("添加第一条 API Key"))
                    .child(text(
                        "同一供应商可添加多条密钥，每次只启用一条。",
                        12.5,
                        palette().sub,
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
                palette().dim,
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
                                text("使用中", 11., palette().bar)
                                    .bg(rgb(palette().text))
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
                        palette().dim,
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
                                palette().sub,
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
            "密钥在本机加密保存。验证仅发送测试文本，可能产生少量费用。",
            12.,
            palette().dim,
        ))
    }
    /// 展示模型检索与选择列表。
    fn models_panel(&self, edit: &KeyForm, cx: &Context<Self>) -> Div {
        /// 每页展示的模型数量。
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
                .child(text(format!("{} 个模型", n), 12., palette().sub))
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
                            .child(
                                text(id.clone(), 13., palette().text)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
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
            palette().dim,
        ))
    }
    /// 编辑服务地址、模型与认证参数。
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
            .child(text(c.provider.clone(), 13., palette().text))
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
                palette().dim,
            ))
            .child(text(
                if exists {
                    "更换供应商或 API 地址需重新填写密钥。启用后沿用全局模型权限。"
                } else {
                    "启用后沿用全局模型权限。验证只发送测试文本，可能产生少量费用。"
                },
                12.,
                palette().dim,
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
    /// 按连接展示调用及令牌统计。
    fn usage_panel(&self) -> Div {
        let settings = &self.ai.settings;
        let stats = &self.ai.stats;
        let mut card = panel()
 .child(text("累计 Token", 12., palette().dim))
            .child(text(stats.tokens().to_string(), 28., palette().text).font_weight(FontWeight::SEMIBOLD))
            .child(text("按 API Key 分别统计，包含连接测试。只计入服务返回的用量，实际费用以供应商账单为准。", 12., palette().sub));
        if settings.keys.is_empty() && stats.keys.is_empty() {
            card = card.child(line()).child(
                text(
                    "暂无密钥。添加 API Key 后，可在这里查看每条密钥的用量。",
                    13.,
                    palette().dim,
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
                palette().sub,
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

    /// 组装助手设置及各个子页面。
    pub(super) fn ai_settings(&self, f: &Form, cx: &Context<Self>) -> Div {
        let active = self.ai.settings.current();
        let mut tabs = section_tabs();
        for (index, (tab, label)) in [
            (Tab::Model, "API Key 管理"),
            (Tab::Translation, "翻译"),
            (Tab::Usage, "用量与限额"),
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
                    .when(f.tab == tab, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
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
                    .child(text(current, 12., palette().sub).truncate().max_w(px(380.))),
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
            Tab::Permissions | Tab::Retention => unreachable!(),
            Tab::Translation => {
                let mut styles = h_flex().flex_wrap().gap_1();
                for (n, style) in crate::ai::TranslationStyle::ALL.into_iter().enumerate() {
                    styles = styles.child(
                        Button::new(("translation-style", n))
                            .small()
                            .ghost()
                            .label(style.label())
                            .disabled(self.busy)
                            .when(style == f.style, |b| {
                                b.bg(rgb(palette().selected))
                                    .text_color(rgb(palette().accent))
                            })
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Ai(Op::Style(style)), w, cx)
                            })),
                    );
                }
                page=page.child(panel().child(subtitle("翻译风格")).child(styles).child(line()).child(subtitle("中英文固定译法"))
                    .when_some(f.terms.as_ref(),|e,input|e.child(control(input).disabled(self.busy)))
                    .child(text("每对写作 中文=English，用分号分隔，最多 32 对。仅在本机双向匹配完整标题或短句，单段重译不套用。",12.,palette().sub))
                    .child(text("设置对所有邮箱生效。词表以普通设置保存在本机，请勿填写敏感信息。",12.,palette().dim)))
                    .child(h_flex().child(self.button("save-translation",G::Save,"保存设置",A::Ai(Op::Save),cx).primary().disabled(self.busy)));
            }
            Tab::Usage => {
                page = page
                    .child(self.budget_page(f, cx))
                    .when(f.edited(&self.ai.settings, cx), |e| {
                        e.child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .child(text("限额有未保存的更改", 12., palette().star))
                                .child(spacer())
                                .child(
                                    self.button(
                                        "reset-limits",
                                        G::RotateCcw,
                                        "撤销更改",
                                        A::Ai(Op::ResetAccess),
                                        cx,
                                    )
                                    .disabled(self.busy),
                                )
                                .child(
                                    self.button(
                                        "save-limits",
                                        G::Save,
                                        "保存限额",
                                        A::Ai(Op::Save),
                                        cx,
                                    )
                                    .primary()
                                    .disabled(self.busy),
                                ),
                        )
                    })
                    .child(self.usage_panel());
            }
            Tab::Logs => {
                let mut logs = panel()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(subtitle("最近 100 次调用"))
                            .child(spacer())
                            .child(self.button(
                                "manage-calls",
                                G::HardDrive,
                                "存储管理",
                                A::Storage(StorageAction::Show),
                                cx,
                            )),
                    )
                    .child(text(
                        "仅保留本地调用信息，不记录邮件、对话、模型输出或密钥。",
                        12.,
                        palette().sub,
                    ));
                if self.ai.stats.logs.is_empty() {
                    logs = logs.child(text("暂无调用记录", 13., palette().dim).py_4());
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
                                        palette().sub,
                                    )
                                    .truncate()
                                    .flex_1()
                                    .min_w_0(),
                                )
                                .child(text(date(log.time, true), 11., palette().dim)),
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
                            palette().sub,
                        ))
                        .when_some(log.trace.preparation_ms, |e, ms| {
                            let detail = match log.trace.reused_segments {
                                Some(n) if n > 0 => {
                                    format!("本机处理 {ms} ms · 复用 {n} 段固定译文")
                                }
                                _ => format!("本机处理 {ms} ms"),
                            };
                            let e = e.child(text(detail, 11.5, palette().dim));
                            // Keep ordinary entries compact. Only expose the breakdown for slow or interrupted setup.
                            if (ms >= 500 || log.trace.blocked)
                                && let Some(t) = log.trace.timing
                            {
                                use crate::ai::SetupWait;
                                let sync = match log.trace.sync_active {
                                    Some(true) => "启动翻译时正在同步",
                                    Some(false) => "启动翻译时未同步",
                                    None => "同步状态未知",
                                };
                                let stages = match t.waiting {
                                    Some(SetupWait::Credential) => "等待凭据".into(),
                                    Some(SetupWait::Client) => "等待网络客户端".into(),
                                    _ => format!(
                                        "排队 {} ms · 凭据 {} ms · 客户端 {} ms",
                                        t.queue_ms, t.credential_ms, t.client_ms
                                    ),
                                };
                                let e=e.child(text(format!("{sync} · {stages}"), 11.5, palette().dim));
                                if let (Some(db),Some(master))=(t.vault_db_ms,t.vault_unlock_ms){
                                    let read=t.record_us.map_or_else(||"未完成".into(), |n| format!("{n} μs"));
                                    e.child(text(format!("本次会话初始化 · 打开库 {db} ms · 解锁和校验 {master} ms · 本次读取 {read}"),11.5,palette().dim))
                                } else {e}
                            } else {
                                e
                            }
                        })
                        .when(!log.trace.run.is_empty(), |e| {
                            e.child(text(
                                format!(
                                    "{} · 第 {} 次 · 运行编号 {}",
                                    log.trace.source.map_or("调用", crate::ai::Source::label),
                                    log.trace.attempt,
                                    log.trace.run
                                ),
                                11.5,
                                palette().dim,
                            ))
                        })
                        .when(!log.trace.notice.is_empty(), |e| {
                            e.child(text(log.trace.notice.clone(), 12., palette().star))
                        });
                }
                page = page.child(logs);
            }
        }
        if !f.message.is_empty() {
            page = page.child(
                h_flex()
                    .gap_2()
                    .child(
                        text(f.message.clone(), 12.5, palette().sub)
                            .min_w_0()
                            .flex_1(),
                    )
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
    /// 提供按授权可用的快捷入口。
    fn toolbox(&self, cx: &Context<Self>) -> impl IntoElement {
        let mut body = v_flex()
            .id("toolbox")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .p_3()
            .gap_2();
        let disabled = self.busy || self.editor.is_some();
        let mut reports = h_flex().flex_wrap().gap_2().items_stretch();
        for (id, g, title, description, ty) in [
            (
                "weekly",
                G::CalendarDays,
                "本周工作报告",
                "进展、风险和下一步",
                owl_app::automation::ReportType::ThisWeek,
            ),
            (
                "daily",
                G::Clock,
                "昨日重要邮件汇总",
                "昨天仍未处理的重要来信",
                owl_app::automation::ReportType::Yesterday,
            ),
        ] {
            reports = reports.child(
                h_flex()
                    .id(id)
                    .accessibility_id(title)
                    .flex_1()
                    .min_w(px(210.))
                    .gap_3()
                    .px_3()
                    .py_3()
                    .rounded(px(9.))
                    .border_1()
                    .border_color(rgb(palette().edge))
                    .bg(rgb(palette().list))
                    .when(!disabled, |e| {
                        e.cursor_pointer()
                            .hover(|e| e.bg(rgb(palette().hover)))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Ai(Op::Report(ty)), w, cx)
                            }))
                    })
                    .when(disabled, |e| e.opacity(0.55))
                    .child(icon(g, 18.).text_color(rgb(palette().accent)))
                    .child(
                        v_flex()
                            .gap_1()
                            .min_w_0()
                            .flex_1()
                            .child(subtitle(title))
                            .child(text(description, 12., palette().dim)),
                    )
                    .child(icon(G::ChevronRight, 14.).text_color(rgb(palette().sub))),
            );
        }
        body = body
            .child(text("选择报告，再确认邮箱范围", 12., palette().sub))
            .child(reports)
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        self.button(
                            "library",
                            G::FileText,
                            "查看智能报告",
                            A::Ai(Op::Reports),
                            cx,
                        )
                        .disabled(disabled),
                    )
                    .child(
                        self.button(
                            "timing",
                            G::Settings,
                            "定时设置",
                            A::Ai(Op::ReportSettings),
                            cx,
                        )
                        .disabled(disabled),
                    ),
            );
        use crate::ai::HistorySkill;
        let running = self.ai.history_run.is_some();
        let preview = self.ai.history_preview.is_some();
        let locked = disabled || running || self.ai.schedule.running();
        let mut tools = h_flex().gap_2().flex_wrap();
        for (key, g, skill) in [
            ("tool-quadrant", G::Grid2x2, HistorySkill::Quadrant),
            ("tool-extract", G::Check, HistorySkill::Extract),
        ] {
            tools = tools.child(
                self.button(key, g, skill.label(), A::Ai(Op::HistoryPreview(skill)), cx)
                    .disabled(locked),
            );
        }
        let mut history = panel()
            .child(subtitle("处理历史收件"))
            .child(text(
                "当前邮箱视图 · 每次最多 50 封，跳过已处理和受限邮件。不改变自动化开关。",
                12.,
                palette().sub,
            ))
            .child(tools);
        if !self.ai.history_status.is_empty() {
            history = history.child(text(self.ai.history_status.clone(), 12., palette().sub));
        }
        if running || preview {
            let mut actions = h_flex().gap_2().flex_wrap();
            if preview {
                history=history.child(text("按收件规则权限提供发件人、主题和正文片段，可能产生费用。安全检查和逐项审批仍生效。",12.,palette().sub));
                actions = actions.child(
                    self.button(
                        "history-start",
                        G::Check,
                        "确认处理",
                        A::Ai(Op::HistoryStart),
                        cx,
                    )
                    .primary()
                    .disabled(locked),
                );
            }
            history = history.child(actions.child(self.button(
                "history-stop",
                G::X,
                if running {
                    "停止后续处理"
                } else {
                    "取消"
                },
                A::Ai(Op::HistoryCancel),
                cx,
            )));
        }
        body.child(history).child(self.approval_link(false, cx))
    }
    /// 组合对话内容、邮件上下文和输入区。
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
        let reply = self.page.is_none()
            && self.editor.is_none()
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
        // 避免助手头部的设置入口覆盖正在填写的凭据及登录表单。
        let editing =
            self.editor.is_some() || matches!(self.page, Some(Page::Edit(_) | Page::Ai(_)));
        let target = cx.entity().downgrade();
        let picker = Button::new("chat-key")
            .small()
            .ghost()
            .h(px(ACTION_HEIGHT))
            .px_1()
            .disabled(
                waiting || matches!(self.page, Some(Page::Ai(_))) || (editing && items.is_empty()),
            )
            .tooltip("验证并切换 API Key，沿用全局模型权限并开始新对话")
            .when_some(active, |b, c| b.child(provider_icon(&c.provider, 15.)))
            .child(
                text(
                    active
                        .map(|c| format!("{}  ·  {}", c.name, c.model))
                        .unwrap_or_else(|| "选择 API Key".into()),
                    12.,
                    palette().sub,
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
                (AssistantTab::Guide, G::Info, "设置指南"),
            ]
            .into_iter()
            .enumerate()
            {
                if tab == AssistantTab::Guide && self.page.is_none() && chat.tab != tab {
                    continue;
                }
                row = row.child(
                    self.button(
                        ("assistant-tab", i),
                        glyph,
                        title,
                        A::Ai(Op::Panel(tab)),
                        cx,
                    )
                    .when(chat.tab == tab, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .disabled(self.busy || self.ai.testing),
                );
            }
            row
        };
        let top = bar()
            .px_2()
            .gap_1()
            .h(px(if bottom { 44. } else { BAR_HEIGHT }))
            .child(icon(G::Sparkles, 16.).text_color(rgb(palette().accent)))
            .child(
                text("AI 助手", 15., palette().text)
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
                e.child(
                    Button::new("minimize-chat")
                        .small()
                        .ghost()
                        .size(px(28.))
                        .p_0()
                        .child(icon(G::ChevronDown, 15.))
                        .tooltip("折叠到窗口底部")
                        .accessibility_label("折叠助手")
                        .on_click(cx.listener(|this, _, w, cx| {
                            if let Some(c) = this.ai.chat.as_mut() {
                                c.minimized = true;
                            }
                            this.focus.focus(w, cx);
                            cx.notify()
                        })),
                )
                .child(self.tool(
                    "close-chat",
                    G::X,
                    "收起 AI 助手",
                    A::Ai(Op::Hide),
                    cx,
                ))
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
                        .border_color(rgb(palette().edge)),
                )
            });
        match chat.tab {
            AssistantTab::Guide => {
                return panel.when_some(chat.guide.as_ref(), |p, g| {
                    p.child(self.guide_view(g, bottom, cx))
                });
            }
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
                    .child(text(
                        format!("{} · 临时允许", grant.kind.label()),
                        12.,
                        palette().sub,
                    ))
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
            .when(turns.len() > 12, |e| {
                e.on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            })
            .p_4()
            .when(bottom, |e| e.py_2())
            .gap_4();
        if session.turns.is_none() && chat.error.is_empty() {
            feed = feed.child(text("正在读取会话…", 13., palette().dim));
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
                    .child(text(hint, 13., palette().sub).max_w(px(410.)).text_center())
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
        // 只有消息行与滚动子项一一对应时才使用已测高度，保留前后两条缓冲区。
        let first = chat.scroll.top_item().saturating_sub(2);
        let last = chat.scroll.bottom_item().saturating_add(2);
        for (i, t) in turns.iter().enumerate() {
            if turns.len() > 12
                && i + 1 < turns.len()
                && !(first..=last).contains(&i)
                && let Some(bounds) = chat.scroll.bounds_for_item(i)
                && bounds.size.height > px(0.)
            {
                answers[i] = Default::default();
                feed = feed.child(div().w_full().flex_shrink_0().h(bounds.size.height));
                continue;
            }
            let (source, display) = &mut answers[i];
            let partial = if session.pending && i + 1 == turns.len() && t.answer.is_empty() {
                chat.preview
                    .as_ref()
                    .map(|(_, s)| s.as_str())
                    .unwrap_or_default()
            } else {
                ""
            };
            let full = if partial.is_empty() {
                t.answer.as_str()
            } else {
                partial
            };
            let long =
                partial.is_empty() && (full.len() > 12288 || full.lines().take(161).count() > 160);
            let expanded = chat.expanded.borrow().contains(&i);
            let visible = if long && !expanded {
                let limit = full.floor_char_boundary(3072.min(full.len()));
                let cut = full[..limit]
                    .match_indices('\n')
                    .nth(48)
                    .map_or(limit, |(n, _)| n);
                &full[..cut]
            } else {
                full
            };
            if source != visible {
                *display = answer::prepare(visible);
                *source = visible.to_owned();
            }
            let mut row = v_flex()
                .min_w_0()
                .w_full()
                .flex_shrink_0()
                .gap_2()
                .child(
                    h_flex().justify_end().child(
                        text(t.ask.clone(), 13., palette().text)
                            .max_w(relative(0.88))
                            .min_w_0()
                            .bg(rgb(palette().selected))
                            .rounded_lg()
                            .p_3(),
                    ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(icon(G::Sparkles, 14.).text_color(rgb(palette().sub)))
                        .child(
                            text(
                                format!("{}  ·  {}", t.key_name, t.model),
                                12.,
                                palette().dim,
                            )
                            .flex_1()
                            .truncate()
                            .min_w_0(),
                        )
                        .child(text(date(t.time, true), 11., palette().dim)),
                );
            if !source.is_empty() {
                row = row.child(answer::view(
                    document_colors(),
                    chat.id,
                    i,
                    source,
                    display.as_ref(),
                ));
            }
            if long {
                let id = chat.id;
                row = row.child(
                    Button::new(("expand-answer", i))
                        .small()
                        .ghost()
                        .label(if expanded {
                            "收起回答"
                        } else {
                            "展开完整回答"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(chat) = this.ai.chat.as_ref().filter(|c| c.id == id) {
                                let mut open = chat.expanded.borrow_mut();
                                if !open.remove(&i) {
                                    open.insert(i);
                                }
                                cx.notify();
                            }
                        })),
                );
            }
            if !t.sources.is_empty() && !bottom && t.sources != session.mails {
                row = row.child(text(
                    format!("历史关联 {} 封 · 未自动附带", t.sources.len()),
                    11.,
                    palette().dim,
                ));
            }
            for (j, key) in t.sources.iter().enumerate() {
                let Some(mail) = self.resolve_mail(key) else {
                    continue;
                };
                let add = !session.linked(mail);
                let Some(idx) = self.mails.iter().position(|m| std::ptr::eq(m, mail)) else {
                    continue;
                };
                if !add && self.selected_mail().is_some_and(|s| std::ptr::eq(s, mail)) {
                    continue;
                }
                row = row.child(
                    h_flex()
                        .gap_1()
                        .child(
                            text(mail.title().to_string(), 12., palette().sub)
                                .min_w_0()
                                .truncate()
                                .flex_1(),
                        )
                        .child(
                            self.tool(
                                ("turn-original", i * crate::ai::MAX_CHAT_MAILS + j),
                                G::Mail,
                                "查看原信",
                                A::Ai(Op::History(H::Original(i, j))),
                                cx,
                            )
                            .disabled(self.editor.is_some()),
                        )
                        .when(add, |r| {
                            r.child(
                                self.button(
                                    ("turn-attach", i * crate::ai::MAX_CHAT_MAILS + j),
                                    G::Paperclip,
                                    "重新附带",
                                    A::Ai(Op::History(H::ToggleMail(idx))),
                                    cx,
                                )
                                .disabled(
                                    waiting || session.mails.len() >= crate::ai::MAX_CHAT_MAILS,
                                ),
                            )
                        }),
                );
            }
            if let Some(items) = &t.proposals {
                if !items.is_empty() {
                    row = row.child(self.suggestions(i, items, cx));
                }
            } else if !t.answer.is_empty() {
                row = row.child(
                    h_flex()
                        .gap_2()
                        .child(self.button(
                            ("copy-answer", i),
                            G::Copy,
                            if t.action == Kind::TranslateMail.label() {
                                "复制译文"
                            } else {
                                "复制"
                            },
                            A::Ai(Op::Copy(i)),
                            cx,
                        ))
                        .when(
                            reply
                                && session.can_reply_to(i)
                                && (t.action == Kind::Reply.label()
                                    || t.action == Kind::Chat.label()
                                    || (t.action.is_empty()
                                        && ![Kind::Summary, Kind::TranslateMail]
                                            .iter()
                                            .any(|k| t.ask.starts_with(k.label())))),
                            |e| {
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
                            },
                        ),
                );
            } else if session.pending && i + 1 == turns.len() {
                row = row.child(text("正在生成…", 13., palette().dim));
            } else {
                row = row.child(
                    h_flex()
                        .gap_2()
                        .child(text(
                            t.error.clone().unwrap_or_else(|| "上次请求已中断".into()),
                            12.,
                            palette().sub,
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
                    palette().dim,
                )
                .text_center()
                .py_2(),
            );
        }
        let mut input = v_flex()
            .p_2()
            .gap_2()
            .when(bottom, |e| e.py_2().gap_1())
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(palette().edge));
        if restricted {
            input = input.child(text(
                "数据保护禁止向此模型提供邮件。请切换模型或移除关联邮件。",
                12.,
                palette().star,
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
                input = input.child(text(status.message, 12., palette().star));
            }
        }
        if !chat.error.is_empty() {
            input = input.child(text(chat.error.clone(), 12., palette().sub));
        }
        let reader_has_actions = self.ai.window.is_none()
            && self.checked.is_none()
            && self.selected_mail().is_some_and(|m| {
                !m.restricted()
                    && !matches!(m.folder, Folder::Trash | Folder::Spam | Folder::Drafts)
                    && session.mails.as_slice() == [crate::store::chats::mail_ref(m)]
                    && self.ai.settings.available(Kind::Summary)
            });
        if attached && reader_has_actions {
            input = input.child(self.button(
                "chat-more",
                G::ChevronDown,
                if chat.shortcuts {
                    "收起对话操作"
                } else {
                    "在会话中处理"
                },
                A::Ai(Op::Shortcuts),
                cx,
            ));
        }
        if attached && (!reader_has_actions || chat.shortcuts) {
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
                    .when(multiple,|e|{
                        let locked=waiting||!chat.input.read(cx).value().trim().is_empty();
                        e.child(self.button("compare",G::ListTodo,"对比分析",A::Ai(Op::History(H::Prefill("请按主题对比这些邮件，列出共识、差异、进展与风险，并标注来源邮件编号。"))),cx).disabled(locked))
                         .child(self.button("collect",G::Check,"汇总待办",A::Ai(Op::History(H::Prefill("请汇总这些邮件中的待办，按事项去重，列出负责人、截止时间和来源邮件编号。"))),cx).disabled(locked))
                    })
                    .when(!multiple, |e| {
                        e.child(
                            self.button(
                                "translate-mail",
                                G::Languages,
                                self.session_mail(session).map_or("翻译邮件",|m|crate::ai::Language::suggest(&m.body).action()),
                                A::Ai(Op::Ask(Kind::TranslateMail)),
                                cx,
                            )
                            .outline()
                            .disabled(waiting),
                        )
                        .child(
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
        let composer = v_flex().flex_shrink_0().px_2().pb_2().child(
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
                            .border_l_1()
                            .border_color(rgb(palette().edge))
                            .child(
                                v_flex()
                                    .id("context-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(context)
                                    .child(input),
                            )
                            .child(composer),
                    ),
            );
        } else {
            panel = panel
                .child(context)
                .child(feed)
                .child(
                    div()
                        .id("assistant-options")
                        .max_h(px(150.))
                        .overflow_y_scroll()
                        .child(input),
                )
                .child(composer);
        }
        panel
    }
}
