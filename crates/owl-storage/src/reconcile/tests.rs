//! 合成邮件验证目录识别、只读边界、旧库升级和保守合并。
//! @author Andersen
use super::*;
use owl_core::link::{LinkSettings, Operation};

/// 互不共享状态的模拟账号。
fn account(name: &str) -> Account {
    Account {
        email: format!("{name}@example.invalid"),
        imap: "mail.example.invalid".into(),
        ..Default::default()
    }
}

/// 构造具有相同 Message-ID 的邮件。只有原始字节完全相同才分配相同测试摘要。
fn mail(folder: Folder, uid: u32, digest: u8) -> Mail {
    let id = Location {
        folder: name(folder).into(),
        uid,
        validity: 7,
        before_trash: None,
    }
    .download_id();
    Mail {
        id,
        folder,
        from: "sender@example.invalid".into(),
        subject: "test".into(),
        message_id: "<duplicate@example.invalid>".into(),
        wire_digest: Some([digest; 32]),
        unread: true,
        server_read_only: folder != Folder::Inbox,
        server_spam: folder == Folder::Spam,
        spam_checked: folder == Folder::Spam,
        ..Default::default()
    }
}

/// 测试使用带分隔符和非英文名称的服务端文件夹。
fn name(folder: Folder) -> &'static str {
    match folder {
        Folder::Inbox => "INBOX",
        Folder::Spam => "Junk-E-mail",
        Folder::Archive => "项目/归档",
        Folder::Trash => "Deleted Items",
        _ => unreachable!(),
    }
}

/// 覆盖整个文件夹的可靠快照。
fn snapshot(kind: Folder, uids: &[u32]) -> Snapshot {
    Snapshot {
        kind,
        folder: name(kind).into(),
        validity: 7,
        first_uid: 1,
        uids: uids.iter().copied().collect(),
        seen: HashSet::new(),
    }
}

/// 根据本地原始双键读取，跨目录移动不应修改双键。
fn get(db: &Store, a: &Account, id: &str) -> Result<Mail> {
    db.message(a.key(), id.to_owned())
        .blocking_recv()??
        .context("测试邮件不存在")
}

/// 跨目录、跨重启保留旧编号、附件引用、只读状态和安全记录，更新后不作为新信。
#[test]
fn identity_and_protection_follow_verified_moves() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("db");
    let (db, _, _) = Store::open(&path)?;
    let a = account("one");
    let b = account("two");
    let mut original = mail(Folder::Inbox, 1, 11);
    original.starred = true;
    original.files.push(File::new("part.txt", vec![1, 2]));
    original.security = Some(owl_core::safety::Findings {
        remote_images: true,
        ..Default::default()
    });
    let id = original.id.clone();
    let mut profiles = Profiles::from_legacy(a.clone());
    profiles.vault.insert(a.key(), "test-ref".into());
    db.activate(profiles, vec![original.clone()])
        .blocking_recv()??;
    db.ingest(b.clone(), vec![original.clone()])
        .blocking_recv()??;
    let junk = mail(Folder::Spam, 1, 11);
    let target = junk.id.clone();
    let snapshots = vec![snapshot(Folder::Inbox, &[]), snapshot(Folder::Spam, &[1])];
    let (added, changed) = db
        .ingest_snapshot(a.clone(), vec![junk.clone()], None, snapshots.clone())
        .blocking_recv()??;
    assert!(changed && added.is_empty());
    assert_eq!(
        db.known(&a).blocking_recv()??,
        HashSet::from([id.clone(), target.clone()])
    );
    assert_eq!(get(&db, &b, &id)?.folder, Folder::Inbox);
    let (added, changed) = db
        .ingest_snapshot(a.clone(), vec![junk], None, snapshots)
        .blocking_recv()??;
    assert!(!changed && added.is_empty());
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    let moved = get(&db, &a, &id)?;
    assert!(moved.is_junk() && moved.server_spam && moved.spam_checked && moved.server_read_only);
    assert!(moved.starred && moved.security.unwrap().remote_images);
    assert_eq!(moved.files[0].id, original.files[0].id);
    assert_eq!(
        db.data(moved.files[0].clone()).blocking_recv()??,
        vec![1, 2]
    );
    assert_eq!(
        db.original_location(a.clone(), id.clone())
            .blocking_recv()??
            .0
            .download_id(),
        target
    );
    let (added, changed) = db
        .ingest_snapshot(
            a.clone(),
            vec![mail(Folder::Inbox, 9, 11)],
            None,
            vec![snapshot(Folder::Spam, &[]), snapshot(Folder::Inbox, &[9])],
        )
        .blocking_recv()??;
    assert!(changed && added.is_empty());
    let inbox = get(&db, &a, &id)?;
    assert_eq!(inbox.folder, Folder::Inbox);
    assert!(!inbox.server_spam && !inbox.server_read_only && !inbox.spam_checked);
    assert!(inbox.security.unwrap().remote_images);
    assert_eq!(db.original_location(a, id).blocking_recv()??.0.uid, 9);
    Ok(())
}

