//! 核验文件迁移、回滚与分类清理的边界。
//! @author Andersen
use super::*;
use crate::diagnostics::Event;
use owl_core::model::{Account, File as Attachment};
use tempfile::tempdir;

/// 核对当前分类统计与文件大小。
fn verify_usage(u: &Usage) -> Result<()> {
    let mut disk = 0;
    for (home, files) in [(&u.home, DB_FILES), (&u.log_home, migration::LOG_FILES)] {
        for file in files {
            if home.join(file).is_file() {
                disk += fs::metadata(home.join(file))?.len();
            }
        }
    }
    assert_eq!(disk, u.disk);
    assert_eq!(
        u.disk,
        u.message_bytes
            + u.image_bytes
            + u.attachment_bytes
            + u.analysis_bytes
            + u.report_bytes
            + u.chat_bytes
            + u.call_bytes
            + u.task_bytes
            + u.content_bytes
            + u.work_bytes
            + u.runtime_bytes
            + u.system_bytes
    );
    Ok(())
}

/// 分类清理相互隔离且统计与实际占用一致。
#[test]
fn totals_match_real_files_and_manual_clear_does_not_cross_categories() -> Result<()> {
    let tmp = tempdir()?;
    let (db, _, _) = Store::open_managed(tmp.path())?;
    let empty = db.usage().blocking_recv()??;
    verify_usage(&empty)?;
    assert_eq!(empty.disk, empty.runtime_bytes + empty.system_bytes);
    assert!(empty.runtime_bytes > 0 && empty.system_bytes > 0);
    db.note(Event::Started);
    db.run(|db|{
        db.execute_batch(r#"INSERT INTO ai_chats VALUES('chat','{}');
        INSERT INTO ai_turns VALUES('chat',0,'{"ask":"hello"}');
        INSERT INTO todos VALUES('todo','{}');
        INSERT INTO preferences VALUES('ai_stats','{"keys":{"test":123},"logs":[{"time":10}]}');
        INSERT INTO preferences VALUES('permission_history','[1]');
        INSERT INTO task_runs(id,account,source,kind,label,state,detail) VALUES('old','','','mail','','done',''),('pending','','','mail','','waiting','');
        INSERT INTO content_events(at,kind,action) VALUES(1,'image','preview');
        INSERT INTO content_rules(payload) VALUES('{}');
        INSERT INTO files VALUES('removed',zeroblob(200));"#)?;
        Ok(())
    }).blocking_recv()??;
    let mut m = Mail::default();
    m.files.push(Attachment::new("keep", vec![7; 100]));
    db.put(&Account::default(), &m).blocking_recv()??;
    let s = db.usage().blocking_recv()??;
    verify_usage(&s)?;
    assert_eq!(
        (s.finished, s.events, s.calls, s.chats, s.orphans),
        (1, 1, 1, 1, 1)
    );
    assert!(
        s.task_bytes > 0
            && s.chat_bytes > 0
            && s.call_bytes > 0
            && s.content_bytes > 0
            && s.work_bytes > 0
    );
    assert_eq!((s.orphan_bytes, s.attachment_bytes), (200, 300));
    db.note(Event::Manual);
    db.clear_category(Category::Runtime(s.runtime_id))
        .blocking_recv()??;
    assert_eq!(
        db.runtime_logs(None).blocking_recv()??.rows[0].event,
        Event::Manual
    );
    db.clear_category(Category::Orphans).blocking_recv()??;
    let s = db.usage().blocking_recv()??;
    assert_eq!(
        (s.orphans, s.attachment_bytes, s.chats, s.calls),
        (0, 100, 1, 1)
    );
    db.clear_category(Category::Chats).blocking_recv()??;
    assert_eq!(db.usage().blocking_recv()??.calls, 1);
    db.clear_category(Category::Calls).blocking_recv()??;
    db.clear_category(Category::Tasks).blocking_recv()??;
    db.clear_category(Category::Content(s.event_id))
        .blocking_recv()??;
    db.run(|db|{
        let row=db.query_row("SELECT (SELECT count(*) FROM task_events),(SELECT count(*) FROM task_runs WHERE id='pending'),
            (SELECT count(*) FROM content_rules),(SELECT count(*) FROM todos),
            (SELECT json_extract(value,'$.keys.test') FROM preferences WHERE key='ai_stats'),
            (SELECT value FROM preferences WHERE key='permission_history')",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,i64>(4)?,r.get::<_,String>(5)?)))?;
        assert_eq!(row,(1,1,1,1,123,"[1]".to_string()));
        Ok(())
    }).blocking_recv()??;
    let s = db.usage().blocking_recv()??;
    verify_usage(&s)?;
    assert_eq!(
        (s.finished, s.events, s.calls, s.chats, s.runtime_count),
        (0, 0, 0, 0, 1)
    );
    assert_eq!((s.messages, s.attachments), (1, 1));
    Ok(())
}

/// 自动维护需显式启用且跨重启保持限制。
#[test]
fn automatic_policy_is_opt_in_bounded_and_survives_restart() -> Result<()> {
    let tmp = tempdir()?;
    let (db, _, _) = Store::open_managed(tmp.path())?;
    let a = Account::default();
    let mut m = Mail::draft(&a);
    m.files.push(Attachment::new("keep", vec![1; 10]));
    db.put(&a, &m).blocking_recv()??;
    db.with_journal(|db,_,journal|{
        db.execute_batch("INSERT INTO files VALUES('orphan',zeroblob(21000));
        INSERT INTO task_runs(id,account,source,kind,label,state,detail,updated) VALUES
        ('old','','','mail','','done','',1),('waiting','','','mail','','waiting','',1),('new','','','mail','','done','',unixepoch()),('retry','','','mail','','failed','',1);
        INSERT INTO skill_queue(account,mail_id,spam_only,scope) VALUES('x','id',0,'{}');
        UPDATE skill_queue SET run='retry';
        INSERT INTO content_events(at,kind,action) VALUES(1,'image','preview'),(unixepoch(),'image','preview');")?;
        journal.connection()?.execute_batch("INSERT INTO events(at,code,reason,version,system) VALUES(1,'APP-001','','','');
        WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<500)
        INSERT INTO events(at,code,reason,version,system) SELECT unixepoch(),'APP-001',hex(zeroblob(100)),'','' FROM n;")?;
        Ok(())
    }).blocking_recv()??;
    assert!(!db.maintain_storage(true).blocking_recv()??);
    assert_eq!(db.usage().blocking_recv()??.orphans, 1);
    let policy = Policy {
        enabled: true,
        log_days: 7,
        log_kib: 64,
        task_days: 7,
        content_days: 30,
        orphans: true,
        ..Policy::default()
    };
    assert!(
        db.set_maintenance(Policy {
            log_days: 0,
            ..policy
        })
        .blocking_recv()?
        .is_err()
    );
    db.set_maintenance(policy).blocking_recv()??;
    assert!(db.maintain_storage(false).blocking_recv()??);
    let s = db.usage().blocking_recv()??;
    assert!(s.runtime_count > 0 && s.runtime_count < 500 && s.runtime_bytes <= 65536);
    assert_eq!(
        (
            s.events,
            s.finished,
            s.orphans,
            s.messages,
            s.attachment_bytes
        ),
        (1, 1, 0, 1, 10)
    );
    db.run(|db| {
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM task_runs WHERE id IN ('waiting','new','retry')",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            3
        );
        Ok(())
    })
    .blocking_recv()??;
    drop(db);
    let (db, _, _) = super::tests::reopen(tmp.path())?;
    assert_eq!(db.usage().blocking_recv()??.policy, policy);
    assert!(!db.maintain_storage(false).blocking_recv()??);
    assert!(db.maintain_storage(true).blocking_recv()??);
    Ok(())
}

/// 旧分离日志迁移拒绝冲突且支持恢复默认目录。
#[test]
fn legacy_split_log_migration_rejects_conflicts_and_restores_default() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("home");
    let custom = tmp.path().join("custom");
    fs::create_dir(&root)?;
    fs::create_dir(&custom)?;
    let (tmp_db, _, _) = Store::open(&custom.join(DB))?;
    tmp_db.flush()?;
    drop(tmp_db);
    fs::write(root.join(CONFIG), serde_json::to_vec(&custom)?)?;
    let (db, p, _) = Store::open_managed(&root)?;
    db.note(Event::Manual);
    let s = db.usage().blocking_recv()??;
    assert_ne!(s.log_home, s.home);
    verify_usage(&s)?;
    fs::write(custom.join("runtime.sqlite-wal"), b"other")?;
    assert!(
        db.relocate(custom.clone(), p.clone())
            .blocking_recv()?
            .is_err()
    );
    assert_eq!(fs::read(custom.join("runtime.sqlite-wal"))?, b"other");
    fs::remove_file(custom.join("runtime.sqlite-wal"))?;
    db.relocate(custom.clone(), p).blocking_recv()??;
    db.note(Event::Started);
    db.flush()?;
    assert!(!root.join("runtime.sqlite").exists());
    assert!(custom.join("runtime.sqlite").is_file());
    drop(db);
    let (db, p, _) = super::tests::reopen(&root)?;
    assert_eq!(db.runtime_logs(None).blocking_recv()??.rows.len(), 2);
    assert_eq!(
        db.usage().blocking_recv()??.log_home,
        custom.canonicalize()?
    );
    db.relocate(root.clone(), p).blocking_recv()??;
    assert!(!custom.join("runtime.sqlite").exists());
    assert!(root.join("runtime.sqlite").is_file());
    let s = db.usage().blocking_recv()??;
    verify_usage(&s)?;
    assert_eq!(s.runtime_count, 2);
    Ok(())
}

/// 指针写入失败回滚两份快照并保持旧日志可用。
#[test]
fn pointer_failure_rolls_back_both_snapshots_and_keeps_active_log() -> Result<()> {
    let tmp = tempdir()?;
    let target = tempdir()?;
    let (db, p, _) = Store::open_managed(tmp.path())?;
    db.note(Event::Started);
    fs::create_dir(tmp.path().join(CONFIG))?;
    assert!(
        db.relocate(target.path().into(), p)
            .blocking_recv()?
            .is_err()
    );
    db.note(Event::Manual);
    assert_eq!(db.runtime_logs(None).blocking_recv()??.rows.len(), 2);
    assert!(tmp.path().join("runtime.sqlite").is_file());
    for f in DB_FILES.into_iter().chain(migration::LOG_FILES) {
        assert!(!target.path().join(f).exists());
    }
    Ok(())
}
/// 未完成进度可重开并由新结果原子替换。
#[test]
fn pending_progress_survives_reopen_and_is_replaced_atomically() -> Result<()> {
    use crate::{
        chats,
        results::{Artifact, Kind},
    };
    let tmp = tempfile::tempdir()?;
    let a = Account {
        email: "test@example.invalid".into(),
        ..Default::default()
    };
    let mail = Mail {
        owner: a.key(),
        id: "source".into(),
        folder: owl_core::model::Folder::Inbox,
        body: "A\nB".into(),
        ..Default::default()
    };
    let key = Some(chats::mail_ref(&mail));
    let config = owl_ai::Config::preset(0);
    let mut item = Artifact::new(
        Kind::Translation,
        &mail,
        String::new(),
        owl_ai::Source::Assistant,
        &config,
    );
    item.progress = Some(serde_json::from_value(
        serde_json::json!({"target":"en","total":2,"revision":vec![1;32],"values":["foo"]}),
    )?);
    {
        let (db, _, _) = Store::open_managed(tmp.path())?;
        db.put(&a, &mail).blocking_recv()??;
        db.save_mail_result(item.clone()).blocking_recv()??;
        assert!(db.results(key.clone()).blocking_recv()??.is_empty());
    }
    let (db, _, _) = super::tests::reopen(tmp.path())?;
    let pending = db.reader_results(key.clone()).blocking_recv()??;
    assert_eq!(pending[0].progress.as_ref().unwrap().counts(), (1, 2));
    assert_eq!(db.usage().blocking_recv()??.analyses, 1);
    item.progress = None;
    item.set_translation(
        owl_ai::TranslationPlan::new(&mail.body, owl_ai::Language::English, false),
        "[[1]] foo\n[[2]] bar",
    );
    db.save_mail_result(item).blocking_recv()??;
    let rows = db.reader_results(key).blocking_recv()??;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].body, "foo\nbar");
    Ok(())
}
