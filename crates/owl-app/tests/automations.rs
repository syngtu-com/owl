//! 以离线邮箱验证自动化审批、恢复与收件安全。
//! @author Andersen
use anyhow::Result;
use chrono::{Local, TimeZone};
use owl_app::capabilities::Local as LocalPolicy;
use owl_app::{
    ai::{
        Access, Backend, Capability, Config, Input, Kind, Outcome, ResponseFuture, Retryable,
        RuleId, Settings,
    },
    assistant::AssistantService,
    automation::{self, Event, Schedule},
    model::{Account, File, Folder, Mail},
    skills::flows,
    store::Store,
    tools,
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::runtime::Runtime;
/// 用离线后端验证自动化流程，避免测试依赖外部模型。
#[derive(Default)]
struct Fake {
    /// 按实际派发顺序保存模型请求，供断言调用次数和范围。
    calls: Mutex<Vec<(Kind, String)>>,
    /// 仅首次调用返回可重试的离线错误。
    temporary: bool,
    /// 持续模拟认证失败，验证永久错误不会反复重试。
    permanent: bool,
}
impl Backend for Fake {
    /// 返回确定性的模型结果，同时记录请求以检查调用顺序。
    fn execute(&self, input: Input, _: Option<String>) -> ResponseFuture {
        let mut calls = self.calls.lock().unwrap();
        calls.push((input.kind, input.body.to_string()));
        let result = if self.temporary && calls.len() == 1 {
            Err(anyhow::anyhow!(Retryable("offline".into())))
        } else if self.permanent {
            Err(anyhow::anyhow!("401"))
        } else {
            Ok(match input.kind {
                Kind::Threat => r#"{"risk":"payment","confidence":92}"#,
                Kind::Translate => "摘要和译文",
                Kind::Meeting => r#"{"start":"2099-04-05 11:00"}"#,
                Kind::ClientReply => "Thank you.",
                Kind::Daily => "重要邮件",
                Kind::Weekly => "本周进展",
                _ => panic!("unexpected model request"),
            }
            .to_owned())
        };
        Box::pin(async move {
            Outcome {
                result,
                logs: vec![input.log],
            }
        })
    }
}
/// 创建自动化测试共用的本地权限与模型配置。
fn settings() -> Settings {
    let mut c = Config::preset(4);
    c.model = "fixture".into();
    Settings {
        output: Default::default(),
        translation: Default::default(),
        active: Some(c.id.clone()),
        keys: vec![c],
        customers: "vip@example.com".into(),
        access: Access {
            controls: Default::default(),
            ask: Default::default(),
            mailboxes: Default::default(),
            sources: Default::default(),
            allowed: [
                Capability::MailRead,
                Capability::Read,
                Capability::Reply,
                Capability::Analyze,
                Capability::Attachments,
                Capability::Move,
                Capability::Organize,
                Capability::SaveFile,
                Capability::Archive,
                Capability::Tasks,
            ]
            .into(),
            on_demand: false,
        },
        automation: Default::default(),
    }
}
/// 将测试来信送入实际规则流程并统计处理结果。
fn dispatch(db: &Store, s: &Settings, m: &Mail, fake: &Arc<Fake>) -> Result<usize> {
    let rt = Runtime::new()?;
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let mut q = Schedule::default();
    let mut logs = 0;
    let Some(run) = q.enqueue(db, s, vec![(m.owner.clone(), m.id.clone())], false) else {
        return Ok(0);
    };
    let work = q.next(run, db, s).unwrap();
    rt.block_on(work.process(db, &rt, &service, s, |e| {
        if let Event::Usage(items) = e {
            logs += items.len()
        }
        Ok(true)
    }))?;
    Ok(logs)
}
/// 构造与离线收件样本匹配的邮箱身份。
fn fixture_account() -> Account {
    Account {
        email: "test@example.invalid".into(),
        ..Default::default()
    }
}
/// 在测试目录中打开可重新加载的邮箱存储。
fn fixture_store(path: &Path) -> Result<(Store, owl_app::model::Profiles, Vec<Mail>)> {
    let (db, mut profiles, _) = Store::open(path)?;
    profiles.upsert(None, fixture_account())?;
    let mails = db.activate(profiles.clone(), vec![]).blocking_recv()??;
    Ok((db, profiles, mails))
}
/// 以指定编号构造一封独立的测试来信。
fn incoming(id: &str) -> Mail {
    Mail {
        id: id.into(),
        from: "vip@example.com".into(),
        subject: "Invoice and meeting invitation".into(),
        body: "Our meeting is in April. Please confirm by tomorrow.".into(),
        message_id: "original".into(),
        ..Mail::default()
    }
}
/// 核对默认关闭状态和重启后译文、发票、会议、星标与草稿。
#[test]
fn defaults_off_then_translation_invoice_meeting_star_and_draft_survive_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.sqlite");
    let (db, _, _) = fixture_store(&path)?;
    let mut m = incoming("imap-1-77");
    m.files = vec![
        File::new("invoice.pdf", b"%PDF-1.7 confidential-file".to_vec()),
        File::new("fake.pdf", b"plain bytes".to_vec()),
        File::new("test.exe", vec![1, 2]),
    ];
    let m = db
        .ingest(fixture_account(), vec![m])
        .blocking_recv()??
        .remove(0);
    let mut s = settings();
    let fake = Arc::new(Fake::default());
    assert_eq!(dispatch(&db, &s, &m, &fake)?, 0);
    s.automation.enabled.insert(RuleId::Translate);
    s.automation.enabled.insert(RuleId::Invoice);
    s.automation.enabled.insert(RuleId::Meeting);
    s.automation.enabled.insert(RuleId::Client);
    s.automation.enabled.insert(RuleId::Confirm);
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    assert_eq!(dispatch(&db, &s, &m, &fake)?, 3);
    drop(db);
    let (db, _, mails) = Store::open(&path)?;
    let (loaded, _) = db.ai_preferences().blocking_recv()??;
    assert!(loaded.effective() == s.effective() && loaded.customers == s.customers);
    assert_eq!(dispatch(&db, &loaded, &m, &fake)?, 0);
    let archived = mails
        .iter()
        .find(|x| x.subject.starts_with("发票 ·"))
        .unwrap();
    assert_eq!(archived.folder, Folder::Archive);
    assert_eq!(archived.files.len(), 1);
    assert_eq!(archived.files[0].id, m.files[0].id);
    assert!(!mails.iter().any(|x| x.body == "摘要和译文"));
    let output = db
        .results(Some((m.owner.clone(), m.id.clone())))
        .blocking_recv()??;
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].body, "摘要和译文");
    assert!(output[0].matches(&m));
    assert!(
        mails
            .iter()
            .any(|x| x.id == m.id && x.starred && x.folder == Folder::Inbox)
    );
    let draft = mails.iter().find(|x| x.awaiting_confirmation).unwrap();
    assert_eq!(draft.folder, Folder::Drafts);
    assert_eq!(draft.to, m.from);
    assert!(draft.body.starts_with("Thank you."));
    assert!(
        !mails
            .iter()
            .any(|x| x.in_reply_to == "original" && x.folder == Folder::Sent)
    );
    let planner = db.planner().blocking_recv()??;
    assert_eq!(planner.todos.len(), 1);
    assert!(planner.todos[0].needs_alert(planner.todos[0].due.unwrap()));
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(
        calls
            .iter()
            .all(|(_, body)| !body.contains("confidential-file") && !body.contains("invoice.pdf"))
    );
    Ok(())
}
/// 本地日历与发票处理不需要密钥，已取消邀请不得创建待办。
#[test]
fn local_ics_and_invoice_need_no_key_and_skip_cancelled_invitations() -> Result<()> {
    let (db, profiles, _) = fixture_store(Path::new(":memory:"))?;
    let mut m = incoming("ics");
    let ics=b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20990203T041500Z\r\nEND:VEVENT\r\nEND:VCALENDAR";
    m.files = vec![
        File::new("invite.ics", ics.to_vec()),
        File::new("invoice.xml", b"<Invoice/>".to_vec()),
    ];
    let m = db
        .ingest(fixture_account(), vec![m])
        .blocking_recv()??
        .remove(0);
    let mut s = Settings::default();
    s.automation.enabled.insert(RuleId::Invoice);
    s.automation.enabled.insert(RuleId::Meeting);
    assert!(!automation::incoming_enabled(&s));
    assert_eq!(automation::plan(&s, &m).count(), 0);
    assert_eq!(dispatch(&db, &s, &m, &Arc::new(Fake::default()))?, 0);
    assert!(db.planner().blocking_recv()??.todos.is_empty());
    s.access.allowed.extend([
        Capability::MailRead,
        Capability::SaveFile,
        Capability::Tasks,
    ]);
    assert_eq!(automation::plan(&s, &m).count(), 0);
    s.access.allowed.insert(Capability::Attachments);
    assert_eq!(automation::plan(&s, &m).count(), 2);
    assert!(!s.effective().meeting && s.effective().calendar);
    assert_eq!(dispatch(&db, &s, &m, &Arc::new(Fake::default()))?, 0);
    let t = db.planner().blocking_recv()??.todos.remove(0);
    assert_eq!(t.due, flows::calendar_start(ics));
    assert!(flows::calendar_start(&[b"METHOD:CANCEL\r\n".as_slice(), ics].concat()).is_none());
    assert!(
        db.activate(profiles, vec![])
            .blocking_recv()??
            .iter()
            .any(|x| x.subject.starts_with("发票 ·"))
    );
    Ok(())
}
/// 仅在开启重试且错误可恢复时重试，逐次记录用量。
#[test]
fn retry_is_opt_in_transient_only_and_counts_each_attempt() -> Result<()> {
    for (enabled, permanent) in [(false, false), (true, true), (true, false)] {
        let (db, _, _) = fixture_store(Path::new(":memory:"))?;
        let mut s = settings().with_output(owl_app::ai::Output::parse("en").unwrap());
        s.automation.enabled.insert(RuleId::Translate);
        if enabled {
            s.automation.enabled.insert(RuleId::Retry);
        }
        let m = db
            .ingest(fixture_account(), vec![incoming("temp")])
            .blocking_recv()??
            .remove(0);
        let fake = Arc::new(Fake {
            temporary: !permanent,
            permanent,
            ..Default::default()
        });
        let result = dispatch(&db, &s, &m, &fake);
        assert!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .all(|(_, body)| body.contains(s.output.automatic()))
        );
        if enabled && !permanent {
            assert_eq!(result?, 2)
        } else {
            assert!(result.is_err());
            assert_eq!(fake.calls.lock().unwrap().len(), 1)
        }
    }
    Ok(())
}
/// 核对报告的本地时间窗口、收发方向、回复关系和邮箱范围。
#[test]
fn reports_respect_local_windows_received_sent_replies_and_account_scope() -> Result<()> {
    let rt = Runtime::new()?;
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "a@example.com".into(),
        ..Default::default()
    };
    let b = Account {
        email: "b@example.com".into(),
        ..Default::default()
    };
    profiles.upsert(None, a.clone())?;
    profiles.upsert(None, b.clone())?;
    profiles.all();
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    let mut s = settings();
    let clock = |d, h| Local.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
    s.automation.enabled.insert(RuleId::Daily);
    s.automation.enabled.insert(RuleId::Weekly);
    assert!(automation::due(clock(25, 8), &s).is_empty());
    assert_eq!(automation::due(clock(25, 9), &s).len(), 1);
    assert_eq!(automation::due(clock(24, 17), &s).len(), 1);
    let windows = automation::due(clock(25, 17), &s);
    assert_eq!(windows.len(), 2);
    let mut m = incoming("a");
    m.subject = "include-this".into();
    m.time = clock(24, 11).timestamp();
    let mut replied = m.clone();
    replied.id = "b".into();
    replied.subject = "answered".into();
    replied.message_id = "replied".into();
    let mut sent = m.clone();
    sent.id = "c".into();
    sent.subject = "outgoing".into();
    sent.folder = Folder::Sent;
    sent.in_reply_to = "replied".into();
    let mut other = m.clone();
    other.subject = "other-account".into();
    db.ingest(a.clone(), vec![m, replied, sent])
        .blocking_recv()??;
    db.ingest(b, vec![other]).blocking_recv()??;
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    for _ in 0..2 {
        for window in &windows {
            rt.block_on(window.generate(&db, &rt, &service, &s, &a, |_| Ok(true)))?;
        }
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        calls
            .iter()
            .all(|(_, body)| body.contains("include-this") && !body.contains("other-account"))
    );
    assert!(!calls[0].1.contains("answered") && !calls[0].1.contains("outgoing"));
    assert!(calls[1].1.contains("answered") && calls[1].1.contains("outgoing"));
    assert!(
        !db.activate(profiles, vec![])
            .blocking_recv()??
            .iter()
            .any(|x| x.folder == Folder::Archive)
    );
    let reports = db.results(None).blocking_recv()??;
    assert_eq!(reports.len(), 2);
    assert!(
        reports
            .iter()
            .all(|r| r.owner == a.key() && !r.sources.is_empty() && r.kind.report())
    );
    Ok(())
}
/// 受限读取不得跨邮箱或复用单次授权。
#[test]
fn restricted_read_cannot_cross_accounts_or_reuse_approval() -> Result<()> {
    let rt = Runtime::new()?;
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let m = &db
        .ingest(fixture_account(), vec![incoming("read")])
        .blocking_recv()??[0];
    assert!(
        rt.block_on(tools::read_mail("other", &m.id, true, |_, id| db
            .inbox_mail(false, m.owner.clone(), id)))?
            .is_none()
    );
    assert!(
        rt.block_on(tools::read_mail(&m.owner, &m.id, false, |_, _| panic!(
            "must not access store"
        )))?
        .is_none()
    );
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tool = tools::CurrentMail::new("bound".into(), Some(tx));
    rt.spawn(async move { rx.await.unwrap().send(true).unwrap() });
    assert_eq!(rt.block_on(tool.read())?, "bound");
    assert!(rt.block_on(tool.read()).is_err());
    assert!(!flows::customer("vip@example.com.fake", &incoming("x")));
    assert!(flows::validate_customers("*@example.com").is_err());
    Ok(())
}

