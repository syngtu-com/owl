//! 写信工具栏和单区原生富文本画布。
//! @author Andersen
mod library;
mod markdown;
pub(super) mod translate;
use super::content_preview::reading::{picture, preview_nodes};
use super::*;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use model::reading::{Align, Family, Font, Node, Run, Width, web_link};
use rich::{Panel, Rich};

/// 富文本工具栏的格式命令。
#[derive(Clone, Copy)]
enum Format {
    /// 设置段落标题级别。
    Heading(u8),
    /// 选择可用字体系列。
    Family(Option<Family>),
    /// 调整文字大小。
    Size(u8),
    /// 修改选中文字颜色。
    Color(u32),
    /// 切换加粗。
    Bold,
    /// 切换斜体。
    Italic,
    /// 切换下划线。
    Underline,
    /// 切换删除线。
    Strike,
    /// 还原默认文字样式。
    Clear,
}
impl Format {
    /// 把当前命令应用到选区或后续输入。
    fn apply(self, f: &mut Font) {
        match self {
            Self::Heading(size) => {
                f.size = size;
                f.bold = size > 15;
            }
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
/// 组织可选的字体与段落命令。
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
        .child(label.clone())
        .child(icon(G::ChevronDown, 12.))
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.check_side(Side::Right);
            for &(name, op) in &items {
                let weak = weak.clone();
                let item = if let Format::Heading(size) = op {
                    PopupMenuItem::element(move |_, _| {
                        text(
                            name,
                            if size == 15 { 13. } else { size as f32 * 0.72 },
                            palette().text,
                        )
                        .when(size > 15, |t| t.font_weight(FontWeight::SEMIBOLD))
                        .py_1()
                        .min_w(px(86.))
                    })
                } else {
                    PopupMenuItem::new(name)
                };
                menu = menu.item(
                    item.checked(name == label.trim_end_matches(" px"))
                        .on_click(move |_, w, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(e) = &mut this.editor {
                                    if let Format::Heading(size) = op {
                                        e.rich.heading(size, w, cx)
                                    } else {
                                        e.rich.format(|f| op.apply(f), w, cx);
                                    }
                                }
                            });
                        }),
                );
            }
            menu
        })
}
/// 生成编辑器的工具按钮。
fn tool(id: &'static str, g: G, disabled: bool, active: bool) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .disabled(disabled)
        .accessibility_label(id)
        .tooltip(id)
        .h(px(29.))
        .w(px(30.))
        .when(active, |b| {
            b.bg(rgb(palette().selected))
                .text_color(rgb(palette().accent))
        })
        .child(icon(g, 15.))
}
/// 编辑待插入的表格内容。
fn table_panel(rows: Vec<Vec<String>>, w: &mut Window, cx: &mut Context<Owl>) -> Panel {
    Panel::Table(
        rows.into_iter()
            .map(|row| row.into_iter().map(|s| field("", &s, w, cx)).collect())
            .collect(),
    )
}
/// 提供链接或对象的编辑表单。
fn edit_panel(r: &mut Rich, id: Option<usize>, link: bool, w: &mut Window, cx: &mut Context<Owl>) {
    let object = id.as_ref().and_then(|key| r.doc.objects.get(key));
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
            field("显示文字", &r.doc.selected_text(), w, cx),
            field("https://", "", w, cx),
        ),
        None => table_panel(vec![vec![String::new(); 3]; 3], w, cx),
    };
    let first = match &panel {
        Panel::Library(..) => None,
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
    /// 校验输入后插入正文节点。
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
                    anchor: None,
                    text,
                    href: Some(url),
                    font: Font {
                        underline: true,
                        color: 0x1565c0,
                        ..e.rich.doc.typing
                    },
                }])
            }
            Some(Panel::Table(rows)) => rich::table(
                rows.iter()
                    .map(|row| row.iter().map(|f| f.read(cx).value().to_string()).collect())
                    .collect(),
            ),
            Some(Panel::Library(..)) | None => return,
        };
        e.rich.insert(node, w, cx);
        self.status = "已更新正文 · 点击链接或表格可再次编辑".into();
    }

    /// 展示当前激活的插入工具。
    fn insert_panel(&self, p: &Panel, editing: bool, cx: &Context<Self>) -> Div {
        let mut form = surface().p_3().gap_2();
        match p {
            Panel::Library(..) => return form,
            Panel::Link(label, url) => {
                form = form
                    .child(self.input_row("显示文字", label))
                    .child(self.input_row("链接地址", url));
            }
            Panel::Table(rows) => {
                let mut tools =
                    h_flex()
                        .gap_1()
                        .flex_wrap()
                        .child(text("首行为表头", 12., palette().dim));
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
                                e.rich.focus.focus(w, cx);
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

    /// 组合文字排版和插入控件。
    fn rich_tools(&self, r: &Rich, expanded: bool, frozen: bool, cx: &Context<Self>) -> Div {
        let range = r.doc.selection();
        let f = if range.is_empty() {
            r.doc.typing
        } else {
            r.doc.at(range.start)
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
        let heading = match (f.bold, f.size) {
            (true, 28) => "标题 1",
            (true, 24) => "标题 2",
            (true, 21) => "标题 3",
            _ => "正文",
        };
        let mut tools = h_flex()
            .flex_wrap()
            .gap(px(2.))
            .child(menu(
                "heading",
                heading.into(),
                [("正文", 15), ("标题 1", 28), ("标题 2", 24), ("标题 3", 21)]
                    .map(|(name, size)| (name, Format::Heading(size)))
                    .to_vec(),
                frozen,
                cx,
            ))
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
            ))
            .child(separator());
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
        let weak = cx.weak_entity();
        tools = tools.child(
            Button::new("font-color")
                .small()
                .ghost()
                .h(px(29.))
                .px_2()
                .disabled(frozen)
                .accessibility_label("文字颜色")
                .tooltip("文字颜色")
                .child(
                    div()
                        .size(px(15.))
                        .bg(rgb(f.color))
                        .border_1()
                        .border_color(rgb(0x979ba6))
                        .rounded_full(),
                )
                .child(icon(G::ChevronDown, 12.))
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu.min_w(px(120.)).check_side(Side::Right);
                    for (label, color) in [
                        ("墨黑", 0x202124),
                        ("灰色", 0x667085),
                        ("红色", 0xc93737),
                        ("橙色", 0xc25a08),
                        ("绿色", 0x12805b),
                        ("蓝色", 0x1565c0),
                        ("紫色", 0x7c3cb8),
                    ] {
                        let weak = weak.clone();
                        menu = menu.item(
                            PopupMenuItem::element(move |_, _| {
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(14.))
                                            .rounded_full()
                                            .bg(rgb(color))
                                            .border_1()
                                            .border_color(rgb(0x858992)),
                                    )
                                    .child(text(label, 13., palette().text))
                            })
                            .checked(color == f.color)
                            .on_click(move |_, w, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.rich.format(
                                            |font| Format::Color(color).apply(font),
                                            w,
                                            cx,
                                        );
                                    }
                                });
                            }),
                        );
                    }
                    menu
                }),
        );
        tools = tools.child(
            self.button(
                "more-format",
                G::ChevronDown,
                if expanded { "收起" } else { "更多格式" },
                A::MoreFormat,
                cx,
            )
            .disabled(frozen),
        );
        if !expanded {
            return tools;
        }
        let para = r.doc.para(r.doc.row(range.start));
        tools = tools.child(separator());
        for (name, g, align, list) in [
            ("左对齐", G::TextAlignStart, Some(Align::Left), None),
            ("居中", G::TextAlignCenter, Some(Align::Center), None),
            ("右对齐", G::TextAlignEnd, Some(Align::Right), None),
            ("项目符号", G::List, None, Some(rich::List::Bullet)),
            ("编号列表", G::ListOrdered, None, Some(rich::List::Number)),
        ] {
            tools = tools.child(
                tool(
                    name,
                    g,
                    frozen,
                    align == Some(para.align) || list == Some(para.list),
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.paragraph(align, list);
                        e.rich.focus.focus(w, cx);
                        cx.notify();
                    }
                })),
            );
        }
        tools = tools.child(separator());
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
        tools
    }
    /// 绘制当前正文编辑方式的工作区。
    pub(super) fn writing(&self, e: &Editor, width: f32, cx: &Context<Self>) -> Div {
        let r = &e.rich;
        let frozen = self.busy || r.panel.is_some();
        if let Some(nodes) = &r.preview {
            return self.mail_preview(r, nodes, width, cx);
        }
        let mut tools = if r.doc.markdown {
            self.markdown_tools(r, frozen, cx)
        } else {
            self.rich_tools(r, e.more_format, frozen, cx)
        };
        tools = tools
            .child(
                tool("插入图片", G::Image, frozen, false)
                    .on_click(cx.listener(|this, _, w, cx| this.attach(true, w, cx))),
            )
            .child(spacer());
        let mut library = h_flex().gap_1().flex_shrink_0();
        for (label, g, sig) in [
            ("签名", G::Signature, true),
            ("模板", G::LayoutTemplate, false),
        ] {
            library = library.child(
                Button::new(label)
                    .small()
                    .ghost()
                    .disabled(
                        self.busy || matches!(r.panel, Some(Panel::Table(_) | Panel::Link(..))),
                    )
                    .accessibility_label(label)
                    .child(icon(g, 15.))
                    .child(label)
                    .child(icon(G::ChevronDown, 12.))
                    .on_click(cx.listener(move |this, _, w, cx| this.open_library(sig, w, cx))),
            );
        }
        if !r.doc.markdown && self.ai.settings.available(crate::ai::Kind::TranslateMail) {
            tools = tools.child(
                tool(
                    "翻译选中内容或正文",
                    G::Languages,
                    frozen || e.translation.is_some(),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.prepare_draft_translation(cx))),
            );
        }
        tools = tools.child(library);
        let mut area = v_flex().gap_2().child(toolbar(tools));
        if e.translation.is_some() {
            area = area.child(self.draft_translation(e, cx));
        }
        if let Some(panel) = &r.panel {
            area = area.child(match panel {
                Panel::Library(sig, name, delete) => self.library_panel(e, *sig, name, *delete, cx),
                _ => self.insert_panel(panel, r.editing.is_some(), cx),
            });
        }
        if r.quote.is_some() {
            area = area.child(
                h_flex()
                    .gap_2()
                    .child(text(
                        "引用原邮件 · 已加载的图片将作为副本随信发出",
                        12.,
                        palette().sub,
                    ))
                    .child(
                        Button::new("remove-quote")
                            .small()
                            .ghost()
                            .child("移除引用")
                            .disabled(frozen)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(e) = &mut this.editor {
                                    e.rich.quote = None;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        if r.doc.markdown
            && (r.attach_source || !r.doc.objects.is_empty() || r.doc.text.len() > 128 * 1024)
        {
            let note = if r.attach_source {
                "将附带 message.md 源码，包含原文中的链接和标记。内嵌对象以文字表示，不含独立原信引用。"
            } else if r.doc.text.len() > 128 * 1024 {
                "长文本可能按原文发送，请先预览。"
            } else {
                "图片及特殊排版作为独立内容保留。切回富文本可调整原有排版。"
            };
            area = area.child(text(note, 12., palette().sub).px_2());
        }
        area.child(self.paper(r, frozen, cx))
    }

    /// 显示实际邮件内容的只读预览。
    fn mail_preview(&self, r: &Rich, nodes: &[Node], width: f32, cx: &Context<Self>) -> Div {
        let mut bar = h_flex()
            .w_full()
            .gap_1()
            .child(icon(G::Eye, 15.).text_color(rgb(palette().dim)))
            .child(text("邮件预览", 13., palette().text))
            .child(spacer());
        if r.doc.markdown && r.attach_source {
            bar = bar
                .child(icon(G::Paperclip, 14.))
                .child(text("message.md", 12., palette().sub))
                .child(separator());
        }
        for (label, g, narrow) in [("桌面", G::Monitor, false), ("手机", G::Smartphone, true)] {
            bar = bar.child(
                Button::new(label)
                    .small()
                    .ghost()
                    .h(px(29.))
                    .px_2()
                    .when(narrow == r.narrow_preview, |b| {
                        b.bg(rgb(palette().selected))
                            .text_color(rgb(palette().accent))
                    })
                    .accessibility_label(format!("{label}宽度预览"))
                    .child(icon(g, 15.))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(e) = &mut this.editor {
                            e.rich.narrow_preview = narrow;
                            cx.notify();
                        }
                    })),
            );
        }
        bar = bar.child(separator()).child(
            Button::new("back-edit")
                .small()
                .ghost()
                .child(icon(G::PencilLine, 14.))
                .child("返回编辑")
                .accessibility_label("返回编辑")
                .on_click(cx.listener(|this, _, w, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.preview = None;
                        e.rich.focus.focus(w, cx);
                        e.rich.follow.set(true);
                        cx.notify();
                    }
                })),
        );
        let width = (width - 40.).min(if r.narrow_preview { 390. } else { 1040. });
        let inner =
            (width - if r.narrow_preview { 40. } else { 64. }).clamp(1., rich::typeset::COLUMN);
        let mut content = v_flex()
            .w_full()
            .min_w_0()
            .max_w(px(rich::typeset::COLUMN))
            .min_h(px(400.))
            .child(preview_nodes(nodes, &r.pictures, Some(inner)));
        if let Some(q) = &r.quote {
            content = content.child(preview_nodes(
                std::slice::from_ref(q),
                &r.pictures,
                Some(inner),
            ));
        }
        v_flex().w_full().gap_2().child(toolbar(bar)).child(
            v_flex()
                .w_full()
                .items_center()
                .child(sheet(r.narrow_preview).max_w(px(width)).child(content)),
        )
    }
}

