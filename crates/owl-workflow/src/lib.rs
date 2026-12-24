//! 后台处理流程。UI 以事件响应实时授权、用量和显示变化，不直接执行模型或调度重试。
mod permission;
mod reports;
pub use owl_storage::approvals::Ticket;
pub use permission::Review;
use permission::{Gate, Step};
mod runner;
mod security;
use owl_ai::{Kind, Log, Request, ResponseFuture, Settings};
use owl_core::model::Mail;
use owl_skills::{self as skills, Effect, Skill, Trigger};
pub use owl_storage::workflows::{Action, Product};
use owl_storage::{
    Store,
    jobs::{JobRef, Scope},
};
pub use reports::*;

/// 风险策略只读取本机检测特征，只能追加限制，不能授予操作权限。
pub trait EnterpriseProtection: Send + Sync {
    /// 只接收类别，不能授予访问权或读取内容。
    fn blocks_content(&self, _kind: owl_core::safety::content::Kind) -> bool {
        false
    }
    fn restrict(&self, findings: &owl_core::safety::Findings) -> bool;
}
/// 仅接收规则与触发来源，不能授予用户未开放的权限，也不接触邮件内容。
pub trait RuleGuard: Send + Sync {
    fn permits(&self, rule: owl_ai::RuleId, source: owl_ai::Source) -> bool;
}
pub trait Dispatcher {
    fn permits_rule(&self, _rule: owl_ai::RuleId, _source: owl_ai::Source) -> bool {
        true
    }
    fn enterprise_protection(&self) -> Option<&dyn EnterpriseProtection> {
        None
    }
    fn allows(&self, kind: Kind) -> bool;
    fn dispatch(&self, request: Request) -> ResponseFuture;
}
use anyhow::Result;
use owl_runtime::Queue;
pub use owl_runtime::Run;
use tokio::{runtime::Runtime, sync::oneshot};

#[derive(Default)]
pub struct Schedule {
    queue: Queue<JobRef>,
    writes: Vec<oneshot::Receiver<Result<()>>>,
}

impl Schedule {
    pub fn running(&self) -> bool {
        self.queue.running()
    }
    pub fn waiting(&self) -> usize {
        self.queue.waiting()
    }
    pub fn current(&self, run: Run) -> bool {
        self.queue.current(run)
    }
    pub fn finish(&mut self) {
        self.queue.cancel();
        self.writes.clear();
    }
    pub fn cancel(&mut self, db: &Store) -> oneshot::Receiver<Result<()>> {
        self.queue.cancel();
        self.writes.clear();
        // 和后续批次走同一个串行写队列，取消不会误删新任务。
        db.cancel_jobs()
    }
    pub fn enqueue(
        &mut self,
        db: &Store,
        settings: &Settings,
        items: Vec<(String, String)>,
        spam_only: bool,
    ) -> Option<Run> {
        let scope = Scope::of(settings)?;
        if spam_only && !settings.candidates(None).spam {
            return None;
        }
        let added: Vec<_> = items
            .into_iter()
            .filter(|(owner, _)| {
                let p = settings.candidates(Some(owner));
                if spam_only {
                    p.spam && settings.current().is_some()
                } else {
                    can_receive(settings, p)
                }
            })
            .map(|(owner, id)| JobRef {
                owner,
                id,
                spam_only,
            })
            .filter(|job| self.queue.push(job.clone()))
            .collect();
        if !added.is_empty() {
            self.writes.push(db.queue_jobs(added, scope));
        }
        self.queue.start()
    }

    pub fn restore(&mut self, db: &Store, settings: &Settings) -> Result<Option<Run>> {
        for job in db.pending_jobs(Scope::of(settings)).blocking_recv()?? {
            self.queue.push(job);
        }
        Ok(self.queue.start())
    }

    pub fn next(&mut self, run: Run, db: &Store, settings: &Settings) -> Option<Work> {
        let job = self.queue.advance(run)?;
        let claim = db.claim_tracked(job.clone(), Scope::of(settings)?);
        Some(Work {
            job,
            claim,
            writes: std::mem::take(&mut self.writes),
        })
    }
}

