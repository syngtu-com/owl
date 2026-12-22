//! 正文和收件人视角的预览共用同一份内容，窄窗改为上下布局。
use super::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use model::reading::{Family, Font, Node, Run, web_link};
use rich::{Panel, Rich};

#[derive(Clone, Copy)]
enum Format {
    Family(Option<Family>),
    Size(u8),
    Color(u32),
    Bold,
    Italic,
    Underline,
    Strike,
    Clear,
}
impl Format {
    fn apply(self, f: &mut Font) {
        match self {
            Self::Family(v) => f.family = v,
            Self::Size(v) => f.size = v,
            Self::Color(v) => f.color = v,
            Self::Bold => f.bold = !f.bold,
            Self::Italic => f.italic = !f.italic,
            Self::Underline => f.underline = !f.underline,
            Self::Strike => f.strike = !f.strike,
            Self::Clear => *f = Font::default(),
        }
    }
}
fn menu(
    id: &'static str,
    label: String,
    items: Vec<(&'static str, Format)>,
    disabled: bool,
    cx: &Context<Owl>,
) -> impl IntoElement + use<> {
    let weak = cx.weak_entity();
    Button::new(id)
        .small()
        .ghost()
        .h(px(29.))
        .disabled(disabled)
        .accessibility_label(label.clone())
        .child(label)
        .child(icon(G::ChevronDown, 12.))
        .dropdown_menu(move |mut menu, _, _| {
            for &(name, op) in &items {
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(name).on_click(move |_, w, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(e) = &mut this.editor {
                            e.rich.format(|f| op.apply(f), w, cx);
                        }
                    });
                }));
            }
            menu
        })
}
fn tool(id: &'static str, g: G, disabled: bool, active: bool) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .disabled(disabled)
        .accessibility_label(id)
        .tooltip(id)
        .h(px(29.))
        .w(px(30.))
        .when(active, |b| b.bg(rgb(ACTIVE)))
        .child(icon(g, 15.))
}
fn table_panel(rows: Vec<Vec<String>>, w: &mut Window, cx: &mut Context<Owl>) -> Panel {
    Panel::Table(
        rows.into_iter()
            .map(|row| row.into_iter().map(|s| field("", &s, w, cx)).collect())
            .collect(),
    )
}
fn edit_panel(r: &mut Rich, id: Option<String>, link: bool, w: &mut Window, cx: &mut Context<Owl>) {
    let object = id.as_ref().and_then(|key| r.objects.get(key));
    let panel = match object {
        Some(Node::Group(_, _, rows)) => {
            let data = rows
                .iter()
                .filter_map(|row| {
                    let Node::Group(_, _, cells) = row else {
                        return None;
                    };
                    Some(
                        cells
                            .iter()
                            .map(|cell| {
                                if let Node::Group(_, _, children) = cell
                                    && let Some(Node::Line(runs)) = children.first()
                                {
                                    return runs.iter().map(|r| r.text.as_str()).collect();
                                }
                                String::new()
                            })
                            .collect(),
                    )
                })
                .collect();
            table_panel(data, w, cx)
        }
        Some(Node::Line(runs)) => Panel::Link(
            field("显示文字", &runs[0].text, w, cx),
            field("https://", &runs[0].href.clone().unwrap_or_default(), w, cx),
        ),
        Some(_) => return,
        None if link => Panel::Link(
            field("显示文字", &r.body.read(cx).selected_value(), w, cx),
            field("https://", "", w, cx),
        ),
        None => table_panel(vec![vec![String::new(); 3]; 3], w, cx),
    };
    let first = match &panel {
        Panel::Link(label, url) => Some(if label.read(cx).value().is_empty() {
            label
        } else {
            url
        }),
        Panel::Table(rows) => rows.first().and_then(|row| row.first()),
    };
    if let Some(input) = first {
        input.update(cx, |s, cx| s.focus(w, cx));
    }
    r.editing = id;
    r.panel = Some(panel);
    cx.notify();
}
impl Owl {
    fn confirm_insert(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let node = match &e.rich.panel {
            Some(Panel::Link(label, url)) => {
                let Some(url) = web_link(&url.read(cx).value()) else {
                    self.status =
                        "请输入完整的 https:// 或 http:// 网页地址，不可包含账号密码".into();
                    cx.notify();
                    return;
                };
                let mut text = label.read(cx).value().trim().to_owned();
                if text.is_empty() {
                    text.clone_from(&url);
                }
                Node::Line(vec![Run {
                    text,
                    href: Some(url),
                    font: Font {
                        underline: true,
                        color: 0x1565c0,
                        ..e.rich.typing
                    },
                }])
            }
            Some(Panel::Table(rows)) => rich::table(
                rows.iter()
                    .map(|row| row.iter().map(|f| f.read(cx).value().to_string()).collect())
                    .collect(),
            ),
            None => return,
        };
        e.rich.insert(node, w, cx);
        self.status = "已更新正文 · 点击链接或表格可再次编辑".into();
    }

