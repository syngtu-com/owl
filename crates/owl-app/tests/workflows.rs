//! 用内存 SQLite 与确定性的模型替身覆盖实际服务调用和事件顺序。
//! @author Andersen
use anyhow::Result;
use owl_app::capabilities::{AiFeature, AiPolicy, Local};
use owl_app::{
    ai::{
        Access, Backend, Capability, Config, Input, Kind, Outcome, ResponseFuture, RuleId, Settings,
    },
    assistant::AssistantService,
    automation::{Event, Schedule},
    model::{Account, Folder, Mail},
    skills,
    store::Store,
    todo::{PlannerData, Quadrant},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::runtime::Runtime;

/// 模拟分类与待办提取，并记录实际请求的种类。
#[derive(Default)]
struct Model {
    /// 按实际派发顺序保存模型请求，供断言调用次数和范围。
    calls: Mutex<Vec<Kind>>,
    /// 控制分类替身是否把来信判定为垃圾邮件。
    spam: bool,
}
impl Backend for Model {
    /// 返回确定性的模型结果，同时记录请求以检查调用顺序。
    fn execute(&self, input: Input, _: Option<String>) -> ResponseFuture {
        self.calls.lock().unwrap().push(input.kind);
        let answer = match input.kind {
            Kind::Spam if self.spam => r#"{"spam":true,"confidence":99}"#,
            Kind::Spam => r#"{"spam":false,"confidence":99}"#,
            Kind::Prioritize => r#"{"quadrant":"Q1"}"#,
            Kind::AutoTasks => r#"{"tasks":[{"title":"检查合同","quadrant":"Q2"}]}"#,
            _ => "ok",
        };
        Box::pin(async move {
            Outcome {
                result: Ok(answer.into()),
                logs: vec![input.log],
            }
        })
    }
}
/// 仅拒绝指定能力，用于验证用户同意和产品限制相互独立。
struct Deny(AiFeature);
impl AiPolicy for Deny {
    /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
    fn allows(&self, feature: AiFeature) -> bool {
        feature != self.0
    }
}
/// 构造不访问外部服务的工作流设置。
fn setup() -> Settings {
    let mut c = Config::preset(4);
    c.model = "test".into();
    Settings {
        output: Default::default(),
        translation: Default::default(),
        customers: String::new(),
        active: Some(c.id.clone()),
        keys: vec![c],
        access: Access {
            controls: Default::default(),
            ask: Default::default(),
            mailboxes: Default::default(),
            sources: Default::default(),
            allowed: [
                Capability::MailRead,
                Capability::Read,
                Capability::Analyze,
                Capability::Move,
                Capability::Organize,
                Capability::Tasks,
            ]
            .into(),
            on_demand: false,
        },
        automation: owl_app::ai::Automation {
            enabled: [RuleId::Spam, RuleId::Quadrant, RuleId::Extract].into(),
            ..Default::default()
        },
    }
}
/// 缺少用户同意时，即使能力可用也不能向模型泄露邮件。
#[test]
fn entitlements_cannot_grant_user_consent_or_leak_mail_to_backend() -> Result<()> {
    let rt = Runtime::new()?;
    let model = Arc::new(Model::default());
    let service = AssistantService::new(model.clone(), Arc::new(Deny(AiFeature::ReadCurrentMail)));
    let mut s = setup();
    let m = Mail::default();
    for on_demand in [false, true] {
        s.access.on_demand = on_demand;
        for kind in [Kind::Chat, Kind::Summary, Kind::Tasks] {
            let request = s.request(kind, Some(&m), &[], "test")?;
            let out = rt.block_on(service.call(request, None));
            assert!(out.result.is_err() && out.logs.is_empty());
        }
    }
    assert!(model.calls.lock().unwrap().is_empty());
    rt.block_on(service.call(s.request(Kind::Chat, None, &[], "test")?, None))
        .result?;
    s.access.allowed.remove(&Capability::Read);
    assert!(s.request(Kind::Summary, Some(&m), &[], "").is_err());
    assert_eq!(*model.calls.lock().unwrap(), [Kind::Chat]);
    Ok(())
}
/// 模拟完整收件链，记录执行顺序和可取消的阶段。
fn run(
    spam: bool,
    stop: bool,
    policy: Arc<dyn AiPolicy>,
) -> Result<(Vec<Kind>, PlannerData, bool)> {
    let rt = Runtime::new()?;
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let model = Arc::new(Model {
        spam,
        ..Default::default()
    });
    let service = AssistantService::new(model.clone(), policy);
    let s = setup();
    let m = Mail {
        id: "test".into(),
        folder: Folder::Inbox,
        ..Default::default()
    };
    let m = db
        .ingest(Account::default(), vec![m])
        .blocking_recv()??
        .remove(0);
    let mut schedule = Schedule::default();
    let items = vec![(m.owner.clone(), m.id.clone()); 2];
    let run = schedule.enqueue(&db, &s, items, false).unwrap();
    assert_eq!(schedule.waiting(), 1);
    let work = schedule.next(run, &db, &s).unwrap();
    let mut data = PlannerData::default();
    let mut logs = 0;

    rt.block_on(work.process(&db, &rt, &service, &s, |event| {
        match event {
            Event::Waiting(_) | Event::Access(_) | Event::Permission(_) => return Ok(true),
            Event::Produced(..) | Event::Security(_) | Event::SecurityFailed => unreachable!(),
            Event::Check(m, skill) => return Ok(skill.ready(m, data.analysis(m))),
            Event::Usage(batch) => {
                logs += batch.len();
                if stop {
                    return Ok(false);
                }
            }
            Event::Verdict(_, value) => assert_eq!(spam, value),
            Event::Analysis(m, effect, update) => {
                let change = skills::change(&data, m, effect).unwrap();
                data.apply(change.clone());
                *update = Some(change);
            }
        }
        Ok(true)
    }))?;
    let calls = model.calls.lock().unwrap().clone();
    assert_eq!(logs, calls.len());
    assert!(schedule.next(run, &db, &s).is_none());
    let inbox = db
        .inbox_mail(false, m.owner, m.id)
        .blocking_recv()??
        .is_some();
    Ok((calls, db.planner().blocking_recv()??, inbox))
}
/// 验证普通来信的处理顺序以及候选待办和分类的持久化。
#[test]
fn normal_mail_runs_in_order_and_persists_candidate_and_label() -> Result<()> {
    let (calls, data, inbox) = run(false, false, Arc::new(Local))?;
    assert_eq!(calls, [Kind::Spam, Kind::Prioritize, Kind::AutoTasks]);
    assert!(inbox && data.todos.len() == 1);
    let label = data.labels.values().next().unwrap();
    assert!(label.extracted && label.quadrant == Some(Quadrant::Q1));
    Ok(())
}
/// 垃圾邮件终止流水线，取消后丢弃尚未返回的模型结果。
#[test]
fn spam_ends_pipeline_and_cancellation_discards_inflight_result() -> Result<()> {
    for stop in [false, true] {
        let (calls, data, inbox) = run(true, stop, Arc::new(Local))?;
        assert_eq!(calls, [Kind::Spam]);
        assert_eq!(inbox, stop);
        assert!(data.todos.is_empty() && data.labels.is_empty());
    }
    Ok(())
}
/// 被禁用的技能不得调用模型或创建任务。
#[test]
fn blocked_skill_cannot_invoke_model_or_create_tasks() -> Result<()> {
    let (calls, data, _) = run(false, false, Arc::new(Deny(AiFeature::AutoTasks)))?;
    assert_eq!(calls, [Kind::Spam, Kind::Prioritize]);
    assert!(data.todos.is_empty() && !data.labels.values().next().unwrap().extracted);
    Ok(())
}
/// 取消旧批次不应破坏重启后待执行的新批次。
#[test]
fn cancelling_old_batch_preserves_next_batch_on_restart() -> Result<()> {
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    profiles.upsert(
        None,
        Account {
            email: "queue@example.invalid".into(),
            ..Default::default()
        },
    )?;
    let mails = db
        .activate(
            profiles,
            (0..2)
                .map(|n| Mail {
                    id: format!("q-{n}"),
                    ..Default::default()
                })
                .collect(),
        )
        .blocking_recv()??;
    let s = setup();
    let mut schedule = Schedule::default();
    let item = |i: usize| vec![(mails[i].owner.clone(), mails[i].id.clone())];
    let old = schedule.enqueue(&db, &s, item(0), false).unwrap();
    let cancelled = schedule.cancel(&db);
    schedule.enqueue(&db, &s, item(1), false).unwrap();
    cancelled.blocking_recv()??;
    assert!(schedule.next(old, &db, &s).is_none());
    let mut restored = Schedule::default();
    assert!(restored.restore(&db, &s)?.is_some());
    assert_eq!(restored.waiting(), 1);
    Ok(())
}

/// 离线投递失败保留草稿，重试成功后仅记录一封已发邮件。
#[cfg(debug_assertions)]
#[test]
fn offline_delivery_keeps_failed_draft_then_records_one_sent_message() -> Result<()> {
    let rt = Arc::new(Runtime::new()?);
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "offline@example.invalid".into(),
        imap: "imap.example.invalid".into(),
        smtp: "smtp.example.invalid".into(),
    };
    profiles.upsert(None, a.clone())?;
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    owl_app::mail::register_offline(owl_app::mail::OfflineMail {
        matches: |email, imap, smtp| {
            email == "offline@example.invalid"
                && imap == "imap.example.invalid"
                && smtp == "smtp.example.invalid"
        },
        original: |_, _, _| None,
        image: |_| None,
    });
    assert!(!owl_app::mail::simulated(&Account {
        smtp: "elsewhere.invalid".into(),
        ..a.clone()
    }));
    let mut draft = Mail::draft(&a);
    draft.subject = "本地测试".into();
    let delivery = rt.block_on(owl_app::mail::save(
        db.clone(),
        rt.clone(),
        a.clone(),
        None,
        draft.clone(),
        true,
    ));
    assert!(delivery.saved && !delivery.delivered && delivery.result.is_err());
    let loaded = db.activate(profiles.clone(), vec![]).blocking_recv()??;
    assert!(
        loaded
            .iter()
            .any(|m| m.id == draft.id && m.folder == Folder::Drafts)
    );
    draft.to = "test@example.invalid".into();
    let delivery = rt.block_on(owl_app::mail::save(
        db.clone(),
        rt.clone(),
        a,
        None,
        draft.clone(),
        true,
    ));
    delivery.result?;
    assert!(delivery.saved && delivery.delivered);
    let loaded = db.activate(profiles, vec![]).blocking_recv()??;
    let matches: Vec<_> = loaded.iter().filter(|m| m.id == draft.id).collect();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].folder == Folder::Sent);
    Ok(())
}

