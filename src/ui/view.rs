//! 三栏邮箱与独立的写信、账号表单。窄窗口将文件夹收为图标栏。
mod settings;
mod storage;
use super::Action as A;
use super::*;
use chrono::{DateTime, Days};

fn icon(g: G, size: f32) -> Icon {
    Icon::new(g).size(px(size))
}
fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(value.into())
}
fn spacer() -> Div {
    div().flex_1().min_w_0()
}
fn heading(label: &str) -> Div {
    text(label.to_string(), 17., TEXT).font_weight(FontWeight::SEMIBOLD)
}
fn bar() -> Div {
    h_flex()
        .h(px(54.))
        .flex_shrink_0()
        .px_4()
        .gap_2()
        .border_b_1()
        .border_color(rgb(EDGE))
}
fn line() -> Div {
    div().h(px(1.)).bg(rgb(EDGE)).flex_shrink_0()
}
fn date(time: i64, full: bool) -> String {
    let Some(date) = DateTime::from_timestamp(time, 0).map(|t| t.with_timezone(&Local)) else {
        return String::new();
    };
    let now = Local::now().date_naive();
    if full {
        return date.format("%Y年%-m月%-d日  %H:%M").to_string();
    }
    if date.date_naive() == now {
        date.format("%H:%M").to_string()
    } else if date.date_naive() == now - Days::new(1) {
        "昨天".into()
    } else {
        date.format("%m/%d").to_string()
    }
}
fn avatar(name: &str, size: f32) -> Div {
    let initial = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let tone = [0x505052, 0x47474a, 0x606062, 0x59595c, 0x464649]
        [initial.chars().next().unwrap() as usize % 5];
    h_flex()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .flex_shrink_0()
        .bg(rgb(tone))
        .child(text(initial, size * 0.44, TEXT).font_weight(FontWeight::MEDIUM))
}
fn folder_icon(f: Folder) -> G {
    match f {
        Folder::Inbox => G::Inbox,
        Folder::Drafts => G::FilePenLine,
        Folder::Sent => G::Send,
        Folder::Archive => G::Archive,
        Folder::Trash => G::Trash,
        Folder::Starred => G::Star,
        Folder::Unread => G::Mail,
        Folder::Files => G::Paperclip,
    }
}
impl Owl {
    fn button(
        &self,
        id: impl Into<ElementId>,
        g: G,
        label: &'static str,
        a: A,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .icon(icon(g, 16.))
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
    }
    fn tool(
        &self,
        id: impl Into<ElementId>,
        g: G,
        label: &'static str,
        a: A,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .size(px(30.))
            .p_0()
            .child(icon(g, 16.))
            .tooltip(label)
            .accessibility_label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
    }
    fn title(&self, width: f32, cx: &Context<Self>) -> TitleBar {
        let editing = self.editor.is_some() || self.page.is_some();
        let keys = if cfg!(target_os = "macos") {
            "⌘ K"
        } else {
            "Ctrl K"
        };
        TitleBar::new()
            .bg(rgb(BAR))
            .h(px(46.))
            .border_color(rgb(EDGE))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .pr_3()
                    .child(img("owl.png").size(px(29.)))
                    .child(text("Owl", 16., TEXT).font_weight(FontWeight::BOLD))
                    .when(!editing, |el| {
                        el.child(self.tool("side", G::PanelLeft, "展开或折叠侧栏", A::Sidebar, cx))
                    })
                    .child(spacer())
                    .when(!editing, |el| {
                        el.child(
                            h_flex().w(px((width * 0.34).min(480.))).child(
                                Input::new(&self.search)
                                    .small()
                                    .prefix(icon(G::Search, 15.))
                                    .cleanable(true)
                                    .when(self.query.is_empty(), |e| {
                                        e.suffix(text(keys, 11., DIM))
                                    }),
                            ),
                        )
                    })
                    .child(spacer())
                    .when(!editing, |el| {
                        el.child(self.tool("sync", G::RefreshCw, "同步所有已启用邮箱", A::Sync, cx))
                            .child(self.tool("settings", G::Settings, "设置", A::Settings, cx))
                    }),
            )
    }
    fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let folders = [
            Folder::Inbox,
            Folder::Drafts,
            Folder::Sent,
            Folder::Archive,
            Folder::Trash,
            Folder::Starred,
            Folder::Unread,
            Folder::Files,
        ];
        let mut nav = v_flex()
            .id("nav")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap_1()
            .px_2();
        for (i, f) in folders.into_iter().enumerate() {
            if i == 0 || i == 5 {
                if !compact {
                    nav = nav.child(
                        text(if i == 0 { "文件夹" } else { "智能邮箱" }, 11.5, DIM)
                            .pl_3()
                            .mt_4()
                            .mb_1(),
                    )
                } else if i == 5 {
                    nav = nav.child(div().my_2().child(line()))
                }
            }
            let count = self
                .mails
                .iter()
                .filter(|m| f.matches(m) && (f != Folder::Inbox || m.unread))
                .count();
            let active = f == self.folder;
            let item = h_flex()
                .id(("folder", i))
                .h(px(35.))
                .flex_shrink_0()
                .px_3()
                .gap_3()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(rgb(if active { TEXT } else { SUB }))
                .when(active, |el| el.bg(rgb(ACTIVE)))
                .when(!active, |el| el.hover(|el| el.bg(rgb(HOVER))))
                .on_click(cx.listener(move |this, _, w, cx| this.act(A::Folder(f), w, cx)))
                .child(icon(folder_icon(f), 16.))
                .when(!compact, |el| {
                    el.child(f.label()).child(spacer()).when(
                        count > 0 && !matches!(f, Folder::Sent | Folder::Trash | Folder::Archive),
                        |el| {
                            el.child(text(
                                count.to_string(),
                                12.,
                                if active { TEXT } else { DIM },
                            ))
                        },
                    )
                })
                .when(compact, |el| {
                    el.tooltip(move |w, cx| tooltip::Tooltip::new(f.label()).build(w, cx))
                });
            nav = nav.child(item);
        }
        let compose = if compact {
            self.tool("compose", G::SquarePen, "写邮件", A::New, cx)
        } else {
            self.button("compose", G::SquarePen, "写邮件", A::New, cx)
        };
        v_flex()
            .w(px(if compact { 57. } else { 205. }))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(rgb(EDGE))
            .bg(rgb(SIDE))
            .child(
                div()
                    .px_3()
                    .pt_4()
                    .pb_1()
                    .child(compose.primary().h(px(35.)).w_full()),
            )
            .child(nav)
            .child(div().mx_2().my_3().child(self.switcher(compact, cx)))
    }
    fn list(&self, width: f32, ids: &[usize], cx: &Context<Self>) -> Div {
        let mut list = v_flex()
            .flex_1()
            .min_h_0()
            .id("messages")
            .track_scroll(&self.list_scroll)
            .overflow_y_scroll();
        for &i in ids {
            let m = &self.mails[i];
            let chosen = self.selected == Some(i);
            let preview = m
                .body
                .trim()
                .chars()
                .take(100)
                .collect::<String>()
                .replace(['\r', '\n', '\t'], " ");
            let weight = if m.unread {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            };
            let row = h_flex()
                .id(("mail", i))
                .relative()
                .items_start()
                .w_full()
                .flex_shrink_0()
                .gap_3()
                .px_4()
                .py_4()
                .cursor_pointer()
                .border_b_1()
                .border_color(rgb(EDGE))
                .when(chosen, |e| {
                    e.bg(rgb(ACTIVE)).child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(px(3.))
                            .bg(rgb(TEXT)),
                    )
                })
                .when(!chosen, |e| e.hover(|e| e.bg(rgb(HOVER))))
                .on_click(cx.listener(move |this, _, w, cx| this.act(A::Select(i), w, cx)))
                .child(div().pt(px(2.)).child(avatar(m.contact(), 33.)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    text(m.contact().to_owned(), 14., TEXT)
                                        .truncate()
                                        .flex_1()
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .when(m.unread, |e| {
                                    e.child(div().size(px(7.)).rounded_full().bg(rgb(TEXT)))
                                })
                                .child(text(
                                    date(m.time, false),
                                    11.5,
                                    if m.unread { TEXT } else { SUB },
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    text(
                                        m.title().to_owned(),
                                        13.,
                                        if chosen || m.unread { TEXT } else { SUB },
                                    )
                                    .font_weight(weight)
                                    .truncate()
                                    .flex_1(),
                                )
                                .when(!m.files.is_empty(), |e| {
                                    e.child(icon(G::Paperclip, 13.).text_color(rgb(SUB)))
                                })
                                .when(m.starred, |e| e.child(text("★", 14., TEXT))),
                        )
                        .child(
                            text(
                                if preview.is_empty() {
                                    "(无正文)".to_string()
                                } else {
                                    preview
                                },
                                12.,
                                if chosen { SUB } else { DIM },
                            )
                            .truncate(),
                        )
                        .when(self.profiles.unified, |e| {
                            e.child(
                                text(
                                    self.profiles
                                        .owner(m)
                                        .map(|a| a.email.clone())
                                        .unwrap_or_default(),
                                    11.,
                                    DIM,
                                )
                                .truncate(),
                            )
                        }),
                );
            list = list.child(row)
        }
        if ids.is_empty() {
            list = list.child(text("没有符合条件的邮件", 13., DIM).p_5())
        }
        v_flex()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(LIST))
            .border_r_1()
            .border_color(rgb(EDGE))
            .child(
                bar()
                    .child(heading(
                        if self.profiles.unified && self.folder == Folder::Inbox {
                            "统一收件箱"
                        } else {
                            self.folder.label()
                        },
                    ))
                    .child(text(ids.len().to_string(), 13., DIM))
                    .child(spacer())
                    .child(self.tool(
                        "sort",
                        if self.ascending {
                            G::ArrowUpWideNarrow
                        } else {
                            G::ArrowDownWideNarrow
                        },
                        if self.ascending {
                            "最早在前，切换为最新在前"
                        } else {
                            "最新在前，切换为最早在前"
                        },
                        A::Sort,
                        cx,
                    )),
            )
            .child(list)
    }
    fn attachments(&self, files: &[File], draft: bool, cx: &Context<Self>) -> Div {
        let mut box_ = h_flex().gap_2().flex_wrap();
        for (i, f) in files.iter().enumerate() {
            let action = if draft { A::Remove(i) } else { A::Download(i) };
            let size = if f.len < 1024 {
                format!("{} B", f.len)
            } else if f.len < 1024 * 1024 {
                format!("{:.1} KB", f.len as f64 / 1024.)
            } else {
                format!("{:.1} MB", f.len as f64 / 1048576.)
            };
            box_ = box_.child(
                h_flex()
                    .id(("file", i))
                    .cursor_pointer()
                    .bg(rgb(HOVER))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(0x4a4a4d))
                    .p_3()
                    .w(px(215.))
                    .gap_3()
                    .hover(|e| e.bg(rgb(ACTIVE)))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(action, w, cx)))
                    .child(icon(
                        if f.name.ends_with(".csv") {
                            G::FileSpreadsheet
                        } else {
                            G::FileText
                        },
                        22.,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(text(f.name.clone(), 12.5, TEXT).truncate())
                            .child(text(size, 11., DIM)),
                    )
                    .child(icon(if draft { G::X } else { G::Download }, 15.).text_color(rgb(SUB))),
            )
        }
        box_
    }
    fn reader(&self, ids: &[usize], compact: bool, cx: &Context<Self>) -> Div {
        let pane = v_flex().flex_1().min_w_0().h_full().bg(rgb(PAGE));
        let Some(i) = self.selected else {
            return pane
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(rgb(DIM))
                .child(icon(G::MailOpen, 40.))
                .child("暂无邮件");
        };
        let m = &self.mails[i];
        let pos = ids.iter().position(|id| *id == i).unwrap_or_default();
        let draft = m.folder == Folder::Drafts;
        let trash = m.folder == Folder::Trash;
        let archive = m.folder == Folder::Archive;
        let mut tools = bar()
            .gap_1()
            .when(!draft && !trash, |e| {
                e.child(self.button("reply", G::Reply, "回复", A::Reply, cx))
                    .child(self.button("forward", G::Forward, "转发", A::Forward, cx))
            })
            .when(draft, |e| {
                e.child(self.button("edit", G::SquarePen, "继续编辑", A::Edit, cx))
            })
            .child(div().h(px(16.)).w(px(1.)).mx_1().bg(rgb(0x535355)))
            .child(self.tool(
                "mark",
                if m.unread { G::MailOpen } else { G::Mail },
                if m.unread {
                    "标为已读"
                } else {
                    "标为未读"
                },
                A::Mark,
                cx,
            ))
            .when(archive || m.folder == Folder::Inbox, |e| {
                e.child(self.tool(
                    "archive",
                    if archive {
                        G::ArchiveRestore
                    } else {
                        G::Archive
                    },
                    if archive { "移回收件箱" } else { "归档" },
                    A::Archive,
                    cx,
                ))
            })
            .child(self.tool(
                "trash",
                if trash { G::RotateCcw } else { G::Trash },
                if trash {
                    "恢复邮件"
                } else {
                    "移至已删除"
                },
                A::Trash,
                cx,
            ))
            .when(!compact, |e| {
                e.child(self.tool("copy", G::Copy, "复制正文", A::Copy, cx))
            })
            .child(spacer());
        if !compact {
            tools = tools.child(text(format!("{} / {}", pos + 1, ids.len()), 12., DIM))
        }
        tools = tools
            .child(
                self.tool("prev", G::ChevronUp, "上一封", A::Move(-1), cx)
                    .disabled(pos == 0),
            )
            .child(
                self.tool("next", G::ChevronDown, "下一封", A::Move(1), cx)
                    .disabled(pos + 1 >= ids.len()),
            );
        let star = if m.starred {
            Button::new("unstar")
                .small()
                .ghost()
                .child(text("★", 20., TEXT))
                .tooltip("取消星标")
                .on_click(cx.listener(|this, _, w, cx| this.act(A::Star, w, cx)))
        } else {
            self.tool("star", G::Star, "添加星标", A::Star, cx)
        };
        let mut content = v_flex()
            .w_full()
            .flex_shrink_0()
            .p(px(if compact { 18. } else { 30. }))
            .gap_5()
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        text(m.title().to_string(), 22., TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(star),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(avatar(m.sender(), 40.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        text(m.sender().to_string(), 14., TEXT)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .when(!compact && m.sender() != m.from, |e| {
                                        e.child(
                                            text(format!("<{}>", m.from), 12., DIM)
                                                .truncate()
                                                .flex_1(),
                                        )
                                    }),
                            )
                            .when(compact && m.sender() != m.from, |e| {
                                e.child(text(m.from.clone(), 12., DIM).truncate())
                            })
                            .child(text(format!("收件人  {}", m.to), 12., SUB))
                            .when(self.profiles.unified, |e| {
                                e.child(text(
                                    format!(
                                        "所属邮箱  {}",
                                        self.profiles
                                            .owner(m)
                                            .map(|a| a.email.as_str())
                                            .unwrap_or_default()
                                    ),
                                    12.,
                                    DIM,
                                ))
                            })
                            .when(!m.cc.is_empty(), |e| {
                                e.child(text(format!("抄送  {}", m.cc), 12., SUB))
                            })
                            .when(compact, |e| e.child(text(date(m.time, true), 11., DIM))),
                    )
                    .when(!compact, |e| e.child(text(date(m.time, true), 12., DIM))),
            )
            .child(line())
            .child(
                text(m.body.clone(), 14.5, 0xe8e8ea)
                    .line_height(px(25.))
                    .w_full(),
            );
        if !m.files.is_empty() {
            content = content.child(line()).child(
                v_flex()
                    .gap_3()
                    .child(h_flex().gap_2().child(icon(G::Paperclip, 14.)).child(text(
                        format!("{} 个附件", m.files.len()),
                        13.,
                        SUB,
                    )))
                    .child(self.attachments(&m.files, false, cx)),
            )
        }
        pane.child(tools).child(
            div()
                .id(("reader", i))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(content),
        )
    }
    fn input_row(&self, label: &'static str, field: &Field) -> Div {
        h_flex()
            .gap_3()
            .child(text(label, 13., SUB).w(px(95.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(field).disabled(self.busy)),
            )
    }
    fn compose(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        v_flex()
            .size_full()
            .child(
                bar()
                    .child(heading("写邮件"))
                    .child(spacer())
                    .child(self.button("add", G::Paperclip, "添加附件", A::Attach, cx))
                    .child(self.button("save", G::Save, "存草稿", A::Save, cx))
                    .child(
                        self.button(
                            "send",
                            G::Send,
                            if self.profiles.current().demo() {
                                "模拟发送"
                            } else {
                                "发送"
                            },
                            A::Send,
                            cx,
                        )
                        .primary(),
                    )
                    .child(self.button("discard", G::X, "放弃更改", A::Close, cx)),
            )
            .child(
                div()
                    .id("compose-form")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .p_6()
                            .gap_3()
                            .child(self.sender_menu(editor, cx))
                            .child(self.input_row("收件人", &editor.to))
                            .child(self.input_row("抄送", &editor.cc))
                            .child(self.input_row("主题", &editor.subject))
                            .child(self.attachments(&editor.mail.files, true, cx))
                            .child(Textarea::new(&editor.body).disabled(self.busy).h(px(390.))),
                    ),
            )
    }
}
impl Render for Owl {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(w.viewport_size().width);
        let compact = self.collapsed != (width < 1060.);
        let failures = self.reports.values().filter(|r| r.is_err()).count();
        let work = if let Some(e) = &self.editor {
            self.compose(e, cx)
        } else if let Some(page) = &self.page {
            self.settings(page, cx)
        } else {
            let ids = self.visible();
            let list_width = (width * 0.264).clamp(260., 380.);
            h_flex()
                .size_full()
                .child(self.sidebar(compact, cx))
                .child(self.list(list_width, &ids, cx))
                .child(self.reader(
                    &ids,
                    width - list_width - if compact { 57. } else { 205. } < 560.,
                    cx,
                ))
        };
        v_flex()
            .id("owl")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(PAGE))
            .text_color(rgb(TEXT))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(relative(1.45))
            .on_action(cx.listener(|this, _: &Compose, w, cx| this.act(A::New, w, cx)))
            .on_action(cx.listener(|this, _: &FindMail, w, cx| this.act(A::Find, w, cx)))
            .on_action(cx.listener(|this, _: &AboutOwl, w, cx| this.act(A::About, w, cx)))
            .on_action(cx.listener(|this, _: &Settings, w, cx| this.act(A::Settings, w, cx)))
            .on_action(cx.listener(|this, _: &SaveDraft, w, cx| this.act(A::Save, w, cx)))
            .on_action(cx.listener(|this, _: &Quit, w, cx| this.act(A::Quit, w, cx)))
            .child(self.title(width, cx))
            .child(div().flex_1().min_h_0().child(work))
            .child(
                h_flex()
                    .px_3()
                    .gap_2()
                    .h(px(26.))
                    .flex_shrink_0()
                    .bg(rgb(BAR))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .text_color(rgb(DIM))
                    .child(icon(
                        if self.busy || !self.jobs.is_empty() {
                            G::Clock
                        } else {
                            G::HardDrive
                        },
                        13.,
                    ))
                    .child(text(self.status.clone(), 11.5, SUB).truncate().flex_1())
                    .when(failures > 0 && self.jobs.is_empty(), |e| {
                        e.child(text(
                            format!("{failures} 个邮箱同步失败 · 请查看邮箱管理"),
                            11.5,
                            TEXT,
                        ))
                    })
                    .when(!self.jobs.is_empty(), |e| {
                        e.child(text(
                            format!("正在同步 {} 个邮箱", self.jobs.len()),
                            11.5,
                            SUB,
                        ))
                    })
                    .when(self.cancel_sync.is_some() || !self.jobs.is_empty(), |e| {
                        e.child(
                            self.button("stop-sync", G::X, "取消同步", A::CancelSync, cx)
                                .disabled(false),
                        )
                    })
                    .child(text(
                        format!(
                            "{} 封未读",
                            self.mails
                                .iter()
                                .filter(|m| Folder::Unread.matches(m))
                                .count()
                        ),
                        11.5,
                        DIM,
                    )),
            )
    }
}
