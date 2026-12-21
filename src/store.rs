//! 串行 SQLite 工作队列。网络连接与文件选择不占用数据库线程。
use crate::model::{Account, File, Mail, Profiles};
use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::mpsc};
use tokio::sync::oneshot;

pub mod storage;
use storage::Location;
type Job = Box<dyn FnOnce(&mut Connection, &mut Option<Location>) + Send>;
#[derive(Clone)]
pub struct Store(mpsc::Sender<Job>);

impl Store {
    pub fn open_managed(root: &Path) -> Result<(Self, Profiles, Vec<Mail>)> {
        let location = Location::open(root)?;
        Self::start(&location.home.join("mail.sqlite"), Some(location))
    }

    #[cfg(test)]
    pub fn open(path: &Path) -> Result<(Self, Profiles, Vec<Mail>)> {
        Self::start(path, None)
    }

    fn start(path: &Path, mut location: Option<Location>) -> Result<(Self, Profiles, Vec<Mail>)> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL;")?;
        db.execute_batch(include_str!("../migrations/001.sql"))?;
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
        anyhow::ensure!(
            profiles.accounts.first().is_some_and(Account::demo)
                && profiles.active < profiles.accounts.len(),
            "本地邮箱配置无效"
        );
        profiles.restore_view();
        let seed_demo = preference("demo_initialized")?.is_none();
        let tx = db.transaction()?;
        let demo = Account::default();
        if seed_demo
            && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE account=?)",
                [demo.key()],
                |r| r.get::<_, bool>(0),
            )?
        {
            write(&tx, &demo, &crate::sample::letters(), false)?;
        }
        if seed_demo {
            tx.execute("INSERT INTO preferences VALUES('demo_initialized','1')", [])?;
        }
        persist_profiles(&tx, &profiles)?;
        let mails = read(&tx, &profiles)?;
        tx.commit()?;
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("owl-sqlite".into())
            .spawn(move || {
                for job in rx {
                    job(&mut db, &mut location)
                }
                drop(db);
                drop(location);
            })?;
        Ok((Self(tx), profiles, mails))
    }
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        self.dispatch(move |db, _| f(db))
    }
    fn dispatch<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection, &mut Option<Location>) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send(Box::new(move |db, location| {
            let _ = tx.send(f(db, location));
        }));
        rx
    }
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
                m.folder == crate::model::Folder::Drafts && m.from == a.address(),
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
    pub fn ingest(
        &self,
        a: Account,
        mut incoming: Vec<Mail>,
    ) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.run(move |db| {
            let tx = db.transaction()?;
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
            let mut stmt = db.prepare("SELECT id FROM messages WHERE account=?")?;
            Ok(stmt
                .query_map([key], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
    pub fn activate(
        &self,
        profiles: Profiles,
        incoming: Vec<Mail>,
    ) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            persist_profiles(&tx, &profiles)?;
            write(&tx, profiles.current(), &incoming, true)?;
            let mails = read(&tx, &profiles)?;
            tx.commit()?;
            Ok(mails)
        })
    }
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
    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Box::new(move |_, _| {
                let _ = tx.send(());
            }))
            .map_err(|_| anyhow!("数据库已关闭"))?;
        rx.recv()?;
        Ok(())
    }
}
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
    tx.execute("DELETE FROM preferences WHERE key='active'", [])?;
    Ok(())
}