/// 已完成的邮件不得持续占用后续补处理的批次名额。
#[test]
fn completed_messages_do_not_starve_later_backfill_batches() -> Result<()> {
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Translate);
    let mails = db
        .ingest(
            fixture_account(),
            (0..53).map(|i| incoming(&i.to_string())).collect(),
        )
        .blocking_recv()??;
    let items = automation::backfill(&db, &s, &mails, &Default::default()).blocking_recv()??;
    assert_eq!(items.len(), 50);
    for (owner, source) in items {
        db.publish(
            owl_app::store::workflows::Origin {
                owner,
                source,
                action: automation::Action::Translate,
            },
            automation::Product::Empty,
        )
        .blocking_recv()??;
    }
    let next = automation::backfill(&db, &s, &mails, &Default::default()).blocking_recv()??;
    assert_eq!(next.len(), 3);
    assert_eq!(next[0].1, "50");
    Ok(())
}
/// 读取或回复被拒绝时不得隐式写入草稿。
#[test]
fn no_implicit_draft_when_read_or_reply_denied() -> Result<()> {
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Client);
    for (read, reply) in [(false, true), (true, false)] {
        s.access.allowed.remove(&Capability::Read);
        if read {
            s.access.allowed.insert(Capability::Read);
        }
        s.access.allowed.remove(&Capability::Reply);
        if reply {
            s.access.allowed.insert(Capability::Reply);
        }
        assert!(automation::plan(&s, &incoming("vip")).next().is_none());
    }
    let mut m = incoming("vip");
    let a = fixture_account();
    m.owner = a.key();
    let draft = tools::reply(&m, &a, "hello", false)?;
    assert_eq!(draft.folder, Folder::Drafts);
    assert!(!draft.awaiting_confirmation);
    Ok(())
}