    fn insert_panel(&self, p: &Panel, editing: bool, cx: &Context<Self>) -> Div {
        let mut form = surface().p_3().gap_2();
        match p {
            Panel::Link(label, url) => {
                form = form
                    .child(self.input_row("显示文字", label))
                    .child(self.input_row("链接地址", url));
            }
            Panel::Table(rows) => {
                let mut tools = h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(text("首行为表头", 12., DIM));
                for (label, by_row, add) in [
                    ("＋ 行", true, true),
                    ("− 行", true, false),
                    ("＋ 列", false, true),
                    ("− 列", false, false),
                ] {
                    let n = if by_row {
                        rows.len()
                    } else {
                        rows.first().map_or(0, Vec::len)
                    };
                    let limit = if by_row { 20 } else { 8 };
                    tools = tools.child(
                        Button::new(label)
                            .small()
                            .ghost()
                            .child(label)
                            .disabled(self.busy || if add { n >= limit } else { n <= 1 })
                            .on_click(cx.listener(move |this, _, w, cx| {
                                let Some(Panel::Table(rows)) =
                                    this.editor.as_mut().and_then(|e| e.rich.panel.as_mut())
                                else {
                                    return;
                                };
                                if by_row {
                                    if add {
                                        rows.push(
                                            (0..rows[0].len())
                                                .map(|_| field("", "", w, cx))
                                                .collect(),
                                        );
                                    } else if rows.len() > 1 {
                                        rows.pop();
                                    }
                                } else {
                                    for row in rows {
                                        if add {
                                            row.push(field("", "", w, cx));
                                        } else if row.len() > 1 {
                                            row.pop();
                                        }
                                    }
                                }
                                cx.notify()
                            })),
                    );
                }
                form = form.child(tools);
                for row in rows {
                    form = form.child(
                        h_flex().w_full().gap_1().children(
                            row.iter()
                                .map(|f| div().flex_1().min_w_0().child(control(f))),
                        ),
                    );
                }
            }
        }
        form.child(
            h_flex()
                .gap_2()
                .justify_end()
                .child(
                    Button::new("cancel-insert")
                        .small()
                        .ghost()
                        .child("取消")
                        .on_click(cx.listener(|this, _, w, cx| {
                            if let Some(e) = &mut this.editor {
                                e.rich.panel = None;
                                e.rich.editing = None;
                                e.rich.body.update(cx, |s, cx| s.focus(w, cx));
                                cx.notify();
                            }
                        })),
                )
                .child(
                    Button::new("confirm-insert")
                        .small()
                        .primary()
                        .child(if editing {
                            "应用修改"
                        } else {
                            "插入正文"
                        })
                        .on_click(cx.listener(|this, _, w, cx| this.confirm_insert(w, cx))),
                ),
        )
    }

