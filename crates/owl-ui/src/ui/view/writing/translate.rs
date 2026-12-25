//! Draft translations stay in the active editor. Applying text is a separate undoable edit.
//! @author Andersen
use super::*;
use crate::ai::{Capability, Decision, Kind, Language, Source};
use anyhow::{Result, anyhow, ensure};
use std::ops::Range;
use uuid::Uuid;

/// 写信时独立于原草稿的翻译预览。
pub(in crate::ui) struct Preview {
    /// 当前请求的唯一标识。
    id: Uuid,
    /// 待翻译的原文字节范围。
    range: Range<usize>,
    /// 发起请求时的原文快照。
    original: String,
    /// 当前草稿的发件身份。
    owner: String,
    /// 授权与配置代次。
    epoch: u64,
    /// 用户选择的目标语言。
    target: Language,
    /// 当前翻译处理阶段。
    state: State,
}
/// 草稿翻译从确认到可用的状态。
enum State {
    /// 等待用户核对原文。
    Review,
    /// 正在请求译文。
    Running,
    /// 保留原文并显示失败原因。
    Failed(String),
    /// 可供用户核对的返回译文。
    Ready(String),
}
impl Preview {
    /// 复核草稿、原文字段与当前配置仍一致。
    fn matches(&self, e: &Editor, epoch: u64) -> bool {
        self.epoch == epoch
            && e.rich.doc.text == self.original
            && !e.rich.doc.markdown
            && e.rich
                .doc
                .objects
                .range(self.range.clone())
                .next()
                .is_none()
    }
}
impl Owl {
    /// 显示原文、译文和用户确认入口。
    pub(super) fn draft_translation(&self, e: &Editor, cx: &Context<Self>) -> Div {
        let Some(p) = &e.translation else {
            return div();
        };
        let mut box_ = surface().p_2().gap_1();
        let mut row = h_flex()
            .gap_1()
            .flex_wrap()
            .child(text(
                format!("{} · 仅本次预览", p.target.action()),
                12.,
                palette().sub,
            ))
            .child(spacer());
        if !p.matches(e, self.ai.epoch) {
            box_ = box_.child(text(
                "正文、发件账号或权限已变化，请重新翻译。",
                12.,
                palette().star,
            ));
        } else {
            match &p.state {
                State::Review => {
                    let model = self.ai.settings.current().map_or("", |c| &c.model);
                    box_=box_.child(text(format!("仅向 {model} 提供选中内容或当前编辑正文，按权限过滤。可能产生费用，不发信，不保存译文。"),12.,palette().sub));
                    row = row.child(
                        Button::new("translate-confirm")
                            .small()
                            .primary()
                            .label("仅本次允许")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(err) = this.translate_draft(cx)
                                    && let Some(p) =
                                        this.editor.as_mut().and_then(|e| e.translation.as_mut())
                                {
                                    p.state = State::Failed(err.to_string())
                                }
                                cx.notify()
                            })),
                    );
                }
                State::Running => row = row.child(text("翻译中…", 12., palette().dim)),
                State::Failed(msg) => box_ = box_.child(text(msg.clone(), 12., palette().star)),
                State::Ready(output) => {
                    box_ = box_.child(
                        div()
                            .id("draft-result")
                            .max_h(px(130.))
                            .overflow_y_scroll()
                            .child(text(output.clone(), 14., palette().text).line_height(px(22.))),
                    );
                    row = row.child(
                        Button::new("apply-translation")
                            .small()
                            .primary()
                            .label("用译文替换")
                            .disabled(self.busy || e.rich.panel.is_some())
                            .on_click(cx.listener(|this, _, w, cx| {
                                if let Some(e) = this.editor.as_mut()
                                    && let Some(p) = e.translation.take()
                                    && p.matches(e, this.ai.epoch)
                                    && let State::Ready(value) = p.state
                                {
                                    e.rich.checkpoint();
                                    e.rich.doc.replace(p.range, &value);
                                    e.rich.follow.set(true);
                                    e.rich.focus.focus(w, cx);
                                }
                                cx.notify()
                            })),
                    );
                }
            }
        }
        box_.child(
            row.child(
                Button::new("dismiss-translation")
                    .ghost()
                    .small()
                    .label("关闭")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(e) = &mut this.editor {
                            e.translation = None;
                        }
                        cx.notify()
                    })),
            ),
        )
    }
    /// 从当前选区准备独立翻译快照。
    pub(super) fn prepare_draft_translation(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &mut self.editor else { return };
        let Some(sender) = self.profiles.sender(e.sender) else {
            return;
        };
        let doc = &e.rich.doc;
        let selection = doc.selection();
        let range = if selection.is_empty() {
            0..doc.text.len()
        } else {
            selection
        };
        let body = &doc.text[range.clone()];
        let state = if body.trim().is_empty()
            || doc.objects.range(range.clone()).next().is_some()
            || body.chars().count() > 12000
        {
            State::Failed("请选择一段不含图片、表格或链接对象的文本，每次最多 12,000 字。".into())
        } else {
            State::Review
        };
        e.translation = Some(Preview {
            id: Uuid::new_v4(),
            target: Language::suggest(body),
            owner: sender.key(),
            original: doc.text.clone(),
            range,
            epoch: self.ai.epoch,
            state,
        });
        cx.notify();
    }
    /// 在许可范围内发出草稿翻译请求。
    fn translate_draft(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let e = self.editor.as_ref().ok_or_else(|| anyhow!("请打开草稿"))?;
        let p = e
            .translation
            .as_ref()
            .ok_or_else(|| anyhow!("请重新选择正文"))?;
        let id = p.id;
        ensure!(
            p.matches(e, self.ai.epoch)
                && matches!(p.state, State::Review)
                && self
                    .profiles
                    .sender(e.sender)
                    .is_some_and(|a| a.key() == p.owner)
                && self.profiles.can_process(&p.owner)
                && self.assistant.allows(Kind::TranslateMail),
            "当前草稿或邮箱不可用"
        );
        let mail = Mail {
            owner: p.owner.clone(),
            folder: Folder::Drafts,
            body: p.original[p.range.clone()].into(),
            ..Default::default()
        };
        let scope = self
            .ai
            .settings
            .scoped([mail.owner.as_str()], Source::Assistant);
        let needs = &[Capability::MailRead, Capability::Read, Capability::Reply];
        let check = scope.evaluate(needs);
        ensure!(
            check.decision != Decision::Deny,
            "{}",
            check.reasons.join("，")
        );
        let scope = scope
            .for_approved_operation(needs)
            .ok_or_else(|| anyhow!("请检查当前邮箱权限"))?;
        let mut request = scope.conversation_request(Kind::TranslateMail, &[&mail], &[], "")?;
        request.translate_to(p.target)?;
        let plan = request
            .translation_plan()
            .ok_or_else(|| anyhow!("缺少翻译上下文"))?;
        self.editor
            .as_mut()
            .unwrap()
            .translation
            .as_mut()
            .unwrap()
            .state = State::Running;
        self.audit("草稿翻译", "仅本次允许", cx);
        let job = self.runtime.spawn(self.assistant.call(request, None));
        cx.spawn(async move |this, cx| {
            let response = job.await;
            let _ = this.update(cx, |this, cx| {
                let result = match response {
                    Ok(out) => {
                        for log in out.logs {
                            this.ai.stats.add(log);
                        }
                        this.persist_stats(cx);
                        out.result
                    }
                    Err(_) => Err(anyhow!("翻译中断")),
                };
                if let Some(p) = this
                    .editor
                    .as_mut()
                    .and_then(|e| e.translation.as_mut())
                    .filter(|p| p.id == id)
                {
                    p.state = match result {
                        Ok(raw) if !raw.trim().is_empty() => State::Ready(plan.finish(&raw).1),
                        _ => State::Failed("翻译失败，已保留原文。".into()),
                    };
                }
                cx.notify()
            });
        })
        .detach();
        Ok(())
    }
}