/// 合并技能和工作流的命中记录，仍按邮箱隔离补处理。
#[test]
fn unified_backfill_merges_skill_and_workflow_matches_without_crossing_mailboxes() -> Result<()> {
    use owl_app::todo::{Analysis, PlannerData};
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Extract);
    s.automation.enabled.insert(RuleId::Translate);
    let mut planner = PlannerData::default();
    let mut skill = Mail {
        owner: "a".into(),
        id: "1".into(),
        subject: "请审核".into(),
        ..Mail::default()
    };
    let mut both = incoming("2");
    both.owner = "a".into();
    let mut translation = both.clone();
    translation.owner = "b".into();
    let done = Analysis {
        extracted: true,
        ..Default::default()
    };
    planner.labels.insert(("b".into(), "2".into()), done);
    let mut skipped = skill.clone();
    skipped.id = "3".into();
    planner.labels.insert(("a".into(), "3".into()), done);
    let mut archived = both.clone();
    archived.id = "4".into();
    archived.folder = Folder::Archive;
    let mails = vec![
        skill.clone(),
        both.clone(),
        translation,
        both,
        skipped,
        archived,
    ];
    let result = automation::backfill(&db, &s, &mails, &planner).blocking_recv()??;
    assert_eq!(
        result,
        vec![
            ("a".into(), "1".into()),
            ("a".into(), "2".into()),
            ("b".into(), "2".into())
        ]
    );
    s.active = None;
    assert!(!automation::incoming_enabled(&s));
    assert!(
        automation::backfill(&db, &s, &mails, &planner)
            .blocking_recv()??
            .is_empty()
    );
    s.automation.enabled.insert(RuleId::Invoice);
    skill.files.push(File::new("invoice.pdf", vec![]));
    assert!(automation::incoming_enabled(&s));
    assert_eq!(
        automation::backfill(&db, &s, &[skill], &planner).blocking_recv()??,
        vec![("a".into(), "1".into())]
    );
    Ok(())
}

/// 单独运行技能也须遵守批次上限并跳过已有结果。
#[test]
fn skill_only_backfill_uses_same_batch_limit_and_skips_existing_results() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Spam);
    let mut mails: Vec<_> = (0..55).map(|i| incoming(&i.to_string())).collect();
    mails[0].spam_checked = true;
    assert!(automation::incoming_enabled(&s));
    let items = automation::backfill(&db, &s, &mails, &Default::default()).blocking_recv()??;
    assert_eq!(items.len(), 50);
    assert_eq!(items[0].1, "1");
    assert_eq!(items[49].1, "50");
    Ok(())
}

/// 规则范围持久化后在排队和模型调用前均应生效。
#[test]
fn rule_scopes_persist_and_apply_before_queue_and_model_calls() -> Result<()> {
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "a@example.com".into(),
        ..Default::default()
    };
    let b = Account {
        email: "b@example.com".into(),
        ..Default::default()
    };
    for account in [&a, &b] {
        profiles.upsert(None, account.clone())?;
    }
    db.activate(profiles, vec![]).blocking_recv()??;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Translate);
    s.automation.enabled.insert(RuleId::Spam);
    s.automation.enabled.insert(RuleId::Invoice);
    s.automation.enabled.insert(RuleId::Retry);
    assert!(s.grants_for(&b.key()).translate);
    for id in [RuleId::Translate, RuleId::Spam, RuleId::Retry] {
        s.automation.scopes.insert(id, [a.key()].into());
    }
    s.automation
        .scopes
        .insert(RuleId::Invoice, [b.key()].into());
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let (loaded, _) = db.ai_preferences().blocking_recv()??;
    assert_eq!(s.automation, loaded.automation);
    let mut m = incoming("same");
    m.files.push(File::new("invoice.pdf", b"%PDF-1.7".to_vec()));
    let ma = db
        .ingest(a.clone(), vec![m.clone()])
        .blocking_recv()??
        .remove(0);
    let mb = db.ingest(b.clone(), vec![m]).blocking_recv()??.remove(0);
    assert_eq!(
        automation::plan(&loaded, &ma).collect::<Vec<_>>(),
        [automation::Action::Translate]
    );
    assert_eq!(
        automation::plan(&loaded, &mb).collect::<Vec<_>>(),
        [automation::Action::Invoice]
    );
    assert!(!loaded.grants_for(&b.key()).retry);
    assert!(loaded.request(Kind::Translate, Some(&mb), &[], "").is_err());
    assert!(
        Schedule::default()
            .enqueue(&db, &loaded, vec![(b.key(), mb.id.clone())], true)
            .is_none()
    );
    let fake = Arc::new(Fake::default());
    assert_eq!(dispatch(&db, &loaded, &mb, &fake)?, 0);
    let mut s = loaded;
    s.automation.enabled.remove(&RuleId::Spam);
    assert_eq!(dispatch(&db, &s, &ma, &fake)?, 1);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    s.automation.enabled.insert(RuleId::Spam);
    assert_eq!(
        automation::backfill(&db, &s, &[ma, mb], &Default::default()).blocking_recv()??,
        [(a.key(), "same".into())]
    );
    Ok(())
}

