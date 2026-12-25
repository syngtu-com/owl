//! 展示运行事件、失败原因及对应排查建议。
//! @author Andersen
use super::*;
use crate::{
    store::diagnostics::{Level, Module},
    ui::logs::{Activity, LogAction as L, LogPanel},
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

/// 按诊断级别选择提示颜色。
fn color(level: Level) -> u32 {
    match level {
        Level::Error => palette().error,
        Level::Warning => palette().star,
        Level::Info => palette().info,
    }
}
/// 构造活动记录的筛选条件。
fn filter(
    id: &'static str,
    label: &'static str,
    current: L,
    items: Vec<(L, &'static str)>,
    cx: &Context<Owl>,
) -> impl IntoElement + use<> {
    let view = cx.weak_entity();
    Button::new(id)
        .outline()
        .small()
        .h(px(ACTION_HEIGHT))
        .px_3()
        .accessibility_label(label)
        .child(text(label, 13., palette().text))
        .child(icon(G::ChevronDown, 14.))
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.min_w(px(160.)).check_side(Side::Right);
            for &(action, name) in &items {
                let handle = view.clone();
                menu = menu.item(
                    PopupMenuItem::new(name)
                        .checked(current == action)
                        .on_click(move |_, w, cx| {
                            let _ = handle.update(cx, |this, cx| this.act(A::Logs(action), w, cx));
                        }),
                );
            }
            menu
        })
}
impl Owl {
    /// 展示本机事件和处理建议。
    pub(super) fn runtime_log_view(&self, p: &LogPanel, cx: &Context<Self>) -> Div {
        use Activity::*;
        let mut tabs = section_tabs();
        for (i, (a, label)) in [
            (All, "全部"),
            (Tasks, "任务"),
            (Decisions, "权限"),
            (Model, "模型调用"),
            (System, "运行日志"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                Button::new(("activity", i))
                    .small()
                    .ghost()
                    .h(px(ACTION_HEIGHT))
                    .label(label)
                    .when(p.activity == a, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Logs(L::Activity(a)), w, cx)),
                    ),
            );
        }
        let page = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(heading("活动记录"))
                    .child(spacer())
                    .child(
                        self.button(
                            "logs-refresh",
                            G::RefreshCw,
                            if p.loading { "读取中…" } else { "刷新" },
                            A::Logs(L::Refresh),
                            cx,
                        )
                        .disabled(p.loading),
                    )
                    .child(self.button(
                        "logs-storage",
                        G::HardDrive,
                        "存储管理",
                        A::Storage(StorageAction::Show),
                        cx,
                    )),
            )
            .child(tabs);
        if p.activity == System {
            return page.child(self.system_logs(p, cx));
        }
        let query = p.search.read(cx).value().trim().to_lowercase();
        let cutoff = Local::now().timestamp() - 86400 * i64::from(p.days);
        let mut rows = Vec::new();
        let mut push = |at, kind, action: String, detail: String, tint| {
            if at >= cutoff
                && (p.activity == All || p.activity == kind)
                && (query.is_empty()
                    || action.to_lowercase().contains(&query)
                    || detail.to_lowercase().contains(&query))
            {
                rows.push((at, kind, action, detail, tint));
            }
        };
        for r in &self.ai.runs {
            let (state, tint) = super::execution::status(&r.state);
            push(
                r.updated,
                Tasks,
                format!("{} · {state}", r.label),
                format!("{} · {}", r.account, r.id),
                tint,
            );
        }
        for r in &self.ai.audit {
            push(
                r.time,
                Decisions,
                r.action.clone(),
                r.result.clone(),
                palette().accent,
            );
        }
        for r in &self.ai.stats.logs {
            push(
                r.time,
                Model,
                r.task.clone(),
                format!(
                    "{} · {} · {} ms  {}",
                    r.model,
                    r.error.as_deref().unwrap_or("成功"),
                    r.ms,
                    r.trace.run
                ),
                if r.error.is_some() {
                    palette().star
                } else {
                    palette().sub
                },
            );
        }
        for r in p.rows() {
            let d = r.event.detail();
            push(
                r.at,
                System,
                d.module.label().to_string(),
                r.summary(),
                color(d.level),
            );
        }
        rows.sort_by_key(|e| std::cmp::Reverse(e.0));
        let filters = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.))
                    .child(control(&p.search).cleanable(true)),
            )
            .child(filter(
                "activity-range",
                match p.days {
                    1 => "近 24 小时",
                    7 => "近 7 天",
                    _ => "近 30 天",
                },
                L::Days(p.days),
                vec![
                    (L::Days(1), "近 24 小时"),
                    (L::Days(7), "近 7 天"),
                    (L::Days(30), "近 30 天"),
                ],
                cx,
            ));
        let mut list = surface().px_4();
        for (i, (at, kind, action, detail, tint)) in rows.iter().take(p.limit).enumerate() {
            let (glyph, name) = match kind {
                Tasks => (G::Workflow, "任务"),
                Model => (G::Sparkles, "模型"),
                Decisions => (G::ShieldCheck, "权限"),
                _ => (G::ScrollText, "系统"),
            };
            list = list.when(i > 0, |e| e.child(line())).child(
                h_flex()
                    .py_3()
                    .gap_2()
                    .child(icon(glyph, 16.).text_color(rgb(*tint)))
                    .child(
                        v_flex()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(text(name, 12., *tint))
                                    .child(
                                        text(action.clone(), 13., palette().text)
                                            .min_w_0()
                                            .flex_1()
                                            .truncate(),
                                    )
                                    .child(text(date(*at, true), 11.5, palette().dim)),
                            )
                            .child(text(detail.clone(), 12., palette().sub).truncate()),
                    ),
            );
        }
        let details = h_flex()
            .gap_2()
            .flex_wrap()
            .child(text(
                format!("本机最近记录 · {} 条", rows.len()),
                12.,
                palette().dim,
            ))
            .child(spacer())
            .when(p.activity == Tasks, |e| {
                e.child(self.button("run-details", G::Workflow, "执行详情", A::Logs(L::Runs), cx))
            })
            .when(p.activity == Decisions, |e| {
                e.child(self.button(
                    "audit-details",
                    G::ShieldCheck,
                    "审批记录",
                    A::Ai(Op::AuditPage),
                    cx,
                ))
            })
            .when(p.activity == Model, |e| {
                e.child(self.button(
                    "call-details",
                    G::Sparkles,
                    "调用明细",
                    A::Logs(L::Calls),
                    cx,
                ))
            });
        page.child(filters)
            .child(details)
            .when(!p.message.is_empty(), |e| {
                e.child(hint_box(p.message.clone()))
            })
            .child(list.when(rows.is_empty(), |e| {
                e.child(
                    text(
                        if p.loading {
                            "读取中…"
                        } else {
                            "暂无匹配的活动"
                        },
                        13.,
                        palette().dim,
                    )
                    .text_center()
                    .py_6(),
                )
            }))
            .when(rows.len() > p.limit, |e| {
                e.child(self.button(
                    "more-activity",
                    G::ChevronDown,
                    "加载更多",
                    A::Logs(L::More),
                    cx,
                ))
            })
    }
    /// 提供按模块及时间范围查询的运行日志。
    fn system_logs(&self, p: &LogPanel, cx: &Context<Self>) -> Div {
        let rows = p.filtered(cx);
        let n = rows.len();
        let mut view = v_flex().gap_3().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(text(format!("共 {n} 条运行日志"), 12., palette().sub))
                .child(spacer())
                .child(
                    self.button("logs-export", G::Download, "导出", A::Logs(L::Export), cx)
                        .tooltip("导出当前筛选结果为文本")
                        .disabled(n == 0 || p.loading),
                ),
        );
        if let Some(data) = &p.snapshot {
            if data.temporary {
                view = view.child(hint_box(
                    "无法打开本地日志文件，当前仅在内存中记录，退出后丢失。",
                ));
            }
            if data.failed {
                view = view.child(hint_box(
                    "部分运行日志写入失败，请检查磁盘可用空间和目录权限。",
                ));
            }
        }
        if !p.message.is_empty() {
            view = view.child(hint_box(p.message.clone()));
        }
        let mut levels = h_flex().gap_1().flex_wrap();
        for (i, level) in [
            None,
            Some(Level::Error),
            Some(Level::Warning),
            Some(Level::Info),
        ]
        .into_iter()
        .enumerate()
        {
            let name = level.map_or("全部", Level::label);
            let active = p.level == level;
            levels =
                levels.child(
                    Button::new(("logs-level", i))
                        .ghost()
                        .small()
                        .h(px(ACTION_HEIGHT))
                        .px_3()
                        .accessibility_label(name)
                        .when(active, |b| {
                            b.bg(rgb(palette().selected))
                                .text_color(rgb(palette().accent))
                        })
                        .when_some(level, |b, l| {
                            b.child(div().size(px(7.)).rounded_full().bg(rgb(color(l))))
                        })
                        .child(name)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.act(A::Logs(L::Level(level)), w, cx)
                        })),
                );
        }
        let modules = std::iter::once((L::Module(None), "全部模块"))
            .chain(
                Module::ALL
                    .into_iter()
                    .map(|m| (L::Module(Some(m)), m.label())),
            )
            .collect();
        let range = match p.days {
            1 => "近 24 小时",
            7 => "近 7 天",
            _ => "近 30 天",
        };
        let filters = h_flex()
            .gap_2()
            .flex_wrap()
            .child(levels)
            .child(spacer())
            .child(filter(
                "log-modules",
                p.module.map_or("全部模块", Module::label),
                L::Module(p.module),
                modules,
                cx,
            ))
            .child(filter(
                "log-days",
                range,
                L::Days(p.days),
                vec![
                    (L::Days(1), "近 24 小时"),
                    (L::Days(7), "近 7 天"),
                    (L::Days(30), "近 30 天"),
                ],
                cx,
            ));
        let modified = p.module.is_some()
            || p.level.is_some()
            || p.days != 30
            || !p.search.read(cx).value().is_empty();
        view = view.child(filters).child(
            h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(control(&p.search)))
                .when(modified, |r| {
                    r.child(self.button(
                        "logs-reset",
                        G::RotateCcw,
                        "重置筛选",
                        A::Logs(L::Reset),
                        cx,
                    ))
                }),
        );
        let mut list = surface().overflow_hidden();
        if n == 0 {
            let empty = if p.loading {
                "正在读取日志…"
            } else if modified {
                "没有符合条件的日志"
            } else if p.snapshot.is_none() {
                "无法读取日志"
            } else {
                "暂无运行日志"
            };
            list = list.child(
                v_flex()
                    .items_center()
                    .py_8()
                    .gap_2()
                    .child(icon(G::ScrollText, 24.).text_color(rgb(palette().dim)))
                    .child(text(empty, 13., palette().sub)),
            );
        }
        for (i, row) in rows.iter().take(p.limit).enumerate() {
            let d = row.event.detail();
            let id = row.id;
            let expanded = p.expanded == Some(id);
            if i > 0 {
                list = list.child(line());
            }
            let meta = [
                row.time(),
                d.module.label().to_string(),
                d.code.to_string(),
                row.context(),
            ]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("   ·   ");
            list = list.child(
                Button::new(("log-row", id as usize))
                    .ghost()
                    .w_full()
                    .h(px(62.))
                    .px_3()
                    .accessibility_label(format!("{} {}", d.code, d.title))
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Logs(L::Expand(id)), w, cx)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .w(px(46.))
                                    .flex_shrink_0()
                                    .child(
                                        div().rounded_full().size(px(7.)).bg(rgb(color(d.level))),
                                    )
                                    .child(text(d.level.label(), 12., color(d.level))),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        text(d.title, 13.5, palette().text)
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .child(text(meta, 12., palette().dim).truncate()),
                            )
                            .child(
                                icon(
                                    if expanded {
                                        G::ChevronUp
                                    } else {
                                        G::ChevronDown
                                    },
                                    15.,
                                )
                                .text_color(rgb(palette().sub)),
                            ),
                    ),
            );
            if expanded {
                list = list.child(
                    v_flex()
                        .px_4()
                        .pb_3()
                        .gap_2()
                        .when(!row.context().is_empty(), |r| {
                            r.child(text(row.context(), 13., palette().text))
                        })
                        .child(text(d.help, 13., palette().sub))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(text(
                                    format!(
                                        "Owl {}  ·  {}  ·  #{}",
                                        row.version, row.system, row.id
                                    ),
                                    12.,
                                    palette().dim,
                                ))
                                .child(spacer())
                                .child(
                                    self.button(
                                        ("log-copy", id as usize),
                                        G::Copy,
                                        "复制详情",
                                        A::Logs(L::Copy(id)),
                                        cx,
                                    )
                                    .outline(),
                                ),
                        ),
                );
            }
        }
        view.child(list).when(n>p.limit,|v|v.child(self.button("logs-more",G::ChevronDown,"加载更多",A::Logs(L::More),cx).outline()))
            .child(text("本机最多保留 30 天、1,000 条，可在本地存储设置更短期限。邮箱编号按当时的管理列表顺序显示。日志不保存邮箱地址、邮件内容或密钥。",12.,palette().dim))
    }
}
