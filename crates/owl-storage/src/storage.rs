//! 所有统计、清理与迁移串行执行。目录指针留在原始应用目录。
use super::{Connection, Context, Mail, Profiles, Result, Store, oneshot, read};
use anyhow::ensure;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const CONFIG: &str = "storage.json";
const DB: &str = "mail.sqlite";
const DB_FILES: [&str; 4] = [
    DB,
    "mail.sqlite-wal",
    "mail.sqlite-shm",
    "mail.sqlite-journal",
];
// 收件与服务器发件副本分别由 protocol::pull_folder 赋予这两个前缀。
// 本机草稿和发件使用 UUID 或 local- 前缀。
const CACHE: &str = "messages.id GLOB 'imap-*' OR messages.id GLOB 'sent-*'";

pub(super) struct Location {
    root: PathBuf,
    pub(super) home: PathBuf,
    _instance: File,
    target_lock: Option<File>,
}

fn lock(dir: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".desktop-instance.lock"))
        .context("无法写入存储目录")?;
    fs2::FileExt::try_lock_exclusive(&file).context("该目录已由其他 Owl 窗口使用")?;
    Ok(file)
}

impl Location {
    pub(super) fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        let instance = lock(&root)?;
        let config = root.join(CONFIG);
        let (home, target_lock) = if config.try_exists()? {
            let dir: PathBuf =
                serde_json::from_slice(&fs::read(config)?).context("无法读取本地存储位置配置")?;
            ensure!(
                dir.is_absolute() && dir.join(DB).is_file(),
                "无法访问邮件数据库，请检查存储设备或恢复原文件：{}",
                dir.display()
            );
            let dir = dir.canonicalize()?;
            let guard = (dir != root).then(|| lock(&dir)).transpose()?;
            (dir, guard)
        } else {
            (root.clone(), None)
        };
        Ok(Self {
            root,
            home,
            _instance: instance,
            target_lock,
        })
    }

    fn relocate(&mut self, db: &mut Connection, dir: &Path) -> Result<String> {
        let target = dir.canonicalize().context("无法访问所选目录")?;
        ensure!(target.is_dir() && target != self.home, "请选择其他文件夹");
        for name in DB_FILES {
            ensure!(
                target
                    .join(name)
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                "目标目录已有邮件数据或无法访问，请选择其他文件夹"
            );
        }
        ensure!(
            target == self.root || !target.join(CONFIG).try_exists()?,
            "目标目录已有 Owl 配置"
        );
        let guard = (target != self.root).then(|| lock(&target)).transpose()?;
        let old = self.home.join(DB);
        ensure!(
            old.is_file() && !old.is_symlink(),
            "原数据库路径异常，已取消迁移"
        );

        // SQLite 生成包含 WAL 最新提交的独立快照，避免直接复制正在使用的数据库。
        let temp = NamedTempFile::new_in(&target)?.into_temp_path();
        db.execute(
            "VACUUM INTO ?1",
            [temp.to_str().context("存储路径编码无效")?],
        )
        .context("创建数据库副本失败，请检查磁盘空间和写入权限")?;
        OpenOptions::new().write(true).open(&temp)?.sync_all()?;
        let new_path = target.join(DB);
        temp.persist_noclobber(&new_path)
            .context("目标文件已存在或不可写")?;
        let result = (|| -> Result<Connection> {
            let copy = Connection::open_with_flags(
                &new_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
            )?;
            let check: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            ensure!(check == "ok", "迁移校验失败，原数据未改动");
            copy.execute_batch("PRAGMA journal_mode=WAL;")?;
            if target == self.root {
                fs::remove_file(self.root.join(CONFIG)).context("恢复默认位置失败")?;
            } else {
                let mut pointer = NamedTempFile::new_in(&self.root)?;
                serde_json::to_writer(&mut pointer, &target)?;
                pointer.as_file().sync_all()?;
                pointer
                    .persist(self.root.join(CONFIG))
                    .context("保存存储位置失败")?;
            }
            Ok(copy)
        })();
        let copy = match result {
            Ok(copy) => copy,
            Err(err) => {
                let _ = fs::remove_file(&new_path);
                return Err(err);
            }
        };
        // 新库和持久化指针都就绪后再释放旧连接及其目录锁。
        *db = copy;
        self.home = target;
        let removed = fs::remove_file(&old).is_ok();
        self.target_lock = guard;
        if removed {
            Ok("迁移完成，已切换到新位置".into())
        } else {
            Ok(format!("迁移完成，旧副本未能移除：{}", old.display()))
        }
    }
}

