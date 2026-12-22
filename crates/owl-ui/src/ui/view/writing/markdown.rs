use super::*;

impl Owl {
    pub(in crate::ui::view) fn writer_modes(&self, r: &Rich, cx: &Context<Self>) -> Div {
        let mut modes = h_flex()
            .gap_1()
            .rounded_md()
            .bg(rgb(LIST))
            .p(px(2.))
            .flex_shrink_0();
        for (md, label) in [(false, "富文本"), (true, "Markdown")] {
            let active = r.doc.markdown == md;
            modes = modes.child(
                Button::new(label)
                    .small()
                    .ghost()
                    .h(px(26.))
                    .px_2()
                    .disabled(self.busy || r.panel.is_some() || r.marked.is_some())
                    .when(active, |b| b.bg(rgb(HOVER)))
                    .child(text(label, 12., if active { TEXT } else { SUB }))
                    .accessibility_label(format!("切换到{label}编辑"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if let Some(e) = &mut this.editor {
                            let r = &mut e.rich;
                            if r.doc.markdown != md {
                                r.switch_markdown();
                            } else {
                                r.preview = None;
                            }
                            r.focus.focus(w, cx);
                            w.notify_text_input_changed(&r.focus);
                            cx.notify();
                        }
                    })),
            );
        }
        modes
    }

    pub(super) fn markdown_tools(&self, r: &Rich, frozen: bool, cx: &Context<Self>) -> Div {
        let preview = r.preview.is_some();
        let mut tools = h_flex()
            .flex_wrap()
            .gap_1()
            .child(
                Button::new("md-preview")
                    .small()
                    .outline()
                    .h(px(29.))
                    .disabled(frozen || r.marked.is_some())
                    .child(if preview { "返回编辑" } else { "预览" })
                    .accessibility_label(if preview {
                        "返回 Markdown 编辑"
                    } else {
                        "预览邮件排版"
                    })
                    .on_click(cx.listener(|this, _, w, cx| {
                        if let Some(e) = &mut this.editor {
                            let r = &mut e.rich;
                            if r.preview.take().is_some() {
                                r.focus.focus(w, cx);
                                r.follow.set(true);
                            } else {
                                r.selecting = false;
                                r.preview = Some(r.doc.output(0..r.doc.text.len()));
                            }
                            cx.notify()
                        }
                    })),
            )
            .child(separator());
        let blocked = frozen
            || preview
            || r.marked.is_some()
            || r.doc.objects.range(r.doc.selection()).next().is_some();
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
            ("引用", None, "❝", "> ", "引用内容", "", true),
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
            ("行内代码", None, "<>", "`", "代码", "`", false),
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
                    b.bg(rgb(ACTIVE)).child(icon(G::Check, 14.))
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
