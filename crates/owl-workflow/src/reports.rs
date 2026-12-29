//! 按本地日历切分窗口，避免使用固定 24 小时跨越夏令时。
//! @author Andersen
use super::*;
use chrono::{DateTime, Datelike, Days, Local, TimeZone};
use owl_ai::RuleId;
use owl_core::model::Account;
use owl_skills::flows::addresses;
use owl_storage::workflows::Origin;

/// 与报告生成绑定的本地日历范围。
#[derive(Clone)]
pub struct ReportWindow {
    /// 报告对应的持久化动作。
    pub action: Action,
    /// 统计起点时间戳。
    pub start: i64,
    /// 统计终点时间戳。
    pub end: i64,
    /// 本地日历上的报告标识。
    pub date: String,
    /// 用于防止重复生成的占位键。
    reservation: String,
    /// 挂起审批及其恢复答复。
    resume: Option<(Ticket, bool)>,
}
/// 支持的邮件汇总周期。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportType {
    /// 本地日历中的昨日。
    Yesterday,
    /// 当周的邮件汇总。
    ThisWeek,
}
/// 报告排除原因由权限与范围校验产生，展示文本不参与决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportExclusion {
    /// 不在当前视图。
    Outside,
    /// 邮箱未就绪。
    Unavailable,
    /// 不在报告规则范围。
    Scope,
    /// 未启用模型。
    Model,
    /// 数据保护限制。
    Privacy,
    /// 缺少权限。
    Permissions,
}
impl ReportType {
    /// 计划与执行共用邮箱范围、模型数据保护和手动报告权限。
    pub fn exclusion(
        self,
        profiles: &owl_core::model::Profiles,
        settings: &Settings,
        a: &Account,
    ) -> Option<ReportExclusion> {
        if !profiles.includes(a) {
            return Some(ReportExclusion::Outside);
        }
        if !profiles.can_process(&a.key()) {
            return Some(ReportExclusion::Unavailable);
        }
        if !settings.automation.includes(self.rule(), &a.key()) {
            return Some(ReportExclusion::Scope);
        }
        let Some(model) = settings.current() else {
            return Some(ReportExclusion::Model);
        };
        let access = settings
            .access
            .scoped([a.key().as_str()], owl_ai::Source::ManualReport);
        if !access.controls.privacy.permits(model) {
            return Some(ReportExclusion::Privacy);
        }
        if !self.rule().missing(&access).is_empty() {
            return Some(ReportExclusion::Permissions);
        }
        None
    }

    /// 选择对应周期的自动化规则。
    pub fn rule(self) -> RuleId {
        match self {
            Self::Yesterday => RuleId::Daily,
            Self::ThisWeek => RuleId::Weekly,
        }
    }
    /// 选择日报或周报的模型请求。
    pub fn kind(self) -> Kind {
        match self {
            Self::Yesterday => Kind::Daily,
            Self::ThisWeek => Kind::Weekly,
        }
    }
    /// 依照本地日期计算窗口边界。
    fn window(self, now: DateTime<Local>) -> Option<ReportWindow> {
        let today = now.date_naive();
        let midnight = |days| {
            let day = today.checked_sub_days(Days::new(days))?;
            Local
                .from_local_datetime(&day.and_hms_opt(0, 0, 0)?)
                .earliest()
                .map(|dt| dt.timestamp())
        };
        let (action, start, end) = match self {
            Self::Yesterday => (Action::Daily, midnight(1)?, midnight(0)?),
            Self::ThisWeek => (
                Action::Weekly,
                midnight(now.weekday().num_days_from_monday().into())?,
                now.timestamp() + 1,
            ),
        };
        Some(ReportWindow {
            action,
            start,
            end,
            date: today.to_string(),
            reservation: today.to_string(),
            resume: None,
        })
    }

