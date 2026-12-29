//! 检查重启、清理与授权变更后的计量和任务状态。
//! @author Andersen
use super::Store;
use anyhow::{Result, anyhow};
use owl_ai::*;
use owl_core::model::{Account, Folder, Mail, Profiles};
use std::path::Path;
/// 同一服务商下的密钥共享授权但各自统计用量。
#[test]
fn same_provider_keys_share_permissions_but_keep_separate_usage() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let (mut cfg, mut stats) = db.ai_preferences().blocking_recv()??;
    assert!(cfg.keys.is_empty() && !cfg.permits(Kind::Chat));
    for (i, expected) in [
        "https://api.openai.com/v1/chat/completions",
        "https://api.deepseek.com/chat/completions",
        "https://ark.cn-beijing.volces.com/api/v3/chat/completions",
        "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(Config::preset(i).url()?.as_str(), *expected);
    }
    let mut work = Config::preset(1);
    work.name = "工作".into();
    work.secret = Some("keychain-index".into());
    cfg.access
        .allowed
        .extend([Capability::MailRead, Capability::Read]);
    cfg.upsert(work.clone())?;
    cfg.activate_verified(&work.id, Ok("OK".into()))?;
    let pending = cfg.request(Kind::Chat, None, &[], "测试")?;
    let mut life = Config::preset(1);
    life.name = "个人".into();
    life.secret = Some("other-index".into());
    cfg.upsert(life.clone())?;
    assert!(
        cfg.activate_verified(&life.id, Err(anyhow!("HTTP 401")))
            .is_err()
    );
    assert!(cfg.selected(&work));
    cfg.activate_verified(&life.id, Ok("OK".into()))?;
    assert!(!cfg.selected(&work) && cfg.selected(&life));
    assert!(cfg.permits(Kind::Summary));
    let mut previous = pending.log();
    previous.input = Some(17);
    previous.output = Some(22);
    stats.add(previous);
    db.save_preference("ai_config", cfg).blocking_recv()??;
    for i in 0..105 {
        let mut log = life.test_request()?.log();
        log.time = i;
        log.input = Some(3);
        log.output = Some(4);
        stats.add(log);
    }
    db.save_preference("ai_stats", stats).blocking_recv()??;
    let (loaded, usage) = db.ai_preferences().blocking_recv()??;
    let mut loaded = loaded;
    assert_eq!(loaded.keys.len(), 2);
    assert_eq!(loaded.current().unwrap().name, "个人");
    assert!(loaded.permits(Kind::Summary));
    assert_eq!(loaded.keys[0].secret.as_deref(), Some("keychain-index"));
    loaded.remove(0);
    assert_eq!(
        loaded.current().unwrap().secret.as_deref(),
        Some("other-index")
    );
    loaded.remove(0);
    assert!(loaded.current().is_none());
    assert!(!loaded.permits(Kind::Summary));
    assert_eq!(usage.keys.len(), 2);
    assert_eq!(usage.keys[&work.id].totals.tokens(), 39);
    assert_eq!(usage.keys[&life.id].totals.input, 315);
    assert_eq!(usage.keys[&life.id].totals.output, 420);
    assert_eq!(usage.tokens(), 774);
    assert_eq!(usage.logs.len(), 100);
    assert_eq!(usage.logs[0].time, 104);
    Ok(())
}

/// 垃圾判定只影响目标邮件且不能撤销用户还原或归档。
#[test]
fn spam_updates_one_mail_and_never_undoes_restore_or_archive() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let a = Account {
        email: "a@example.com".into(),
        ..Default::default()
    };
    let b = Account {
        email: "b@example.com".into(),
        ..Default::default()
    };
    let mut profiles = Profiles::from_legacy(a.clone());
    profiles.upsert(None, b.clone())?;
    let mut mail = Mail {
        id: "imap-1-1".into(),
        unread: true,
        starred: true,
        ..Default::default()
    };
    for owner in [&a, &b] {
        db.ingest(owner.clone(), vec![mail.clone()])
            .blocking_recv()??;
    }
    assert!(
        db.spam_result(a.key(), mail.id.clone(), true)
            .blocking_recv()??
    );
    let rows = db.activate(profiles.clone(), vec![]).blocking_recv()??;
    let mut classified = rows.iter().find(|m| m.owner == a.key()).unwrap().clone();
    assert!(classified.ai_spam && classified.starred && classified.unread);
    assert!(Folder::Spam.matches(&classified));
    assert!(!Folder::Unread.matches(&classified) && !Folder::Starred.matches(&classified));
    assert!(
        db.inbox_mail(true, b.key(), mail.id.clone())
            .blocking_recv()??
            .is_some()
    );
    classified.trash_or_restore();
    classified.trash_or_restore();
    assert!(Folder::Spam.matches(&classified));
    classified.toggle_spam();
    db.put(&a, &classified).blocking_recv()??;
    assert!(
        !db.spam_result(a.key(), mail.id.clone(), true)
            .blocking_recv()??
    );
    assert!(
        db.inbox_mail(true, a.key(), mail.id.clone())
            .blocking_recv()??
            .is_none()
    );
    mail.folder = Folder::Archive;
    db.put(&b, &mail).blocking_recv()??;
    assert!(
        !db.spam_result(b.key(), mail.id.clone(), true)
            .blocking_recv()??
    );
    let rows = db.activate(profiles, vec![]).blocking_recv()??;
    assert_eq!(rows.iter().filter(|m| m.folder == Folder::Inbox).count(), 1);
    assert_eq!(
        rows.iter().filter(|m| m.folder == Folder::Archive).count(),
        1
    );
    Ok(())
}