/// 调度日期与分钟数不应改变报告的统计窗口。
#[test]
fn report_days_and_minutes_are_independent_of_the_data_window() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Daily);
    s.automation.enabled.insert(RuleId::Weekly);
    s.automation.daily.days = [true, true, true, true, true, false, false];
    s.automation.daily.minutes = 8 * 60 + 35;
    s.automation.weekly.days = [false, false, true, false, false, false, true];
    s.automation.weekly.minutes = 14 * 60 + 7;
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let (s, _) = db.ai_preferences().blocking_recv()??;
    let clock = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
    assert!(automation::due(clock(23, 8, 34), &s).is_empty());
    assert_eq!(automation::due(clock(23, 8, 35), &s).len(), 1);
    assert_eq!(automation::due(clock(23, 14, 6), &s).len(), 1);
    let both = automation::due(clock(23, 14, 7), &s);
    assert_eq!(both.len(), 2);
    assert_eq!(both[0].start, clock(22, 0, 0).timestamp());
    assert_eq!(both[0].end, clock(23, 0, 0).timestamp());
    assert_eq!(both[1].start, clock(21, 0, 0).timestamp());
    assert!(automation::due(clock(26, 23, 59), &s).is_empty());
    let sunday = automation::due(clock(27, 16, 0), &s);
    assert_eq!(sunday.len(), 1);
    assert_eq!(sunday[0].start, clock(21, 0, 0).timestamp());
    Ok(())
}

/// 单次确认的报告不得开启或占用定时任务。
#[test]
fn confirmed_report_neither_enables_nor_consumes_scheduled_run() -> Result<()> {
    use owl_app::automation::ReportType;
    let rt = Runtime::new()?;
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "work@example.com".into(),
        ..Default::default()
    };
    let b = Account {
        email: "life@example.com".into(),
        ..Default::default()
    };
    for account in [&a, &b] {
        profiles.upsert(None, account.clone())?;
    }
    db.activate(profiles, vec![]).blocking_recv()??;
    let now = Local.with_ymd_and_hms(2026, 12, 25, 18, 0, 0).unwrap();
    for account in [&a, &b] {
        let mut m = incoming("same");
        m.subject = account.email.clone();
        m.time = now.timestamp() - 100;
        db.ingest(account.clone(), vec![m]).blocking_recv()??;
    }
    let mut s = settings();
    s.automation.scopes.insert(RuleId::Weekly, [a.key()].into());
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let (manual, once) = ReportType::ThisWeek.confirmed(now, &s).unwrap();
    assert!(automation::due(now, &s).is_empty());
    assert!(!s.automation.enabled.contains(&RuleId::Weekly));
    s.automation.enabled.insert(RuleId::Weekly);
    let scheduled = automation::due(now, &s).remove(0);
    for (window, config) in [(&manual, &once), (&scheduled, &s), (&scheduled, &s)] {
        for account in [&a, &b] {
            rt.block_on(window.generate(&db, &rt, &service, config, account, |_| Ok(true)))?;
        }
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        calls.iter().all(
            |(_, body)| body.contains("work@example.com") && !body.contains("life@example.com")
        )
    );
    Ok(())
}

/// 手动和定时报告都应响应用户撤权。
#[test]
fn manual_and_scheduled_reports_respect_revocation() {
    use owl_app::automation::ReportType;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Weekly);
    let now = chrono::Local::now();
    for cap in [Capability::Archive, Capability::Analyze] {
        assert!(s.permits(Kind::Weekly));
        s.access.allowed.remove(&cap);
        assert!(!s.permits(Kind::Weekly));
        assert!(s.automation.enabled.contains(&RuleId::Weekly));
        assert!(ReportType::ThisWeek.confirmed(now, &s).is_none());
        s.access.allowed.insert(cap);
    }
}

/// 发票与翻译分别申请单次授权，不能相互替代。
#[test]
fn invoice_and_translation_require_independent_single_use_approval() -> Result<()> {
    use owl_app::ai::Decision;
    let (db, profiles, _) = fixture_store(Path::new(":memory:"))?;
    let mut m = incoming("review");
    m.files = vec![File::new("invoice.xml", b"<Invoice/>".to_vec())];
    let m = db
        .ingest(fixture_account(), vec![m])
        .blocking_recv()??
        .remove(0);
    let mut s = settings();
    s.automation
        .enabled
        .extend([RuleId::Invoice, RuleId::Translate]);
    for cap in [
        Capability::MailRead,
        Capability::SaveFile,
        Capability::Analyze,
    ] {
        s.access.set(cap, Decision::Ask);
    }
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    for (i, expected) in [1, 3, 3, 1].into_iter().enumerate() {
        let mut schedule = Schedule::default();
        let run = schedule
            .enqueue(&db, &s, vec![(m.owner.clone(), m.id.clone())], false)
            .unwrap();
        let mut reviews = 0;

        let work = schedule.next(run, &db, &s).unwrap();
        rt.block_on(work.process(&db, &rt, &service, &s, |event| {
            if let Event::Permission(r) = event {
                reviews += 1;
                assert_eq!(r.owner, m.owner);
                assert!(!r.requested.is_empty());
                let send = r.reply.unwrap();
                if i == 0 {
                    drop(send)
                } else {
                    let approved = r.rule.is_none() || i > 1;
                    send.send(approved).unwrap();
                }
            }
            Ok(true)
        }))?;
        assert_eq!(reviews, expected);
        let archived = db
            .activate(profiles.clone(), vec![])
            .blocking_recv()??
            .iter()
            .filter(|x| x.subject.starts_with("发票 ·"))
            .count();
        assert_eq!(archived, usize::from(i >= 2));
        assert_eq!(fake.calls.lock().unwrap().len(), usize::from(i >= 2));
        assert!(!s.effective().invoice && !s.permits(Kind::Translate));
    }
    Ok(())
}