/// 旧 UID 仍在、快照缺失、窗口过窄、有效期改变、指纹不同、重复或待联动均不覆盖原信。
#[test]
fn uncertain_or_ambiguous_changes_preserve_both_copies() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (db, _, _) = Store::open(&tmp.path().join("db"))?;
    for n in 0..11 {
        let a = account(&format!("a{n}"));
        let mut first = mail(Folder::Inbox, 2, 11);
        let mut incoming = vec![mail(Folder::Spam, 2, 11)];
        let mut snapshots = vec![
            snapshot(Folder::Inbox, &[]),
            snapshot(Folder::Spam, &[2, 3]),
        ];
        match n {
            0 => snapshots[0].uids = HashSet::from([2]),
            1 => snapshots[0].first_uid = 3,
            2 => snapshots[0].validity = 8,
            3 => snapshots[1].uids.clear(),
            4 => incoming[0].wire_digest = Some([12; 32]),
            5 => first.wire_digest = None,
            6 => incoming.push(mail(Folder::Spam, 3, 11)),
            7 => {
                snapshots.remove(0);
            }
            8 => incoming[0].message_id.clear(),
            9 => {}
            10 => {
                db.ingest(a.clone(), vec![mail(Folder::Inbox, 1, 11)])
                    .blocking_recv()??;
            }
            _ => unreachable!(),
        }
        db.ingest(a.clone(), vec![first.clone()])
            .blocking_recv()??;
        if n == 9 {
            let key = a.key();
            db.run(move|db|{
                db.execute("INSERT INTO provider_queue(account,mail_id,operation) VALUES(?,'imap-7-2','{}')",[key])?;
                Ok(())
            }).blocking_recv()??;
        }
        let count = incoming.len();
        let (added, changed) = db
            .ingest_snapshot(a.clone(), incoming, None, snapshots)
            .blocking_recv()??;
        assert!(!changed && added.len() == count, "case {n}");
        assert_eq!(get(&db, &a, &first.id)?.folder, Folder::Inbox);
        assert_eq!(
            db.known(&a).blocking_recv()??.len(),
            1 + count + usize::from(n == 10)
        );
    }
    Ok(())
}

/// 用户或模型主动隔离的邮件，即使服务器再次移动到收件箱也不自动解除隔离。
#[test]
fn remote_restore_does_not_clear_manual_or_model_quarantine() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (db, _, _) = Store::open(&tmp.path().join("db"))?;
    for ai in [false, true] {
        let a = account(if ai { "auto" } else { "manual" });
        let mut p = Profiles::from_legacy(a.clone());
        p.vault.insert(a.key(), "simulation-ref".into());
        p.links.insert(
            a.key(),
            LinkSettings {
                enabled: true,
                junk: true,
                ..Default::default()
            },
        );
        let m = mail(Folder::Inbox, 1, 4);
        db.activate(p, vec![m.clone()]).blocking_recv()??;
        let mut local = get(&db, &a, &m.id)?;
        if ai {
            local.apply_verdict(true);
        } else {
            local.toggle_spam();
        }
        assert!(
            db.save_action(&a, &local, Operation::Junk(true))
                .blocking_recv()??
        );
        let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        let moved = Location::original(&mail(Folder::Spam, 2, 4).id).unwrap();
        db.finish_action(job, Some(moved)).blocking_recv()??;
        let (added, changed) = db
            .ingest_snapshot(
                a.clone(),
                vec![mail(Folder::Inbox, 3, 4)],
                None,
                vec![snapshot(Folder::Spam, &[]), snapshot(Folder::Inbox, &[3])],
            )
            .blocking_recv()??;
        assert!(added.is_empty() && changed);
        let protected = get(&db, &a, &m.id)?;
        assert!(protected.is_junk() && !protected.server_spam && protected.spam_checked);
        assert_eq!(protected.ai_spam, ai);
        assert_eq!(db.original_location(a, m.id).blocking_recv()??.0.uid, 3);
    }
    Ok(())
}

