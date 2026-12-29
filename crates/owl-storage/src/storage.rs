//! 所有统计、清理与迁移串行执行。目录指针留在原始应用目录。
//! @author Andersen
use super::{Connection, Context, Mail, Profiles, Result, Store, oneshot, read};
use anyhow::ensure;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

mod maintenance;
pub(crate) mod migration;
mod usage;
pub use maintenance::{Category, Policy};
pub use usage::Usage;

/// 初始目录中的位置指针文件。
const CONFIG: &str = "storage.json";
/// 主邮件数据库文件名。
const DB: &str = "mail.sqlite";
/// 迁移时一起检查的数据库和事务文件。
const DB_FILES: [&str; 4] = [
    DB,
    "mail.sqlite-wal",
    "mail.sqlite-shm",
    "mail.sqlite-journal",
];
/// 收件与服务器发件副本分别由 protocol::pull_folder 赋予这两个前缀。
/// 本机草稿和发件使用 UUID 或 local- 前缀。
const CACHE: &str = "messages.id GLOB 'imap-*' OR messages.id GLOB 'sent-*'";

/// 活动目录与实例锁的生命周期。
pub(super) struct Location {
    /// 初次启动找到的配置目录。
    root: PathBuf,
    /// 当前邮件数据库实际目录。
    pub(super) home: PathBuf,
    /// 保持初始目录独占的文件句柄。
    _instance: File,
    /// 自定义目录另行获取的互斥锁。
    target_lock: Option<File>,
}

/// 同一资料目录已有实例持锁，调用方可尝试唤回既有窗口。
#[derive(Debug)]
pub struct InstanceBusy;
impl std::fmt::Display for InstanceBusy {
    /// 区分锁冲突与磁盘或权限故障。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("该目录已由其他 Owl 窗口使用")
    }
}

/// 第二次启动能区分实例占用和权限错误，且不会破坏第一个实例的锁。
#[test]
fn instance_conflict_is_typed_and_released_normally() -> Result<()> {
    let root = tempfile::tempdir()?;
    let owner = lock(root.path())?;
    for _ in 0..2 {
        assert!(lock(root.path()).unwrap_err().is::<InstanceBusy>());
    }
    drop(owner);
    drop(lock(root.path())?);
    assert!(
        !lock(&root.path().join("missing"))
            .unwrap_err()
            .is::<InstanceBusy>()
    );
    Ok(())
}

/// 以非阻塞方式阻止同一目录重复打开。
fn lock(dir: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".desktop-instance.lock"))
        .context("无法写入存储目录")?;
    if let Err(error) = fs2::FileExt::try_lock_exclusive(&file) {
        if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() {
            return Err(error).context(InstanceBusy);
        }
        return Err(error).context("无法锁定存储目录");
    }
    Ok(file)
}

impl Location {
    /// 恢复自定义路径，设备缺失时拒绝新建空库。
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
}

/// 用户明确选择的数据整理范围。
pub enum Cleanup {
    /// 回收无引用资源和空闲页。
    Compact,
    /// 移除可重新下载的缓存。
    Cache,
    /// 仅清理指定邮箱的服务器缓存。
    Mailbox(String),

    /// 清空本机邮件与相关记录。
    All,
}

/// 单个邮箱占用的分类汇总。
#[derive(Default)]
pub struct MailboxUsage {
    /// 邮箱地址与主机组成的关联键。
    pub key: String,
    /// 当前邮件总数。
    pub messages: u64,
    /// 邮件记录的字节数。
    pub message_bytes: u64,
    /// 可重新下载的缓存条数。
    pub cached: u64,
    /// 关联附件数。
    pub attachments: u64,
    /// 附件内容字节数。
    pub attachment_bytes: u64,
    /// 已缓存图片数。
    pub images: u64,
    /// 图片缓存字节数。
    pub image_bytes: u64,
    /// 分析与报告占用字节数。
    pub result_bytes: u64,
    /// 已保存的结果数量。
    pub results: u64,
}

impl MailboxUsage {
    /// 拆分展示用的邮箱地址与主机。
    pub fn address(&self) -> (&str, &str) {
        match self.key.rsplit_once('|') {
            Some(("", "")) => ("历史本地邮件", ""),
            Some(parts) => parts,
            None => (&self.key, ""),
        }
    }
}