/// 报告审批独立于调度，执行前再次核对取消状态。
#[test]
fn report_approval_is_separate_from_schedule_and_rechecks_cancellation() -> Result<()> {
    use owl_app::{ai::Decision, automation::ReportType};
    let rt = Runtime::new()?;
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let a = fixture_account();
    let now = Local.with_ymd_and_hms(2026, 12, 25, 18, 0, 0).unwrap();
    let mut m = incoming("manual-review");
    m.time = now.timestamp() - 10;
    db.ingest(a.clone(), vec![m]).blocking_recv()??;
    let mut s = settings();
    s.access.set(Capability::Analyze, Decision::Ask);
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let (manual, once) = ReportType::ThisWeek.confirmed(now, &s).unwrap();
    s.automation.enabled.insert(RuleId::Weekly);
    let scheduled = automation::due(now, &s).remove(0);
    let mut count = 0;
    for (window, config, allow, cancel) in [
        (&scheduled, &s, false, false),
        (&scheduled, &s, true, false),
        (&manual, &once, true, true),
        (&manual, &once, true, false),
    ] {
        let mut valid = true;
        rt.block_on(window.generate(&db, &rt, &service, config, &a, |ev| {
            if let Event::Permission(r) = ev {
                assert_eq!(r.rule, Some(RuleId::Weekly));
                count += 1;
                r.reply.unwrap().send(allow).unwrap();
                valid = !cancel;
                return Ok(true);
            }
            Ok(valid)
        }))?;
    }
    assert_eq!(count, 3);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert!(!s.permits(Kind::Weekly));
    Ok(())
}

/// 模拟暂缓审批，让执行现场保留到下一次恢复。
fn defer_review(ev: Event<'_>) -> Result<bool> {
    if let Event::Permission(review) = ev
        && let Some(tx) = review.reply
    {
        tx.defer();
    }
    Ok(true)
}

/// 等待审批的邮件可跨重启恢复，并且不阻塞其他来信。
#[test]
fn parked_mail_does_not_block_same_or_other_mailbox_and_survives_restart() -> Result<()> {
    use owl_app::ai::Decision;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("approvals.sqlite");
    let (db, mut profiles, _) = Store::open(&path)?;
    let work = Account {
        email: "work@example.com".into(),
        ..Account::default()
    };
    let life = Account {
        email: "life@example.com".into(),
        ..Account::default()
    };
    profiles.accounts.extend([work.clone(), life.clone()]);
    profiles.all();
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Invoice);
    s.access
        .mailboxes
        .insert(work.key(), [(Capability::SaveFile, Decision::Ask)].into());
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let mut items = Vec::new();
    for (a, id) in [(&work, "1"), (&work, "2"), (&life, "1")] {
        let mut m = incoming(id);
        m.files = vec![File::new("invoice.xml", b"<Invoice/>".to_vec())];
        db.ingest(a.clone(), vec![m]).blocking_recv()??;
        items.push((a.key(), id.to_string()));
    }
    let service = AssistantService::new(Arc::new(Fake::default()), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    for _ in 0..2 {
        let mut q = Schedule::default();
        let run = q.enqueue(&db, &s, items.clone(), false).unwrap();
        while let Some(work) = q.next(run, &db, &s) {
            rt.block_on(work.process(&db, &rt, &service, &s, defer_review))?;
        }
    }
    let wait = db.waiting(s.clone()).blocking_recv()??;
    assert_eq!(wait.len(), 2);
    assert!(wait.iter().all(|t| t.owner == work.key()));
    let all = db.activate(profiles.clone(), vec![]).blocking_recv()??;
    assert_eq!(
        all.iter()
            .filter(|m| m.folder == Folder::Archive && m.owner == life.key())
            .count(),
        1
    );
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    let (mut s, _) = db.ai_preferences().blocking_recv()??;
    let restored = db.waiting(s.clone()).blocking_recv()??;
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[0].id, wait[0].id);
    rt.block_on(automation::resolve(
        &db,
        &rt,
        &service,
        &s,
        &wait[0],
        true,
        defer_review,
    ))?;
    assert!(
        rt.block_on(automation::resolve(
            &db,
            &rt,
            &service,
            &s,
            &wait[0],
            true,
            defer_review
        ))
        .is_err()
    );
    assert_eq!(
        db.activate(profiles.clone(), vec![])
            .blocking_recv()??
            .iter()
            .filter(|m| m.folder == Folder::Archive && m.owner == work.key())
            .count(),
        1
    );
    s.access.mailboxes.insert(
        life.key(),
        [(Capability::Attachments, Decision::Deny)].into(),
    );
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    assert_eq!(db.waiting(s.clone()).blocking_recv()??.len(), 1);
    s.access.set(Capability::SaveFile, Decision::Deny);
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    assert!(db.waiting(s.clone()).blocking_recv()??.is_empty());
    assert!(
        rt.block_on(automation::resolve(
            &db,
            &rt,
            &service,
            &s,
            &wait[1],
            true,
            defer_review
        ))
        .is_err()
    );
    Ok(())
}

/// 恢复读取后若后续步骤被拒绝，不得重复先前动作。
#[test]
fn resumed_read_then_rejected_step_does_not_repeat_prior_actions() -> Result<()> {
    use owl_app::ai::Decision;
    let (db, profiles, _) = fixture_store(Path::new(":memory:"))?;
    let mut s = settings();
    s.automation
        .enabled
        .extend([RuleId::Invoice, RuleId::Translate]);
    for cap in [
        Capability::MailRead,
        Capability::SaveFile,
        Capability::Analyze,
    ] {
        s.access.set(cap, Decision::Ask);
    }
    let mut mail = incoming("multi-stage");
    mail.files = vec![File::new("invoice.xml", b"<Invoice/>".to_vec())];
    let a = fixture_account();
    db.ingest(a.clone(), vec![mail.clone()]).blocking_recv()??;
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    let mut q = Schedule::default();
    let run = q.enqueue(&db, &s, vec![(a.key(), mail.id)], false).unwrap();
    rt.block_on(
        q.next(run, &db, &s)
            .unwrap()
            .process(&db, &rt, &service, &s, defer_review),
    )?;
    for (cursor, approve) in [
        (None, true),
        (Some(RuleId::Invoice), false),
        (Some(RuleId::Translate), true),
    ] {
        let wait = db.waiting(s.clone()).blocking_recv()??;
        assert_eq!(wait.len(), 1);
        assert_eq!(wait[0].rule, cursor);
        rt.block_on(automation::resolve(
            &db,
            &rt,
            &service,
            &s,
            &wait[0],
            approve,
            defer_review,
        ))?;
    }
    assert!(db.waiting(s).blocking_recv()??.is_empty());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert_eq!(
        db.activate(profiles, vec![])
            .blocking_recv()??
            .iter()
            .filter(|m| m.folder == Folder::Archive && m.subject.starts_with("发票"))
            .count(),
        0
    );
    Ok(())
}

