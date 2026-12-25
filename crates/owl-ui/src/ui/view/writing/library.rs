//! 签名以发件账户为边界，模板不绑定收件人。插入前重新检查身份和图片限额。
//! @author Andersen
use super::*;
use crate::store::stationery::Content;

impl Owl {
    /// 打开当前发件身份可用的素材库。
    pub(super) fn open_library(&mut self, sig: bool, w: &mut Window, cx: &mut Context<Owl>) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let Some(sender) = self.profiles.sender(e.sender) else {
            return;
        };
        if matches!(e.rich.panel,Some(Panel::Library(other,..)) if sig==other) {
            e.rich.panel = None;
            e.rich.focus.focus(w, cx);
            cx.notify();
            return;
        }
        let input = field(if sig { "签名名称" } else { "模板名称" }, "", w, cx);
        let token = input.entity_id();
        e.rich.library.clear();
        e.rich.editing = None;
        e.rich.panel = Some(Panel::Library(sig, input, None));
        let rx = self.db.stationery(sender.key());
        cx.spawn(async move|this,cx|{
            let list=rx.await;
            let _=this.update(cx,|this,cx|{
                if let Some(e)=&mut this.editor && matches!(&e.rich.panel,Some(Panel::Library(_,field,_)) if field.entity_id()==token){
                    match list{
                        Ok(Ok(entries))=>e.rich.library=entries,
                        _=>this.status="读取签名和模板失败".into(),
                    }
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }
    /// 编辑保存到本机的签名或模板。
    fn edit_library(&mut self, remove: Option<i64>, w: &mut Window, cx: &mut Context<Owl>) {
        let Some(e) = &self.editor else {
            return;
        };
        let Some(sender) = self.profiles.sender(e.sender) else {
            return;
        };
        let Some(Panel::Library(sig, name, _)) = &e.rich.panel else {
            return;
        };
        let sig = *sig;
        let key = sender.key();
        let op = if let Some(id) = remove {
            self.db.remove_stationery(id, key)
        } else {
            let name = name.read(cx).value().trim().to_string();
            if name.is_empty() || e.rich.doc.text.trim().is_empty() {
                self.status = "请先撰写正文并填写名称".into();
                cx.notify();
                return;
            }
            let subject = if sig {
                String::new()
            } else {
                e.subject.read(cx).value().to_string()
            };
            self.db.save_stationery(
                if sig { key } else { String::new() },
                name,
                e.rich.reusable(subject),
            )
        };
        self.busy = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = op.await;
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                match result {
                    Ok(Ok(())) => {
                        if let Some(e) = &mut this.editor {
                            e.rich.panel = None;
                        }
                        this.status = if remove.is_some() {
                            "已删除"
                        } else {
                            "已保存到本机"
                        }
                        .into();
                        this.open_library(sig, w, cx);
                    }
                    Ok(Err(err)) => this.status = err.to_string(),
                    _ => this.status = "写入失败".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// 读取用户所选条目并准备插入。
    fn insert_saved(&mut self, id: i64, sig: bool, w: &mut Window, cx: &mut Context<Owl>) {
        let Some(e) = &self.editor else {
            return;
        };
        let Some(sender) = self.profiles.sender(e.sender) else {
            return;
        };
        let key = sender.key();
        let task = self.db.load_stationery(id, key.clone());
        self.busy = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let loaded = task.await;
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                if let Ok(Ok(content)) = loaded
                    && let Some(e) = &this.editor
                    && this
                        .profiles
                        .sender(e.sender)
                        .is_some_and(|a| a.key() == key)
                {
                    this.apply_saved(content, sig, w, cx);
                } else {
                    this.status = "无法读取条目，或发件邮箱已切换".into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// 将已加载的模板内容应用到当前草稿。
    fn apply_saved(&mut self, content: Content, sig: bool, w: &mut Window, cx: &mut Context<Owl>) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let current = e.snapshot(cx);
        if e.rich.image_count(&current, e.mail.files.len()) + content.files.len() > 12
            || current
                .files
                .iter()
                .chain(&content.files)
                .map(|f| f.len)
                .sum::<usize>()
                > protocol::MAX_BYTES
        {
            self.status = "插入后超过 12 张图片或 16 MiB 附件上限".into();
            cx.notify();
            return;
        }
        if !sig && e.subject.read(cx).value().trim().is_empty() {
            e.subject
                .update(cx, |s, cx| s.set_value(content.subject.clone(), w, cx));
        }
        e.rich.apply_content(content, sig);
        e.rich.focus.focus(w, cx);
        self.status = if sig {
            "签名已追加到正文末尾"
        } else {
            "已插入模板，原收件人与已有主题保持不变"
        }
        .into();
        cx.notify();
    }

    /// 展示可保存、使用和移除的素材。
    pub(super) fn library_panel(
        &self,
        e: &Editor,
        sig: bool,
        name: &Field,
        delete: Option<i64>,
        cx: &Context<Self>,
    ) -> Div {
        let caption = if sig {
            format!("{} 的签名 · 插入到正文末尾", e.mail.from)
        } else {
            "本机模板 · 在光标处插入，仅填入空白主题".into()
        };
        let save = if e.rich.doc.selection().is_empty() {
            "保存当前正文"
        } else {
            "保存选中内容"
        };
        let mut form = surface().p_3().gap_2().child(
            h_flex()
                .gap_2()
                .child(
                    text(caption, 13., palette().sub)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    tool("关闭面板", G::X, self.busy, false)
                        .on_click(cx.listener(move |this, _, w, cx| this.open_library(sig, w, cx))),
                ),
        );
        if !sig {
            let mut presets = h_flex()
                .gap_2()
                .flex_wrap()
                .child(text("内置", 12., palette().dim));
            for (subject, body) in [
                (
                    "会议邀请",
                    "你好，\n\n邀请你参加本次会议。\n会议时间：\n会议地点：\n讨论事项：\n\n请确认是否方便参加，谢谢。",
                ),
                (
                    "进度更新",
                    "你好，\n\n本周进展\n\n待确认事项\n\n下一步计划\n",
                ),
                (
                    "邮件跟进",
                    "你好，\n\n想跟进一下上次邮件中提到的事项。如有更新，烦请告知。\n\n谢谢！",
                ),
            ] {
                presets = presets.child(
                    Button::new(subject)
                        .small()
                        .outline()
                        .child(subject)
                        .accessibility_label(subject)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.apply_saved(
                                Content {
                                    subject: subject.into(),
                                    nodes: vec![rich::line(body.into())],
                                    files: vec![],
                                },
                                false,
                                w,
                                cx,
                            )
                        })),
                );
            }
            form = form.child(presets);
        }
        let mut entries = v_flex().gap_1();
        let mut count = 0;
        for item in e
            .rich
            .library
            .iter()
            .filter(|item| sig != item.owner.is_empty())
        {
            let id = item.id;
            count += 1;
            let confirm = delete == Some(id);
            entries = entries.child(
                h_flex()
                    .gap_2()
                    .child(
                        text(item.name.clone(), 13., palette().text)
                            .flex_1()
                            .truncate(),
                    )
                    .child(
                        Button::new(("use-saved", id as usize))
                            .small()
                            .ghost()
                            .child(if confirm { "确认删除" } else { "插入" })
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if confirm {
                                    this.edit_library(Some(id), w, cx);
                                } else {
                                    this.insert_saved(id, sig, w, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new(("delete-saved", id as usize))
                            .small()
                            .ghost()
                            .disabled(self.busy)
                            .accessibility_label(if confirm { "取消删除" } else { "删除" })
                            .child(icon(if confirm { G::X } else { G::Trash }, 14.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Panel::Library(_, _, pending)) =
                                    this.editor.as_mut().and_then(|e| e.rich.panel.as_mut())
                                {
                                    *pending = (!confirm).then_some(id);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        if count > 0 {
            form = form.child(
                div()
                    .id("saved-list")
                    .max_h(px(170.))
                    .overflow_y_scroll()
                    .child(entries),
            );
        } else if sig {
            form = form.child(text(
                "先在正文中写好签名，选中后打开此面板保存。可以包含字体、链接和图片。",
                12.,
                palette().dim,
            ));
        }
        form.child(
            h_flex()
                .gap_2()
                .child(div().flex_1().child(control(name).disabled(self.busy)))
                .child(
                    Button::new("save-stationery")
                        .small()
                        .primary()
                        .disabled(self.busy)
                        .child(save)
                        .accessibility_label(save)
                        .on_click(cx.listener(|this, _, w, cx| this.edit_library(None, w, cx))),
                ),
        )
    }
}
