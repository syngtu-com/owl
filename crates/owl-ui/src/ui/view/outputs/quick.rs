//! A reader action always uses one visible message with no chat context.
use super::*;
use crate::ai::{Capability, Decision, Kind as K, Source};
use anyhow::{Result, anyhow, ensure};

#[derive(Default)]
pub(super) enum Quick {
    #[default]
    Idle,
    Review(K, u64, String),
    Running(K, Uuid),
    Error(K, String),
    Temporary(String, Option<Box<(crate::ai::Translation, String)>>),
    Proposals(Vec<crate::todo::Todo>),
}
impl Owl {
    pub(super) fn run_quick(
        &mut self,
        k: K,
        approved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            matches!(k, K::Reply | K::Tasks | K::Summary | K::TranslateMail)
                && self.assistant.allows(k),
            "该操作不可用"
        );
        let m = self.selected_mail().ok_or_else(|| anyhow!("未选择邮件"))?;
        ensure!(
            !m.restricted() && !matches!(m.folder, Folder::Trash | Folder::Spam | Folder::Drafts),
            "该邮件不可用"
        );
        let key = mail_ref(m);
        ensure!(
            self.outputs.query.as_ref() == Some(&Some(key.clone()))
                && !self.outputs.loading
                && !matches!(self.outputs.quick, Quick::Running(..)),
            "请稍后重试"
        );
        ensure!(
            self.profiles.can_process(&key.0) && self.resolve_mail(&key).is_some(),
            "邮箱已停用或不在当前视图"
        );
        let epoch = self.ai.epoch;
        let scoped = self
            .ai
            .settings
            .scoped([m.owner.as_str()], Source::Assistant);
        let needs = k.assistant_needs(1, &scoped.access);
        let check = scoped.evaluate(needs);
        ensure!(
            check.decision != Decision::Deny,
            "{}",
            check.reasons.join("，")
        );
        if approved {
            ensure!(
                matches!(self.outputs.quick,Quick::Review(kind,e,_) if kind==k && e==epoch),
                "设置已变化，请重新操作"
            );
        } else if check.decision == Decision::Ask {
            self.outputs.quick = Quick::Review(k, epoch, scoped.access.requested(needs));
            return Ok(());
        }
        let scope = scoped
            .for_approved_operation(needs)
            .ok_or_else(|| anyhow!("请检查当前邮箱的权限"))?;
        let mut request = scope.conversation_request(k, &[m], &[], "")?;
        if k == K::TranslateMail {
            request.translate_to(
                self.outputs
                    .target
                    .unwrap_or_else(|| Language::suggest(&m.body)),
            )?;
        }
        let stop = (k == K::TranslateMail).then(|| request.cancellation());
        let mut job = crate::ai::TranslationJob::begin(
            &request,
            self.outputs
                .progress
                .as_ref()
                .filter(|(stamp, _)| *stamp == epoch)
                .map(|(_, p)| p.clone()),
        );
        let translation = request.translation_plan();
        let config = scope.current().ok_or_else(|| anyhow!("请先启用模型"))?;
        let mut item = Artifact::new(
            if k == K::TranslateMail {
                Kind::Translation
            } else {
                Kind::Summary
            },
            m,
            String::new(),
            Source::Assistant,
            config,
        );
        let id = item.id;
        let persist = needs.contains(&Capability::Archive);
        self.audit(
            k.label(),
            if approved {
                "仅本次允许"
            } else {
                "按策略允许"
            },
            cx,
        );
        if persist {
            self.outputs.pending_results.insert(key.clone(), (k, id));
        }
        self.outputs.quick = Quick::Running(k, id);
        owl_app::retry_ai();
        if let Some(stop) = stop {
            self.outputs.cancels.insert(id, stop);
            self.outputs.translation_info = false;
            self.outputs.progress = job.as_ref().map(|j| (epoch, j.progress()));
        }
        let first = job.as_mut().map(|j| j.next_batch()).unwrap_or(request);
        let mut task = self.runtime.spawn(self.assistant.call(first, None));
        cx.spawn_in(w, async move |this, cx| {
            let result = loop {
                let response = task.await;
                let reply = match response {
                    Ok(out) => {
                        let _ = this.update(cx, |this, cx| {
                            for log in out.logs {
                                this.ai.stats.add(log);
                            }
                            this.persist_stats(cx);
                        });
                        out.result
                    }
                    Err(_) => Err(anyhow!("请求中断")),
                };
                let (Some(batch), Some(plan)) = (&mut job, &translation) else {
                    break reply;
                };
                match reply.and_then(|raw| batch.append(&raw)) {
                    Err(e) => break Err(e),
                    Ok(Some(body)) => break Ok(body),
                    Ok(None) => (),
                }
                let Ok(Some(next)) = this.update(cx, |this, cx| {
                    let active = matches!(this.outputs.quick,Quick::Running(_,token) if token==id);
                    let tracked = this
                        .outputs
                        .pending_results
                        .get(&key)
                        .is_some_and(|(_, token)| *token == id);
                    if !(active || tracked)
                        || this.ai.epoch != epoch
                        || !this.profiles.can_process(&key.0)
                        || !this.resolve_mail(&key).is_some_and(|m| {
                            item.matches(m)
                                && !m.restricted()
                                && !matches!(
                                    m.folder,
                                    Folder::Trash | Folder::Spam | Folder::Drafts
                                )
                        })
                    {
                        return None;
                    }
                    if active {
                        let progress = batch.progress();
                        this.outputs.preview = Some(progress.preview(plan));
                        this.outputs.progress = Some((epoch, progress));
                        cx.notify();
                    }
                    Some(
                        this.runtime
                            .spawn(this.assistant.call(batch.next_batch(), None)),
                    )
                }) else {
                    break Err(anyhow!("翻译已停止或权限已变化"));
                };
                task = next;
            };
            let _ = this.update_in(cx, |this, w, cx| {
                this.outputs.cancels.remove(&id);
                let active = matches!(this.outputs.quick, Quick::Running(_,token) if id==token);
                let tracked = this
                    .outputs
                    .pending_results
                    .get(&key)
                    .is_some_and(|&(_, token)| token == id);
                if tracked {
                    this.outputs.pending_results.remove(&key);
                }
                if !active && !tracked {
                    cx.notify();
                    return;
                }
                if active {
                    this.outputs.quick = Quick::Idle;
                    this.outputs.preview = None;
                    if result.is_ok() {
                        this.outputs.progress = None;
                    }
                }
                let finish = || -> Result<()> {
                    ensure!(
                        epoch == this.ai.epoch
                            && this.assistant.allows(k)
                            && this.profiles.can_process(&key.0),
                        "配置已变化，请重试"
                    );
                    let mail = this
                        .resolve_mail(&key)
                        .filter(|m| {
                            item.matches(m)
                                && !m.restricted()
                                && !matches!(
                                    m.folder,
                                    Folder::Trash | Folder::Spam | Folder::Drafts
                                )
                        })
                        .ok_or_else(|| anyhow!("原信已切换或不可用"))?;
                    ensure!(
                        persist
                            || (!this.planner.visible
                                && !this.planner.mail_board
                                && !this.outputs.library
                                && this.selected_mail().is_some_and(|m| item.matches(m))),
                        "当前邮件已切换"
                    );
                    let body = result?;
                    ensure!(!body.trim().is_empty(), "模型未返回内容");
                    match k {
                        K::Reply => {
                            ensure!(
                                this.editor.is_none()
                                    && this.page.is_none()
                                    && this.planner.form.is_none()
                                    && !this.busy,
                                "请先结束当前操作"
                            );
                            let owner = this
                                .profiles
                                .owner(mail)
                                .filter(|a| this.profiles.includes(a))
                                .ok_or_else(|| anyhow!("邮箱不可用"))?;
                            let mut draft = scope.execute(Capability::Reply, || {
                                owl_app::tools::respond(mail, owner, false)
                            })?;
                            draft.body.insert_str(0, &body);
                            this.audit("创建回复草稿", "已放入编辑器，未发送", cx);
                            this.start_edit(draft, w, cx);
                        }
                        K::Tasks => {
                            let tasks =
                                crate::todo::proposals(&body, &crate::todo::Source::of(mail))?;
                            this.outputs.quick =
                                Quick::Proposals(this.planner.candidates(tasks, true));
                        }
                        K::Summary | K::TranslateMail if persist => {
                            if let Some(plan) = translation {
                                item.set_translation(plan, &body)
                            } else {
                                item.body = body
                            }
                            item.run = Some(id.to_string());
                            let lang = item
                                .translation
                                .as_ref()
                                .and_then(|t| Language::parse(&t.target));
                            let write = scope
                                .execute(Capability::Archive, || this.db.save_mail_result(item))?;
                            if active {
                                this.outputs.loading = true;
                            }
                            cx.spawn(async move |this, cx| {
                                let ok = matches!(write.await, Ok(Ok(())));
                                let _ = this.update(cx, |this, cx| {
                                    if this.outputs.query.as_ref() == Some(&Some(key.clone())) {
                                        this.outputs.loading = false;
                                        if ok {
                                            this.outputs.changed(Some(key));
                                            if !active || epoch != this.ai.epoch {
                                                cx.notify();
                                                return;
                                            }
                                            this.outputs.loading = true;
                                            this.outputs.selected = None;
                                            if let Some(lang) = lang {
                                                this.outputs.target = Some(lang);
                                                this.outputs.legacy = false;
                                            }
                                            this.outputs.collapsed = k != K::Summary;
                                            this.outputs.mode = if k == K::Summary {
                                                Mode::Original
                                            } else {
                                                Mode::Translation
                                            };
                                        } else {
                                            this.outputs.quick =
                                                Quick::Error(k, "保存失败，请检查本地存储".into());
                                        }
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        }
                        _ => {
                            this.outputs.quick = if let Some(plan) = translation {
                                let (info, output, _) = plan.finish(&body);
                                let source = scope.access.controls.privacy.protect(mail).body;
                                this.outputs.preview = info.layout(&source, &output);
                                Quick::Temporary(output, Some(Box::new((info, source))))
                            } else {
                                Quick::Temporary(body, None)
                            }
                        }
                    }
                    Ok(())
                };
                if let Err(e) = finish() {
                    if active {
                        this.outputs.quick = Quick::Error(k, e.to_string());
                    } else {
                        this.status = format!("{}未完成 · {e}", k.label());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(in crate::ui::view) fn reader_actions(
        &self,
        m: &Mail,
        narrow: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let s = &self.outputs;
        let has = |k| s.current(k).is_some();
        let enabled = self.ai.settings.available(K::Summary);
        if m.restricted()
            || matches!(m.folder, Folder::Trash | Folder::Spam | Folder::Drafts)
            || self.checked.is_some()
            || !(enabled
                || s.error
                || has(Kind::Summary)
                || s.rows.iter().any(|r| r.kind == Kind::Translation))
        {
            return None;
        }
        let mut row = h_flex().gap_1().flex_wrap();
        let lang = s.target.unwrap_or(Language::Chinese);
        for (id, g, label, kind, op) in [
            (
                "quick-summary",
                G::FileText,
                if has(Kind::Summary) {
                    if s.collapsed {
                        "查看摘要"
                    } else {
                        "收起摘要"
                    }
                } else {
                    "总结邮件"
                },
                K::Summary,
                has(Kind::Summary).then_some(OutputOp::Collapse),
            ),
            (
                "quick-translate",
                G::Languages,
                if s.mode != Mode::Original {
                    "返回原文"
                } else if has(Kind::Translation) && !s.legacy {
                    "查看译文"
                } else {
                    lang.action()
                },
                K::TranslateMail,
                Some(if s.mode != Mode::Original {
                    OutputOp::Mode(Mode::Original)
                } else {
                    OutputOp::Translate(lang)
                }),
            ),
            ("quick-tasks", G::ListTodo, "提取待办", K::Tasks, None),
            ("quick-reply", G::Reply, "起草回复", K::Reply, None),
        ] {
            if op.is_none() && !self.ai.settings.available(kind) {
                continue;
            }
            if kind == K::Tasks {
                if let Some(i) = self.selected {
                    row = row.child(self.task_menu(i, m, true, cx));
                }
                continue;
            }
            if kind == K::TranslateMail {
                if s.mode != Mode::Original || s.show_original {
                    continue;
                }
                if !self.ai.settings.available(kind)
                    && !s.rows.iter().any(|r| r.kind == Kind::Translation)
                {
                    continue;
                }
                row = row.child(self.language_selector(lang, label, op.unwrap(), narrow, cx));
                continue;
            }
            row = row.child(
                self.button(
                    id,
                    g,
                    label,
                    act(op.unwrap_or(OutputOp::Run(kind, false))),
                    cx,
                )
                .outline()
                .when(narrow, |b| b.px_1())
                .disabled(
                    op.is_none()
                        && (s.loading
                            || s.error
                            || self.busy
                            || self.ai.testing
                            || matches!(s.quick, Quick::Running(..) | Quick::Review(..))),
                ),
            );
        }
        let mut shell = v_flex().gap_1().child(row);
        if s.error {
            shell = shell.child(self.button(
                "reload-results",
                G::RefreshCw,
                "读取失败，重新加载本地结果",
                act(OutputOp::Refresh),
                cx,
            ));
        }
        let close = |label| {
            self.button(
                "dismiss-reader-action",
                G::X,
                label,
                act(OutputOp::Dismiss),
                cx,
            )
        };
        let mut bar = h_flex().gap_2().flex_wrap();
        match &s.quick {
            Quick::Idle => return Some(shell),
            Quick::Review(k, _, needs) => {
                shell=shell.child(hint_box(format!("{} · 请求{needs}。仅提供当前邮件给 {}，不附带对话历史。可能产生费用，不会自动发送。",k.label(),self.ai.settings.current().map(|c|c.model.as_str()).unwrap_or("当前模型"))));
                bar = bar.child(close("取消")).child(
                    self.button(
                        "allow-quick",
                        G::Check,
                        "仅本次允许",
                        act(OutputOp::Run(*k, true)),
                        cx,
                    )
                    .primary(),
                );
            }
            Quick::Running(k, _) => {
                let mut status = format!("正在{}…", k.label());
                if *k == K::TranslateMail
                    && let Some((_, progress)) = &s.progress
                {
                    let (done, total) = progress.counts();
                    status = format!("正在翻译 · {done} / {total} 段");
                }
                bar = bar
                    .child(text(status, 12., SUB))
                    .child(close(if *k == K::TranslateMail {
                        "取消翻译"
                    } else {
                        "停止等待"
                    }))
            }
            Quick::Error(k, err) => {
                bar = bar
                    .child(text(err.clone(), 12., STAR))
                    .child(self.button(
                        "retry-quick",
                        G::RefreshCw,
                        "重试",
                        act(OutputOp::Run(*k, false)),
                        cx,
                    ))
                    .child(close("关闭"))
            }
            Quick::Temporary(body, translation) => {
                shell = shell.child(text("未授权保存 · 仅本次展示", 12., SUB));
                if s.preview.is_some() && !self.prefer_plain {
                    shell = shell.child(text("已在正文中对照显示", 12., SUB));
                } else if let Some(meta) = translation
                    && let Some(pairs) = meta.0.pairs(&meta.1, body)
                {
                    let label = Language::parse(&meta.0.target).map_or("译文", Language::label);
                    if meta.0.partial {
                        shell = shell.child(text("仅翻译已提供的正文片段", 12., SUB));
                    }
                    shell = bilingual::paired_rows(shell, &pairs, label, width >= 780.);
                } else {
                    shell = shell.child(text(body.clone(), 14., TEXT));
                }
                bar = bar
                    .child(self.button(
                        "copy-temp",
                        G::Copy,
                        "复制",
                        act(OutputOp::CopyTemporary),
                        cx,
                    ))
                    .child(close("关闭"));
            }
            Quick::Proposals(items) => {
                for (i, t) in items.iter().enumerate() {
                    shell = shell.child(
                        h_flex()
                            .gap_2()
                            .child(text(t.title.clone(), 13., TEXT).min_w_0().flex_1())
                            .child(self.button(
                                ("quick-proposal", i),
                                G::Plus,
                                "核对并添加",
                                act(OutputOp::Proposal(i)),
                                cx,
                            )),
                    );
                }
                bar = bar
                    .child(text(
                        if items.is_empty() {
                            "没有新的待办建议"
                        } else {
                            "核对并保存后才会提醒"
                        },
                        12.,
                        SUB,
                    ))
                    .child(close("关闭"));
            }
        }
        Some(shell.child(bar))
    }
}