pub enum Event<'a> {
    Permission(Review),
    Waiting(Box<Ticket>),
    Access(&'a str),
    Produced(&'a Mail, Action, Product),
    Check(&'a Mail, Skill),
    Usage(Vec<Log>),
    Security(&'a Mail),
    SecurityFailed,
    Verdict(&'a Mail, bool),
    Analysis(&'a Mail, Effect, &'a mut Option<owl_tasks::Change>),
}

/// 在 UI 线程领取，事务提交后才可交给后台模型。只有尚未领取的任务能跨启动恢复。
pub struct Work {
    job: JobRef,
    claim: oneshot::Receiver<Result<Option<String>>>,
    writes: Vec<oneshot::Receiver<Result<()>>>,
}
impl Work {
    pub async fn process(
        self,
        db: &Store,
        rt: &Runtime,
        service: &impl Dispatcher,
        settings: &Settings,
        emit: impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<()> {
        for receipt in self.writes {
            receipt.await??;
        }
        let Some(run) = self.claim.await?? else {
            return Ok(());
        };
        let mut ticket = Ticket::mail(&self.job, settings);
        ticket.run = run;
        execute(
            Step {
                db,
                ticket,
                answer: None,
            },
            rt,
            service,
            settings,
            emit,
        )
        .await
    }
}

/// 先事务领取，再以新的操作上下文执行。旧令牌无法再次消费。
pub async fn resolve(
    db: &Store,
    rt: &Runtime,
    service: &impl Dispatcher,
    settings: &Settings,
    ticket: &Ticket,
    approve: bool,
    mut emit: impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<()> {
    anyhow::ensure!(
        emit(Event::Access(&ticket.owner))?,
        "邮箱已停用或权限已变化"
    );
    let Some(ticket) = db
        .take_approval(ticket.id, settings.clone(), approve)
        .await??
    else {
        anyhow::bail!("审批已过期、已处理或原邮件已变更")
    };
    if ticket.remote.is_some() {
        return Ok(());
    }
    if ticket.report.is_some() {
        let Some(account) = db.enabled_account(ticket.owner.clone()).await?? else {
            anyhow::bail!("邮箱已停用")
        };
        let mut settings = settings.clone();
        if ticket.origin() == owl_ai::Source::ManualReport
            && let Some(rule) = ticket.rule
        {
            settings.automation.enabled.insert(rule);
        }
        return ReportWindow::resume(ticket, approve)?
            .generate(db, rt, service, &settings, &account, emit)
            .await;
    }
    execute(
        Step {
            db,
            ticket,
            answer: Some(approve),
        },
        rt,
        service,
        settings,
        emit,
    )
    .await
}

/// One-shot runs are not put into the automatic queue. Only a pending
/// approval survives restart, bound to the requested operation and scope.
pub async fn history(
    db: &Store,
    rt: &Runtime,
    service: &impl Dispatcher,
    settings: &Settings,
    ticket: Ticket,
    mut emit: impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<()> {
    let skill = ticket
        .history
        .ok_or_else(|| anyhow::anyhow!("未选择操作"))?;
    anyhow::ensure!(
        ticket.valid(settings)
            && ticket.report.is_none()
            && ticket.remote.is_none()
            && !ticket.spam_only
            && ticket.rule.is_none()
            && settings.automation.includes(skill.rule(), &ticket.owner)
            && service.permits_rule(skill.rule(), ticket.origin())
            && service.allows(skill.kind()),
        "操作不可用或邮箱范围已变化"
    );
    if !emit(Event::Access(&ticket.owner))? || !db.start_history(&ticket).await?? {
        return Ok(());
    }
    execute(
        Step {
            db,
            ticket,
            answer: None,
        },
        rt,
        service,
        settings,
        emit,
    )
    .await
}

async fn execute(
    step: Step<'_>,
    rt: &Runtime,
    service: &impl Dispatcher,
    settings: &Settings,
    emit: impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<()> {
    let db = step.db;
    let id = step.ticket.run.clone();
    let isolated = step.ticket.history.map(|skill| skill.isolated(settings));
    let result = process_mail(
        step,
        rt,
        service,
        isolated.as_ref().unwrap_or(settings),
        emit,
    )
    .await;
    db.end_run(&id, result.is_err()).await??;
    result
}
async fn process_mail(
    step: Step<'_>,
    rt: &Runtime,
    service: &impl Dispatcher,
    settings: &Settings,
    mut emit: impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<()> {
    let db = step.db;
    let owner = step.ticket.owner.clone();
    let id = step.ticket.source.clone();
    let spam_only = step.ticket.spam_only;
    let settings = settings.scoped([owner.as_str()], owl_ai::Source::Incoming);
    if !can_receive(&settings, settings.candidates(Some(&owner))) || !emit(Event::Access(&owner))? {
        return Ok(());
    }
    let Some(title) = db.inbox_title(owner.clone(), id.clone()).await?? else {
        return Ok(());
    };
    let Gate::Approved(scoped) = step
        .authorize(service, &settings, None, false, &title, &mut emit)
        .await?
    else {
        return Ok(());
    };
    let settings = scoped.as_ref();
    let trigger = if spam_only {
        Trigger::SpamScan
    } else {
        Trigger::Received
    };
    let runner = runner::Runner {
        source: owl_ai::Source::Incoming,
        report: None,
        run: &step.ticket.run,
        cancelled: Default::default(),
        db,
        rt,
        service,
        settings,
    };
    // 授权读取后先过本机安全检查，模型和附件处理不得绕过已保存的拦截结果。
    let grants = settings.candidates(Some(&owner));
    if !security::check(&runner, &step, grants, &mut emit).await? {
        return Ok(());
    }
    for skill in skills::steps(trigger, grants) {
        if !service.allows(skill.kind) {
            continue;
        }
        let Some(mail) = runner::read(settings, db, &owner, &id, &mut emit).await? else {
            return Ok(());
        };
        if !skill.ready(&mail, Default::default())
            || !settings.available(skill.kind)
            || !emit(Event::Check(&mail, skill))?
        {
            continue;
        }
        let rule = match skill.kind {
            Kind::Spam => owl_ai::RuleId::Spam,
            Kind::Prioritize => owl_ai::RuleId::Quadrant,
            Kind::AutoTasks => owl_ai::RuleId::Extract,
            _ => continue,
        };
        if step.skip(rule) {
            continue;
        }
        let granted = match step
            .authorize(
                service,
                settings,
                Some(rule),
                false,
                mail.title(),
                &mut emit,
            )
            .await?
        {
            Gate::Approved(s) => s,
            Gate::Denied if rule != owl_ai::RuleId::Spam => continue,
            _ => return Ok(()),
        };
        if !granted.grants_for(&owner).permits(skill.kind) {
            continue;
        }
        if matches!(*granted, std::borrow::Cow::Owned(_))
            && runner::read(settings, db, &owner, &id, &mut emit)
                .await?
                .is_none()
        {
            return Ok(());
        }
        let Some(answer) = runner
            .with_settings(&granted)
            .model(&mail, skill.kind, Some(skill), &mut emit)
            .await?
        else {
            continue;
        };
        let effect = skill.decode(&mail, &answer)?;
        match effect {
            Effect::Verdict(spam) => {
                if !granted
                    .execute(owl_ai::Capability::Move, || {
                        db.record_spam(
                            owner.clone(),
                            id.clone(),
                            spam,
                            Some(step.ticket.run.clone()),
                        )
                    })?
                    .await??
                {
                    return Ok(());
                }
                if !emit(Event::Verdict(&mail, spam))? || spam {
                    return Ok(());
                }
            }
            _ => {
                if runner::read(settings, db, &owner, &id, &mut emit)
                    .await?
                    .is_none()
                {
                    return Ok(());
                }
                if emit(Event::Check(&mail, skill))? {
                    let mut change = None;
                    if !emit(Event::Analysis(&mail, effect, &mut change))? {
                        return Ok(());
                    }
                    if let Some(change) = change {
                        let cap = if rule == owl_ai::RuleId::Extract {
                            owl_ai::Tool::Tasks
                        } else {
                            owl_ai::Tool::Quadrant
                        };
                        granted
                            .run_tool(cap, || {
                                db.save_analysis(
                                    change,
                                    Some((step.ticket.run.clone(), rule.label())),
                                )
                            })?
                            .await??;
                    }
                }
            }
        }
    }
    if !spam_only
        && (grants.invoice
            || grants.calendar
            || grants.meeting
            || grants.client
            || grants.translate)
        && let Some(m) = runner::read(settings, db, &owner, &id, &mut emit).await?
    {
        runner.incoming(&m, &step, &mut emit).await?;
    }
    Ok(())
}

pub fn incoming_enabled(settings: &Settings) -> bool {
    can_receive(settings, settings.candidates(None))
}
fn can_receive(settings: &Settings, p: owl_ai::Permissions) -> bool {
    p.security
        || p.images
        || (p.threat && settings.current().is_some())
        || p.invoice
        || p.calendar
        || (settings.current().is_some()
            && (p.meeting
                || p.spam
                || p.extract
                || p.prioritize
                || p.translate
                || p.permits(Kind::ClientReply)))
}

/// 同一个计划用于新邮件和手动筛选。没有模型时可独立执行附件归档和日历解析。
pub fn plan(settings: &Settings, m: &Mail) -> impl Iterator<Item = Action> {
    use owl_skills::flows as f;
    let p = settings.candidates(Some(&m.owner));
    let preview = settings
        .access
        .scoped([m.owner.as_str()], owl_ai::Source::Incoming)
        .decision(owl_ai::Capability::MailRead)
        == owl_ai::Decision::Ask;
    let local_calendar = m
        .files
        .iter()
        .any(|x| x.name.to_ascii_lowercase().ends_with(".ics"));
    [
        (
            Action::Invoice,
            p.invoice
                && m.files
                    .iter()
                    .any(|file| preview || f::invoice_candidate(m, file)),
        ),
        (
            Action::Meeting,
            (if local_calendar {
                p.calendar
            } else {
                p.meeting && settings.current().is_some()
            }) && (preview || f::invitation(m)),
        ),
        (
            Action::Client,
            settings.current().is_some()
                && p.permits(Kind::ClientReply)
                && (preview || f::customer(&settings.customers, m)),
        ),
        (
            Action::Translate,
            settings.current().is_some() && p.translate && (preview || f::english(m)),
        ),
    ]
    .into_iter()
    .filter_map(|(action, enabled)| enabled.then_some(action))
}
/// 新收件和已有收件复用同一执行路径。先计算所有未完成动作的并集，再按邮件限制批次大小。
pub fn backfill(
    db: &Store,
    settings: &Settings,
    mails: &[Mail],
    planner: &owl_tasks::PlannerData,
) -> oneshot::Receiver<Result<Vec<(String, String)>>> {
    let candidates = mails
        .iter()
        .filter(|m| m.folder == owl_core::model::Folder::Inbox)
        .filter_map(|m| {
            if m.restricted() {
                return None;
            }
            let grants = settings.candidates(Some(&m.owner));
            let needs_skill = security::needed(grants, settings.current().is_some(), m)
                || (settings.current().is_some()
                    && skills::eligible(m, planner.analysis(m), grants));
            let actions = if needs_skill {
                vec![]
            } else {
                plan(settings, m).collect()
            };
            if !needs_skill && actions.is_empty() {
                return None;
            }
            Some(owl_storage::workflows::Candidate {
                owner: m.owner.clone(),
                source: m.id.clone(),
                needs_skill,
                actions,
            })
        })
        .collect();
    db.unprocessed(candidates, 50)
}