fn write(tx: &Connection, a: &Account, mails: &[Mail], sync: bool) -> Result<usize> {
    let mut added = 0;
    for m in mails {
        let sql = if sync {
            "INSERT OR IGNORE INTO messages VALUES(?,?,?)"
        } else {
            "INSERT OR REPLACE INTO messages VALUES(?,?,?)"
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
    use crate::model::Folder;
    #[test]
    fn account_isolation_and_uid_deduplication() -> Result<()> {
        let (store, demo, examples) = Store::open(Path::new(":memory:"))?;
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
            store.activate(demo, vec![]).blocking_recv()??.len(),
            examples.len()
        );
        Ok(())
    }
    #[test]
    fn draft_attachments_survive_restart() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.sqlite");
        let (store, a, _) = Store::open(&path)?;
        let mut m = Mail::draft(a.current());
        m.files.push(File::new("draft.bin", vec![2, 3, 0, 8]));
        store.put(a.current(), &m).blocking_recv()??;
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
    fn account(name: &str) -> Account {
        Account {
            email: format!("{name}@example.com"),
            imap: "imap.example.com".into(),
            smtp: "smtp.example.com".into(),
        }
    }

    #[test]
    fn legacy_account_and_mail_survive_upgrade() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("legacy.sqlite");
        let legacy = account("legacy");
        {
            let db = Connection::open(&path)?;
            db.execute_batch(include_str!("../migrations/001.sql"))?;
            db.execute(
                "INSERT INTO preferences VALUES('active',?)",
                [serde_json::to_string(&legacy)?],
            )?;
            write(&db, &legacy, &[Mail::draft(&legacy)], false)?;
        }
        let (store, profiles, rows) = Store::open(&path)?;
        assert_eq!(profiles.accounts.len(), 2);
        assert!(profiles.current() == &legacy);
        assert_eq!(rows[0].from, legacy.email);
        drop(store);
        let (_, profiles, rows) = Store::open(&path)?;
        assert_eq!(profiles.accounts.len(), 2);
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    #[test]
    fn offline_switch_restart_edit_and_remove() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("multi.sqlite");
        let (store, mut profiles, _) = Store::open(&path)?;
        let a = profiles.upsert(None, account("first"))?;
        let b = profiles.upsert(None, account("second"))?;
        for (index, subject) in [(a, "第一封"), (b, "第二封")] {
            profiles.select(index)?;
            let mut draft = Mail::draft(profiles.current());
            assert_eq!(draft.from, profiles.accounts[index].email);
            draft.subject = subject.into();
            draft.id = "same-id".into();
            store.put(profiles.current(), &draft).blocking_recv()??;
            let inbox = store.activate(profiles.clone(), vec![]).blocking_recv()??;
            assert_eq!(inbox.len(), 1);
            assert_eq!(inbox[0].subject, subject);
        }
        drop(store);
        let (store, mut profiles, mails) = Store::open(&path)?;
        assert_eq!(profiles.active, b);
        assert_eq!(mails[0].subject, "第二封");
        let mut updated = profiles.current().clone();
        updated.smtp = "mail.example.com:587".into();
        profiles.upsert(Some(b), updated)?;
        profiles.remove(a)?;
        assert_eq!(profiles.current().email, "second@example.com");
        assert_eq!(
            store.activate(profiles.clone(), vec![]).blocking_recv()??[0].subject,
            "第二封"
        );
        profiles.remove(profiles.active)?;
        assert!(profiles.current().demo());
        store.activate(profiles, vec![]).blocking_recv()??;
        drop(store);
        let (store, mut profiles, _) = Store::open(&path)?;
        assert_eq!(profiles.accounts.len(), 1);
        let restored = profiles.upsert(None, account("first"))?;
        profiles.select(restored)?;
        assert_eq!(
            store.activate(profiles, vec![]).blocking_recv()??[0].subject,
            "第一封"
        );
        Ok(())
    }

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
        p.toggle(4)?;
        assert!(p.toggle_visible(4).is_err());
        assert!(p.toggle_visible(0).is_err());
        p.toggle_visible(1)?;
        assert_eq!(p.active, 2);
        assert_eq!(p.visible_count(), 2);
        assert!(!p.all_selected());
        assert!(p.sender(1).is_some());
        assert_eq!(p.enabled().count(), 3);
        let rows = db.activate(p, vec![]).blocking_recv()??;
        assert_eq!(rows.len(), 2);
        drop(db);
        let (_, mut p, rows) = Store::open(&path)?;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|m| m.owner != account("work").key()));
        assert_eq!(p.visible_count(), 2);
        p.toggle_visible(2)?;
        assert_eq!(p.active, 3);
        assert!(!p.unified);
        assert!(p.toggle_visible(3).is_err());
        assert_eq!(p.visible_count(), 1);
        p.toggle_visible(1)?;
        p.toggle_visible(2)?;
        assert!(p.all_selected());
        p.select(0)?;
        assert!(p.current().demo());
        p.toggle_visible(3)?;
        assert_eq!(p.active, 3);
        assert_eq!(p.visible_count(), 1);
        p.all();
        assert_eq!(p.visible_count(), 3);
        Ok(())
    }

    #[test]
    fn partial_selection_follows_edit_disable_and_remove() -> Result<()> {
        let mut p = Profiles::from_legacy(Account::default());
        for name in ["a", "b", "c", "d"] {
            p.upsert(None, account(name))?;
        }
        p.toggle_visible(2)?;
        p.upsert(Some(3), account("renamed"))?;
        assert!(p.includes(&account("renamed")));
        p.remove(1)?;
        assert_eq!(p.visible_count(), 2);
        assert_eq!(p.current().email, "renamed@example.com");
        p.toggle(2)?;
        assert_eq!(p.visible_count(), 1);
        assert_eq!(p.current().email, "d@example.com");
        Ok(())
    }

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

    #[test]
    fn previous_profiles_default_to_all_without_credentials() -> Result<()> {
        let legacy = serde_json::json!({"accounts":[Account::default(),account("a"),account("b")],"active":1});
        let p: Profiles = serde_json::from_value(legacy)?;
        assert!(p.unified);
        assert_eq!(p.enabled().count(), 2);
        assert!(p.vault.is_empty());
        Ok(())
    }

    #[test]
    fn duplicate_guard_and_demo_protection() -> Result<()> {
        let mut profiles = Profiles::from_legacy(account("first"));
        assert!(profiles.upsert(None, account("FIRST")).is_err());
        assert!(profiles.upsert(Some(0), account("another")).is_err());
        assert!(profiles.remove(0).is_err());
        assert!(profiles.select(99).is_err());
        assert_eq!(profiles.active, 1);
        assert_eq!(profiles.accounts.len(), 2);
        Ok(())
    }

    #[test]
    fn failed_switch_does_not_change_saved_identity() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("rollback.sqlite");
        let (store, mut profiles, _) = Store::open(&path)?;
        let i = profiles.upsert(None, account("broken"))?;
        profiles.select(i)?;
        Connection::open(&path)?.execute(
            "INSERT INTO messages VALUES(?, 'bad', 'not json')",
            [profiles.current().key()],
        )?;
        assert!(store.activate(profiles, vec![]).blocking_recv()?.is_err());
        drop(store);
        let (_, loaded, _) = Store::open(&path)?;
        assert!(loaded.current().demo());
        Ok(())
    }
}