/// 验证提交账户前可取消且未落盘。
#[test]
fn account_commit_can_be_aborted_before_persisting() -> Result<()> {
    use owl_app::accounts::{Change, Progress, update};
    use std::sync::atomic::AtomicBool;
    let rt = Runtime::new()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mail.sqlite");
    let (db, mut profiles, _) = Store::open(&path)?;
    let account = Account {
        email: "test@example.invalid".into(),
        ..Default::default()
    };
    profiles.upsert(None, account.clone())?;
    let change = Change::Save {
        account,
        secret: String::new(),
        oauth: None,
        connect: false,
    };
    let mut validated = false;
    let (result, failed) = rt.block_on(update(
        &db,
        &rt,
        profiles.vault.clone(),
        &mut profiles,
        &change,
        Arc::new(AtomicBool::new(false)),
        |progress| {
            match progress {
                Progress::Validated => validated = true,
                Progress::Committing(_, _) => anyhow::bail!("cancel"),
            }
            Ok(())
        },
    ));
    assert!(validated && result.is_err() && !failed);
    drop(db);
    let (_, loaded, _) = Store::open(&path)?;
    assert_eq!(loaded.enabled().count(), 0);
    Ok(())
}

/// 拒绝或撤回垃圾邮件复核授权后拦截转发。
#[test]
fn spam_review_cannot_forward_mail_when_refused_or_revoked() -> Result<()> {
    let rt = Runtime::new()?;
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let m = db
        .ingest(
            Account::default(),
            vec![Mail {
                id: "ask".into(),
                ..Default::default()
            }],
        )
        .blocking_recv()??
        .remove(0);
    let model = Arc::new(Model::default());
    let service = AssistantService::new(model.clone(), Arc::new(Local));
    let mut s = setup();
    s.access.set(Capability::Move, owl_app::ai::Decision::Ask);
    assert!(s.available(Kind::Spam) && !s.permits(Kind::Spam));
    for (yes, revoke) in [(false, false), (true, true), (true, false)] {
        let mut schedule = Schedule::default();
        let run = schedule
            .enqueue(&db, &s, vec![(m.owner.clone(), m.id.clone())], true)
            .unwrap();
        let work = schedule.next(run, &db, &s).unwrap();
        let mut valid = true;
        rt.block_on(work.process(&db, &rt, &service, &s, |e| {
            if let Event::Permission(r) = e {
                assert_eq!(r.rule, Some(RuleId::Spam));
                r.reply.unwrap().send(yes).unwrap();
                valid = !revoke;
                return Ok(true);
            }
            Ok(valid)
        }))?;
        assert_eq!(
            model.calls.lock().unwrap().len(),
            usize::from(yes && !revoke)
        );
        assert!(!s.permits(Kind::Spam));
    }
    Ok(())
}