/// 提供常用的编辑和预览操作。
fn toolbar(bar: Div) -> Div {
    bar.w_full()
        .min_w_0()
        .rounded(px(6.))
        .px_2()
        .py(px(7.))
        .bg(rgb(palette().side))
        .border_1()
        .border_color(rgb(palette().edge))
}
/// 构造具有可读栏宽的正文画布。
fn sheet(narrow: bool) -> Div {
    v_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .px(px(32.))
        .py(px(34.))
        .when(narrow, |p| p.max_w(px(390.)).px(px(20.)).py(px(24.)))
        .rounded(px(8.))
        .bg(rgb(0xffffff))
        .text_color(rgb(0x202124))
        .overflow_hidden()
}

/// 分隔功能不同的工具组。
fn separator() -> Div {
    div().h(px(17.)).w(px(1.)).mx_1().bg(rgb(palette().edge))
}

/// 绑定目标图片的拖动缩放状态。
struct ResizeImage;
impl Render for ResizeImage {
    /// 绘制拖动调整图片时的反馈。
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Owl {
    /// 依据指针变化更新图片显示尺寸。
    fn resize_image(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(e) = &mut self.editor else {
            return;
        };
        if let Some((pos, start, width, factor)) = e.rich.resize
            && let Some(Node::Image {
                width: dest,
                height,
                ..
            }) = e.rich.doc.objects.get_mut(&pos)
        {
            *dest = Some(Width::Px(
                (width + factor * f32::from(x - start)).clamp(48., 1200.) as u16,
            ));
            *height = None;
            cx.notify();
        }
    }
    /// 绘制正文内可编辑的图像对象。
    fn media(&self, r: &Rich, pos: usize, n: &Node, cx: &Context<Self>) -> AnyElement {
        let selected = r.doc.selection().contains(&pos);
        let mut frame = div()
            .relative()
            .flex_shrink_0()
            .max_w_full()
            .rounded_sm()
            .border_1()
            .border_color(rgb(if selected { 0x3776d6 } else { 0xffffff }));
        if let Node::Image {
            index,
            width,
            height,
            ..
        } = n
            && let Some((_, pic)) = r.pictures.iter().find(|(i, _)| i == index)
        {
            let natural = pic
                .bytes()
                .get(16..20)
                .map(|s| u32::from_be_bytes(s.try_into().unwrap()) as f32)
                .unwrap_or(600.);
            let current = if let Some(Width::Px(n)) = width {
                *n as f32
            } else {
                natural
            };
            let actual = std::rc::Rc::new(std::cell::Cell::new(current));
            let measured = actual.clone();
            let align = r.doc.para(r.doc.row(pos)).align;
            let factor = match align {
                Align::Left => 1.,
                Align::Center => 2.,
                Align::Right => -1.,
            };
            let finish =
                |this: &mut Owl, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Owl>| {
                    this.resize_image(event.position.x, cx);
                    if let Some(e) = &mut this.editor {
                        e.rich.resize = None;
                    }
                };
            let handle = div()
                .id(("resize-inline", pos))
                .absolute()
                .bottom_0()
                .when(align == Align::Right, |d| d.left_0())
                .when(align != Align::Right, |d| d.right_0())
                .size(px(20.))
                .occlude()
                .bg(rgb(0x286ed3))
                .text_color(rgb(0xffffff))
                .rounded_tl_md()
                .flex()
                .items_center()
                .justify_center()
                .cursor_col_resize()
                .child(icon(G::MoveDiagonal2, 14.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        if let Some(e) = &mut this.editor {
                            let r = &mut e.rich;
                            r.focus.focus(w, cx);
                            r.checkpoint();
                            r.doc.anchor = pos;
                            r.doc.cursor = pos + '\u{fffc}'.len_utf8();
                            r.resize = Some((pos, event.position.x, actual.get(), factor));
                            cx.notify();
                        }
                    }),
                )
                .on_drag(ResizeImage, |_, _, _, cx| cx.new(|_| ResizeImage))
                .on_drag_move(cx.listener(|this, e: &DragMoveEvent<ResizeImage>, _, cx| {
                    this.resize_image(e.event.position.x, cx)
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(finish))
                .on_mouse_up_out(MouseButton::Left, cx.listener(finish));
            frame = frame
                .w_full()
                .max_w(px(current + 2.))
                .child(picture(pic, *width, *height))
                .child(
                    canvas(
                        move |bounds, _, _| measured.set(f32::from(bounds.size.width)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(handle)
                .when(selected, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_1()
                            .left_1()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .bg(rgb(0x253040))
                            .child(text(
                                format!("{} px · 拖动蓝色手柄缩放", current as u16),
                                12.,
                                0xffffff,
                            )),
                    )
                });
        } else {
            frame = frame
                .w_full()
                .child(preview_nodes(std::slice::from_ref(n), &r.pictures, None));
        }
        frame
            .id(("inline-item", pos))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, w, cx| {
                    cx.stop_propagation();
                    if let Some(e) = &mut this.editor {
                        let r = &mut e.rich;
                        r.focus.focus(w, cx);
                        r.doc.anchor = pos;
                        r.doc.cursor = pos + '\u{fffc}'.len_utf8();
                        if matches!(
                            r.doc.objects.get(&pos),
                            Some(Node::Group(model::reading::Block::Table, _, _))
                        ) {
                            edit_panel(r, Some(pos), false, w, cx);
                        }
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    /// 组合文字与非文字节点形成编辑画布。
    fn paper(&self, r: &Rich, frozen: bool, cx: &Context<Self>) -> Div {
        let owner = cx.entity();
        let focus = r.focus.clone();
        let doc = &r.doc;
        r.layout.clear();
        let mut body = v_flex()
            .min_h(px(400.))
            .max_w(px(if doc.markdown {
                916.
            } else {
                rich::typeset::COLUMN
            }))
            .w_full()
            .min_w_0()
            .cursor(CursorStyle::IBeam)
            .key_context("OwlWriter")
            .track_focus(&r.focus)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, w, cx| {
                        if !frozen {
                            w.handle_input(&focus, ElementInputHandler::new(bounds, owner), cx);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        let mut start = 0;
        let mut count = 0;
        let cursor_row = doc.row(doc.cursor);
        for (i, s) in doc.text.split('\n').enumerate() {
            let end = start + s.len();
            let para = doc.para(i);
            let spacing = if doc.markdown {
                None
            } else {
                let object = doc
                    .objects
                    .get(&start)
                    .filter(|_| s == "\u{fffc}" && para.list == rich::List::None);
                Some(
                    object
                        .and_then(rich::typeset::object_spacing)
                        .unwrap_or_else(|| {
                            let size = doc
                                .styles(start..end)
                                .iter()
                                .map(|(_, f)| f.size)
                                .max()
                                .unwrap_or(15);
                            rich::typeset::spacing(size, i == 0, para.list != rich::List::None)
                        }),
                )
            };
            let mut inner = v_flex()
                .min_w_0()
                .flex_1()
                .when(para.align == Align::Center, |d| d.items_center())
                .when(para.align == Align::Right, |d| d.items_end());
            for (&pos, n) in doc.objects.range(start..end) {
                if matches!(n, Node::Line(_)) {
                    continue;
                }
                if pos > start || doc.cursor == pos && doc.selection().is_empty() {
                    inner = inner.child(rich::TextBlock::new(
                        cx.entity(),
                        doc,
                        start..pos,
                        para.align,
                    ));
                }
                inner = if frozen {
                    inner.child(preview_nodes(std::slice::from_ref(n), &r.pictures, None))
                } else {
                    inner.child(self.media(r, pos, n, cx))
                };
                start = pos + '\u{fffc}'.len_utf8();
            }
            if start < end || s.is_empty() || doc.cursor == end && doc.selection().is_empty() {
                inner = inner.child(rich::TextBlock::new(
                    cx.entity(),
                    doc,
                    start..end,
                    para.align,
                ));
            }
            let mut row = h_flex().w_full().min_w_0().items_start().flex_shrink_0();
            if let Some((top, bottom)) = spacing {
                row = row.pt(px(top as f32)).pb(px(bottom as f32));
            } else {
                let active = cursor_row == i;
                row = row.child(
                    text(
                        (i + 1).to_string(),
                        12.,
                        if active { 0x3264aa } else { 0x8794a7 },
                    )
                    .w(px(35.))
                    .flex_shrink_0()
                    .pr_3()
                    .text_right()
                    .line_height(px(25.))
                    .border_r_1()
                    .border_color(rgb(0xe4e9ef))
                    .mr_4(),
                );
            }
            if para.list != rich::List::Number {
                count = 0;
            }
            if para.list != rich::List::None {
                let mark = if para.list == rich::List::Bullet {
                    "•".into()
                } else {
                    count += 1;
                    format!("{count}.")
                };
                row = row.child(
                    text(mark, 15., 0x536887)
                        .w(px(33.))
                        .pr_2()
                        .text_right()
                        .line_height(px(26.)),
                );
            }
            body = body.child(row.child(inner));
            start = end + 1;
        }
        let mut page = sheet(false);
        if !frozen {
            body = body
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, w, cx| {
                        if let Some(e) = &mut this.editor {
                            let r = &mut e.rich;
                            r.focus.focus(w, cx);
                            if let Some(pos) = r.layout.link(event.position) {
                                edit_panel(r, Some(pos), true, w, cx);
                                return;
                            }
                            let p = r.layout.hit(event.position).unwrap_or(r.doc.text.len());
                            r.doc.select(p, event.modifiers.shift);
                            if event.click_count >= 2 && r.doc.text.is_char_boundary(p) {
                                let a = r.doc.text[..p]
                                    .rsplit_once('\n')
                                    .map_or(0, |(s, _)| s.len() + 1);
                                let b = r.doc.text[p..]
                                    .find('\n')
                                    .map_or(r.doc.text.len(), |i| p + i);
                                r.doc.anchor = a;
                                r.doc.cursor = b;
                            }
                            r.selecting = true;
                            w.notify_text_selection_changed(&r.focus);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, w, cx| {
                    if let Some(e) = &mut this.editor
                        && e.rich.selecting
                        && event.dragging()
                        && let Some(p) = e.rich.layout.hit(event.position)
                    {
                        e.rich.doc.select(p, true);
                        w.notify_text_selection_changed(&e.rich.focus);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| {
                        if let Some(e) = &mut this.editor {
                            e.rich.selecting = false;
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| {
                        if let Some(e) = &mut this.editor {
                            e.rich.selecting = false;
                        }
                    }),
                )
                .on_key_down(cx.listener(|this, k, w, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.key(k, w, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &Paste, w, cx| {
                    if let Some(item) = cx.read_from_clipboard() {
                        EntityInputHandler::paste(this, item, w, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &SelectAll, w, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.doc.anchor = 0;
                        e.rich.doc.cursor = e.rich.doc.text.len();
                        w.notify_text_selection_changed(&e.rich.focus);
                        cx.notify();
                    }
                }))
                .on_action(cx.listener(|this, _: &Copy, _, cx| {
                    if let Some(e) = &this.editor
                        && !e.rich.doc.selection().is_empty()
                    {
                        cx.write_to_clipboard(e.rich.copy_item());
                    }
                }))
                .on_action(cx.listener(|this, _: &Cut, w, cx| {
                    if let Some(e) = &this.editor
                        && !e.rich.doc.selection().is_empty()
                    {
                        cx.write_to_clipboard(e.rich.copy_item());
                        this.replace_text_in_range(None, "", w, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &Undo, _, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.history(false);
                        cx.notify();
                    }
                }))
                .on_action(cx.listener(|this, _: &Redo, _, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.history(true);
                        cx.notify();
                    }
                }));
        }
        page = page.child(body);
        if let Some(q) = &r.quote {
            page = page.child(
                preview_nodes(std::slice::from_ref(q), &r.pictures, None)
                    .max_w(px(rich::typeset::COLUMN)),
            );
        }
        page
    }
}
