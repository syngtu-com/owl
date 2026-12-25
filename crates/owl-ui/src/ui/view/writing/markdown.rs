//! 提供源码编辑模式选择与常用语法工具。
//! @author Andersen
use super::*;

impl Owl {
    /// 提供富文本与标记源码的切换入口。
    pub(in crate::ui::view) fn writer_modes(&self, r: &Rich, cx: &Context<Self>) -> Div {
        let preview = r.preview.is_some();
        let mut modes = h_flex()
            .gap(px(2.))
            .rounded(px(9.))
            .bg(rgb(palette().bar))
            .p(px(3.))
            .ml_2()
            .flex_shrink_0();
        for (i, label) in ["富文本", "Markdown", "预览"].into_iter().enumerate() {
            let active = if preview {
                i == 2
            } else {
                i == usize::from(r.doc.markdown)
            };
            let action = match i {
                2 if preview => "返回编辑",
                2 => "预览邮件排版",
                1 => "切换到Markdown编辑",
                _ => "切换到富文本编辑",
            };
            modes = modes.child(
                Button::new(("editor-mode", i))
                    .small()
                    .ghost()
                    .h(px(27.))
                    .px(px(11.))
                    .rounded(px(7.))
                    .disabled(self.busy || r.panel.is_some() || r.marked.is_some())
                    .when(active, |b| b.bg(rgb(palette().active)))
                    .when(i == 2, |b| b.child(icon(G::Eye, 14.)))
                    .child(text(
                        label,
                        12.5,
                        if active {
                            palette().text
                        } else {
                            palette().sub
                        },
                    ))
                    .accessibility_label(action)
                    .tooltip(action)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let Some(e) = &mut this.editor else { return };
                        let r = &mut e.rich;
                        if i == 2 && r.preview.is_none() {
                            r.selecting = false;
                            r.preview = Some(r.doc.formatted(0..r.doc.text.len()));
                            r.scroll.set_offset(point(px(0.), px(0.)));
                        } else {
                            if i < 2 && r.doc.markdown != (i == 1) {
                                r.switch_markdown();
                            }
                            r.preview = None;
                            r.focus.focus(w, cx);
                            r.follow.set(true);
                            w.notify_text_input_changed(&r.focus);
                        }
                        cx.notify();
                    })),
            );
        }
        modes
    }

    /// 为源码选择区提供常用语法工具。
    pub(super) fn markdown_tools(&self, r: &Rich, frozen: bool, cx: &Context<Self>) -> Div {
        let mut tools = h_flex().flex_wrap().gap(px(2.));
        let blocked =
            frozen || r.marked.is_some() || r.doc.objects.range(r.doc.selection()).next().is_some();
        for (label, glyph, short, before, sample, after, block) in [
            ("一级标题", None, "H1", "# ", "标题", "", true),
            ("二级标题", None, "H2", "## ", "小标题", "", true),
            ("加粗", Some(G::Bold), "", "**", "加粗文字", "**", false),
            ("斜体", Some(G::Italic), "", "*", "斜体文字", "*", false),
            (
                "删除线",
                Some(G::Strikethrough),
                "",
                "~~",
                "文字",
                "~~",
                false,
            ),
            ("引用", Some(G::Quote), "", "> ", "引用内容", "", true),
            ("项目符号", Some(G::List), "", "- ", "列表项", "", true),
            (
                "编号列表",
                Some(G::ListOrdered),
                "",
                "1. ",
                "列表项",
                "",
                true,
            ),
            (
                "任务列表",
                Some(G::ListChecks),
                "",
                "- [ ] ",
                "任务",
                "",
                true,
            ),
            (
                "插入链接",
                Some(G::Link),
                "",
                "[",
                "链接文字",
                "](https://example.com)",
                false,
            ),
            (
                "插入表格",
                Some(G::Table),
                "",
                "| ",
                "项目",
                " | 状态 |\n| --- | --- |\n| 内容 | 待确认 |",
                true,
            ),
            ("行内代码", Some(G::Code), "", "`", "代码", "`", false),
            (
                "代码块",
                Some(G::CodeXml),
                "",
                "```\n",
                "代码",
                "\n```",
                true,
            ),
            ("分割线", None, "—", "\n---\n", "", "", true),
        ] {
            if matches!(label, "引用" | "插入链接" | "行内代码") {
                tools = tools.child(separator());
            }
            let button = if let Some(g) = glyph {
                tool(label, g, blocked, false)
            } else {
                Button::new(label)
                    .small()
                    .ghost()
                    .h(px(29.))
                    .w(px(30.))
                    .p_0()
                    .disabled(blocked)
                    .child(short)
                    .tooltip(label)
                    .accessibility_label(label)
            };
            tools = tools.child(button.on_click(cx.listener(move |this, _, w, cx| {
                if let Some(e) = &mut this.editor {
                    e.rich.insert_snippet(before, sample, after, block);
                    e.rich.focus.focus(w, cx);
                    w.notify_text_input_changed(&e.rich.focus);
                    cx.notify();
                }
            })));
        }
        tools.child(separator()).child(
            Button::new("attach-markdown")
                .small()
                .ghost()
                .h(px(29.))
                .disabled(frozen)
                .accessibility_label("附带 Markdown 源文件")
                .tooltip("另附 message.md，允许收件人获取源码")
                .when(r.attach_source, |b| {
                    b.bg(rgb(palette().active)).child(icon(G::Check, 14.))
                })
                .child("附带 .md")
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(e) = &mut this.editor {
                        e.rich.attach_source = !e.rich.attach_source;
                        cx.notify();
                    }
                })),
        )
    }
}