/// 单次历史处理不得改变自动化设置或放宽发送限制。
#[test]
fn one_shot_history_preserves_automation_and_delivery_limits() -> Result<()> {
    use owl_app::{
        ai::{Decision, HistorySkill},
        automation::{Ticket, history},
        store::jobs::JobRef,
    };
    let rt = Runtime::new()?;
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let m = db
        .ingest(
            Account::default(),
            vec![Mail {
                id: "history".into(),
                folder: Folder::Inbox,
                ..Default::default()
            }],
        )
        .blocking_recv()??
        .remove(0);
    let job = JobRef {
        owner: m.owner.clone(),
        id: m.id.clone(),
        spam_only: false,
    };
    let model = Arc::new(Model {
        spam: true,
        ..Default::default()
    });
    let service = AssistantService::new(model.clone(), Arc::new(Local));
    let mut s = setup();
    s.automation.enabled.remove(&RuleId::Quadrant);
    let skill = HistorySkill::Quadrant;
    let t = Ticket::history(&job, &s, skill);
    let mut planner = PlannerData::default();
    rt.block_on(history(&db, &rt, &service, &s, t, |event| {
        match event {
            Event::Analysis(m, effect, update) => {
                let c = skills::change(&planner, m, effect).unwrap();
                planner.apply(c.clone());
                *update = Some(c);
            }
            Event::Usage(logs) => {
                let binding = logs[0].trace.delivery.as_ref().unwrap();
                let key = s.current().unwrap().usage_id();
                assert!(binding.valid(&s, key));
                let mut changed = s.clone();
                changed.access.set(Capability::Analyze, Decision::Deny);
                assert!(!binding.valid(&changed, key));
                changed = s.clone();
                changed
                    .automation
                    .scopes
                    .insert(RuleId::Quadrant, Default::default());
                assert!(!binding.valid(&changed, key));
            }
            _ => (),
        }
        Ok(true)
    }))?;
    assert_eq!(*model.calls.lock().unwrap(), [Kind::Prioritize]);
    assert!(!s.automation.enabled.contains(&RuleId::Quadrant));
    assert!(
        db.planner()
            .blocking_recv()??
            .analysis(&m)
            .quadrant
            .is_some()
    );
    s.automation
        .scopes
        .insert(RuleId::Quadrant, Default::default());
    let blocked = Ticket::history(&job, &s, skill);
    assert!(
        rt.block_on(history(&db, &rt, &service, &s, blocked, |_| Ok(true)))
            .is_err()
    );
    assert_eq!(model.calls.lock().unwrap().len(), 1);
    Ok(())
}

