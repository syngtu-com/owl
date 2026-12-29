//! 两个 SQLite 快照都就绪后才发布位置。旧版自定义目录的日志留在默认目录，直到用户确认迁移。
//! @author Andersen
use super::*;
use crate::diagnostics::Journal;
use rusqlite::OpenFlags;

/// 本机诊断数据库名称。
pub(super) const LOG: &str = "runtime.sqlite";
/// 诊断库及附属事务文件。
pub(super) const LOG_FILES: [&str; 4] = [
    LOG,
    "runtime.sqlite-wal",
    "runtime.sqlite-shm",
    "runtime.sqlite-journal",
];
/// 记录日志是否随邮件迁移的标记。
const MARK: &str = "storage_runtime_local";

/// 检查诊断库是否已随主库迁移。
fn marked(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 FROM preferences WHERE key=? AND value='true'")?
        .exists([MARK])?)
}
/// 写入诊断目录已迁移的状态。
fn mark(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO preferences VALUES(?, 'true')",
        [MARK],
    )?;
    Ok(())
}
/// 启动失败时定位仍可使用的日志目录。
pub(crate) fn emergency_dir(root: &Path) -> Option<PathBuf> {
    let home: PathBuf = serde_json::from_slice(&fs::read(root.join(CONFIG)).ok()?).ok()?;
    if !home.is_absolute() || !home.join(LOG).is_file() {
        return None;
    }
    let db = Connection::open_with_flags(home.join(DB), OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    marked(&db).ok()?.then_some(home)
}

/// 避免迁移覆盖目标目录中已有的数据文件。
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

/// 只回滚本次通过 persist_noclobber 新建的文件，不删除目录或其他文件。
struct Staged {
    /// 迁移期间的数据库快照句柄。
    db: Option<Connection>,
    /// 尚未正式切换的目标位置。
    path: PathBuf,
}
impl Drop for Staged {
    /// 失败时回收尚未交付的快照。
    fn drop(&mut self) {
        if let Some(db) = self.db.take() {
            drop(db);
            let _ = fs::remove_file(&self.path);
        }
    }
}
impl Staged {
    /// 在目标目录准备独立数据库副本。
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
    /// 将验证后的快照切换到正式位置。
    fn publish(mut self) -> Connection {
        self.db.take().unwrap()
    }
}

impl Location {
    /// 兼容早期日志仍保存在初始目录的布局。
    pub(crate) fn journal_dir(&self, db: &Connection) -> Result<&Path> {
        Ok(if self.home == self.root || marked(db)? {
            &self.home
        } else {
            &self.root
        })
    }
    /// 校验文件冲突并原子切换实际存储目录。
    pub(super) fn relocate(
        &mut self,
        db: &mut Connection,
        journal: &mut Journal,
        dir: &Path,
    ) -> Result<(String, bool)> {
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
        Ok((
            if failed.is_empty() {
                "迁移完成，邮件和运行日志已统一存放".into()
            } else {
                format!("已切换，未能移除旧副本 · {}", failed.join("、"))
            },
            !failed.is_empty(),
        ))
    }
}
