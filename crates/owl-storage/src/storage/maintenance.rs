//! 用户选择的维护范围。任何自动策略都不能删除邮件、会话、授权、审批或关联中的附件。
//! @author Andersen
use super::*;
use crate::{diagnostics::Journal, meter};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// 维护策略的版本化偏好键。
const POLICY: &str = "storage_maintenance_v1";
/// 最近维护时间的记录键。
const LAST: &str = "storage_last_run";
/// 一天对应的秒数。
const DAY: i64 = 86400;
/// 找出不再由业务记录引用的附件。
pub(super) const ORPHANS: &str = "id NOT IN (
    SELECT json_extract(f.value,'$.id') FROM messages m, json_each(m.payload,'$.files') f
    WHERE json_extract(f.value,'$.id') IS NOT NULL)";
/// 可分开清理的数据类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// 失去引用的附件。
    Orphans,
    /// 已缓存的图片。
    Pictures,
    /// 助手对话历史。
    Chats,
    /// 单封邮件分析。
    Analyses(i64),
    /// 汇总报告。
    Reports(i64),
    /// 模型调用明细。
    Calls,
    /// 已结束的后台任务。
    Tasks,
    /// 内容访问历史。
    Content(i64),
    /// 本机运行日志。
    Runtime(i64),
}