/// 恢复延后任务时仅执行原先选择的技能。
#[test]
fn deferred_history_restores_only_the_selected_skill() -> Result<()> {
    use owl_app::{
        ai::{Decision, HistorySkill},
        automation::{Ticket, history, resolve},
        store::jobs::JobRef,
    };
    let rt = Runtime::new()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("history.sqlite");
    let (db, mut profiles, _) = Store::open(&path)?;
    let account = Account {
        email: "history@example.invalid".into(),
        ..Default::default()
    };
    profiles.accounts.push(account.clone());
    profiles.all();
    db.activate(profiles, vec![]).blocking_recv()??;
    let m = db
        .ingest(
            account,
            vec![Mail {
                id: "history".into(),
                folder: Folder::Inbox,
                ..Default::default()
            }],
        )
        .blocking_recv()??
        .remove(0);
    let job = JobRef {
        owner: m.owner,
        id: m.id,
        spam_only: false,
    };
    let model = Arc::new(Model::default());
    let service = AssistantService::new(model.clone(), Arc::new(Local));
    let mut s = setup();
    s.automation.enabled.remove(&RuleId::Extract);
    s.access.set(Capability::Tasks, Decision::Ask);
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let t = Ticket::history(&job, &s, HistorySkill::Extract);
    rt.block_on(history(&db, &rt, &service, &s, t, |event| {
        if let Event::Permission(r) = event
            && let Some(tx) = r.reply
        {
            tx.defer();
        }
        Ok(true)
    }))?;
    assert!(model.calls.lock().unwrap().is_empty());
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    let t = db.waiting(s.clone()).blocking_recv()??.remove(0);
    assert_eq!(t.history, Some(HistorySkill::Extract));
    rt.block_on(resolve(&db, &rt, &service, &s, &t, true, |_| Ok(true)))?;
    assert_eq!(*model.calls.lock().unwrap(), [Kind::AutoTasks]);
    assert!(db.waiting(s).blocking_recv()??.is_empty());
    Ok(())
}