pub enum Cleanup {
    Compact,
    Cache,
    Mailbox(String),
    All,
}

#[derive(Default)]
pub struct MailboxUsage {
    pub key: String,
    pub messages: u64,
    pub message_bytes: u64,
    pub cached: u64,
    pub attachments: u64,
    pub attachment_bytes: u64,
}

impl MailboxUsage {
    pub fn address(&self) -> (&str, &str) {
        match self.key.rsplit_once('|') {
            Some(("", "")) => ("历史本地邮件", ""),
            Some(parts) => parts,
            None => (&self.key, ""),
        }
    }
}

// 同一附件在一个邮箱中只计一次。跨邮箱转发时各行均计入，物理总量仍按 files 表统计。
fn mailbox_usage(db: &Connection) -> Result<Vec<MailboxUsage>> {
    let mut by_key = BTreeMap::new();
    let mut stmt = db.prepare(&format!(
        "SELECT account, count(*), sum(length(CAST(payload AS BLOB))),
         count(*) FILTER (WHERE {CACHE}) FROM messages GROUP BY account"
    ))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let key: String = r.get(0)?;
        by_key.insert(
            key.clone(),
            MailboxUsage {
                key,
                messages: r.get::<_, i64>(1)? as u64,
                message_bytes: r.get::<_, i64>(2)? as u64,
                cached: r.get::<_, i64>(3)? as u64,
                ..Default::default()
            },
        );
    }
    let mut stmt = db.prepare(
        "WITH refs AS (
            SELECT DISTINCT m.account, json_extract(f.value,'$.id') AS file_id
            FROM messages m, json_each(m.payload,'$.files') f
        )
        SELECT refs.account, count(*), sum(length(files.content))
        FROM refs JOIN files ON files.id=refs.file_id GROUP BY refs.account",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let key: String = r.get(0)?;
        if let Some(item) = by_key.get_mut(&key) {
            item.attachments = r.get::<_, i64>(1)? as u64;
            item.attachment_bytes = r.get::<_, i64>(2)? as u64;
        }
    }
    // 显示已配置但尚无邮件的邮箱，也保留已移除账号及旧服务器的缓存入口。
    let json: String = db.query_row(
        "SELECT value FROM preferences WHERE key='profiles'",
        [],
        |r| r.get(0),
    )?;
    let profiles: Profiles = serde_json::from_str(&json)?;
    let mut list = Vec::new();
    for account in &profiles.accounts {
        let key = account.key();
        list.push(by_key.remove(&key).unwrap_or_else(|| MailboxUsage {
            key,
            ..Default::default()
        }));
    }
    list.extend(by_key.into_values());
    Ok(list)
}

pub struct Usage {
    pub mailboxes: Vec<MailboxUsage>,
    pub home: PathBuf,
    pub root: PathBuf,
    pub disk: u64,
    pub messages: u64,
    pub message_bytes: u64,
    pub cached: u64,
    pub attachments: u64,
    pub attachment_bytes: u64,
    pub unused_bytes: u64,
}