    /// 仅在用户确认本次可读取的邮箱后调用。临时授权不写回配置，不占用定时名额。
    pub fn confirmed(
        self,
        now: DateTime<Local>,
        saved: &Settings,
    ) -> Option<(ReportWindow, Settings)> {
        saved.current()?;
        let mut settings = saved.clone();
        if !self.rule().missing(&settings.access).is_empty() {
            return None;
        }
        settings.automation.enabled.insert(self.rule());
        let mut window = self.window(now)?;
        window.reservation = format!(
            "manual/{}-{}",
            now.timestamp(),
            now.timestamp_subsec_nanos()
        );
        Some((window, settings))
    }
}
/// 核对指定报告计划是否已到期。
pub fn due(now: DateTime<Local>, settings: &Settings) -> Vec<ReportWindow> {
    [
        (ReportType::Yesterday, settings.automation.daily),
        (ReportType::ThisWeek, settings.automation.weekly),
    ]
    .into_iter()
    .filter(|(ty, time)| settings.available(ty.kind()) && time.due(now))
    .filter_map(|(ty, _)| ty.window(now))
    .collect()
}
impl ReportWindow {
    /// 由待处理审批恢复原来的统计范围。
    pub(super) fn resume(ticket: Ticket, yes: bool) -> Result<Self> {
        let Some(w) = &ticket.report else {
            anyhow::bail!("缺少报告范围")
        };
        let action = match ticket.rule {
            Some(RuleId::Daily) => Action::Daily,
            Some(RuleId::Weekly) => Action::Weekly,
            _ => anyhow::bail!("无效的报告类型"),
        };
        Ok(Self {
            action,
            start: w.start,
            end: w.end,
            date: w.date.clone(),
            reservation: ticket.source.clone(),
            resume: Some((ticket, yes)),
        })
    }
    /// 仅对已确认的邮箱和邮件集合形成报告。
    pub async fn generate(
        &self,
        db: &Store,
        rt: &Runtime,
        service: &impl Dispatcher,
        settings: &Settings,
        account: &Account,
        mut emit: impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<()> {
        let owner = account.key();
        let action = self.action;
        let daily = action == Action::Daily;
        let rule = if daily { RuleId::Daily } else { RuleId::Weekly };
        let mut ticket = Ticket::timed(
            owner.clone(),
            self.reservation.clone(),
            owl_storage::approvals::Window {
                start: self.start,
                end: self.end,
                date: self.date.clone(),
            },
            rule,
            settings,
        );
        if let Some((old, _)) = &self.resume {
            ticket.run = old.run.clone();
        }
        let scoped = settings.scoped([owner.as_str()], ticket.origin());
        let settings = &scoped;
        let step = Step {
            db,
            ticket,
            answer: self.resume.as_ref().map(|(_, yes)| *yes),
        };
        let kind = if daily { Kind::Daily } else { Kind::Weekly };
        if !settings.available(kind)
            || !settings.candidates(Some(&owner)).permits(kind)
            || !service.allows(kind)
            || !emit(Event::Access(&owner))?
        {
            return Ok(());
        }
        let origin = Origin {
            owner: owner.clone(),
            source: self.reservation.clone(),
            action,
        };
        if db.completed(origin.clone()).await??
            || db.enabled_account(owner.clone()).await??.is_none()
        {
            return Ok(());
        }
        if self.resume.is_none() {
            if db
                .report_waiting(owner.clone(), self.reservation.clone(), action.id())
                .await??
            {
                return Ok(());
            }
            db.start_report(&step.ticket).await??;
        }
        let outcome: Result<()> = async {
            let target = format!("{} · 最多 50 封 · 保存到智能报告", self.date);
            let granted = match step
                .authorize(service, settings, Some(rule), false, &target, &mut emit)
                .await?
            {
                Gate::Approved(s) => s,
                Gate::Waiting => return Ok(()),
                Gate::Denied => {
                    // 用户明确拒绝当日定时执行后，避免每 30 秒重复提示。取消任务不占名额。
                    if self.reservation == self.date
                        && emit(Event::Access(&owner))?
                        && settings.access.check(rule.required()) == owl_ai::Decision::Ask
                    {
                        db.reserve_report(origin).await??;
                    }
                    return Ok(());
                }
            };
            let asked = matches!(*granted, std::borrow::Cow::Owned(_));
            let settings = granted.as_ref();
            let list = addresses(&settings.customers)
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let rows = settings
                .execute(owl_ai::Capability::MailRead, || {
                    db.report_rows(
                        owner.clone(),
                        self.start,
                        self.end,
                        daily,
                        list,
                        self.resume.as_ref().map(|(t, _)| t.targets.clone()),
                    )
                })?
                .await??;
            if rows.is_empty() {
                // 需要询问的定时任务已得到本次决定，空结果也不应在下一个时钟周期再次打扰用户。
                if asked && self.reservation == self.date && emit(Event::Access(&owner))? {
                    db.reserve_report(origin).await??;
                }
                return Ok(());
            }
            if !emit(Event::Access(&owner))? || !db.reserve_report(origin.clone()).await?? {
                return Ok(());
            }
            let n = rows.len().min(50);
            let output = settings.output;
            let title = format!(
                "{} · {}",
                self.date,
                if daily {
                    output.daily_title()
                } else {
                    output.weekly_title()
                }
            );
            let source = Mail {
                owner: owner.clone(),
                subject: title.clone(),
                ..Default::default()
            };
            let runner = runner::Runner {
                source: step.ticket.origin(),
                report: Some(&rows),
                run: &step.ticket.run,
                cancelled: Default::default(),
                db,
                rt,
                service,
                settings,
            };
            let Some(answer) = runner.model(&source, kind, None, &mut emit).await? else {
                return Ok(());
            };
            if !emit(Event::Access(&owner))? {
                return Ok(());
            }
            let note = if rows.len() > n {
                output.latest().to_owned()
            } else {
                output.count(n)
            };
            use owl_storage::results::{Artifact, Kind as Output};
            let mut m = Artifact::new(
                if daily { Output::Daily } else { Output::Weekly },
                &source,
                format!("{note} · {}\n\n{answer}", account.address()),
                step.ticket.origin(),
                settings
                    .current()
                    .ok_or_else(|| anyhow::anyhow!("模型配置已失效"))?,
            );
            m.generation = Some(output.generation());
            m.run = Some(step.ticket.run.clone());
            m.sources = rows.iter().take(n).map(|r| r.id.clone()).collect();
            if let Some(product) = settings
                .execute(owl_ai::Capability::Archive, || {
                    db.publish_tracked(
                        origin,
                        Product::Result(Box::new(m)),
                        Some((step.ticket.run.clone(), rule.label())),
                    )
                })?
                .await??
            {
                emit(Event::Produced(&source, action, product))?;
            }
            Ok(())
        }
        .await;
        db.end_run(&step.ticket.run, outcome.is_err()).await??;
        outcome
    }
}