/// 已读只刷新可靠标记，手动更改优先。即使账号允许联动，附加目录也只能改变本机状态。
#[test]
fn remote_seen_respects_local_edits_and_revoked_access() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (db, _, _) = Store::open(&tmp.path().join("db"))?;
    let a = account("read");
    let mut p = Profiles::from_legacy(a.clone());
    p.vault.insert(a.key(), "local-ref".into());
    p.links.insert(
        a.key(),
        LinkSettings {
            enabled: true,
            ..Default::default()
        },
    );
    let m = mail(Folder::Spam, 2, 5);
    let id = m.id.clone();
    db.activate(p, vec![m]).blocking_recv()??;
    let mut s = snapshot(Folder::Spam, &[2]);
    s.seen.insert(2);
    let sync = |binding| {
        db.ingest_snapshot(a.clone(), vec![], binding, vec![s.clone()])
            .blocking_recv()
            .unwrap()
    };
    assert!(sync(Some(("revoked".into(), Route::Direct))).is_err());
    assert!(get(&db, &a, &id)?.unread);
    assert!(sync(None)?.1);
    let mut m = get(&db, &a, &id)?;
    assert!(!m.unread);
    m.unread = true;
    assert!(
        !db.save_action(&a, &m, Operation::Seen(false))
            .blocking_recv()??
    );
    assert!(!sync(None)?.1);
    assert!(get(&db, &a, &id)?.unread);
    m.server_read_only = false;
    assert!(
        db.save_action(&a, &m, Operation::Star(true))
            .blocking_recv()?
            .is_err()
    );
    assert!(db.next_action(a, 0).blocking_recv()??.is_none());
    Ok(())
}

/// 本地手动分类不会被后续服务器移动冲掉。归档与已删除也能提供可靠位置。
#[test]
fn local_decision_and_extra_folders_keep_their_boundaries() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (db, _, _) = Store::open(&tmp.path().join("db"))?;
    let a = account("folders");
    let first = mail(Folder::Spam, 1, 1);
    let second = mail(Folder::Archive, 6, 2);
    db.ingest(a.clone(), vec![first.clone(), second.clone()])
        .blocking_recv()??;
    let mut local = get(&db, &a, &first.id)?;
    local.toggle_spam();
    db.put(&a, &local).blocking_recv()??;
    let (added, changed) = db
        .ingest_snapshot(
            a.clone(),
            vec![mail(Folder::Archive, 7, 1), mail(Folder::Trash, 8, 2)],
            None,
            vec![
                snapshot(Folder::Spam, &[]),
                snapshot(Folder::Archive, &[7]),
                snapshot(Folder::Trash, &[8]),
            ],
        )
        .blocking_recv()??;
    assert!(added.is_empty() && changed);
    let local = get(&db, &a, &first.id)?;
    assert_eq!(local.folder, Folder::Inbox);
    assert!(!local.server_spam && local.spam_checked && local.server_read_only);
    let deleted = get(&db, &a, &second.id)?;
    assert_eq!(deleted.folder, Folder::Trash);
    assert_eq!(deleted.previous, Some(Folder::Archive));
    Ok(())
}

/// 用临时旧结构验证迁移只添加索引，不为历史原信伪造 MIME 指纹，也不改旧草稿。
#[test]
fn migration_keeps_legacy_rows_and_drops_tracking_with_messages() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("db");
    let a = account("legacy");
    let (db, _, _) = Store::open(&path)?;
    let mut old = mail(Folder::Inbox, 1, 4);
    old.wire_digest = None;
    let draft = Mail::draft(&a);
    db.activate(
        Profiles::from_legacy(a.clone()),
        vec![old.clone(), draft.clone()],
    )
    .blocking_recv()??;
    drop(db);
    let conn = Connection::open(&path)?;
    conn.execute_batch(
        "DROP TRIGGER protect_sync_source;DROP TRIGGER drop_sync_source;DROP TABLE sync_sources;
        DROP TRIGGER forget_trashed_junk;DROP TABLE trashed_junk;PRAGMA user_version=15;",
    )?;
    let before: String =
        conn.query_row("SELECT payload FROM messages WHERE id=?", [&old.id], |r| {
            r.get(0)
        })?;
    drop(conn);
    let (db, _, rows) = Store::open(&path)?;
    assert_eq!(rows.len(), 2);
    assert_eq!(get(&db, &a, &draft.id)?.folder, Folder::Drafts);
    let new = mail(Folder::Spam, 2, 4);
    let (added, changed) = db
        .ingest_snapshot(
            a,
            vec![new.clone()],
            None,
            vec![snapshot(Folder::Inbox, &[]), snapshot(Folder::Spam, &[2])],
        )
        .blocking_recv()??;
    assert!(!changed && added.len() == 1);
    let conn = Connection::open(&path)?;
    assert_eq!(
        conn.query_row("SELECT payload FROM messages WHERE id=?", [old.id], |r| {
            r.get::<_, String>(0)
        })?,
        before
    );
    let count = || {
        conn.query_row("SELECT COUNT(*) FROM sync_sources", [], |r| {
            r.get::<_, i64>(0)
        })
    };
    assert_eq!(count()?, 1);
    conn.execute("DELETE FROM messages WHERE id=?", [new.id])?;
    assert_eq!(count()?, 0);
    Ok(())
}