/// 清理与重启后仍须计入预算预留。
#[test]
fn meter_reservations_survive_cleanup_and_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("meter.sqlite");
    let rt = tokio::runtime::Builder::new_current_thread().build()?;
    let (db, _, _) = Store::open(&path)?;
    let mut settings = Settings::default();
    settings.access.controls.budget = Budget {
        limits: [1, 0, 0, 0],
        overflow: Overflow::All,
        ..Default::default()
    };
    db.save_preference("ai_config", settings)
        .blocking_recv()??;
    let log = Config::preset(0).test_request()?.log();
    let first = db.record(&log, None);
    let second = db.record(&log, None);
    rt.block_on(first)?;
    assert!(rt.block_on(second).unwrap_err().is::<BudgetExceeded>());
    rt.block_on(db.record(&log, Some(42)))?;
    let mut stats = Stats::default();
    stats.add(log.clone());
    db.save_preference("ai_stats", stats).blocking_recv()??;
    db.save_preference(
        "permission_history",
        vec![AuditEntry {
            code: None,
            time: 1,
            action: "test".into(),
            result: "ok".into(),
        }],
    )
    .blocking_recv()??;
    db.run(|db|{for state in ["done","waiting","uncertain","running"]{db.execute("INSERT INTO task_runs(id,account,source,kind,label,state,detail) VALUES(?1,'a','b','mail','任务',?1,'测试')",[state])?;}Ok(())}).blocking_recv()??;
    assert!(db.log_bytes().blocking_recv()?? > 0);
    db.clear_history().blocking_recv()??;
    let runs = db.task_runs().blocking_recv()??;
    assert_eq!(runs.len(), 3);
    assert!(
        runs.iter()
            .all(|r| r.state != "done" && !r.events.is_empty())
    );
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    let (_, stats) = db.ai_preferences().blocking_recv()??;
    assert!(stats.logs.is_empty() && stats.keys[&log.key_id].totals.calls == 1);
    assert!(db.permission_history().blocking_recv()??.is_empty());
    assert!(rt.block_on(db.record(&log, None)).is_err());
    assert_eq!(
        db.ledger().blocking_recv()??.totals(None, &day(log.time)),
        [1, 1, 42, 42]
    );
    Ok(())
}
/// 隐去策略内容并按邮箱判断策略是否失效。
#[test]
fn policy_revision_is_redacted_and_invalidated_per_owner() {
    let mut s = Settings {
        customers: "secret@example.org".into(),
        ..Default::default()
    };
    let t = super::approvals::Ticket::mail(
        &super::jobs::JobRef {
            owner: "a".into(),
            id: "1".into(),
            spam_only: false,
        },
        &s,
    );
    assert!(
        !serde_json::to_string(&t)
            .unwrap()
            .contains("secret@example.org")
    );
    s.access
        .controls
        .owners
        .entry("b".into())
        .or_default()
        .local = true;
    s.access.controls.days = 30;
    assert!(t.valid(&s));
    s.access
        .controls
        .owners
        .entry("a".into())
        .or_default()
        .local = true;
    assert!(!t.valid(&s));
}

/// 后续模型交互仍需核对审批后的存储范围。
#[test]
fn second_exchange_rechecks_the_saved_scope_after_approval() -> Result<()> {
    let (db, _, mails) = crate::fixture_store(Path::new(":memory:"))?;
    let rt = tokio::runtime::Builder::new_current_thread().build()?;
    let mail = &mails[0];
    let key = Config::preset(0);
    let mut settings = Settings {
        active: Some(key.id.clone()),
        keys: vec![key],
        ..Default::default()
    };
    settings.access.set(Capability::Read, Decision::Ask);
    settings.access.set(Capability::MailRead, Decision::Allow);
    settings.access.on_demand = true;
    db.save_preference("ai_config", settings.clone())
        .blocking_recv()??;
    let granted = settings
        .scoped([mail.owner.as_str()], Source::Assistant)
        .for_approved_operation(Kind::Chat.conversation_needs())
        .unwrap();
    let log = granted.request(Kind::Chat, Some(mail), &[], "总结")?.log();
    rt.block_on(db.record(&log, None))?;
    settings
        .access
        .controls
        .owners
        .entry(mail.owner.clone())
        .or_default()
        .hidden
        .insert(Field::Subject);
    db.save_preference("ai_config", settings)
        .blocking_recv()??;
    assert!(rt.block_on(db.record(&log, None)).is_err());
    assert_eq!(
        db.ledger().blocking_recv()??.totals(None, &day(log.time))[0],
        1
    );
    Ok(())
}
/// 保留策略只清理已经到期的记录。
#[test]
fn retention_removes_only_old_entries() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let mut stats = Stats::default();
    let mut log = Config::preset(0).test_request()?.log();
    stats.add(log.clone());
    log.time = 1;
    stats.add(log);
    db.save_preference("ai_stats", stats).blocking_recv()??;
    let mut s = Settings::default();
    s.access.controls.days = 7;
    db.save_preference("ai_config", s).blocking_recv()??;
    let (_, stats) = db.ai_preferences().blocking_recv()??;
    assert_eq!(stats.logs.len(), 1);
    assert!(stats.logs[0].time > 1);
    assert_eq!(stats.keys.values().next().unwrap().totals.calls, 2);
    Ok(())
}
