//! 两个 SQLite 快照都就绪后才发布位置。旧版自定义目录的日志留在默认目录，直到用户确认迁移。
use super::*;
use crate::diagnostics::Journal;
use rusqlite::OpenFlags;

pub(super) const LOG: &str = "runtime.sqlite";
pub(super) const LOG_FILES: [&str; 4] = [
    LOG,
    "runtime.sqlite-wal",
    "runtime.sqlite-shm",
    "runtime.sqlite-journal",
];
const MARK: &str = "storage_runtime_local";

fn marked(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 FROM preferences WHERE key=? AND value='true'")?
        .exists([MARK])?)
}
fn mark(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO preferences VALUES(?, 'true')",
        [MARK],
    )?;
    Ok(())
}
pub(crate) fn emergency_dir(root: &Path) -> Option<PathBuf> {
    let home: PathBuf = serde_json::from_slice(&fs::read(root.join(CONFIG)).ok()?).ok()?;
    if !home.is_absolute() || !home.join(LOG).is_file() {
        return None;
    }
    let db = Connection::open_with_flags(home.join(DB), OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    marked(&db).ok()?.then_some(home)
}

fn vacant(dir: &Path, names: &[&str]) -> Result<()> {
    for name in names {
        ensure!(
            dir.join(name)
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "目标目录已有 {name} 或无法访问，不会覆盖原文件"
        );
    }
    Ok(())
}

// 只回滚本次通过 persist_noclobber 新建的文件，不删除目录或其他文件。
struct Staged {
    db: Option<Connection>,
    path: PathBuf,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(db) = self.db.take() {
            drop(db);
            let _ = fs::remove_file(&self.path);
        }
    }
}
impl Staged {
    fn new(source: &Connection, dir: &Path, name: &str) -> Result<Self> {
        let temp = NamedTempFile::new_in(dir)?.into_temp_path();
        source
            .execute(
                "VACUUM INTO ?",
                [temp.to_str().context("存储路径编码无效")?],
            )
            .with_context(|| format!("创建 {name} 快照失败，请检查磁盘空间和写入权限"))?;
        {
            let copy = Connection::open_with_flags(&temp, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            ensure!(
                copy.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
                "{name} 校验失败"
            );
            if name == DB {
                mark(&copy)?;
            }
        }
        OpenOptions::new().write(true).open(&temp)?.sync_all()?;
        let path = dir.join(name);
        temp.persist_noclobber(&path)
            .context("目标文件已存在或不可写")?;
        let opened = (|| -> Result<Connection> {
            let copy = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            if name == DB {
                copy.execute_batch("PRAGMA journal_mode=WAL;")?;
            } else {
                crate::diagnostics::configure(&copy)?;
                copy.prepare("SELECT id,at,code,reason,mailbox,version,system FROM events")?;
            }
            Ok(copy)
        })();
        let db = opened.inspect_err(|_| {
            let _ = fs::remove_file(&path);
        })?;
        Ok(Self { db: Some(db), path })
    }
    fn publish(mut self) -> Connection {
        self.db.take().unwrap()
    }
}

impl Location {
    pub(crate) fn journal_dir(&self, db: &Connection) -> Result<&Path> {
        Ok(if self.home == self.root || marked(db)? {
            &self.home
        } else {
            &self.root
        })
    }
    pub(super) fn relocate(
        &mut self,
        db: &mut Connection,
        journal: &mut Journal,
        dir: &Path,
    ) -> Result<String> {
        let target = dir.canonicalize().context("无法访问所选目录")?;
        let old_log = self.journal_dir(db)?.to_path_buf();
        let mail_move = target != self.home;
        let log_move = target != old_log;
        ensure!(
            target.is_dir() && (mail_move || log_move),
            "请选择其他文件夹"
        );
        let guard = (mail_move && target != self.root)
            .then(|| lock(&target))
            .transpose()?;
        ensure!(
            target == self.root || !target.join(CONFIG).try_exists()?,
            "目标目录已有 Owl 配置"
        );
        let mut obsolete = Vec::new();
        for (moving, src, name, files) in [
            (mail_move, &self.home, DB, DB_FILES),
            (log_move, &old_log, LOG, LOG_FILES),
        ] {
            if moving {
                vacant(&target, &files)?;
                let old = src.join(name);
                ensure!(
                    old.is_file() && !old.is_symlink(),
                    "原 {name} 路径异常，迁移已取消"
                );
                obsolete.push(old);
            }
        }
        ensure!(
            !journal.temporary,
            "运行日志当前仅在内存中，恢复日志目录后再迁移"
        );
        let log = journal.connection()?;
        let mail_copy = mail_move
            .then(|| Staged::new(db, &target, DB))
            .transpose()?;
        let log_copy = log_move
            .then(|| Staged::new(log, &target, LOG))
            .transpose()?;
        if !mail_move {
            mark(db)?;
        } else if target == self.root {
            fs::remove_file(self.root.join(CONFIG)).context("恢复默认位置失败")?;
        } else {
            let mut pointer = NamedTempFile::new_in(&self.root)?;
            serde_json::to_writer(&mut pointer, &target)?;
            pointer.as_file().sync_all()?;
            pointer
                .persist(self.root.join(CONFIG))
                .context("保存存储位置失败")?;
        }
        if let Some(copy) = log_copy {
            *log = copy.publish();
        }
        if let Some(copy) = mail_copy {
            *db = copy.publish();
        }
        let failed: Vec<_> = obsolete
            .into_iter()
            .filter(|p| fs::remove_file(p).is_err())
            .map(|p| p.display().to_string())
            .collect();
        if mail_move {
            self.home = target;
            self.target_lock = guard;
        }
        Ok(if failed.is_empty() {
            "迁移完成，邮件和运行日志已统一存放".into()
        } else {
            format!("已切换，未能移除旧副本 · {}", failed.join("、"))
        })
    }
}