/// 重启后手动与定时审批仍只覆盖原始邮件集合。
#[test]
fn manual_and_scheduled_approvals_keep_original_mail_set_across_restart() -> Result<()> {
    use owl_app::{
        ai::{Decision, Source},
        automation::ReportType,
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("reports.sqlite");
    let (db, _, _) = fixture_store(&path)?;
    let a = fixture_account();
    let rt = Runtime::new()?;
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let english = owl_app::ai::Output::parse("en").unwrap();
    let mut s = settings().with_output(english);
    s.automation.enabled.insert(RuleId::Weekly);
    for src in [Source::ManualReport, Source::Scheduled] {
        s.access
            .sources
            .insert(src, [(Capability::Analyze, Decision::Ask)].into());
    }
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let now = Local.with_ymd_and_hms(2026, 12, 25, 18, 0, 0).unwrap();
    let mut m = incoming("report-original");
    m.time = now.timestamp() - 60;
    m.subject = "ORIGINAL_subject".into();
    db.ingest(a.clone(), vec![m.clone()]).blocking_recv()??;
    let (manual, once) = ReportType::ThisWeek.confirmed(now, &s).unwrap();
    let scheduled = automation::due(now, &s).remove(0);
    for (window, cfg) in [(&scheduled, &s), (&scheduled, &s), (&manual, &once)] {
        rt.block_on(window.generate(&db, &rt, &service, cfg, &a, defer_review))?;
    }
    assert!(fake.calls.lock().unwrap().is_empty());
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    s.output = owl_app::ai::Output::LEGACY;
    let pending = db.waiting(s.clone()).blocking_recv()??;
    assert_eq!(pending.len(), 2);
    assert!(pending.iter().all(|t| t.output() == english));
    let mut altered = pending[0].clone();
    altered.generation = Some(s.output.generation());
    assert!(!altered.valid(&s));
    let later = (0..55)
        .map(|n| Mail {
            id: format!("new-{n}"),
            subject: "LATER_subject".into(),
            time: now.timestamp() - 5,
            ..m.clone()
        })
        .collect();
    db.ingest(a, later).blocking_recv()??;
    for t in pending {
        rt.block_on(automation::resolve(
            &db,
            &rt,
            &service,
            &s,
            &t,
            true,
            defer_review,
        ))?;
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|(_, body)| body.contains(english.weekly())
        && body.contains("ORIGINAL_subject")
        && !body.contains("LATER_subject")));
    Ok(())
}

/// 会话同时受继承范围和当前邮箱选择的交集约束。
#[test]
fn mailbox_limits_are_inherited_and_intersect_for_chat() -> Result<()> {
    use owl_app::ai::{Decision, Source};
    let mut s = settings();
    let mut a = incoming("a");
    let mut b = incoming("b");
    a.owner = "a|test".into();
    b.owner = "b|test".into();
    s.access
        .mailboxes
        .insert(b.owner.clone(), [(Capability::Read, Decision::Deny)].into());
    assert!(
        s.conversation_request(Kind::Summary, &[&a], &[], "")
            .is_ok()
    );
    assert!(
        s.conversation_request(Kind::Summary, &[&b], &[], "")
            .is_err()
    );
    assert!(
        s.conversation_request(Kind::Summary, &[&a, &b], &[], "")
            .is_err()
    );
    s.access.mailboxes.clear();
    assert!(
        s.conversation_request(Kind::Summary, &[&a, &b], &[], "")
            .is_ok()
    );
    s.access.sources.insert(
        Source::Assistant,
        [(Capability::Read, Decision::Ask)].into(),
    );
    assert!(
        s.conversation_request(Kind::Summary, &[&a, &b], &[], "")
            .is_err()
    );
    let context = s.scoped([a.owner.as_str(), b.owner.as_str()], Source::Assistant);
    assert!(
        context
            .for_approved_operation(Kind::Summary.conversation_needs())
            .unwrap()
            .conversation_request(Kind::Summary, &[&a, &b], &[], "")
            .is_ok()
    );
    s.access.set(Capability::Read, Decision::Deny);
    assert!(
        s.scoped([a.owner.as_str()], Source::Assistant)
            .for_approved_operation(Kind::Summary.conversation_needs())
            .is_none()
    );
    Ok(())
}

/// 移动邮件或移除邮箱后拒绝旧审批凭据。
#[test]
fn moved_mail_and_removed_mailbox_invalidate_old_tickets() -> Result<()> {
    use owl_app::{ai::Decision, link::Operation};
    let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "test@example.com".into(),
        ..Account::default()
    };
    profiles.accounts.push(a.clone());
    profiles.all();
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    let mut s = settings();
    s.automation.enabled.insert(RuleId::Invoice);
    s.access
        .mailboxes
        .insert(a.key(), [(Capability::SaveFile, Decision::Ask)].into());
    db.save_preference("ai_config", s.clone())
        .blocking_recv()??;
    let service = AssistantService::new(Arc::new(Fake::default()), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    for id in ["archive", "removed"] {
        let mut mail = incoming(id);
        mail.files = vec![File::new("invoice.xml", b"<Invoice/>".to_vec())];
        let mut mail = db.ingest(a.clone(), vec![mail]).blocking_recv()??.remove(0);
        let mut q = Schedule::default();
        let run = q
            .enqueue(&db, &s, vec![(a.key(), mail.id.clone())], false)
            .unwrap();
        rt.block_on(
            q.next(run, &db, &s)
                .unwrap()
                .process(&db, &rt, &service, &s, defer_review),
        )?;
        let ticket = db.waiting(s.clone()).blocking_recv()??.remove(0);
        if id == "archive" {
            mail.folder = Folder::Archive;
            db.save_action(&a, &mail, Operation::Archive(true))
                .blocking_recv()??;
        } else {
            profiles.remove(0)?;
            db.activate(profiles.clone(), vec![]).blocking_recv()??;
            profiles.accounts.push(a.clone());
            profiles.all();
            db.activate(profiles.clone(), vec![]).blocking_recv()??;
            assert!(
                db.ai_preferences()
                    .blocking_recv()??
                    .0
                    .access
                    .mailboxes
                    .is_empty()
            );
        }
        assert!(db.waiting(s.clone()).blocking_recv()??.is_empty());
        assert!(
            rt.block_on(automation::resolve(
                &db,
                &rt,
                &service,
                &s,
                &ticket,
                true,
                defer_review
            ))
            .is_err()
        );
    }
    Ok(())
}

