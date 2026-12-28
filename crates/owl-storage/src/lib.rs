//! 串行 SQLite 工作队列。网络连接与文件选择不占用数据库线程。
//! @author Andersen
use anyhow::{Context, Result, anyhow};
use owl_core::model::{Account, File, Mail, Profiles};
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::mpsc};
use tokio::sync::oneshot;

pub mod approvals;
pub mod chats;
pub mod content;
pub mod diagnostics;
pub mod pictures;
pub mod results;
use diagnostics::{Event as LogEvent, Journal};
pub mod jobs;
pub mod layout;
mod link;
pub mod listing;
mod meter;
pub mod modules;
mod safety;
pub mod stationery;
pub mod storage;
pub mod todos;
pub mod tracking;
pub mod workflows;
use storage::Location;
/// 交给数据库工作线程的一次操作。
type Job = Box<dyn FnOnce(&mut Connection, &mut Option<Location>, &mut Journal) + Send>;
/// 可在线程间共享的存储队列入口。
#[derive(Clone)]
pub struct Store {
    /// 唯一的 SQLite 工作队列入口。
    jobs: mpsc::Sender<Job>,
    /// 桌面模式禁止在启动、切换账号或维护后装载完整邮件集合。
    paged: bool,
    /// 同一连接的临时查询状态仅由一个分页或历史遍历任务使用。
    pages: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Store {
    /// 解析目录指针并获取实例锁后打开邮件库。
    pub fn open_managed(root: &Path) -> Result<(Self, Profiles, Vec<Mail>)> {
        Self::managed(root, false)
    }
    /// 桌面端只初始化配置及数据库，按需读取正文，切换邮箱也不预读。
    pub fn open_paged(root: &Path) -> Result<(Self, Profiles, Vec<Mail>)> {
        Self::managed(root, true)
    }
    /// 两种入口共用迁移、锁和异常恢复路径。
    fn managed(root: &Path, paged: bool) -> Result<(Self, Profiles, Vec<Mail>)> {
        (|| {
            let location = Location::open(root)?;
            Self::start(
                &location.home.join("mail.sqlite"),
                Some(location),
                Some(root),
                paged,
            )
        })()
        .inspect_err(|e| diagnostics::emergency(root, LogEvent::Startup, Some(e)))
    }

    /// 从给定数据库路径初始化非托管存储。
    pub fn open(path: &Path) -> Result<(Self, Profiles, Vec<Mail>)> {
        Self::start(path, None, None, false)
    }

    /// 执行增量迁移并启动串行工作线程。
    fn start(
        path: &Path,
        mut location: Option<Location>,
        root: Option<&Path>,
        paged: bool,
    ) -> Result<(Self, Profiles, Vec<Mail>)> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL;")?;
        let migrations = [
            include_str!("../../../migrations/001.sql"),
            include_str!("../../../migrations/002.sql"),
            include_str!("../../../migrations/003.sql"),
            include_str!("../../../migrations/004.sql"),
            include_str!("../../../migrations/005.sql"),
            include_str!("../../../migrations/006.sql"),
            include_str!("../../../migrations/007.sql"),
            include_str!("../../../migrations/008.sql"),
            include_str!("../../../migrations/009.sql"),
            include_str!("../../../migrations/010.sql"),
            include_str!("../../../migrations/011.sql"),
            include_str!("../../../migrations/012.sql"),
            include_str!("../../../migrations/013.sql"),
            include_str!("../../../migrations/014.sql"),
            include_str!("../../../migrations/015.sql"),
        ];
        let version =
            db.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))? as usize;
        anyhow::ensure!(version <= migrations.len(), "数据库版本较新，请升级 Owl");
        if version < migrations.len() {
            let tx = db.transaction()?;
            for sql in &migrations[version..] {
                tx.execute_batch(sql)?;
            }
            if version < 13 {
                results::migrate(&tx)?;
            }
            tx.commit()?;
        }
        let preference = |key: &str| {
            db.query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()
        };
        let mut profiles: Profiles = if let Some(value) = preference("profiles")? {
            serde_json::from_str(&value)?
        } else {
            let old = preference("active")?
                .map(|s| serde_json::from_str(&s))
                .transpose()?
                .unwrap_or_default();
            Profiles::from_legacy(old)
        };
        profiles.restore_accounts()?;
        let tx = db.transaction()?;
        pictures::trim(&tx, storage::Policy::load(&tx)?)?;
        tracking::recover(&tx)?;
        link::revoke(&tx, &link::policy(&tx)?)?;
        meter::retain(&tx, link::policy(&tx)?.access.controls.days)?;
        persist_profiles(&tx, &profiles)?;
        let mails = if paged { vec![] } else { read(&tx, &profiles)? };
        tx.commit()?;
        let log_home = location
            .as_ref()
            .map(|loc| loc.journal_dir(&db))
            .transpose()?
            .or(root);
        let mut journal = Journal::open(log_home);
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("owl-sqlite".into())
            .spawn(move || {
                for job in rx {
                    job(&mut db, &mut location, &mut journal)
                }
                drop(db);
                drop(journal);
                drop(location);
            })?;
        Ok((
            Self {
                jobs: tx,
                paged,
                pages: Default::default(),
            },
            profiles,
            mails,
        ))
    }
    /// 排队执行需要数据库连接的闭包。
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        self.dispatch(move |db, _| f(db))
    }
    /// 将带返回值的操作交给工作线程。
    fn dispatch<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection, &mut Option<Location>) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        self.with_journal(move |db, location, _| f(db, location))
    }
    /// 执行同时需要诊断存储的操作。
    fn with_journal<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection, &mut Option<Location>, &mut Journal) -> Result<T>
        + Send
        + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.jobs.send(Box::new(move |db, location, journal| {
            let result = f(db, location, journal);
            if let Err(e) = &result
                && (e.is::<rusqlite::Error>() || e.is::<serde_json::Error>())
            {
                journal.write(
                    LogEvent::Database,
                    diagnostics::reason(e),
                    None,
                    chrono::Local::now().timestamp(),
                );
            }
            let _ = tx.send(result);
        }));
        rx
    }
    /// 旧信按需补齐排版。只补排版、静态文档及其版本，不覆盖同步期间的已读、星标或文件夹变更。
    pub fn cache_reading(&self, m: &Mail) -> oneshot::Receiver<Result<bool>> {
        let (owner, id, mid) = (m.owner.clone(), m.id.clone(), m.message_id.clone());
        let reading = m.reading.clone();
        let web = m.web.clone();
        self.run(move |db| {
            use owl_core::model::reading::{Body, WebDocument};
            let (Some(reading), Some(web)) = (reading, web) else {
                return Ok(false);
            };
            if !matches!(&*reading, Body::Html(_)) || web.version != WebDocument::VERSION {
                return Ok(false);
            }
            let reading = serde_json::to_string(&reading)?;
            let markup = serde_json::to_string(&web)?;
            Ok(db.execute(
                "UPDATE messages SET payload=json_set(payload,'$.reading',json(?4),'$.web',json(?5),'$.layout_version',?7)
                 WHERE account=?1 AND id=?2 AND json_extract(payload,'$.message_id')=?3
                 AND coalesce(json_extract(payload,'$.web.version'),0) < ?6
                 AND json_extract(payload,'$.folder') NOT IN ('Drafts','Spam')",
                 params![owner, id, mid, reading, markup, web.version, owl_core::model::reading::LAYOUT_VERSION],
            )? == 1)
        })
    }

    /// 仅当原信、静态标记和排版版本仍匹配时更新。保留同步期间的标记和其他字段。
    pub fn upgrade_layout(&self, m: &Mail) -> oneshot::Receiver<Result<bool>> {
        let (account, id, mid) = (m.owner.clone(), m.id.clone(), m.message_id.clone());
        let (reading, doc) = (m.reading.clone(), m.web.clone());
        self.run(move |db| {
            use owl_core::model::reading::{Body, LAYOUT_VERSION};
            let (Some(body), Some(doc)) = (reading, doc) else {
                return Ok(false);
            };
            if !matches!(*body, Body::Html(_)) {
                return Ok(false);
            }
            let layout = serde_json::to_string(&body)?;
            let markup = serde_json::to_string(&doc)?;
            Ok(db.execute("UPDATE messages SET payload=json_set(payload,'$.reading',json(?4),'$.layout_version',?5)
                WHERE account=?1 AND id=?2 AND json_extract(payload,'$.message_id')=?3
                AND coalesce(json_extract(payload,'$.layout_version'),0) < ?5
                AND json_extract(payload,'$.web')=json(?6)
                AND json_extract(payload,'$.folder') NOT IN ('Drafts','Spam')",
                params![account, id, mid, layout, LAYOUT_VERSION, markup])?==1)
        })
    }

    /// 写入指定邮箱的一封邮件。
    pub fn put(&self, a: &Account, m: &Mail) -> oneshot::Receiver<Result<()>> {
        let (a, m) = (a.clone(), m.clone());
        self.run(move |db| {
            let tx = db.transaction()?;
            write(&tx, &a, &[m], false)?;
            tx.commit()?;
            Ok(())
        })
    }
    /// 切换发件身份时在同一事务内迁移原草稿，附件引用不变。
    pub fn save_draft(&self, a: &Account, m: &Mail) -> oneshot::Receiver<Result<()>> {
        let (a, m) = (a.clone(), m.clone());
        self.run(move |db| {
            anyhow::ensure!(
                m.folder == owl_core::model::Folder::Drafts && m.from == a.address(),
                "草稿发件人不匹配"
            );
            let tx = db.transaction()?;
            if m.owner != a.key() {
                tx.execute(
                    "DELETE FROM messages WHERE account=? AND id=?
                     AND json_extract(payload,'$.folder')='Drafts'",
                    params![m.owner, m.id],
                )?;
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE account=? AND id=?)",
                    params![a.key(), m.id],
                    |r| r.get(0),
                )?;
                anyhow::ensure!(!exists, "目标邮箱已有同名草稿");
            }
            write(&tx, &a, &[m], false)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// 每个后台任务只能追加自己邮箱的新邮件，不会重写活动配置和本地标记。
    pub fn ingest(&self, a: Account, incoming: Vec<Mail>) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.ingest_checked(a, incoming, None)
    }
    /// 长连接在下载期间可能被停用或换绑。与增量写入在同一事务中核对账号、路由及凭据编号。
    pub fn ingest_checked(
        &self,
        a: Account,
        mut incoming: Vec<Mail>,
        binding: Option<(String, owl_core::network::Route)>,
    ) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            if let Some((id, route)) = binding {
                let p = link::profiles(&tx)?;
                anyhow::ensure!(
                    p.enabled().any(|(_, live)| live == &a)
                        && p.vault.get(&a.key()) == Some(&id)
                        && p.network.route(&a)? == route,
                    "收信授权或网络已变化"
                );
            }
            let mut added = Vec::new();
            for mut m in incoming.drain(..) {
                if write(&tx, &a, std::slice::from_ref(&m), true)? > 0 {
                    m.owner = a.key();
                    for f in &mut m.files {
                        f.bytes = None;
                    }
                    added.push(m);
                }
            }
            tx.commit()?;
            Ok(added)
        })
    }
    /// 切换账号后同步时也用目标邮箱的 UID 去重。
    pub fn known(
        &self,
        account: &Account,
    ) -> oneshot::Receiver<Result<std::collections::HashSet<String>>> {
        let key = account.key();
        self.run(move |db| {
            let mut stmt = db.prepare("SELECT id FROM messages WHERE account=?1 UNION ALL SELECT download_id FROM provider_locations WHERE account=?1")?;
            Ok(stmt
                .query_map([key], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
    /// 只读重载当前视图，后台收信结束时不得回写旧的邮箱偏好。
    pub fn visible(&self, profiles: Profiles) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.run(move |db| read(db, &profiles))
    }
    /// 切换账号配置并同步持久化关联变化。
    pub fn activate(
        &self,
        profiles: Profiles,
        incoming: Vec<Mail>,
    ) -> oneshot::Receiver<Result<Vec<Mail>>> {
        let paged = self.paged;
        self.run(move |db| {
            let tx = db.transaction()?;
            persist_profiles(&tx, &profiles)?;
            if !incoming.is_empty() {
                write(
                    &tx,
                    profiles.current().context("没有启用的邮箱")?,
                    &incoming,
                    true,
                )?;
            }
            let mails = if paged { vec![] } else { read(&tx, &profiles)? };
            tx.commit()?;
            Ok(mails)
        })
    }
    /// 按附件索引加载原始内容。
    pub fn data(&self, file: File) -> oneshot::Receiver<Result<Vec<u8>>> {
        self.run(move |db| match file.bytes {
            Some(data) => Ok((*data).clone()),
            None => db
                .query_row("SELECT content FROM files WHERE id=?", [file.id], |r| {
                    r.get(0)
                })
                .context("附件读取失败"),
        })
    }
    /// 查询本机保存的授权变更记录。
    pub fn permission_history(&self) -> oneshot::Receiver<Result<Vec<owl_ai::AuditEntry>>> {
        self.run(|db| {
            let raw: Option<String> = db
                .query_row(
                    "SELECT value FROM preferences WHERE key='permission_history'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(raw
                .map(|value| serde_json::from_str(&value))
                .transpose()?
                .unwrap_or_default())
        })
    }
    /// 权限检查只读取当前配置，跳过累计用量和调用日志。
    pub fn ai_settings(&self) -> oneshot::Receiver<Result<owl_ai::Settings>> {
        self.run(|db| link::policy(db))
    }
    /// 恢复模型配置与用量统计。
    pub fn ai_preferences(&self) -> oneshot::Receiver<Result<(owl_ai::Settings, owl_ai::Stats)>> {
        self.run(|db| {
            /// 读取指定偏好，缺失时使用类型默认值。
            fn load<T: serde::de::DeserializeOwned + Default>(
                db: &Connection,
                key: &str,
            ) -> Result<T> {
                let v: Option<String> = db
                    .query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
                        r.get(0)
                    })
                    .optional()?;
                Ok(v.map(|s| serde_json::from_str(&s))
                    .transpose()?
                    .unwrap_or_default())
            }
            let settings = link::policy(db)?;
            Ok((settings, load(db, "ai_stats")?))
        })
    }
    /// 按偏好键保存序列化配置。
    pub fn save_preference(
        &self,
        key: &'static str,
        value: impl serde::Serialize + Send + 'static,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let raw = serde_json::to_string(&value)?;
            if key == "ai_config" {
                let settings = owl_ai::Settings::decode(&raw)?;
                meter::retain(&tx, settings.access.controls.days)?;
                approvals::prune(&tx, &settings)?;
                link::revoke(&tx, &settings)?;
                let scope = jobs::Scope::of(&settings);
                jobs::discard_stale(&tx, scope)?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO preferences VALUES(?,?)",
                params![key, raw],
            )?;
            tx.commit()?;
            Ok(())
        })
    }
    /// 只更新仍在收件箱且尚未判定的邮件，避免覆盖用户的恢复、归档、删除或已读操作。
    pub fn spam_result(
        &self,
        owner: String,
        id: String,
        spam: bool,
    ) -> oneshot::Receiver<Result<bool>> {
        self.record_spam(owner, id, spam, None)
    }
    /// 将垃圾邮件复核结果限定到对应原信。
    pub fn record_spam(
        &self,
        owner: String,
        id: String,
        spam: bool,
        run: Option<String>,
    ) -> oneshot::Receiver<Result<bool>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let folder = if spam { "Spam" } else { "Inbox" };
            let n = tx.execute(
                "UPDATE messages SET payload=json_set(payload,
                    '$.spam_checked',json('true'),'$.folder',?3,'$.ai_spam',json(?4))
                 WHERE account=?1 AND id=?2 AND json_extract(payload,'$.folder')='Inbox'
                   AND coalesce(json_extract(payload,'$.spam_checked'),0)=0",
                params![owner, id, folder, spam.to_string()],
            )?;
            if n > 0
                && let Some(run) = run
            {
                tracking::mark(
                    &tx,
                    &run,
                    "done",
                    if spam {
                        "垃圾邮件过滤 · 已移入本机垃圾箱"
                    } else {
                        "垃圾邮件过滤 · 正常邮件"
                    },
                )?;
                if spam {
                    link::enqueue(
                        &tx,
                        &owner,
                        &id,
                        owl_core::link::Operation::Junk(true),
                        Some(&run),
                    )?;
                }
            }
            tx.commit()?;
            Ok(n > 0)
        })
    }
    /// 审批前仅取待核对的主题，不将正文和附件交给规则。
    pub fn inbox_title(
        &self,
        owner: String,
        id: String,
    ) -> oneshot::Receiver<Result<Option<String>>> {
        self.run(move|db|Ok(db.query_row(
            "SELECT coalesce(nullif(json_extract(payload,'$.subject'),''),'无主题') FROM messages WHERE account=? AND id=? AND json_extract(payload,'$.folder')='Inbox'",
            params![owner,id],|row|row.get(0)).optional()?))
    }
    /// 仅定位仍在收件箱中的目标。
    pub fn inbox_mail(
        &self,
        spam_only: bool,
        owner: String,
        id: String,
    ) -> oneshot::Receiver<Result<Option<Mail>>> {
        self.run(move |db| {
            let raw: Option<String> = db
                .query_row(
                    "SELECT payload FROM messages WHERE account=? AND id=?",
                    params![owner, id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(raw) = raw else { return Ok(None) };
            let mut mail: Mail = serde_json::from_str(&raw)?;
            mail.owner = owner;
            Ok(
                (mail.folder == owl_core::model::Folder::Inbox && (!spam_only || mail.can_scan()))
                    .then_some(mail),
            )
        })
    }
    /// 等待先前排队的存储操作完成。
    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.jobs
            .send(Box::new(move |_, _, _| {
                let _ = tx.send(());
            }))
            .map_err(|_| anyhow!("数据库已关闭"))?;
        rx.recv()?;
        Ok(())
    }
}
/// 恢复邮箱范围内的本地邮件。
fn read(db: &Connection, profiles: &Profiles) -> Result<Vec<Mail>> {
    let mut stmt = db.prepare("SELECT payload FROM messages WHERE account=?")?;
    let mut list = vec![];
    for a in profiles.accounts.iter().filter(|a| profiles.includes(a)) {
        let key = a.key();
        let mut rows = stmt.query([&key])?;
        while let Some(row) = rows.next()? {
            let mut m = serde_json::from_str::<Mail>(&row.get::<_, String>(0)?)?;
            m.owner = key.clone();
            list.push(m);
        }
    }
    list.sort_by_key(|m| std::cmp::Reverse(m.time));
    Ok(list)
}
/// 复用偏好表，旧的单邮箱配置与新列表在同一个事务中交接。
fn persist_profiles(tx: &Connection, profiles: &Profiles) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO preferences VALUES('profiles',?)",
        [serde_json::to_string(profiles)?],
    )?;
    link::discard_disabled(tx, profiles)?;
    // 移除账号后再添加同一地址，只继承全局设置。停用保留限制。
    if let Some(raw) = tx
        .query_row(
            "SELECT value FROM preferences WHERE key='ai_config'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        && let Ok(mut config) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        let mut changed = false;
        for path in ["/access/mailboxes", "/access/controls/owners"] {
            if let Some(boxes) = config
                .pointer_mut(path)
                .and_then(serde_json::Value::as_object_mut)
            {
                let n = boxes.len();
                boxes.retain(|key, _| profiles.accounts.iter().any(|a| a.key() == *key));
                changed |= n != boxes.len();
            }
        }
        if changed {
            tx.execute(
                "UPDATE preferences SET value=? WHERE key='ai_config'",
                [serde_json::to_string(&config)?],
            )?;
        }
    }
    tx.execute("DELETE FROM preferences WHERE key='active'", [])?;
    let queued = tx
        .prepare("SELECT account FROM skill_queue UNION SELECT account FROM approvals")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for owner in queued {
        if !profiles.can_process(&owner) {
            tx.execute("DELETE FROM approvals WHERE account=?", [&owner])?;
            tx.execute("DELETE FROM skill_queue WHERE account=?", [owner])?;
        }
    }
    Ok(())
}