/// 只读目录间移动和返回原目录仍使旧窗口失效，已排队任务与审批不随原信返回。
#[test]
fn folder_round_trip_invalidates_old_views_and_work() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("db");
    let (db, _, _) = Store::open(&path)?;
    let a = account("round-trip");
    let m = mail(Folder::Inbox, 1, 8);
    db.activate(Profiles::from_legacy(a.clone()), vec![m.clone()])
        .blocking_recv()??;
    let old = get(&db, &a, &m.id)?;
    let conn = Connection::open(&path)?;
    conn.execute(
        "INSERT INTO skill_queue(account,mail_id,spam_only,scope) VALUES(?,?,0,'mock')",
        params![a.key(), m.id],
    )?;
    conn.execute("INSERT INTO task_runs(id,account,source,kind,label,state,detail) VALUES('old',?,?,'mail','mock','waiting','')",params![a.key(),m.id])?;
    conn.execute(
        "INSERT INTO approvals VALUES('mock',?,?,'mail',?)",
        params![a.key(), m.id, r#"{"run":"old","requested":"mock"}"#],
    )?;
    let move_to = |src, dst, uid| -> Result<()> {
        let (added, changed) = db
            .ingest_snapshot(
                a.clone(),
                vec![mail(dst, uid, 8)],
                None,
                vec![snapshot(src, &[]), snapshot(dst, &[uid])],
            )
            .blocking_recv()??;
        assert!(added.is_empty() && changed);
        Ok(())
    };
    move_to(Folder::Inbox, Folder::Archive, 2)?;
    let archive = get(&db, &a, &m.id)?;
    move_to(Folder::Archive, Folder::Spam, 3)?;
    assert!(archive.server_read_only && !archive.server_spam);
    assert!(db.put(&a, &archive).blocking_recv()?.is_err());
    assert!(
        db.save_action(&a, &archive, Operation::Star(true))
            .blocking_recv()?
            .is_err()
    );
    let spam = get(&db, &a, &m.id)?;
    assert!(spam.server_spam && spam.server_read_only && spam.is_junk());
    move_to(Folder::Spam, Folder::Inbox, 4)?;
    assert!(db.put(&a, &old).blocking_recv()?.is_err());
    assert!(
        !db.record_security(&old, &Default::default(), "old")
            .blocking_recv()??
    );
    let current = get(&db, &a, &m.id)?;
    assert_eq!(current.server_revision, Some(3));
    db.put(&a, &current).blocking_recv()??;
    assert_eq!(
        conn.query_row(
            "SELECT (SELECT count(*) FROM skill_queue)+(SELECT count(*) FROM approvals)",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM task_runs WHERE state='cancelled'",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    Ok(())
}

/// 载荷和同步索引意外不一致时，领取和最终提交都以更严格的只读状态为准。
#[test]
fn source_index_independently_blocks_linked_operations() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("db");
    let (db, _, _) = Store::open(&path)?;
    let a = account("read-only");
    let mut p = Profiles::from_legacy(a.clone());
    p.vault.insert(a.key(), "mock-ref".into());
    p.links.insert(
        a.key(),
        LinkSettings {
            enabled: true,
            ..Default::default()
        },
    );
    let m = mail(Folder::Inbox, 1, 1);
    db.activate(p, vec![m.clone()]).blocking_recv()??;
    let local = get(&db, &a, &m.id)?;
    assert!(
        db.save_action(&a, &local, Operation::Star(true))
            .blocking_recv()??
    );
    let pending = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
    Connection::open(&path)?.execute("UPDATE sync_sources SET read_only=1", [])?;
    assert!(db.next_action(a, 0).blocking_recv()??.is_none());
    assert!(!db.begin_submission(&pending).blocking_recv()??);
    Ok(())
}
