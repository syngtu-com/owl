use super::*;
use crate::{
    store::diagnostics::{Level, Module},
    ui::logs::{LogAction as L, LogPanel},
};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

fn color(level: Level) -> u32 {
    match level {
        Level::Error => 0xff9385,
        Level::Warning => STAR,
        Level::Info => 0x81bdfa,
    }
}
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
        .child(text(label, 13., TEXT))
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
    pub(super) fn runtime_log_view(&self, p: &LogPanel, cx: &Context<Self>) -> Div {
        let rows = p.filtered(cx);
        let n = rows.len();
        let mut view = v_flex().gap_3().child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(heading("运行日志"))
                .child(text(format!("{} 条", n), 12., DIM))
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
                .child(
                    self.button("logs-export", G::Download, "导出", A::Logs(L::Export), cx)
                        .tooltip("导出当前筛选结果为文本")
                        .disabled(n == 0 || p.loading),
                )
                .child(
                    self.button("logs-clear", G::Trash, "清空", A::Logs(L::Clear(true)), cx)
                        .disabled(p.rows().is_empty() || p.loading || p.confirm),
                ),
        );
        if p.confirm {
            view = view.child(
                surface()
                    .p_3()
                    .gap_2()
                    .child(text(
                        format!(
                            "清空全部 {} 条运行日志？包括筛选范围外的记录。",
                            p.rows().len()
                        ),
                        13.,
                        TEXT,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                text("无法撤销。不会删除邮件、AI 调用日志或审批记录。", 12., SUB)
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(self.button(
                                "logs-keep",
                                G::X,
                                "取消",
                                A::Logs(L::Clear(false)),
                                cx,
                            ))
                            .child(
                                self.button(
                                    "logs-confirm",
                                    G::Trash,
                                    "确认清空",
                                    A::Logs(L::Confirm),
                                    cx,
                                )
                                .danger(),
                            ),
                    ),
            );
        }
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
                        .when(active, |b| b.bg(rgb(SELECTED)).text_color(rgb(ACCENT)))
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
                    .child(icon(G::ScrollText, 24.).text_color(rgb(DIM)))
                    .child(text(empty, 13., SUB)),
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
                                        text(d.title, 13.5, TEXT)
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .child(text(meta, 12., DIM).truncate()),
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
                                .text_color(rgb(SUB)),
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
                            r.child(text(row.context(), 13., TEXT))
                        })
                        .child(text(d.help, 13., SUB))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(text(
                                    format!(
                                        "Owl {}  ·  {}  ·  #{}",
                                        row.version, row.system, row.id
                                    ),
                                    12.,
                                    DIM,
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
            .child(text("本机最多保留 30 天、1,000 条，可在本地存储设置更短期限。邮箱编号按当时的管理列表顺序显示。日志不保存邮箱地址、邮件内容或密钥。",12.,DIM))
    }
}
