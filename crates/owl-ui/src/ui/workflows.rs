//! 工作流只向窗口交付已提交的产物。待发送内容保留在草稿箱，沿用人工发信路径。
//! @author Andersen
use super::*;
use owl_app::automation::{self, Action as Step, Event, Product, ReportType, ReportWindow};
use std::time::Duration;

impl Owl {
    /// 把已经提交的流程产物同步到界面。
    pub(super) fn workflow_product(&mut self, source: &Mail, action: Step, product: Product) {
        match product {
            Product::Empty => {}
            Product::Result(item) => self
                .outputs
                .changed((!item.kind.report()).then(|| crate::store::chats::mail_ref(source))),
            Product::Reminder(task) => self.planner.data.apply(crate::todo::Change {
                put: vec![*task],
                ..Default::default()
            }),
            Product::Mail(mail) => {
                if action == Step::Client
                    && let Some(original) = self
                        .mails
                        .iter_mut()
                        .find(|m| m.owner == source.owner && m.id == source.id)
                {
                    owl_app::tools::set_star(original, true);
                }
                if self
                    .profiles
                    .owner(&mail)
                    .is_some_and(|a| self.profiles.includes(a))
                    && !self
                        .mails
                        .iter()
                        .any(|m| m.owner == mail.owner && m.id == mail.id)
                {
                    self.mails.push(*mail);
                    if self.selected.is_none() && self.folder != Folder::Unread {
                        self.first()
                    }
                }
            }
        }
    }

    /// 安排下一次报告调度检查。
    pub(super) fn schedule_reports(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if this.update(cx, |this, cx| this.run_reports(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 执行已到达计划时间的报告。
    fn run_reports(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.ai.reports_running
            || self.ai.schedule.running()
            || !self.jobs.is_empty()
        {
            return;
        }
        let windows = automation::due(Local::now(), &self.ai.settings);
        if windows.is_empty() {
            return;
        }
        let accounts = self
            .profiles
            .enabled()
            .map(|(_, a)| a.clone())
            .collect::<Vec<_>>();
        if accounts.is_empty() {
            return;
        }
        self.generate_reports(windows, accounts, self.ai.settings.clone(), false, cx);
    }

    /// 判断邮箱未进入报告范围的原因。
    pub(super) fn report_exclusion(&self, a: &Account, ty: ReportType) -> Option<&'static str> {
        if !self.profiles.includes(a) {
            return Some("不在当前视图");
        }
        if !self.profiles.can_process(&a.key()) {
            return Some("邮箱未就绪");
        }
        if !self.ai.settings.automation.includes(ty.rule(), &a.key()) {
            return Some("不在报告规则范围");
        }
        let Some(model) = self.ai.settings.current() else {
            return Some("未启用模型");
        };
        let access = self
            .ai
            .settings
            .access
            .scoped([a.key().as_str()], crate::ai::Source::ManualReport);
        if !access.controls.privacy.permits(model) {
            return Some("数据保护限制");
        }
        if !ty.rule().missing(&access).is_empty() {
            return Some("缺少权限");
        }
        None
    }
    /// 从当前选择发起一次性报告。
    pub(super) fn manual_report(&mut self, ty: ReportType, cx: &mut Context<Self>) -> Result<()> {
        anyhow::ensure!(!self.ai.reports_running, "已有报告正在生成");
        let missing = ty.rule().missing(&self.ai.settings.access);
        anyhow::ensure!(missing.is_empty(), "需要权限 · {}", missing.join("、"));
        let accounts: Vec<_> = self
            .profiles
            .accounts
            .iter()
            .filter(|a| {
                self.outputs.chosen.contains(&a.key()) && self.report_exclusion(a, ty).is_none()
            })
            .cloned()
            .collect();
        anyhow::ensure!(
            accounts.len() == self.outputs.chosen.len(),
            "邮箱或权限已变更，请重新选择"
        );
        anyhow::ensure!(!accounts.is_empty(), "当前视图没有符合报告范围的邮箱");
        anyhow::ensure!(self.assistant.allows(ty.kind()), "当前服务未开放此报告");
        let (window, settings) = ty
            .confirmed(Local::now(), &self.ai.settings)
            .ok_or_else(|| anyhow::anyhow!("请先启用模型并检查本地时间"))?;
        self.ai.report_message = format!(
            "正在为 {} 个邮箱生成「{}」…",
            accounts.len(),
            ty.kind().label()
        );
        self.generate_reports(vec![window], accounts, settings, true, cx);
        Ok(())
    }

    /// 协调统计范围、生成过程与结果展示。
    fn generate_reports(
        &mut self,
        windows: Vec<ReportWindow>,
        accounts: Vec<Account>,
        settings: crate::ai::Settings,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        let epoch = self.ai.epoch;
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let service = self.assistant.clone();
        let request = self.outputs.plan_id;
        self.ai.reports_running = true;
        cx.spawn(async move |this, cx| {
            let mut generated = 0;
            let mut pending = 0;
            let mut failures = 0;
            let mut last_error = String::new();
            for window in windows {
                for account in &accounts {
                    let result = window
                        .generate(&db, &rt, &service, &settings, account, |event| {
                            this.update(cx, |this, cx| {
                                let valid = this.ai.epoch == epoch
                                    && this.profiles.can_process(&account.key())
                                    && (!manual || this.profiles.includes(account));
                                match event {
                                    Event::Waiting(t) if valid => {
                                        pending += 1;
                                        this.waiting_step(*t, cx);
                                    }
                                    Event::Permission(review) if valid => {
                                        this.review_step(review, cx)
                                    }
                                    Event::Usage(logs) => {
                                        for log in logs {
                                            this.ai.stats.add(log)
                                        }
                                        this.persist_stats(cx);
                                    }
                                    Event::Produced(m, action, product) if valid => {
                                        generated += 1;
                                        if manual
                                            && let Product::Result(r) = &product
                                            && this.outputs.plan_id == request
                                            && this.outputs.library
                                            && this.outputs.plan.is_some()
                                        {
                                            this.outputs.generated.push(r.id);
                                        }
                                        this.workflow_product(m, action, product);
                                        this.status = "已保存到智能报告".into();
                                    }
                                    _ => {}
                                }
                                cx.notify();
                                valid
                            })
                        })
                        .await;
                    if let Err(e) = result {
                        db.error(LogEvent::Report, &e);
                        failures += 1;
                        last_error = e.to_string();
                        let _ = this.update(cx, |this, cx| {
                            this.status = format!("邮件报告生成失败 · {e}");
                            cx.notify();
                        });
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.ai.reports_running = false;
                this.refresh_reviews(cx);
                if manual {
                    let skipped = accounts.len().saturating_sub(generated + failures);
                    this.ai.report_message = if this.ai.epoch != epoch {
                        format!("设置已变更，已停止。已保存 {generated} 份。")
                    } else if failures > 0 {
                        format!("已保存 {generated} 份，{failures} 个邮箱失败 · {last_error}")
                    } else if pending > 0 {
                        format!("已保存 {generated} 份，{pending} 份等待审批。")
                    } else if generated == 0 {
                        "当前时段没有匹配的邮件，未生成报告。".into()
                    } else {
                        format!("已保存 {generated} 份报告，跳过 {skipped} 个邮箱。")
                    };
                    if this.outputs.plan_id == request
                        && this.outputs.library
                        && !this.outputs.generated.is_empty()
                    {
                        this.outputs.show_generated();
                    }
                    this.status = this.ai.report_message.clone();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