fn usage(db: &Connection, loc: &Location) -> Result<Usage> {
    let mut disk = 0;
    for name in DB_FILES {
        match fs::metadata(loc.home.join(name)) {
            Ok(meta) => disk += meta.len(),
            Err(e) if name != DB && e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let mailboxes = mailbox_usage(db)?;
    let messages = mailboxes.iter().map(|m| m.messages).sum();
    let message_bytes = mailboxes.iter().map(|m| m.message_bytes).sum();
    let cached = mailboxes.iter().map(|m| m.cached).sum();
    let (attachments, attachment_bytes) = db.query_row(
        "SELECT count(*), coalesce(sum(length(content)),0) FROM files",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )?;
    let unused_bytes = db.query_row(
        "SELECT freelist_count * page_size FROM pragma_freelist_count, pragma_page_size",
        [],
        |r| r.get::<_, i64>(0),
    )? as u64;
    Ok(Usage {
        mailboxes,
        home: loc.home.clone(),
        root: loc.root.clone(),
        disk,
        messages,
        message_bytes,
        cached,
        attachments,
        attachment_bytes,
        unused_bytes,
    })
}

pub struct ChangeResult {
    pub mails: Vec<Mail>,
    pub message: String,
}

fn clean(db: &mut Connection, mode: Cleanup, profiles: &Profiles) -> Result<ChangeResult> {
    let tx = db.transaction()?;
    // 单邮箱清理只考虑该缓存中的附件，不能顺带删除其他邮箱的孤立附件。
    let scope = match &mode {
        Cleanup::Mailbox(key) => Some(key.as_str()),
        _ => None,
    };
    let files = if let Some(key) = scope {
        ensure!(!key.is_empty() && key != "|", "该邮箱没有服务器缓存");
        tx.execute(
            &format!(
                "WITH refs AS (
                SELECT json_extract(f.value,'$.id') AS file_id,
                       (messages.account=?1 AND ({CACHE})) AS targeted
                FROM messages, json_each(messages.payload,'$.files') f
            )
            DELETE FROM files WHERE id IN (
                SELECT file_id FROM refs WHERE targeted
                EXCEPT SELECT file_id FROM refs WHERE NOT targeted
            )"
            ),
            [key],
        )?
    } else {
        0
    };
    let removed = match &mode {
        Cleanup::Compact => 0,
        Cleanup::Cache => tx.execute(&format!("DELETE FROM messages WHERE {CACHE}"), [])?,
        Cleanup::Mailbox(key) => tx.execute(
            &format!("DELETE FROM messages WHERE account=?1 AND ({CACHE})"),
            [key],
        )?,
        Cleanup::All => {
            tx.execute("DELETE FROM approvals", [])?;
            tx.execute("DELETE FROM task_runs", [])?;
            tx.execute("DELETE FROM workflow_runs", [])?;
            tx.execute("DELETE FROM messages", [])?
        }
    };
    let files = if scope.is_some() {
        files
    } else {
        tx.execute(
            "DELETE FROM files WHERE id NOT IN (
                SELECT json_extract(f.value,'$.id') FROM messages m, json_each(m.payload,'$.files') f
                WHERE json_extract(f.value,'$.id') IS NOT NULL
            )",
            [],
        )?
    };
    let mails = read(&tx, profiles)?;
    tx.commit()?;
    let mut message = format!("已清理 {removed} 封邮件、{files} 个附件");
    if let Some(key) = scope {
        let (email, _) = key.rsplit_once('|').unwrap_or((key, ""));
        message = format!("{email} · {message}");
    }
    if db.execute_batch("VACUUM;").is_err()
        || !matches!(
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r
                .get::<_, i32>(0)),
            Ok(0)
        )
    {
        message.push_str(" · 数据已清理，空间未完全释放，请稍后再整理");
    }
    Ok(ChangeResult { mails, message })
}