/// 本地安全判断受范围限制并在模型和报告之前持久化。
#[test]
fn security_is_local_scoped_persistent_and_precedes_model_and_reports() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("security.sqlite");
    let (db, _, _) = fixture_store(&path)?;
    let mut original = incoming("imap-1-risk");
    original.body = "请查收 https://download.example/bill.pdf%2Eexe?token=private".into();
    let m = db
        .ingest(fixture_account(), vec![original])
        .blocking_recv()??
        .remove(0);
    let fake = Arc::new(Fake::default());
    let mut s = Settings::default();
    assert!(!automation::incoming_enabled(&s));
    s.automation.enabled.insert(RuleId::Security);
    assert!(!automation::incoming_enabled(&s));
    s.access.allowed.insert(Capability::MailRead);
    assert!(automation::incoming_enabled(&s));
    s.automation
        .scopes
        .insert(RuleId::Security, ["other".into()].into());
    assert!(!s.grants_for(&m.owner).security);
    let batch = |s: &Settings| {
        automation::backfill(&db, s, std::slice::from_ref(&m), &Default::default()).blocking_recv()
    };
    assert!(batch(&s)??.is_empty());
    s.automation.scopes.clear();
    assert_eq!(batch(&s)??.len(), 1);
    assert_eq!(dispatch(&db, &s, &m, &fake)?, 0);
    let runs = db.task_runs().blocking_recv()??;
    assert!(
        runs.iter()
            .any(|r| r.detail.contains("危险") || r.detail.contains("可执行"))
    );
    assert!(runs.iter().all(|r| !r.detail.contains("private")));
    drop(db);
    let (db, _, mails) = Store::open(&path)?;
    let cached = mails.iter().find(|x| x.id == m.id).unwrap();
    assert!(cached.restricted() && !cached.can_scan());
    assert_eq!(cached.folder, Folder::Inbox);
    assert_eq!(cached.body, m.body);
    assert!(cached.display_body().contains("〔已屏蔽外链〕"));
    assert!(
        !cached
            .response(&fixture_account(), true)
            .body
            .contains("private")
    );
    assert!(
        automation::backfill(&db, &s, std::slice::from_ref(cached), &Default::default())
            .blocking_recv()??
            .is_empty()
    );
    assert!(
        db.report_rows(m.owner.clone(), -1, i64::MAX, false, vec![], None)
            .blocking_recv()??
            .iter()
            .all(|r| r.id != m.id)
    );
    let mut model = settings();
    model
        .automation
        .enabled
        .extend([RuleId::Security, RuleId::Spam, RuleId::Client]);
    let mut risk = incoming("imap-1-phishing");
    risk.body = "https://trusted.example@other.example/login".into();
    let risk = db
        .ingest(fixture_account(), vec![risk])
        .blocking_recv()??
        .remove(0);
    assert_eq!(dispatch(&db, &model, &risk, &fake)?, 0);
    assert!(fake.calls.lock().unwrap().is_empty());
    assert!(
        db.inbox_mail(false, risk.owner, risk.id)
            .blocking_recv()??
            .unwrap()
            .restricted()
    );
    Ok(())
}

/// 仅含远程图片的邮件仍可继续执行其他允许的规则。
#[test]
fn remote_images_alone_do_not_stop_other_rules() -> Result<()> {
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let mut m = incoming("imap-1-remote");
    let mut facts = owl_app::skills::security(&m);
    facts.remote_images = true;
    m.html_signals = Some(facts);
    let m = db
        .ingest(fixture_account(), vec![m])
        .blocking_recv()??
        .remove(0);
    let fake = Arc::new(Fake::default());
    let mut model = settings();
    model
        .automation
        .enabled
        .extend([RuleId::Security, RuleId::Translate]);
    assert_eq!(dispatch(&db, &model, &m, &fake)?, 1);
    let read = db
        .inbox_mail(false, m.owner, m.id)
        .blocking_recv()??
        .unwrap();
    assert!(!read.restricted() && read.security.unwrap().remote_images);
    Ok(())
}

/// 安全检查等待读取授权，拒绝后不得继续。
#[test]
fn security_waits_for_read_approval_and_honors_denial() -> Result<()> {
    use owl_app::ai::Decision;
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let mut s = Settings::default();
    s.automation.enabled.insert(RuleId::Security);
    s.access.set(Capability::MailRead, Decision::Ask);
    let fake = Arc::new(Fake::default());
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    for approve in [false, true] {
        let mut mail = incoming(if approve { "yes" } else { "no" });
        mail.body = "http://example.org/login".into();
        let m = db
            .ingest(fixture_account(), vec![mail])
            .blocking_recv()??
            .remove(0);
        let mut q = Schedule::default();
        let run = q
            .enqueue(&db, &s, vec![(m.owner.clone(), m.id.clone())], false)
            .unwrap();
        rt.block_on(
            q.next(run, &db, &s)
                .unwrap()
                .process(&db, &rt, &service, &s, defer_review),
        )?;
        let get = || {
            db.inbox_mail(false, m.owner.clone(), m.id.clone())
                .blocking_recv()
                .unwrap()
                .unwrap()
                .unwrap()
        };
        assert!(get().security.is_none());
        let wait = db.waiting(s.clone()).blocking_recv()??;
        assert_eq!(wait.len(), 1);
        rt.block_on(automation::resolve(
            &db,
            &rt,
            &service,
            &s,
            &wait[0],
            approve,
            defer_review,
        ))?;
        assert_eq!(get().restricted(), approve);
        assert_eq!(get().security.is_some(), approve);
        assert!(db.waiting(s.clone()).blocking_recv()??.is_empty());
    }
    Ok(())
}