/// 旧网络配置和草稿升级后仍可读取，重复地址不会新建账号或改变草稿归属。
#[test]
fn repeated_setup_preserves_draft_and_network() -> Result<()> {
    use owl_app::network::{ProxyMode, Route};
    let root = tempfile::tempdir()?;
    let path = root.path().join("mail.sqlite");
    let (db, mut profiles, _) = Store::open(&path)?;
    let a = Account {
        email: "Original@example.invalid".into(),
        imap: "imap.example.invalid:993".into(),
        smtp: "smtp.example.invalid:465".into(),
    };
    profiles.upsert(None, a.clone())?;
    profiles.network.selected.insert(a.key());
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    let mut draft = Mail::draft(&a);
    draft.subject = "尚未发送".into();
    draft.body = "测试正文".into();
    db.save_draft(&a, &draft).blocking_recv()??;
    let duplicate = Account {
        email: a.email.to_ascii_lowercase(),
        ..a.clone()
    };
    assert!(profiles.upsert(None, duplicate).is_err());
    profiles.upsert(Some(0), a.clone())?;
    let b = Account {
        email: "second@example.invalid".into(),
        ..a.clone()
    };
    profiles.upsert(None, b.clone())?;
    profiles
        .network
        .overrides
        .insert(b.key(), (ProxyMode::Socks5, "localhost:1080".into()));
    db.activate(profiles, vec![]).blocking_recv()??;
    db.flush()?;
    drop(db);
    let (_, restored, mails) = Store::open(&path)?;
    assert_eq!(restored.accounts.len(), 2);
    assert_eq!(restored.network.route(&a)?, Route::System);
    assert!(matches!(restored.network.route(&b)?,Route::Proxy(url) if url.scheme()=="socks5h"));
    assert!(mails.iter().any(|m| m.id == draft.id
        && m.owner == a.key()
        && m.folder == Folder::Drafts
        && m.subject == draft.subject));
    Ok(())
}
