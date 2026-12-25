//! 绘制任务列表、四象限看板与候选核对界面。
//! @author Andersen
use super::*;
use crate::{
    todo::{Filter, Quadrant as Q, Todo, format_time},
    ui::todos::{EditTask, Mode},
};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

/// 按重要性和紧急程度区分颜色。
fn accent(q: Q) -> u32 {
    [
        palette().error,
        palette().info,
        palette().star,
        palette().success,
    ][q.index()]
}
/// 展示任务状态或象限标记。
fn tag(q: Q) -> Div {
    h_flex()
        .gap_1()
        .flex_shrink_0()
        .child(div().size(px(6.)).rounded_full().bg(rgb(accent(q))))
        .child(text(q.label(), 11.5, palette().sub))
}
/// 构造任务区统一的内容面板。
fn panel() -> Div {
    surface().overflow_hidden()
}
/// 显示可操作的单个待办。
fn task(a: T) -> A {
    A::Task(a)
}
/// 展示任务来源和截止时间。
fn details(t: &Todo) -> String {
    let mut fields = vec![];
    if !t.person.is_empty() {
        fields.push(t.person.clone());
    }
    fields.push(if t.due.is_some() {
        format_time(t.due)
    } else {
        "无截止时间".into()
    });
    if let Some(mail) = &t.source {
        fields.push(mail.subject.clone());
    }
    fields.join("   ·   ")
}
impl Owl {
    /// 为当前邮件提供关联待办操作。
    pub(super) fn mail_task_menu(
        mut menu: PopupMenu,
        index: usize,
        target: WeakEntity<Self>,
    ) -> PopupMenu {
        let view = target.clone();
        menu = menu
            .item(
                PopupMenuItem::new("添加到待办事项")
                    .icon(icon(G::ListTodo, 16.))
                    .on_click(move |_, w, cx| {
                        let _ =
                            view.update(cx, |this, cx| this.act(task(T::FromMail(index)), w, cx));
                    }),
            )
            .separator();
        for q in Q::ALL {
            let view = target.clone();
            menu = menu.item(
                PopupMenuItem::new(q.label())
                    .icon(icon(G::CircleDot, 14.).text_color(rgb(accent(q))))
                    .on_click(move |_, w, cx| {
                        let _ =
                            view.update(cx, |this, cx| this.act(task(T::SetMail(index, q)), w, cx));
                    }),
            );
        }
        menu
    }
    /// 展示或调整原信优先级。
    pub(super) fn mail_priority(&self, m: &Mail) -> Option<Div> {
        self.planner.data.analysis(m).quadrant.map(tag)
    }
    /// 提供列表与四象限切换入口。
    pub(super) fn todo_nav(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let count = self
            .planner
            .data
            .todos
            .iter()
            .filter(|t| !t.done && self.task_visible(t))
            .count();
        h_flex()
            .id("planner")
            .h(px(32.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(rgb(if self.planner.visible {
                palette().text
            } else {
                palette().sub
            }))
            .when(self.planner.visible, |e| e.bg(rgb(palette().selected)))
            .when(!self.planner.visible, |e| {
                e.hover(|e| e.bg(rgb(palette().hover)))
            })
            .on_click(cx.listener(|this, _, w, cx| this.act(task(T::Open), w, cx)))
            .child(icon(G::ListTodo, 16.))
            .when(!compact, |e| {
                e.child("待办事项").child(spacer()).when(count > 0, |e| {
                    e.child(text(count.to_string(), 12., palette().sub))
                })
            })
            .when(compact, |e| {
                e.tooltip(|w, cx| tooltip::Tooltip::new("待办事项").build(w, cx))
            })
    }
    /// 绘制任务列表中的可选行。
    fn task_row(&self, index: usize, t: &Todo, compact: bool, cx: &Context<Self>) -> Div {
        let id = t.id;
        let late = !t.done && t.due.is_some_and(|d| d < Local::now().timestamp());
        h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(palette().edge))
            .when(!t.suggested, |e| {
                e.child(self.tool(
                    ("task-check", index),
                    if t.done { G::CircleCheck } else { G::Circle },
                    if t.done {
                        "恢复待办"
                    } else {
                        "标记完成"
                    },
                    task(T::Done(id)),
                    cx,
                ))
            })
            .child(
                v_flex()
                    .id(("task-edit", index))
                    .gap_1()
                    .min_w_0()
                    .flex_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| this.act(task(T::Edit(id)), w, cx)))
                    .child(
                        text(
                            t.title.clone(),
                            13.5,
                            if t.done {
                                palette().dim
                            } else {
                                palette().text
                            },
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .truncate(),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .when(
                                t.due.is_some() && t.remind && !t.done && !t.suggested,
                                |e| e.child(icon(G::Bell, 12.).text_color(rgb(palette().dim))),
                            )
                            .when(late, |e| {
                                e.child(text("已逾期", 11., accent(Q::Q1)).flex_shrink_0())
                            })
                            .child(
                                text(details(t), 11.5, palette().dim)
                                    .truncate()
                                    .flex_1()
                                    .min_w_0(),
                            ),
                    ),
            )
            .when(!compact, |e| e.child(tag(t.quadrant)))
            .when(t.suggested && compact, |e| {
                e.child(self.tool(
                    ("task-accept", index),
                    G::Check,
                    "确认待办",
                    task(T::Accept(id)),
                    cx,
                ))
            })
            .when(t.suggested && !compact, |e| {
                e.child(
                    self.button(
                        ("task-accept", index),
                        G::Check,
                        "确认",
                        task(T::Accept(id)),
                        cx,
                    )
                    .outline(),
                )
            })
            .when(t.source.is_some(), |e| {
                e.child(self.tool(
                    ("task-source", index),
                    G::Mail,
                    "查看原邮件",
                    task(T::Source(id)),
                    cx,
                ))
            })
            .child(self.tool(
                ("task-pencil", index),
                G::Pencil,
                "编辑待办",
                task(T::Edit(id)),
                cx,
            ))
    }
    /// 在看板上显示来源邮件。
    fn board_mail(&self, i: usize, cx: &Context<Self>) -> impl IntoElement {
        let m = &self.mails[i];
        let target = cx.entity().downgrade();
        h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(palette().edge))
            .child(
                v_flex()
                    .id(("board-mail", i))
                    .gap_1()
                    .cursor_pointer()
                    .min_w_0()
                    .flex_1()
                    .on_click(cx.listener(move |this, _, w, cx| this.act(task(T::Mail(i)), w, cx)))
                    .child(text(m.title().to_owned(), 13., palette().text).truncate())
                    .child(
                        text(
                            format!("{} · {}", m.sender(), date(m.time, false)),
                            11.5,
                            palette().dim,
                        )
                        .truncate(),
                    ),
            )
            .child(self.tool(
                ("mail-to-task", i),
                G::Plus,
                "转为待办",
                task(T::FromMail(i)),
                cx,
            ))
            .context_menu(move |menu, _, _| Self::mail_task_menu(menu, i, target.clone()))
    }
    /// 按象限组织任务和邮件卡片。
    pub(super) fn todo_board(&self, width: f32, cx: &Context<Self>) -> Div {
        let p = &self.planner;
        let mode = if p.mail_board { Mode::Mail } else { p.mode };
        let now = Local::now().timestamp();
        let mut rows: Vec<_> = p
            .data
            .todos
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                (self.task_visible(t) || p.filter == Filter::Alerts)
                    && (self.query.is_empty()
                        || format!("{} {}", t.title, details(t))
                            .to_lowercase()
                            .contains(&self.query))
            })
            .collect();
        rows.sort_by_key(|(_, t)| (t.due.unwrap_or(i64::MAX), std::cmp::Reverse(t.created)));
        let mut modes = h_flex()
            .gap_1()
            .bg(rgb(palette().side))
            .rounded(px(7.))
            .p_1();
        for (i, (mode, label)) in [(Mode::List, "清单"), (Mode::Matrix, "待办四象限")]
            .into_iter()
            .enumerate()
        {
            modes = modes.child(
                Button::new(("board-mode", i))
                    .small()
                    .h(px(ACTION_HEIGHT))
                    .ghost()
                    .label(label)
                    .when(p.mode == mode, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(task(T::Mode(mode)), w, cx)),
                    ),
            );
        }
        let ids = if p.mail_board { self.visible() } else { vec![] };
        let unassigned = ids
            .iter()
            .copied()
            .filter(|&i| p.data.analysis(&self.mails[i]).quadrant.is_none())
            .collect::<Vec<_>>();
        let mut board = if p.mail_board {
            v_flex()
                .h_full()
                .flex_1()
                .min_w_0()
                .child(
                    bar()
                        .child(self.button(
                            "back-list",
                            G::ChevronLeft,
                            "返回列表",
                            task(T::Board(false)),
                            cx,
                        ))
                        .child(heading(if self.folder == Folder::Unread {
                            "未读邮件 · 四象限"
                        } else {
                            "收件箱 · 四象限"
                        }))
                        .child(spacer())
                        .child(
                            Button::new("unassigned")
                                .small()
                                .h(px(ACTION_HEIGHT))
                                .outline()
                                .label(if p.unassigned {
                                    "返回四象限".into()
                                } else {
                                    format!("未分类  {}", unassigned.len())
                                })
                                .when(p.unassigned, |b| b.primary())
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.act(task(T::Unassigned), w, cx)
                                })),
                        )
                        .child(self.button(
                            "board-settings",
                            G::Workflow,
                            "邮件自动化",
                            A::Ai(Op::Automation),
                            cx,
                        )),
                )
                .child(
                    text(
                        "右键邮件可调整象限，点击 + 转为待办。已读邮件仍保留分类，可从收件箱查看。",
                        12.,
                        palette().sub,
                    )
                    .px_4()
                    .py_3(),
                )
        } else {
            v_flex().h_full().flex_1().min_w_0().child(
                bar()
                    .child(heading("待办事项"))
                    .child(spacer())
                    .child(modes)
                    .child(spacer())
                    .child(self.tool(
                        "task-skills",
                        G::Puzzle,
                        "邮件自动化",
                        A::Ai(Op::Automation),
                        cx,
                    ))
                    .child(
                        self.button("add-task", G::Plus, "新建待办", task(T::New(Q::Q2)), cx)
                            .primary()
                            .h(px(ACTION_HEIGHT))
                            .px_3(),
                    ),
            )
        };
        if !p.mail_board {
            let mut filters = h_flex().gap_1().py_3().px_4().flex_wrap().flex_shrink_0();
            for (i, f) in Filter::ALL.into_iter().enumerate() {
                let n = rows
                    .iter()
                    .filter(|(_, t)| {
                        f.includes(t, now) && (p.filter != Filter::Alerts || self.task_visible(t))
                    })
                    .count();
                filters = filters.child(
                    Button::new(("todo-filter", i))
                        .small()
                        .h(px(ACTION_HEIGHT))
                        .ghost()
                        .label(format!("{}  {}", f.label(), n))
                        .when(f == p.filter, |b| {
                            b.bg(rgb(palette().selected))
                                .text_color(rgb(palette().accent))
                        })
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.act(task(T::Filter(f)), w, cx)),
                        ),
                );
            }
            if p.filter == Filter::Alerts {
                filters = filters.child(text(Filter::Alerts.label(), 12., palette().star).px_2());
            }
            board = board.child(filters);
            rows.retain(|(_, t)| p.filter.includes(t, now));
        } else if p.unassigned {
            let mut list = v_flex()
                .id("unassigned-mails")
                .flex_1()
                .min_h_0()
                .mx_4()
                .mb_4()
                .bg(rgb(palette().list))
                .rounded(px(9.))
                .overflow_y_scroll();
            if unassigned.is_empty() {
                list = list.child(text("当前没有未分类邮件", 13., palette().dim).p_4());
            }
            for i in unassigned {
                list = list.child(self.board_mail(i, cx));
            }
            return board.child(list);
        }
        if mode == Mode::List {
            let mut list = v_flex()
                .id(("todo-list", p.filter as usize))
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .mx_4()
                .mb_4()
                .rounded(px(9.))
                .bg(rgb(palette().list));
            if rows.is_empty() {
                let (title, hint) = match p.filter {
                    Filter::Open if self.query.is_empty() => (
                        "还没有待办事项",
                        "新建一项待办，或在邮件中通过 AI 助手提取待办。",
                    ),
                    Filter::Review => (
                        "暂无待确认事项",
                        "在设置中启用自动提取待办，新邮件中的建议会出现在这里。",
                    ),
                    _ => ("没有符合条件的待办", "试试其他筛选条件。"),
                };
                list = list.child(
                    v_flex()
                        .items_center()
                        .gap_3()
                        .py_5()
                        .flex_shrink_0()
                        .child(icon(G::ListChecks, 36.).text_color(rgb(palette().dim)))
                        .child(heading(title))
                        .child(text(hint, 13., palette().sub)),
                );
            }
            for (i, t) in rows {
                list = list.child(self.task_row(i, t, false, cx));
            }
            return board.child(list);
        }
        // 底部停靠时允许整个矩阵滚动，每个象限至少能展示标题和一项内容。
        let mut matrix = v_flex()
            .id("board-matrix")
            .track_scroll(&p.matrix_scroll)
            .overflow_y_scroll()
            .gap_3()
            .px_4()
            .pb_4()
            .flex_1()
            .min_h_0();
        for pair in Q::ALL.chunks(2) {
            let mut band = h_flex().flex_1().min_h(px(124.)).gap_3().items_stretch();
            for &q in pair {
                let mut count = 0;
                let mut cells = v_flex()
                    .id(("quadrant", q.index() + 4 * (mode as usize)))
                    .track_scroll(&p.cell_scroll[q.index() + 4 * usize::from(mode == Mode::Mail)])
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll();
                if mode == Mode::Mail {
                    for &i in &ids {
                        if p.data.analysis(&self.mails[i]).quadrant == Some(q) {
                            count += 1;
                            cells = cells.child(self.board_mail(i, cx));
                        }
                    }
                } else {
                    for &(i, t) in &rows {
                        if t.quadrant == q {
                            count += 1;
                            cells = cells.child(self.task_row(i, t, true, cx));
                        }
                    }
                }
                if count == 0 {
                    cells = cells.child(
                        text(
                            if mode == Mode::Mail {
                                "暂无邮件"
                            } else {
                                "暂无待办"
                            },
                            12.,
                            palette().dim,
                        )
                        .p_4(),
                    );
                }
                band = band.child(
                    panel()
                        .child(div().h(px(2.)).flex_shrink_0().bg(rgb(accent(q))))
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .px_3()
                                .gap_2()
                                .h(px(46.))
                                .flex_shrink_0()
                                .child(
                                    text(format!("Q{}", q.index() + 1), 12., accent(q))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    text(q.label(), 14., palette().text)
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    text(count.to_string(), 12., palette().sub)
                                        .px_1()
                                        .bg(rgb(palette().hover))
                                        .rounded(px(4.)),
                                )
                                .child(spacer())
                                .when(width >= 680., |e| {
                                    e.child(text(q.hint(), 11.5, palette().dim))
                                })
                                .when(mode != Mode::Mail, |e| {
                                    e.child(self.tool(
                                        ("board-new", q.index()),
                                        G::Plus,
                                        "在此象限添加待办",
                                        task(T::New(q)),
                                        cx,
                                    ))
                                }),
                        )
                        .child(line())
                        .child(cells),
                );
            }
            matrix = matrix.child(band);
        }
        board.child(matrix)
    }

    /// 编辑任务内容、提醒和截止时间。
    pub(super) fn task_dialog(&self, f: &EditTask, short: bool, cx: &Context<Self>) -> Div {
        let exists = self.planner.data.todos.iter().any(|x| x.id == f.task.id);
        let mut form = v_flex()
            .gap_3()
            .p_5()
            .w_full()
            .max_w(px(568.))
            .when(short, |e| e.gap_2().py_3())
            .flex_shrink_0()
            .bg(rgb(palette().page))
            .rounded(px(16.))
            .shadow_xl()
            .border_1()
            .border_color(rgb(palette().edge))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_center()
                            .size(px(30.))
                            .rounded(px(9.))
                            .bg(rgb(palette().active))
                            .child(icon(if f.confirm { G::Trash } else { G::ListTodo }, 17.)),
                    )
                    .child(heading(if f.confirm {
                        "删除待办"
                    } else if f.task.suggested {
                        "确认待办"
                    } else if exists {
                        "编辑待办"
                    } else {
                        "新建待办"
                    }))
                    .child(spacer())
                    .child(self.tool("task-close", G::X, "取消", task(T::Cancel), cx)),
            );
        if f.confirm {
            form = form
                .child(text(
                    "删除这项待办？原邮件会保留，此操作无法撤销。",
                    13.,
                    palette().sub,
                ))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(self.button("keep-task", G::X, "取消", task(T::Cancel), cx))
                        .child(
                            self.button(
                                "delete-confirm",
                                G::Trash,
                                "确认删除",
                                task(T::ConfirmDelete),
                                cx,
                            )
                            .danger(),
                        ),
                );
        } else {
            if let Some(source) = &f.task.source {
                form = form.child(
                    h_flex()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(px(8.))
                        .bg(rgb(palette().side))
                        .child(icon(G::Mail, 15.).text_color(rgb(palette().dim)))
                        .child(
                            text(source.subject.clone(), 12., palette().sub)
                                .truncate()
                                .flex_1()
                                .min_w_0(),
                        ),
                );
            }
            let mut qrow = v_flex().gap_2();
            for pair in Q::ALL.chunks(2) {
                let mut row = h_flex().gap_2();
                for &q in pair {
                    let selected = f.task.quadrant == q;
                    let tint = |alpha| rgba((accent(q) << 8) | alpha);
                    let style = gpui_kit::component::button::ButtonCustomVariant::new(cx)
                        .color(tint(if selected { 0x28 } else { 0x0c }).into())
                        .hover(tint(0x25).into())
                        .active(tint(0x38).into())
                        .foreground(rgb(accent(q)).into());
                    row = row.child(
                        Button::new(("priority", q.index()))
                            .custom(style)
                            .flex_1()
                            .min_w_0()
                            .h(px(44.))
                            .px_3()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(tint(if selected { 0xff } else { 0x45 }))
                            .accessibility_label(format!(
                                "{}，{}{}",
                                q.label(),
                                q.hint(),
                                if selected { "，已选中" } else { "" }
                            ))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        text(format!("Q{}", q.index() + 1), 12., accent(q))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        text(q.label(), 13., accent(q))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(text(q.hint(), 12., palette().sub))
                                    .child(spacer())
                                    .when(selected, |e| {
                                        e.child(icon(G::Check, 16.).text_color(rgb(accent(q))))
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(task(T::Priority(q)), w, cx)
                            })),
                    );
                }
                qrow = qrow.child(row);
            }
            let mut quick = h_flex().gap_1();
            for (i, (label, mins)) in [
                ("1 小时后", 60),
                ("今天 18:00", -1),
                ("明天 18:00", -2),
                ("不设置", 0),
            ]
            .into_iter()
            .enumerate()
            {
                quick = quick.child(
                    Button::new(("quick-time", i))
                        .small()
                        .secondary()
                        .h(px(26.))
                        .px_2()
                        .label(label)
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.act(task(T::Time(mins)), w, cx)),
                        ),
                );
            }
            /// 对齐表单字段的标签宽度。
            const LABEL: f32 = 60.;
            let field_row =
                |label: &'static str, input: &Field| form_row(label, LABEL, control(input));
            form = form
                .child(field_row("待办标题", &f.title))
                .child(field_row("负责人", &f.person))
                .child(field_row("截止时间", &f.due))
                .child(quick.ml(px(LABEL + FORM_GAP)))
                .child(line())
                .child(text("时间管理四象限", 13., palette().text).font_weight(FontWeight::MEDIUM))
                .child(qrow)
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Checkbox::new("task-notify")
                                .checked(f.task.remind)
                                .accessibility_label("到期提醒")
                                .on_change(
                                    cx.listener(|this, _, w, cx| this.act(task(T::Remind), w, cx)),
                                ),
                        )
                        .child(text("到期提醒", 13., palette().text))
                        .child(
                            text(
                                "需设置截止时间。退出期间错过的提醒会在下次启动时补发。",
                                12.,
                                palette().dim,
                            )
                            .flex_1(),
                        ),
                )
                .child(line())
                .when(!f.error.is_empty(), |e| {
                    e.child(text(f.error.clone(), 12., accent(Q::Q1)))
                })
                .child(
                    h_flex()
                        .gap_2()
                        .when(exists, |e| {
                            e.child(self.button(
                                "task-delete",
                                G::Trash,
                                if f.task.suggested {
                                    "忽略建议"
                                } else {
                                    "删除"
                                },
                                task(T::Delete),
                                cx,
                            ))
                        })
                        .child(spacer())
                        .child(
                            self.button("task-cancel", G::X, "取消", task(T::Cancel), cx)
                                .outline()
                                .h(px(ACTION_HEIGHT))
                                .px_3(),
                        )
                        .child(
                            self.button(
                                "task-save",
                                G::Check,
                                if exists && !f.task.suggested {
                                    "保存更改"
                                } else {
                                    "添加待办"
                                },
                                task(T::Save),
                                cx,
                            )
                            .primary()
                            .h(px(ACTION_HEIGHT))
                            .px_3(),
                        ),
                );
        }
        h_flex()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(cx.theme().overlay)
            .child(
                v_flex()
                    .id("task-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .items_center()
                    .p_4()
                    .child(spacer())
                    .child(form)
                    .child(spacer()),
            )
    }
    /// 供用户审阅自动提取的事项。
    pub(super) fn suggestions(&self, turn: usize, items: &[Todo], cx: &Context<Self>) -> Div {
        let mut card = panel().p_3().gap_2();
        let mut count = 0;
        for (j, t) in items.iter().enumerate() {
            let done = self.planner.has(t);
            let on = !self.planner.skipped.contains(&t.id);
            if on && !done {
                count += 1;
            }
            let id = t.id;
            let idx = turn * 12 + j;
            card = card.child(
                h_flex()
                    .gap_2()
                    .child(
                        Checkbox::new(("suggestion", idx))
                            .checked(done || on)
                            .disabled(done)
                            .accessibility_label(t.title.clone())
                            .on_change(cx.listener(move |this, _, w, cx| {
                                this.act(task(T::Choose(id)), w, cx)
                            })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(text(t.title.clone(), 13., palette().text))
                            .child(
                                h_flex().gap_2().child(tag(t.quadrant)).child(
                                    text(
                                        format!(
                                            "{}  ·  {}",
                                            if t.person.is_empty() {
                                                "未指定"
                                            } else {
                                                &t.person
                                            },
                                            if t.due.is_some() {
                                                format_time(t.due)
                                            } else {
                                                "无截止时间".into()
                                            }
                                        ),
                                        11.5,
                                        palette().dim,
                                    )
                                    .min_w_0()
                                    .truncate(),
                                ),
                            ),
                    )
                    .when(done, |e| e.child(text("已添加", 12., palette().dim)))
                    .when(!done, |e| {
                        e.child(self.button(
                            ("edit-proposal", idx),
                            G::Pencil,
                            "编辑",
                            task(T::EditProposal(turn, j)),
                            cx,
                        ))
                    }),
            );
        }
        if !items.is_empty() {
            card = card
                .child(line())
                .child(import_actions(self, turn, count, cx));
        }
        card
    }
    /// 展示当前已到期的提醒。
    pub(super) fn alert_bar(&self, cx: &Context<Self>) -> Div {
        let n = self.planner.alerts.len();
        let title = self
            .planner
            .alerts
            .first()
            .and_then(|id| self.planner.data.todos.iter().find(|t| t.id == *id))
            .map(|t| t.title.as_str())
            .unwrap_or_default();
        h_flex()
            .bg(rgb(palette().active))
            .gap_2()
            .px_4()
            .h(px(ALERT_HEIGHT))
            .flex_shrink_0()
            .child(icon(G::Bell, 16.).text_color(rgb(palette().star)))
            .child(
                text(
                    format!(
                        "待办到期 · {title}{}",
                        if n > 1 {
                            format!(" 等 {n} 项")
                        } else {
                            String::new()
                        }
                    ),
                    13.,
                    palette().text,
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .child(
                self.button("show-due", G::ListTodo, "查看", task(T::Alerts), cx)
                    .primary(),
            )
            .child(self.tool("hide-due", G::X, "关闭提醒", task(T::Dismiss), cx))
    }
}
/// 为建议提供编辑与导入入口。
fn import_actions(owl: &Owl, turn: usize, count: usize, cx: &Context<Owl>) -> Div {
    h_flex()
        .child(
            text(
                "请核对负责人和截止时间，确认后启用到期提醒。",
                11.5,
                palette().dim,
            )
            .flex_1(),
        )
        .child(
            Button::new(("import-tasks", turn))
                .small()
                .h(px(ACTION_HEIGHT))
                .primary()
                .label(format!("添加 {count} 项待办"))
                .disabled(count == 0 || owl.busy)
                .on_click(
                    cx.listener(move |this, _, w, cx| this.act(task(T::Import(turn)), w, cx)),
                ),
        )
}