impl Store {
    pub fn usage(&self) -> oneshot::Receiver<Result<Usage>> {
        self.dispatch(|db, loc| usage(db, loc.as_ref().context("未配置存储位置")?))
    }
    pub fn clean(
        &self,
        mode: Cleanup,
        profiles: Profiles,
    ) -> oneshot::Receiver<Result<ChangeResult>> {
        self.run(move |db| clean(db, mode, &profiles))
    }
    pub fn relocate(
        &self,
        dir: PathBuf,
        profiles: Profiles,
    ) -> oneshot::Receiver<Result<ChangeResult>> {
        self.dispatch(move |db, loc| {
            let mails = read(db, &profiles)?;
            let message = loc.as_mut().context("未配置存储位置")?.relocate(db, &dir)?;
            Ok(ChangeResult { mails, message })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::{Account, File as Attachment, Folder};
    use tempfile::tempdir;

    fn reopen(root: &Path) -> Result<(Store, Profiles, Vec<Mail>)> {
        // 等上一实例的工作线程关闭 SQLite 连接并释放目录锁。
        for _ in 0..100 {
            if let Ok(guard) = lock(root) {
                drop(guard);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Store::open_managed(root)
    }

    #[test]
    fn migrate_live_wal_and_reopen_then_restore_default() -> Result<()> {
        let tmp = tempdir()?;
        let root = tmp.path().join("默认");
        let target = tmp.path().join("新位置 ' 邮件");
        fs::create_dir(&target)?;
        fs::write(target.join("unrelated.txt"), b"keep")?;
        let (db, mut p, _) = Store::open_managed(&root)?;
        assert!(Store::open_managed(&root).is_err());
        p.upsert(
            None,
            Account {
                email: "draft@example.invalid".into(),
                ..Default::default()
            },
        )?;
        db.activate(p.clone(), vec![]).blocking_recv()??;
        let mut draft = Mail::draft(p.current().unwrap());
        draft.files.push(Attachment::new("test.bin", vec![9, 8, 7]));
        db.save_draft(p.current().unwrap(), &draft)
            .blocking_recv()??;
        db.relocate(target.clone(), p.clone()).blocking_recv()??;
        assert_eq!(db.usage().blocking_recv()??.home, target.canonicalize()?);
        assert!(Store::open_managed(&target).is_err());
        assert!(target.join(DB).is_file());
        assert!(!root.join(DB).exists());
        draft.subject = "切换后写入".into();
        db.save_draft(p.current().unwrap(), &draft)
            .blocking_recv()??;
        drop(db);
        let (db, p, rows) = reopen(&root)?;
        let saved = rows.iter().find(|m| m.id == draft.id).unwrap();
        assert_eq!(saved.subject, draft.subject);
        assert_eq!(db.data(saved.files[0].clone()).blocking_recv()??, [9, 8, 7]);
        db.relocate(root.clone(), p).blocking_recv()??;
        assert_eq!(db.usage().blocking_recv()??.home, root.canonicalize()?);
        assert!(root.join(DB).is_file());
        assert!(!root.join(CONFIG).exists());
        assert!(!target.join(DB).exists());
        assert_eq!(fs::read(target.join("unrelated.txt"))?, b"keep");
        drop(db);
        let (_, _, rows) = reopen(&root)?;
        assert!(rows.iter().any(|m| m.id == draft.id));
        Ok(())
    }

    #[test]
    fn migration_collision_missing_device_and_pointer_failure_are_safe() -> Result<()> {
        let tmp = tempdir()?;
        let root = tmp.path().join("root");
        let target = tmp.path().join("occupied");
        fs::create_dir(&target)?;
        fs::write(target.join(DB), b"other")?;
        let (db, mut p, _) = Store::open_managed(&root)?;
        p.upsert(
            None,
            Account {
                email: "test@example.invalid".into(),
                ..Default::default()
            },
        )?;
        db.activate(p.clone(), owl_core::sample::letters())
            .blocking_recv()??;
        assert!(
            db.relocate(root.clone(), p.clone())
                .blocking_recv()?
                .is_err()
        );
        assert!(
            db.relocate(target.clone(), p.clone())
                .blocking_recv()?
                .is_err()
        );
        assert_eq!(fs::read(target.join(DB))?, b"other");
        let empty = tmp.path().join("empty");
        fs::create_dir(&empty)?;
        fs::create_dir(root.join(CONFIG))?;
        assert!(
            db.relocate(empty.clone(), p.clone())
                .blocking_recv()?
                .is_err()
        );
        assert!(!empty.join(DB).exists());
        assert!(db.usage().blocking_recv()??.messages > 0);
        fs::remove_dir(root.join(CONFIG))?;
        db.relocate(empty.clone(), p).blocking_recv()??;
        drop(db);
        let (db, _, _) = reopen(&root)?;
        drop(db);
        let guard = (0..100)
            .find_map(|_| {
                let guard = lock(&root).ok();
                if guard.is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                guard
            })
            .context("等待关闭数据库超时")?;
        fs::rename(&empty, tmp.path().join("offline"))?;
        drop(guard);
        assert!(Store::open_managed(&root).is_err());
        assert!(!root.join(DB).exists());
        Ok(())
    }

    #[test]
    fn per_mailbox_cache_keeps_other_uids_drafts_and_shared_files() -> Result<()> {
        let tmp = tempdir()?;
        let (db, mut p, _) = Store::open_managed(tmp.path())?;
        let base = db.usage().blocking_recv()??;
        let account = |name: &str| Account {
            email: format!("{name}@example.invalid"),
            imap: "imap.example.invalid".into(),
            smtp: "smtp.example.invalid".into(),
        };
        let (a, b, c) = (account("work"), account("life"), account("empty"));
        let enabled = p.upsert(None, a.clone())?;
        p.upsert(None, b.clone())?;
        p.upsert(None, c.clone())?;
        p.vault.insert(a.key(), "fake-id".into());
        p.toggle(enabled)?;
        db.activate(p.clone(), vec![]).blocking_recv()??;
        let shared = Attachment::new("shared", vec![1, 2, 3]);
        let unique = Attachment::new("unique", vec![4, 5, 6, 7]);
        let mut m = Mail {
            id: "imap-1-1".into(),
            files: vec![shared.clone(), unique.clone()],
            ..Default::default()
        };
        db.put(&a, &m).blocking_recv()??;
        m.files.pop();
        db.put(&b, &m).blocking_recv()??;
        m.id = "sent-Sent-1-2".into();
        m.folder = Folder::Sent;
        db.put(&a, &m).blocking_recv()??;
        db.put(&b, &m).blocking_recv()??;
        let draft = Mail::draft(&a);
        db.save_draft(&a, &draft).blocking_recv()??;
        let mut sent = Mail::draft(&a);
        sent.folder = Folder::Sent;
        db.put(&a, &sent).blocking_recv()??;
        let before = db.usage().blocking_recv()??;
        assert_eq!(before.attachment_bytes, base.attachment_bytes + 7);
        assert_eq!(before.cached, 4);
        let work = &before.mailboxes[0];
        assert_eq!(work.key, a.key());
        assert_eq!(
            (
                work.messages,
                work.cached,
                work.attachments,
                work.attachment_bytes
            ),
            (4, 2, 2, 7)
        );
        assert_eq!(before.mailboxes[1].attachment_bytes, 3);
        assert_eq!(before.mailboxes[2].messages, 0);
        assert_eq!(
            before.message_bytes,
            before
                .mailboxes
                .iter()
                .map(|r| r.message_bytes)
                .sum::<u64>()
        );

        let change = db
            .clean(Cleanup::Mailbox(a.key()), p.clone())
            .blocking_recv()??;
        assert_eq!(change.mails.len(), 2);
        assert!(change.mails.iter().all(|m| m.owner == b.key()));
        let after = db.usage().blocking_recv()??;
        assert_eq!(after.mailboxes[0].cached, 0);
        assert_eq!(after.mailboxes[1].cached, 2);
        assert_eq!(
            after.mailboxes[1].message_bytes,
            before.mailboxes[1].message_bytes
        );
        assert_eq!(after.attachment_bytes, base.attachment_bytes + 3);
        let ids = db.known(&a).blocking_recv()??;
        assert!(ids.contains(&draft.id) && ids.contains(&sent.id));
        let mut shared = shared;
        shared.bytes = None;
        assert_eq!(db.data(shared).blocking_recv()??, [1, 2, 3]);
        let mut unique = unique;
        unique.bytes = None;
        assert!(db.data(unique).blocking_recv()?.is_err());
        drop(db);
        let (_, saved, _) = reopen(tmp.path())?;
        assert_eq!(saved.vault[&a.key()], "fake-id");
        Ok(())
    }

    #[test]
    fn historical_cache_is_scoped_to_its_original_server() -> Result<()> {
        let tmp = tempdir()?;
        let (db, mut p, _) = Store::open_managed(tmp.path())?;
        let old = Account {
            email: "me@example.invalid".into(),
            imap: "old.example.invalid".into(),
            ..Default::default()
        };
        let new = Account {
            imap: "new.example.invalid".into(),
            ..old.clone()
        };
        let i = p.upsert(None, old.clone())?;
        let m = Mail {
            id: "imap-3-3".into(),
            ..Default::default()
        };
        db.put(&old, &m).blocking_recv()??;
        p.upsert(Some(i), new.clone())?;
        db.activate(p.clone(), vec![m]).blocking_recv()??;
        let stats = db.usage().blocking_recv()??;
        assert_eq!(stats.mailboxes[0].key, new.key());
        assert_eq!(stats.mailboxes[1].key, old.key());
        assert_eq!(stats.mailboxes[1].address().1, "old.example.invalid");
        let result = db.clean(Cleanup::Mailbox(old.key()), p).blocking_recv()??;
        assert_eq!(result.mails.len(), 1);
        assert_eq!(result.mails[0].owner, new.key());
        assert!(db.known(&old).blocking_recv()??.is_empty());
        Ok(())
    }

    #[test]
    fn cache_cleanup_preserves_shared_draft_files_and_credentials() -> Result<()> {
        let tmp = tempdir()?;
        let (db, mut p, examples) = Store::open_managed(tmp.path())?;
        let base = db.usage().blocking_recv()??;
        assert!(base.disk > 0 && base.message_bytes == 0);
        assert_eq!(base.messages, examples.len() as u64);
        let a = Account {
            email: "work@example.invalid".into(),
            ..Default::default()
        };
        let b = Account {
            email: "life@example.invalid".into(),
            ..Default::default()
        };
        p.upsert(None, a.clone())?;
        p.upsert(None, b.clone())?;
        p.vault.insert(a.key(), "reference-only".into());
        db.activate(p.clone(), vec![]).blocking_recv()??;
        let mut m = Mail {
            id: "imap-12-13".into(),
            folder: Folder::Archive,
            ..Default::default()
        };
        m.files.push(Attachment::new("shared", vec![1, 2, 3]));
        let mut draft = m.response(&b, true);
        db.put(&a, &m).blocking_recv()??;
        draft.files[0].bytes = None;
        db.save_draft(&b, &draft).blocking_recv()??;
        m.id = "sent-Sent-12-3".into();
        m.folder = Folder::Sent;
        m.files = vec![Attachment::new("not-shared", vec![7; 32768])];
        db.put(&b, &m).blocking_recv()??;
        let mut sent = Mail::draft(&a);
        sent.folder = Folder::Sent;
        db.put(&a, &sent).blocking_recv()??;
        let before = db.usage().blocking_recv()??;
        assert_eq!(before.attachment_bytes, base.attachment_bytes + 32771);
        assert_eq!(before.cached, 2);
        let update = db.clean(Cleanup::Cache, p.clone()).blocking_recv()??;
        assert_eq!(update.mails.len(), 2);
        assert!(update.mails.iter().any(|m| m.id == sent.id));
        assert_eq!(db.data(draft.files[0].clone()).blocking_recv()??, [1, 2, 3]);
        let after = db.usage().blocking_recv()??;
        assert_eq!(after.attachment_bytes, base.attachment_bytes + 3);
        assert_eq!(after.cached, 0);
        draft.files.clear();
        db.save_draft(&b, &draft).blocking_recv()??;
        db.clean(Cleanup::Compact, p.clone()).blocking_recv()??;
        let compact = db.usage().blocking_recv()??;
        assert_eq!(compact.messages, after.messages);
        assert_eq!(compact.attachment_bytes, base.attachment_bytes);
        db.clean(Cleanup::All, p).blocking_recv()??;
        drop(db);
        let (db, p, rows) = reopen(tmp.path())?;
        assert!(rows.is_empty());
        assert_eq!(p.vault[&a.key()], "reference-only");
        let cleared = db.usage().blocking_recv()??;
        assert_eq!((cleared.messages, cleared.attachments), (0, 0));
        assert!(cleared.disk < before.disk);
        Ok(())
    }
}