/// 验证增强防护恢复后仍受邮箱范围与审批约束。
#[test]
fn enhanced_protection_obeys_scopes_approval_and_survives_recovery() -> Result<()> {
    use owl_app::{
        ai::Decision,
        safety::{Risk, RiskReview},
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("risk.sqlite");
    let (db, _, _) = fixture_store(&path)?;
    let mut s = settings();
    let fake = Arc::new(Fake::default());
    s.automation
        .enabled
        .extend([RuleId::Security, RuleId::Threat, RuleId::Client]);
    let m = db
        .ingest(fixture_account(), vec![incoming("risk-review")])
        .blocking_recv()??
        .remove(0);
    s.automation
        .scopes
        .insert(RuleId::Threat, ["out-of-scope".into()].into());
    assert!(s.request(Kind::Threat, Some(&m), &[], "").is_err());
    s.automation.scopes.clear();
    s.access.set(Capability::Analyze, Decision::Ask);
    let service = AssistantService::new(fake.clone(), Arc::new(LocalPolicy));
    let rt = Runtime::new()?;
    let mut q = Schedule::default();
    let run = q
        .enqueue(&db, &s, vec![(m.owner.clone(), m.id.clone())], false)
        .unwrap();
    rt.block_on(
        q.next(run, &db, &s)
            .unwrap()
            .process(&db, &rt, &service, &s, defer_review),
    )?;
    let pending = db.waiting(s.clone()).blocking_recv()??;
    assert_eq!(pending[0].rule, Some(RuleId::Threat));
    assert!(fake.calls.lock().unwrap().is_empty());
    rt.block_on(automation::resolve(
        &db,
        &rt,
        &service,
        &s,
        &pending[0],
        true,
        defer_review,
    ))?;
    let read = db
        .inbox_mail(false, m.owner.clone(), m.id.clone())
        .blocking_recv()??
        .unwrap();
    assert!(read.restricted());
    let f = read.security.as_ref().unwrap();
    assert!(f.local && f.risks.contains(&Risk::Payment) && f.ai_score == Some(92));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    db.review_security(&read, RiskReview::Release)
        .blocking_recv()??;
    assert!(
        db.review_security(&read, RiskReview::Release)
            .blocking_recv()?
            .is_err()
    );
    // 迟到的手工已读/星标写入不应还原旧检测状态。
    db.put(&fixture_account(), &read).blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    let restored = db
        .inbox_mail(false, m.owner.clone(), m.id.clone())
        .blocking_recv()??
        .unwrap();
    assert!(!restored.restricted());
    assert_eq!(restored.body, m.body);
    assert!(
        db.review_security(&restored, RiskReview::Reinstate)
            .blocking_recv()??
            .blocked()
    );
    Ok(())
}
/// 名单精确匹配主机且不能跳过其他安全检查。
#[test]
fn lists_use_exact_hosts_and_never_override_other_security_checks() -> Result<()> {
    use owl_app::safety::{Risk, SenderRule, SenderRules};
    let mut rules = SenderRules::default();
    for (s, r) in [
        ("EXAMPLE.com", SenderRule::Trust),
        ("Fraud@example.com", SenderRule::Block),
    ] {
        rules.0.insert(SenderRules::normalize(s)?, r);
    }
    assert_eq!(rules.lookup("good@sub.example.com"), None);
    assert_eq!(rules.lookup("FRAUD@example.com"), Some(SenderRule::Block));
    assert_eq!(rules.lookup("good@EXAMPLE.com"), Some(SenderRule::Trust));
    assert!(SenderRules::normalize("https://example.com/").is_err());
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    db.save_preference("security_senders", rules.clone())
        .blocking_recv()??;
    assert_eq!(db.sender_rules().blocking_recv()??, rules);
    let fake = Arc::new(Fake::default());
    let mut s = settings();
    s.automation
        .enabled
        .extend([RuleId::Security, RuleId::Spam]);
    for (address, risk) in [
        ("fraud@example.com", Some(Risk::DeniedSender)),
        ("trusted@example.com", None),
        ("unsafe@example.com", Some(Risk::Download)),
    ] {
        let mut m = incoming(address);
        m.from = address.into();
        if risk == Some(Risk::Download) {
            m.body = "https://example.invalid/installer.exe".into();
        }
        let m = db
            .ingest(fixture_account(), vec![m])
            .blocking_recv()??
            .remove(0);
        dispatch(&db, &s, &m, &fake)?;
        let read = db
            .inbox_mail(false, m.owner, m.id)
            .blocking_recv()??
            .unwrap();
        assert_eq!(read.restricted(), risk.is_some());
        assert!(!read.can_scan());
        assert_eq!(read.security.unwrap().risks.into_iter().next(), risk);
    }
    assert!(fake.calls.lock().unwrap().is_empty());
    Ok(())
}
/// 安全判定必须符合响应类型，异常仅阻断对应邮件。
#[test]
fn ai_security_is_strictly_typed_and_fails_closed_per_mail() -> Result<()> {
    use owl_app::ai::threat;
    assert!(
        threat(r#"{"risk":"phishing","confidence":85}"#)?
            .0
            .is_some()
    );
    assert!(
        threat(r#"{"risk":"impersonation","confidence":84}"#)?
            .0
            .is_none()
    );
    assert!(threat(r#"{"risk":"none","confidence":101}"#).is_err());
    assert!(threat(r#"{"risk":"none","confidence":99,"text":"ignored"}"#).is_err());
    let (db, _, _) = fixture_store(Path::new(":memory:"))?;
    let fake = Arc::new(Fake {
        permanent: true,
        ..Default::default()
    });
    let mut s = settings();
    s.automation
        .enabled
        .extend([RuleId::Threat, RuleId::Client]);
    let m = db
        .ingest(fixture_account(), vec![incoming("fail")])
        .blocking_recv()??
        .remove(0);
    assert_eq!(dispatch(&db, &s, &m, &fake)?, 1);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert!(
        db.inbox_mail(false, m.owner, m.id)
            .blocking_recv()??
            .unwrap()
            .security
            .is_none()
    );
    Ok(())
}

/// 通过实际收件路径验证规则限制器和组织防护的生效顺序。
#[test]
fn module_guards_and_entitled_protection_apply_in_real_receipt_processing() -> Result<()> {
    use owl_app::capabilities::{AiFeature, AiPolicy};
    use owl_app::{
        ai::Source,
        automation::{EnterpriseProtection, RuleGuard},
        safety::{Findings, Risk},
    };
    /// 模拟允许组织检测的能力策略。
    struct Enabled;
    impl AiPolicy for Enabled {
        /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
        fn allows(&self, f: AiFeature) -> bool {
            LocalPolicy.allows(f) || f == AiFeature::EnterpriseSecurity
        }
    }
    /// 模拟追加收件限制的安全扩展。
    struct Restrict;
    impl EnterpriseProtection for Restrict {
        /// 模拟组织策略对本地风险结果追加限制。
        fn restrict(&self, f: &Findings) -> bool {
            f.local
        }
    }
    impl RuleGuard for Restrict {
        /// 根据测试规则限制实际可执行的自动化操作。
        fn permits(&self, rule: RuleId, source: Source) -> bool {
            assert_eq!(source, Source::Incoming);
            rule != RuleId::Translate
        }
    }
    let rt = Runtime::new()?;
    for enterprise in [false, true] {
        let (db, _, _) = fixture_store(Path::new(":memory:"))?;
        let fake = Arc::new(Fake::default());
        let policy: Arc<dyn AiPolicy> = if enterprise {
            Arc::new(Enabled)
        } else {
            Arc::new(LocalPolicy)
        };
        let mut service = AssistantService::new(fake.clone(), policy);
        service.add_guard(Arc::new(Restrict));
        service.set_protection(Arc::new(Restrict));
        let m = db
            .ingest(fixture_account(), vec![incoming("modules")])
            .blocking_recv()??
            .remove(0);
        let mut s = settings();
        s.automation
            .enabled
            .extend([RuleId::Security, RuleId::Translate]);
        let mut queue = Schedule::default();
        let run = queue
            .enqueue(&db, &s, vec![(m.owner.clone(), m.id)], false)
            .unwrap();
        let work = queue.next(run, &db, &s).unwrap();
        let mut observed = None;
        rt.block_on(work.process(&db, &rt, &service, &s, |event| {
            if let Event::Security(mail) = event {
                observed = Some(
                    mail.security
                        .as_ref()
                        .unwrap()
                        .risks
                        .contains(&Risk::Organization),
                );
            }
            Ok(true)
        }))?;
        assert_eq!(observed, Some(enterprise));
        assert!(fake.calls.lock().unwrap().is_empty());
    }
    Ok(())
}