/// 按邮箱和邮件编号持久化内容。
fn write(tx: &Connection, a: &Account, mails: &[Mail], sync: bool) -> Result<usize> {
    let mut added = 0;
    for m in mails {
        let sql = if sync {
            "INSERT OR IGNORE INTO messages SELECT ?1,?2,?3 WHERE NOT EXISTS
                (SELECT 1 FROM provider_locations WHERE account=?1 AND download_id=?2)"
        } else {
            "INSERT INTO messages VALUES(?,?,?) ON CONFLICT(account,id) DO UPDATE SET payload=
                CASE WHEN json_extract(messages.payload,'$.security') IS NOT NULL
                THEN json_set(excluded.payload,'$.security',json_extract(messages.payload,'$.security'))
                ELSE excluded.payload END"
        };
        if tx.execute(sql, params![a.key(), m.id, serde_json::to_string(m)?])? == 0 {
            continue;
        }
        added += 1;
        for f in &m.files {
            if let Some(bytes) = &f.bytes {
                tx.execute(
                    "INSERT OR IGNORE INTO files VALUES(?,?)",
                    params![f.id, bytes.as_slice()],
                )?;
            }
        }
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::Folder;
    /// 全部停用或只有旧占位账号时不可发信。
    #[test]
    fn no_sender_when_all_disabled_or_only_legacy_placeholder_remains() -> Result<()> {
        let mut p: Profiles = serde_json::from_value(serde_json::json!({
            "accounts":[Account::default()], "active":0, "unified":false
        }))?;
        p.restore_accounts()?;
        assert!(p.accounts.is_empty() && p.current().is_none());
        let first = p.upsert(
            None,
            Account {
                email: "first@example.com".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(first, 0);
        p.toggle(first)?;
        p.restore_accounts()?;
        assert!(p.current().is_none() && p.sender(first).is_none());
        assert_eq!(p.enabled().count(), 0);
        p.toggle(first)?;
        assert_eq!(p.current().unwrap().email, "first@example.com");
        Ok(())
    }

    /// 首次使用保持空白，升级移除占位身份并保留历史数据。
    #[test]
    fn first_run_is_empty_and_legacy_placeholder_is_retired_without_deleting_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, profiles, rows) = Store::open(&path)?;
        assert!(rows.is_empty() && profiles.accounts.is_empty() && profiles.current().is_none());
        drop(db);
        let conn = Connection::open(&path)?;
        let local = Account::default();
        let work = Account {
            email: "work@example.invalid".into(),
            ..Default::default()
        };
        let life = Account {
            email: "life@example.invalid".into(),
            ..Default::default()
        };
        let legacy = serde_json::json!({"accounts":[local,work,life],"active":2,"unified":false,"vault":{(life.key()):"index-only"}});
        conn.execute(
            "UPDATE preferences SET value=? WHERE key='profiles'",
            [legacy.to_string()],
        )?;
        for a in [&local, &work, &life] {
            let mut mail = Mail::draft(a);
            mail.files.push(File::new("draft.txt", vec![1, 2, 3]));
            write(&conn, a, &[mail], false)?;
        }
        drop(conn);
        for _ in 0..2 {
            let (db, p, mails) = Store::open(&path)?;
            assert_eq!(p.accounts.len(), 2);
            assert_eq!(p.current().unwrap().email, life.email);
            assert_eq!(p.vault[&life.key()], "index-only");
            assert_eq!(mails.len(), 1);
            assert_eq!(mails[0].owner, life.key());
            drop(db);
        }
        let conn = Connection::open(&path)?;
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0))?,
            3
        );
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))?,
            3
        );
        Ok(())
    }

    /// 邮件编号只能在所属邮箱内去重。
    #[test]
    fn account_isolation_and_uid_deduplication() -> Result<()> {
        let (store, empty, initial) = Store::open(Path::new(":memory:"))?;
        let a = Account {
            email: "a@example.com".into(),
            imap: "imap.example.com".into(),
            smtp: "smtp.example.com".into(),
        };
        let profiles = Profiles::from_legacy(a.clone());
        let mut m = Mail {
            id: "imap-7-9".into(),
            ..Mail::default()
        };
        let old = m.clone();
        assert_eq!(
            store
                .activate(profiles.clone(), vec![m.clone()])
                .blocking_recv()??
                .len(),
            1
        );
        m.folder = Folder::Archive;
        store.put(&a, &m).blocking_recv()??;
        let rows = store.activate(profiles, vec![old]).blocking_recv()??;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].folder, Folder::Archive);
        assert_eq!(
            store.activate(empty, vec![]).blocking_recv()??.len(),
            initial.len()
        );
        Ok(())
    }
    /// 排版缓存往返不能覆盖纯文本。
    #[test]
    fn reading_layout_round_trips_without_replacing_plain_text() -> Result<()> {
        use owl_core::model::reading::{Body, Node, Run};
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.sqlite");
        let (store, _, _) = Store::open(&path)?;
        let a = Profiles::from_legacy(Account {
            email: "draft@example.invalid".into(),
            ..Default::default()
        });
        store.activate(a.clone(), vec![]).blocking_recv()??;
        let mut m = Mail {
            id: "imap-2-9".into(),
            body: "Plain alternative".into(),
            ..Default::default()
        };
        let legacy = serde_json::to_value(&m)?;
        assert!(legacy.get("reading").is_none() && legacy.get("web").is_none());
        assert!(serde_json::from_value::<Mail>(legacy)?.reading.is_none());
        m.reading = Some(
            Body::Html(vec![Node::Line(vec![Run {
                anchor: None,
                font: Default::default(),
                text: "Formatted".into(),
                href: None,
            }])])
            .into(),
        );
        m.web = Some(
            owl_core::model::reading::WebDocument {
                version: 1,
                markup: "<p>previous</p>".into(),
                images: vec![],
            }
            .into(),
        );
        store.put(a.current().unwrap(), &m).blocking_recv()??;
        m.owner = a.current().unwrap().key();
        m.web = Some(
            owl_core::model::reading::WebDocument {
                version: owl_core::model::reading::WebDocument::VERSION,
                markup: "<p>Formatted</p>".into(),
                images: vec![],
            }
            .into(),
        );
        let mut other = m.clone();
        other.message_id = "mismatch".into();
        assert!(!store.cache_reading(&other).blocking_recv()??);
        assert!(store.cache_reading(&m).blocking_recv()??);
        assert!(!store.cache_reading(&m).blocking_recv()??);
        drop(store);
        let (_, _, rows) = Store::open(&path)?;
        let stored = rows.iter().find(|r| r.id == m.id).unwrap();
        assert_eq!(stored.display_body(), "Plain alternative");
        assert_eq!(stored.web.as_ref().unwrap().markup, "<p>Formatted</p>");
        assert!(
            matches!(stored.reading.as_deref(),Some(Body::Html(nodes)) if matches!(&nodes[0],Node::Line(runs) if runs[0].text=="Formatted"))
        );
        Ok(())
    }

    /// 更新布局时保留邮件状态并拒绝已替换的内容。
    #[test]
    fn conditional_layout_upgrade_preserves_mail_state_and_refuses_replaced_content() -> Result<()>
    {
        use owl_core::model::{
            Folder,
            reading::{Body, LAYOUT_VERSION, Node, WebDocument},
        };
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.sqlite");
        let (store, _, _) = Store::open(&path)?;
        let a = Profiles::from_legacy(Account {
            email: "test@example.invalid".into(),
            ..Default::default()
        });
        store.activate(a.clone(), vec![]).blocking_recv()??;
        let account = a.current().unwrap();
        let mut m = Mail {
            owner: account.key(),
            id: "imap-2-9".into(),
            message_id: "fixed".into(),
            body: "original".into(),
            web: Some(
                WebDocument {
                    version: 2,
                    markup: "<hr>".into(),
                    images: vec![],
                }
                .into(),
            ),
            reading: Some(Body::Html(vec![Node::Divider]).into()),
            ..Default::default()
        };
        let pending = m.clone();
        m.starred = true;
        m.unread = true;
        m.folder = Folder::Archive;
        store.put(account, &m).blocking_recv()??;
        let mut replaced = pending.clone();
        std::sync::Arc::make_mut(replaced.web.as_mut().unwrap())
            .markup
            .push(' ');
        assert!(!store.upgrade_layout(&replaced).blocking_recv()??);
        assert!(store.upgrade_layout(&pending).blocking_recv()??);
        assert!(!store.upgrade_layout(&pending).blocking_recv()??);
        drop(store);
        let (_, _, rows) = Store::open(&path)?;
        let row = rows.iter().find(|r| r.id == m.id).unwrap();
        assert_eq!(row.layout_version, LAYOUT_VERSION);
        assert!(
            row.unread && row.starred && row.folder == Folder::Archive && row.body == "original"
        );
        Ok(())
    }

    /// 草稿重开后保留内嵌索引、格式和链接。
    #[test]
    fn composed_draft_keeps_inline_index_style_and_link_on_restart() -> Result<()> {
        use owl_core::model::reading::{Body, Font, ImageSource, Node, Run};
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.sqlite");
        let (store, _, _) = Store::open(&path)?;
        let a = Profiles::from_legacy(Account {
            email: "draft@example.invalid".into(),
            ..Default::default()
        });
        store.activate(a.clone(), vec![]).blocking_recv()??;
        let mut m = Mail::draft(a.current().unwrap());
        m.body = "活动说明 <https://example.com/>".into();
        m.files.push(File::new("inline.png", vec![1, 2, 3]));
        m.reading = Some(
            Body::Html(vec![
                Node::Line(vec![Run {
                    anchor: None,
                    href: Some("https://example.com/".into()),
                    font: Font {
                        bold: true,
                        ..Font::default()
                    },
                    text: "活动说明".into(),
                }]),
                Node::Image {
                    index: 0,
                    source: ImageSource::Embedded,
                    width: None,
                    height: None,
                    alt: String::new(),
                },
            ])
            .into(),
        );
        store
            .save_draft(a.current().unwrap(), &m)
            .blocking_recv()??;
        drop(store);
        let (store, _, rows) = Store::open(&path)?;
        let row = rows.iter().find(|row| row.id == m.id).unwrap();
        assert_eq!(row.body, m.body);
        assert_eq!(
            serde_json::to_value(&row.reading)?,
            serde_json::to_value(&m.reading)?
        );
        assert_eq!(
            store.data(row.files[0].clone()).blocking_recv()??,
            vec![1, 2, 3]
        );
        Ok(())
    }

    /// 草稿附件跨重启可用。
    #[test]
    fn draft_attachments_survive_restart() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.sqlite");
        let (store, _, _) = Store::open(&path)?;
        let a = Profiles::from_legacy(Account {
            email: "draft@example.invalid".into(),
            ..Default::default()
        });
        store.activate(a.clone(), vec![]).blocking_recv()??;
        let mut m = Mail::draft(a.current().unwrap());
        m.files.push(File::new("draft.bin", vec![2, 3, 0, 8]));
        store.put(a.current().unwrap(), &m).blocking_recv()??;
        drop(store);
        let (store, _, rows) = Store::open(&path)?;
        let row = rows.iter().find(|r| r.id == m.id).unwrap();
        assert_eq!(row.folder, Folder::Drafts);
        assert!(row.files[0].bytes.is_none());
        assert_eq!(
            store.data(row.files[0].clone()).blocking_recv()??,
            [2, 3, 0, 8]
        );
        Ok(())
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    /// 构造具有独立身份的测试邮箱。
    fn account(name: &str) -> Account {
        Account {
            email: format!("{name}@example.com"),
            imap: "imap.example.com".into(),
            smtp: "smtp.example.com".into(),
        }
    }

    /// 手动/实时重复通知只产生一个新增结果；凭据、路由或启用状态变化时拒绝迟到批次。
    #[test]
    fn recheck_delivery_binding_before_ingest() -> Result<()> {
        let (db, _, _) = Store::open(std::path::Path::new(":memory:"))?;
        let a = account("delivery");
        let mut profiles = Profiles::from_legacy(a.clone());
        profiles.vault.insert(a.key(), "test".into());
        db.activate(profiles.clone(), vec![]).blocking_recv()??;
        let put = |id: &str, credential: &str, route| {
            db.ingest_checked(
                a.clone(),
                vec![Mail {
                    id: id.into(),
                    ..Default::default()
                }],
                Some((credential.into(), route)),
            )
            .blocking_recv()
            .unwrap()
        };
        use owl_core::network::Route;
        assert_eq!(put("imap-9-1", "test", Route::Direct)?.len(), 1);
        assert!(put("imap-9-1", "test", Route::Direct)?.is_empty());
        assert!(put("imap-9-2", "stale", Route::Direct).is_err());
        assert!(put("imap-9-2", "test", Route::System).is_err());
        profiles.toggle(0)?;
        db.activate(profiles, vec![]).blocking_recv()??;
        assert!(put("imap-9-2", "test", Route::Direct).is_err());
        assert_eq!(db.known(&a).blocking_recv()??.len(), 1);
        Ok(())
    }

    /// 升级保留旧账号与邮件。
    #[test]
    fn legacy_account_and_mail_survive_upgrade() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("legacy.sqlite");
        let legacy = account("legacy");
        {
            let db = Connection::open(&path)?;
            db.execute_batch(include_str!("../../../migrations/001.sql"))?;
            db.execute(
                "INSERT INTO preferences VALUES('active',?)",
                [serde_json::to_string(&legacy)?],
            )?;
            write(&db, &legacy, &[Mail::draft(&legacy)], false)?;
        }
        let (store, profiles, rows) = Store::open(&path)?;
        assert_eq!(profiles.accounts.len(), 1);
        assert!(profiles.current() == Some(&legacy));
        assert!(store.sessions().blocking_recv()??.is_empty());
        assert_eq!(rows[0].from, legacy.email);
        drop(store);
        let (_, profiles, rows) = Store::open(&path)?;
        assert_eq!(profiles.accounts.len(), 1);
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    /// 断网时允许切换、编辑和移除账号。
    #[test]
    fn offline_switch_restart_edit_and_remove() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("multi.sqlite");
        let (store, mut profiles, _) = Store::open(&path)?;
        let a = profiles.upsert(None, account("first"))?;
        let b = profiles.upsert(None, account("second"))?;
        for (index, subject) in [(a, "第一封"), (b, "第二封")] {
            profiles.select(index)?;
            let mut draft = Mail::draft(profiles.current().unwrap());
            assert_eq!(draft.from, profiles.accounts[index].email);
            draft.subject = subject.into();
            draft.id = "same-id".into();
            store
                .put(profiles.current().unwrap(), &draft)
                .blocking_recv()??;
            let inbox = store.activate(profiles.clone(), vec![]).blocking_recv()??;
            assert_eq!(inbox.len(), 1);
            assert_eq!(inbox[0].subject, subject);
        }
        drop(store);
        let (store, mut profiles, mails) = Store::open(&path)?;
        assert_eq!(profiles.active, b);
        assert_eq!(mails[0].subject, "第二封");
        let mut updated = profiles.current().unwrap().clone();
        updated.smtp = "mail.example.com:587".into();
        profiles.upsert(Some(b), updated)?;
        profiles.remove(a)?;
        assert_eq!(profiles.current().unwrap().email, "second@example.com");
        assert_eq!(
            store.activate(profiles.clone(), vec![]).blocking_recv()??[0].subject,
            "第二封"
        );
        profiles.remove(profiles.active)?;
        assert!(profiles.current().is_none());
        store.activate(profiles, vec![]).blocking_recv()??;
        drop(store);
        let (store, mut profiles, _) = Store::open(&path)?;
        assert!(profiles.accounts.is_empty());
        let restored = profiles.upsert(None, account("first"))?;
        profiles.select(restored)?;
        assert_eq!(
            store.activate(profiles, vec![]).blocking_recv()??[0].subject,
            "第一封"
        );
        Ok(())
    }

    /// 聚合视图区分相同编号并恢复启用状态。
    #[test]
    fn unified_inbox_scopes_duplicate_uids_and_remembers_enabled_accounts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("unified.sqlite");
        let (db, mut p, _) = Store::open(&path)?;
        let a = p.upsert(None, account("a"))?;
        let b = p.upsert(None, account("b"))?;
        let c = p.upsert(None, account("c"))?;
        p.vault
            .insert(p.accounts[c].key(), "opaque-reference".into());
        p.toggle(c)?;
        assert!(p.sender(c).is_none());
        assert!(p.select(c).is_err());
        for i in [a, b, c] {
            let mail = Mail {
                id: "imap-7-9".into(),
                time: i as i64,
                from: "user@example.com".into(),
                ..Default::default()
            };
            db.ingest(p.accounts[i].clone(), vec![mail])
                .blocking_recv()??;
        }
        let mut rows = db.activate(p.clone(), vec![]).blocking_recv()??;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].owner, p.accounts[b].key());
        assert_eq!(rows[1].owner, p.accounts[a].key());
        rows[0].starred = true;
        let owner = p.owner(&rows[0]).unwrap();
        db.put(owner, &rows[0]).blocking_recv()??;
        let reply = rows[0].response(owner, false);
        assert_eq!(reply.from, p.accounts[b].email);
        assert_eq!(reply.to, "user@example.com");
        drop(db);
        let (db, mut p, rows) = Store::open(&path)?;
        assert!(p.unified);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].starred && !rows[1].starred);
        assert!(p.sender(c).is_none());
        assert_eq!(p.vault[&p.accounts[c].key()], "opaque-reference");
        p.select(a)?;
        assert!(p.sender(b).is_some());
        assert_eq!(db.activate(p.clone(), vec![]).blocking_recv()??.len(), 1);
        p.toggle(c)?;
        assert_eq!(db.activate(p.clone(), vec![]).blocking_recv()??.len(), 3);
        let mut changed = p.accounts[c].clone();
        changed.smtp = "another.example.com".into();
        p.upsert(Some(c), changed)?;
        assert!(p.vault.is_empty());
        Ok(())
    }

    /// 局部筛选跨重启且不影响其他邮箱同步。
    #[test]
    fn subset_survives_restart_and_does_not_disable_other_accounts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("picker.sqlite");
        let (db, mut p, _) = Store::open(&path)?;
        for name in ["work", "life", "studio", "extra"] {
            let a = account(name);
            p.upsert(None, a.clone())?;
            db.ingest(
                a,
                vec![Mail {
                    id: "same".into(),
                    ..Default::default()
                }],
            )
            .blocking_recv()??;
        }
        p.toggle(3)?;
        assert!(p.toggle_visible(3).is_err());
        assert!(p.toggle_visible(99).is_err());
        p.toggle_visible(0)?;
        assert_eq!(p.active, 1);
        assert_eq!(p.visible_count(), 2);
        assert!(!p.all_selected());
        assert!(p.sender(0).is_some());
        assert_eq!(p.enabled().count(), 3);
        let rows = db.activate(p, vec![]).blocking_recv()??;
        assert_eq!(rows.len(), 2);
        drop(db);
        let (_, mut p, rows) = Store::open(&path)?;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|m| m.owner != account("work").key()));
        assert_eq!(p.visible_count(), 2);
        p.toggle_visible(1)?;
        assert_eq!(p.active, 2);
        assert!(!p.unified);
        assert!(p.toggle_visible(2).is_err());
        assert_eq!(p.visible_count(), 1);
        p.toggle_visible(0)?;
        p.toggle_visible(1)?;
        assert!(p.all_selected());
        p.select(2)?;
        assert_eq!(p.visible_count(), 1);
        p.all();
        assert_eq!(p.visible_count(), 3);
        Ok(())
    }

    /// 账号编辑、停用和删除时更新筛选范围。
    #[test]
    fn partial_selection_follows_edit_disable_and_remove() -> Result<()> {
        let mut p = Profiles::from_legacy(Account::default());
        for name in ["a", "b", "c", "d"] {
            p.upsert(None, account(name))?;
        }
        p.toggle_visible(1)?;
        p.upsert(Some(2), account("renamed"))?;
        assert!(p.includes(&account("renamed")));
        p.remove(0)?;
        assert_eq!(p.visible_count(), 2);
        assert_eq!(p.current().unwrap().email, "renamed@example.com");
        p.toggle(1)?;
        assert_eq!(p.visible_count(), 1);
        assert_eq!(p.current().unwrap().email, "d@example.com");
        Ok(())
    }

    /// 切换发件账号时携带草稿及附件。
    #[test]
    fn switching_sender_moves_draft_and_preserves_attachment() -> Result<()> {
        let (db, mut p, _) = Store::open(Path::new(":memory:"))?;
        let a = account("a");
        let b = account("b");
        p.upsert(None, a.clone())?;
        p.upsert(None, b.clone())?;
        let mut draft = Mail::draft(&a);
        draft.files.push(File::new("data.txt", vec![1, 2, 3]));
        db.save_draft(&a, &draft).blocking_recv()??;
        let mut saved = db
            .activate(p.clone(), vec![])
            .blocking_recv()??
            .pop()
            .unwrap();
        assert!(saved.files[0].bytes.is_none());
        assert!(db.save_draft(&b, &saved).blocking_recv()?.is_err());
        saved.from = b.email.clone();
        db.save_draft(&b, &saved).blocking_recv()??;
        let rows = db.activate(p, vec![]).blocking_recv()??;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].owner, b.key());
        assert_eq!(rows[0].from, b.email);
        assert_eq!(
            db.data(rows[0].files[0].clone()).blocking_recv()??,
            [1, 2, 3]
        );
        Ok(())
    }

    /// 自定义图标可恢复且不改变凭据。
    #[test]
    fn custom_icons_survive_restart_and_never_change_credentials() -> Result<()> {
        use owl_core::model::{CUSTOM, MailGlyph, MailIcon, MailProvider, MailTone};
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("icons.sqlite");
        let (db, mut p, _) = Store::open(&path)?;
        let (a, mut b) = (account("work"), account("private"));
        let work = MailIcon {
            glyph: MailGlyph::Work,
            tone: MailTone::Blue,
        };
        let home = MailIcon {
            glyph: MailGlyph::Home,
            tone: MailTone::Teal,
        };
        let i = p.save_provider(None, a.clone(), CUSTOM, Default::default())?;
        let j = p.save_provider(None, b.clone(), CUSTOM, home)?;
        p.vault.insert(a.key(), "keep".into());
        p.save_provider(Some(i), a.clone(), CUSTOM, work)?;
        db.activate(p, vec![]).blocking_recv()??;
        drop(db);
        let (_, mut p, _) = Store::open(&path)?;
        assert_eq!(p.custom_icon(&a), work);
        assert_eq!(p.custom_icon(&b), home);
        assert_eq!(p.vault[&a.key()], "keep");
        p.save_provider(Some(i), a.clone(), CUSTOM, Default::default())?;
        assert_eq!(p.custom_icon(&a), MailIcon::default());
        assert_eq!(p.vault[&a.key()], "keep");
        let old = b.clone();
        b.imap = "imap.changed.invalid".into();
        p.save_provider(Some(j), b.clone(), CUSTOM, home)?;
        assert_eq!(p.custom_icon(&old), MailIcon::default());
        assert_eq!(p.custom_icon(&b), home);
        p.save_provider(Some(j), b.clone(), MailProvider::by_id("qq").unwrap(), home)?;
        assert_eq!(p.custom_icon(&b), MailIcon::default());
        p.save_provider(Some(j), b.clone(), CUSTOM, work)?;
        p.remove(j)?;
        assert_eq!(p.custom_icon(&b), MailIcon::default());
        Ok(())
    }
    /// 编辑主机后保留服务商设置。
    #[test]
    fn provider_follows_account_after_restart_and_custom_host_edit() -> Result<()> {
        use owl_core::model::{CUSTOM, MailProvider};
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("providers.sqlite");
        let (db, mut profiles, _) = Store::open(&file)?;
        let mut a = account("work");
        let brand = MailProvider::by_id("tencent").unwrap();
        let i = profiles.save_provider(None, a.clone(), brand, Default::default())?;
        profiles.vault.insert(a.key(), "test-reference".into());
        profiles.save_provider(Some(i), a.clone(), brand, Default::default())?;
        assert_eq!(profiles.vault[&a.key()], "test-reference");
        a.imap = "imap.company.example:993".into();
        profiles.save_provider(Some(i), a.clone(), brand, Default::default())?;
        assert!(profiles.vault.is_empty());
        db.activate(profiles, vec![]).blocking_recv()??;
        drop(db);
        let (_, mut restored, _) = Store::open(&file)?;
        assert_eq!(restored.provider(&a), brand);
        assert_eq!(restored.accounts[i].imap, a.imap);
        restored.remove(i)?;
        restored.upsert(None, a.clone())?;
        assert_eq!(restored.provider(&a), CUSTOM);
        Ok(())
    }
    /// 旧配置通过两个主机识别服务商且不改凭据。
    #[test]
    fn old_accounts_detect_provider_from_both_hosts_without_changing_credentials() -> Result<()> {
        use owl_core::model::CUSTOM;
        let mut a = account("old");
        a.imap = "IMAP.GMAIL.COM".into();
        a.smtp = "smtp.gmail.com:587".into();
        let legacy = serde_json::json!({"accounts":[Account::default(),a],"active":1,"vault":{(a.key()):"saved"}});
        let mut profiles: Profiles = serde_json::from_value(legacy)?;
        assert_eq!(profiles.provider(&a).id, "gmail");
        assert_eq!(profiles.accounts[1].smtp, "smtp.gmail.com:587");
        profiles.save_provider(Some(1), a.clone(), CUSTOM, Default::default())?;
        assert_eq!(profiles.provider(&a), CUSTOM);
        assert_eq!(profiles.vault[&a.key()], "saved");
        a.smtp = "smtp.gmail.com.example".into();
        assert_eq!(profiles.provider(&a), CUSTOM);
        Ok(())
    }
    /// 旧版缺省选择全部账号且不生成凭据。
    #[test]
    fn previous_profiles_default_to_all_without_credentials() -> Result<()> {
        let legacy = serde_json::json!({"accounts":[Account::default(),account("a"),account("b")],"active":1});
        let mut p: Profiles = serde_json::from_value(legacy)?;
        p.restore_accounts()?;
        assert!(p.unified);
        assert_eq!(p.enabled().count(), 2);
        assert!(p.vault.is_empty());
        Ok(())
    }

    /// 阻止重复账号并允许编辑首个配置。
    #[test]
    fn duplicate_guard_and_first_account_is_editable() -> Result<()> {
        let mut profiles = Profiles::from_legacy(account("first"));
        assert!(profiles.upsert(None, account("FIRST")).is_err());
        profiles.upsert(Some(0), account("another"))?;
        assert!(profiles.remove(1).is_err());
        assert!(profiles.select(99).is_err());
        assert_eq!(profiles.active, 0);
        assert_eq!(profiles.accounts.len(), 1);
        Ok(())
    }

    /// 切换失败保留已存身份。
    #[test]
    fn failed_switch_does_not_change_saved_identity() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("rollback.sqlite");
        let (store, mut profiles, _) = Store::open(&path)?;
        let i = profiles.upsert(None, account("broken"))?;
        profiles.select(i)?;
        Connection::open(&path)?.execute(
            "INSERT INTO messages VALUES(?, 'bad', 'not json')",
            [profiles.current().unwrap().key()],
        )?;
        assert!(store.activate(profiles, vec![]).blocking_recv()?.is_err());
        drop(store);
        let (_, loaded, _) = Store::open(&path)?;
        assert!(loaded.current().is_none());
        Ok(())
    }
}

/// 为存储测试准备独立数据库。
#[cfg(test)]
fn fixture_store(path: &Path) -> Result<(Store, Profiles, Vec<Mail>)> {
    let (db, mut p, _) = Store::open(path)?;
    p.upsert(
        None,
        Account {
            email: "test@example.invalid".into(),
            ..Default::default()
        },
    )?;
    let mails = db
        .activate(p.clone(), owl_core::sample::letters())
        .blocking_recv()??;
    Ok((db, p, mails))
}

#[cfg(test)]
mod ai_tests;