/// 同一附件在一个邮箱中只计一次。跨邮箱转发时各行均计入，物理总量仍按 files 表统计。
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
    let mut outputs=db.prepare("SELECT account,count(*),sum(length(CAST(payload AS BLOB))) FROM ai_results GROUP BY account")?;
    let mut results = outputs.query([])?;
    while let Some(r) = results.next()? {
        let key: String = r.get(0)?;
        let row = by_key.entry(key.clone()).or_insert_with(|| MailboxUsage {
            key,
            ..Default::default()
        });
        row.results = r.get::<_, i64>(1)? as u64;
        row.result_bytes = r.get::<_, i64>(2)? as u64;
    }
    for (key, row) in &mut by_key {
        (row.images, row.image_bytes) = db.query_row(
            "SELECT count(*),coalesce(sum(length(data)),0) FROM image_blobs WHERE account=?",
            [key],
            |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
        )?;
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

/// 事务结束后供不同宿主展示的结果。无凭据、文件路径或原始异常，不参与持久化。
#[derive(Clone, PartialEq)]
pub enum StorageOutcome {
    /// 实际清理计数，单一邮箱时保留原有邮箱提示。
    Cleaned {
        /// 被清理的邮箱地址，全局操作为空。
        account: Option<String>,
        /// 清理的邮件数。
        messages: usize,
        /// 清理的附件数。
        files: usize,
        /// 已提交删除但未能完全回收空间。
        partial: bool,
    },
    /// 迁移已完成，旧文件清理失败不改变新位置。
    Moved {
        /// 是否仍有未能清理的旧副本。
        old_copies: bool,
    },
}
/// 存储操作完成后的刷新内容。
pub struct ChangeResult {
    /// 仍需展示的本地邮件。
    pub mails: Vec<Mail>,
    /// 本次整理结果的提示。
    pub message: String,
    /// 已提交操作的结构化展示结果。
    pub outcome: StorageOutcome,
}

/// 按清理范围更新数据库并重读剩余邮件。
fn clean(
    db: &mut Connection,
    mode: Cleanup,
    profiles: &Profiles,
    paged: bool,
) -> Result<ChangeResult> {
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
        maintenance::orphans(&tx)?
    };
    let mails = if paged { vec![] } else { read(&tx, profiles)? };
    tx.commit()?;
    let mut message = format!("已清理 {removed} 封邮件、{files} 个附件");
    let mut account = None;
    if let Some(key) = scope {
        let (email, _) = key.rsplit_once('|').unwrap_or((key, ""));
        account = Some(email.to_owned());
        message = format!("{email} · {message}");
    }
    let partial = db.execute_batch("VACUUM;").is_err()
        || !matches!(
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r
                .get::<_, i32>(0)),
            Ok(0)
        );
    if partial {
        message.push_str(" · 数据已清理，空间未完全释放，请稍后再整理");
    }
    Ok(ChangeResult {
        mails,
        message,
        outcome: StorageOutcome::Cleaned {
            account,
            messages: removed,
            files,
            partial,
        },
    })
}

impl Store {
    /// 获取与当前数据库一致的容量快照。
    pub fn usage(&self) -> oneshot::Receiver<Result<Usage>> {
        self.with_journal(|db, loc, journal| {
            usage::measure(db, loc.as_ref().context("未配置存储位置")?, journal)
        })
    }
    /// 将用户确认的清理提交给串行队列。
    pub fn clean(
        &self,
        mode: Cleanup,
        profiles: Profiles,
    ) -> oneshot::Receiver<Result<ChangeResult>> {
        let paged = self.paged;
        self.run(move |db| clean(db, mode, &profiles, paged))
    }
    /// 由数据库工作线程迁移活动文件。
    pub fn relocate(
        &self,
        dir: PathBuf,
        profiles: Profiles,
    ) -> oneshot::Receiver<Result<ChangeResult>> {
        let paged = self.paged;
        self.with_journal(move |db, loc, journal| {
            let mails = if paged { vec![] } else { read(db, &profiles)? };
            let (message, old_copies) = loc
                .as_mut()
                .context("未配置存储位置")?
                .relocate(db, journal, &dir)?;
            Ok(ChangeResult {
                mails,
                message,
                outcome: StorageOutcome::Moved { old_copies },
            })
        })
    }
}

#[cfg(test)]
#[path = "storage/tests.rs"]
mod maintenance_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::{Account, File as Attachment, Folder};
    use tempfile::tempdir;

    /// 按原初始目录重开测试数据库。
    pub(super) fn reopen(root: &Path) -> Result<(Store, Profiles, Vec<Mail>)> {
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

    /// 带活动事务日志迁移后可重开并恢复默认位置。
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

    /// 目标冲突、设备缺失和指针失败时保护原库。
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

    /// 分账号清理保留其他编号、草稿和共享文件。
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

    /// 旧缓存仍按原始收信主机隔离。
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

    /// 清除缓存时保留草稿共用的附件与凭据。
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