/// 持久化的自动维护与容量约束。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    /// 是否启用定期维护。
    pub enabled: bool,
    /// 运行日志保留天数，默认三十天。
    pub log_days: u16,
    /// 运行日志容量上限，单位为 KiB，零表示不按容量裁剪。
    pub log_kib: u16,
    /// 分析结果保留天数。
    pub analysis_days: u16,
    /// 报告保留天数。
    pub report_days: u16,
    /// 已完成任务保留天数。
    pub task_days: u16,
    /// 内容历史保留天数。
    pub content_days: u16,
    /// 是否回收无引用附件。
    pub orphans: bool,
    /// 图片缓存保留天数。
    pub image_days: u16,
    /// 图片缓存容量，单位为 MiB。
    pub image_mib: u16,
}
impl Default for Policy {
    /// 默认关闭自动维护并限制缓存规模。
    fn default() -> Self {
        Self {
            enabled: false,
            log_days: 30,
            log_kib: 0,
            task_days: 0,
            analysis_days: 0,
            report_days: 0,
            content_days: 0,
            orphans: false,
            image_days: 30,
            image_mib: 256,
        }
    }
}
impl Policy {
    /// 拒绝界面支持范围之外的保留参数。
    fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.image_days, 1 | 7 | 14 | 30 | 90)
                && matches!(self.image_mib, 0 | 64 | 128 | 256 | 512)
                && matches!(self.log_days, 1 | 7 | 14 | 30)
                && matches!(self.log_kib, 0 | 64 | 128 | 256)
                && matches!(self.analysis_days, 0 | 7 | 30 | 90)
                && matches!(self.report_days, 0 | 30 | 90 | 180 | 365)
                && matches!(self.task_days, 0 | 7 | 30 | 90)
                && matches!(self.content_days, 0 | 7 | 30 | 90),
            "请选择有效的保留范围"
        );
        Ok(())
    }
    /// 恢复当前维护配置。
    pub(crate) fn load(db: &Connection) -> Result<Self> {
        let raw: Option<String> = db
            .query_row("SELECT value FROM preferences WHERE key=?", [POLICY], |r| {
                r.get(0)
            })
            .optional()?;
        let p: Self = raw
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default();
        p.validate()?;
        Ok(p)
    }
}
/// 查询上次完成维护的时间。
pub(super) fn last_run(db: &Connection) -> Result<i64> {
    Ok(db
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM preferences WHERE key=?",
            [LAST],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}
/// 删除不再被邮件或素材引用的附件并返回删除数量。
pub(super) fn orphans(db: &Connection) -> Result<usize> {
    Ok(db.execute(&format!("DELETE FROM files WHERE {ORPHANS}"), [])?)
}

/// 仅清理明确指定的数据类别。
fn clear(db: &mut Connection, journal: &mut Journal, kind: Category) -> Result<String> {
    if let Category::Runtime(through) = kind {
        let log = journal.connection()?;
        let n = log.execute("DELETE FROM events WHERE id<=?", [through])?;
        let reclaimed = log.execute_batch("VACUUM").is_ok();
        return Ok(format!(
            "已清理 {n} 条运行日志{}",
            if reclaimed {
                ""
            } else {
                " · 空间未完全释放"
            }
        ));
    }
    let tx = db.transaction()?;
    let n = match kind {
        Category::Pictures => tx.execute("DELETE FROM image_slots", [])?,
        Category::Orphans => orphans(&tx)?,
        Category::Content(through) => {
            tx.execute("DELETE FROM content_events WHERE id<=?", [through])?
        }
        Category::Analyses(seq) => tx.execute(
            "DELETE FROM ai_results WHERE mail_id IS NOT NULL AND seq<=?",
            [seq],
        )?,
        Category::Reports(seq) => tx.execute(
            "DELETE FROM ai_results WHERE mail_id IS NULL AND seq<=?",
            [seq],
        )?,
        Category::Chats => {
            tx.execute("DELETE FROM ai_turns", [])?;
            tx.execute("DELETE FROM ai_chats", [])?
        }
        Category::Calls => {
            tx.execute("UPDATE preferences SET value=json_set(value,'$.logs',json('[]')) WHERE key='ai_stats'",[])?;
            tx.commit()?;
            return Ok("已清除 AI 调用日志，保留累计用量和预算".into());
        }
        Category::Tasks => meter::prune_tasks(&tx, i64::MAX)?,
        Category::Runtime(_) => unreachable!(),
    };
    tx.commit()?;
    Ok(format!(
        "已清理 {n} 项 · 空闲页可供数据库复用或通过整理回收"
    ))
}

/// 先按时间裁剪，再检查页数。超过自定义容量时先回收空页，再淘汰最旧的一批记录。
fn trim_runtime(db: &Connection, policy: Policy, now: i64) -> Result<()> {
    let n = db.execute(
        "DELETE FROM events WHERE at<?",
        [now - i64::from(policy.log_days) * DAY],
    )?;
    let max = i64::from(policy.log_kib) * 1024;
    let bytes = || {
        db.query_row(
            "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
            [],
            |r| r.get::<_, i64>(0),
        )
    };
    if n > 0 || (max > 0 && bytes()? > max) {
        db.execute_batch("VACUUM")?;
    }
    while max > 0 && bytes()? > max {
        let n=db.execute("DELETE FROM events WHERE id IN (SELECT id FROM events ORDER BY id LIMIT MAX(1,(SELECT COUNT(*) FROM events)/8))",[])?;
        if n == 0 {
            break;
        }
        db.execute_batch("VACUUM")?;
    }
    Ok(())
}

/// 根据保留设置执行到期维护。
fn maintain(db: &mut Connection, journal: &mut Journal, now: i64, force: bool) -> Result<bool> {
    let policy = Policy::load(db)?;
    crate::pictures::trim(db, policy)?;
    if !policy.enabled {
        return Ok(false);
    }
    let last = last_run(db)?;
    if !force && last > 0 && now >= last && now - last < DAY {
        return Ok(false);
    }
    trim_runtime(journal.connection()?, policy, now)?;
    let tx = db.transaction()?;
    for (report, days) in [(false, policy.analysis_days), (true, policy.report_days)] {
        if days > 0 {
            tx.execute(
                "DELETE FROM ai_results WHERE (mail_id IS NULL)=? AND created<?",
                (report, now - i64::from(days) * DAY),
            )?;
        }
    }
    if policy.task_days > 0 {
        meter::prune_tasks(&tx, now - i64::from(policy.task_days) * DAY)?;
    }
    if policy.content_days > 0 {
        tx.execute(
            "DELETE FROM content_events WHERE at<?",
            [now - i64::from(policy.content_days) * DAY],
        )?;
    }
    let removed = if policy.orphans { orphans(&tx)? } else { 0 };
    tx.execute(
        "INSERT OR REPLACE INTO preferences VALUES(?,?)",
        (LAST, now.to_string()),
    )?;
    tx.commit()?;
    if removed > 0 {
        db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(true)
}
impl Store {
    /// 将单类清理提交给存储工作线程。
    pub fn clear_category(&self, category: Category) -> oneshot::Receiver<Result<String>> {
        self.with_journal(move |db, _, journal| clear(db, journal, category))
    }
    /// 自动维护页只读取策略和上次维护时间（秒），不遍历历史邮件及磁盘占用。
    pub fn maintenance_settings(&self) -> oneshot::Receiver<Result<(Policy, i64)>> {
        self.run(|db| Ok((Policy::load(db)?, last_run(db)?)))
    }
    /// 校验并持久化自动维护偏好。
    pub fn set_maintenance(&self, policy: Policy) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            policy.validate()?;
            let tx = db.transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO preferences VALUES(?,?)",
                (POLICY, serde_json::to_string(&policy)?),
            )?;
            crate::pictures::trim(&tx, policy)?;
            tx.execute("DELETE FROM preferences WHERE key=?", [LAST])?;
            tx.commit()?;
            Ok(())
        })
    }
    /// 请求执行当前存储维护策略。
    pub fn maintain_storage(&self, force: bool) -> oneshot::Receiver<Result<bool>> {
        self.with_journal(move |db, _, journal| {
            let changed = maintain(db, journal, chrono::Utc::now().timestamp(), force)?;
            // 仅后台空闲检查时让 SQLite 自行选择需要更新统计信息的索引。
            if !force {
                db.execute_batch("PRAGMA optimize")?;
            }
            Ok(changed)
        })
    }
}