    pub(super) fn writing(&self, e: &Editor, wide: bool, cx: &Context<Self>) -> Div {
        let r = &e.rich;
        let frozen = self.busy || r.panel.is_some();
        let range = r.body.read(cx).selected_range();
        let f = if range.is_empty() {
            r.typing
        } else {
            r.at(range.start)
        };
        let families = [
            ("默认字体", None),
            ("黑体", Some(Family::CjkSans)),
            ("宋体", Some(Family::CjkSerif)),
            ("Arial", Some(Family::Sans)),
            ("Georgia", Some(Family::Georgia)),
            ("Times New Roman", Some(Family::Serif)),
            ("等宽", Some(Family::Mono)),
        ];
        let family = families
            .iter()
            .find(|(_, v)| *v == f.family)
            .map_or("默认字体", |(s, _)| *s);
        let mut tools = h_flex()
            .flex_wrap()
            .gap_1()
            .child(menu(
                "font",
                family.into(),
                families.map(|(s, v)| (s, Format::Family(v))).to_vec(),
                frozen,
                cx,
            ))
            .child(menu(
                "font-size",
                format!("{} px", f.size),
                [
                    ("12", 12),
                    ("14", 14),
                    ("15", 15),
                    ("16", 16),
                    ("18", 18),
                    ("20", 20),
                    ("24", 24),
                    ("28", 28),
                    ("32", 32),
                ]
                .map(|(s, v)| (s, Format::Size(v)))
                .to_vec(),
                frozen,
                cx,
            ));
        for (name, g, op, active) in [
            ("加粗", G::Bold, Format::Bold, f.bold),
            ("斜体", G::Italic, Format::Italic, f.italic),
            ("下划线", G::Underline, Format::Underline, f.underline),
            ("删除线", G::Strikethrough, Format::Strike, f.strike),
            ("清除格式", G::RemoveFormatting, Format::Clear, false),
        ] {
            tools = tools.child(tool(name, g, frozen, active).on_click(cx.listener(
                move |this, _, w, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.format(|f| op.apply(f), w, cx);
                    }
                },
            )));
        }
        for (i, (label, color)) in [
            ("墨黑", 0x202124),
            ("灰色", 0x667085),
            ("红色", 0xc93737),
            ("橙色", 0xc25a08),
            ("绿色", 0x12805b),
            ("蓝色", 0x1565c0),
            ("紫色", 0x7c3cb8),
        ]
        .into_iter()
        .enumerate()
        {
            tools = tools.child(
                Button::new(("ink", i))
                    .small()
                    .ghost()
                    .w(px(19.))
                    .h(px(26.))
                    .p_0()
                    .tooltip(label)
                    .disabled(frozen)
                    .child(
                        div()
                            .size(px(15.))
                            .rounded_full()
                            .bg(rgb(color))
                            .border_1()
                            .border_color(rgb(if color == f.color { TEXT } else { 0x818187 })),
                    )
                    .when(!frozen, |d| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(e) = &mut this.editor {
                                e.rich.format(|f| Format::Color(color).apply(f), w, cx);
                            }
                        }))
                    })
                    .accessibility_label(label),
            );
        }
        for (name, g, link) in [("插入链接", G::Link, true), ("插入表格", G::Table, false)]
        {
            tools = tools.child(tool(name, g, frozen, false).on_click(cx.listener(
                move |this, _, w, cx| {
                    if let Some(e) = &mut this.editor {
                        edit_panel(&mut e.rich, None, link, w, cx);
                    }
                },
            )));
        }
        tools = tools
            .child(
                tool("插入图片", G::Image, frozen, false)
                    .on_click(cx.listener(|this, _, w, cx| this.attach(true, w, cx))),
            )
            .child(spacer())
            .child(
                Button::new("show-preview")
                    .small()
                    .ghost()
                    .child(icon(G::Eye, 15.))
                    .child(if r.preview {
                        "收起预览"
                    } else {
                        "显示预览"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(e) = &mut this.editor {
                            e.rich.preview = !e.rich.preview;
                            cx.notify();
                        }
                    })),
            );
        let input = Textarea::new(&r.body)
            .bg(rgb(FIELD))
            .rounded(px(9.))
            .disabled(frozen)
            .h(px(if wide { 330. } else { 235. }))
            .on_token_click(cx.listener(
                |this, event: &gpui_kit::component::input::InlineTokenClickEvent, w, cx| {
                    if let Some(e) = &mut this.editor {
                        edit_panel(
                            &mut e.rich,
                            Some(event.token().id().to_string()),
                            false,
                            w,
                            cx,
                        );
                    }
                },
            ));
        let mut panes = if wide && r.preview {
            h_flex().items_start()
        } else {
            v_flex()
        };
        panes = panes.w_full().gap_3().child(
            v_flex()
                .min_w_0()
                .gap_2()
                .when(wide && r.preview, |d| d.flex_1())
                .child(input),
        );
        if r.preview {
            let page = content_preview::reading::compose_page(&r.nodes(cx), &r.pictures, wide);
            panes = panes.child(v_flex().min_w_0().when(wide, |d| d.flex_1()).child(page));
        }
        let mut area = v_flex().gap_2().child(tools);
        if let Some(p) = &r.panel {
            area = area.child(self.insert_panel(p, r.editing.is_some(), cx));
        }
        area = area.child(text(
            "选中文字修改格式，或先选格式再输入。点击表格或链接可编辑，退格可移除。",
            12.,
            DIM,
        ));
        if r.quote.is_some() {
            area = area.child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(text(
                        "已引用原邮件 · 已加载的图片将作为副本随信发出",
                        12.,
                        SUB,
                    ))
                    .child(
                        Button::new("remove-quote")
                            .ghost()
                            .small()
                            .disabled(frozen)
                            .child("移除引用")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(e) = &mut this.editor {
                                    e.rich.quote = None;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        area.child(panes)
    }
}
