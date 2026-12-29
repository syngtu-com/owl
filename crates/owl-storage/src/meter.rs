//! The SQLite worker serializes admission, independently of the rolling display logs.
//! @author Andersen
use super::*;
use owl_ai::{Ledger, Log, Meter, Receipt, Source, day};

/// 从偏好存储恢复独立的预算账本。
fn ledger(db: &Connection) -> Result<Ledger> {
    let raw: Option<String> = db
        .query_row(
            "SELECT value FROM preferences WHERE key='ai_meter'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default())
}
impl Meter for Store {
    /// 在串行事务中复核授权并预留或结算用量。
    fn record(&self, log: &Log, tokens: Option<u64>) -> Receipt {
        let automatic = matches!(log.trace.source, Some(Source::Incoming | Source::Scheduled));
        let date = day(log.time);
        let id = log.key_id.clone();
        let delivery = log.trace.delivery.clone();
        let rx = self.run(move |db| {
            let tx = db.transaction()?;
            let mut usage = ledger(&tx)?;
            let settings = link::policy(&tx)?;
            let controls = &settings.access.controls;
            if tokens.is_none() {
                if let Some(binding) = delivery {
                    let profiles = link::profiles(&tx)?;
                    anyhow::ensure!(
                        binding.valid(&settings, &id)
                            && binding
                                .owners
                                .iter()
                                .all(|owner| profiles.can_process(owner)),
                        "邮箱、模型或授权发生变化，已取消调用"
                    );
                }
                let status = usage.status(controls, &id, automatic, &date);
                anyhow::ensure!(!status.paused, owl_ai::BudgetExceeded(status.message));
            }
            usage.record(id.clone(), date.clone(), tokens);
            tx.execute(
                "INSERT OR REPLACE INTO preferences VALUES('ai_meter',?)",
                [serde_json::to_string(&usage)?],
            )?;
            tx.commit()?;
            Ok(usage.status(controls, &id, automatic, &date).message)
        });
        Box::pin(async move { rx.await? })
    }
}
/// 仅匹配可清理的已结束任务。
pub(super) const FINISHED:&str = "updated<? AND state IN ('done','partial','rejected','skipped','cancelled','expired','interrupted','failed')
    AND NOT EXISTS(SELECT 1 FROM provider_queue WHERE run=task_runs.id)
    AND NOT EXISTS(SELECT 1 FROM approvals WHERE json_extract(payload,'$.run')=task_runs.id)
    AND NOT EXISTS(SELECT 1 FROM skill_queue WHERE run=task_runs.id)";
/// 按截止时间清理完成记录。
pub(super) fn prune_tasks(db: &Connection, cutoff: i64) -> Result<usize> {
    Ok(db.execute(&format!("DELETE FROM task_runs WHERE {FINISHED}"), [cutoff])?)
}
/// 限制历史记录的保留范围。
pub(super) fn prune(db: &Connection, cutoff: i64) -> Result<()> {
    prune_tasks(db, cutoff)?;
    db.execute("UPDATE preferences SET value=(SELECT json_group_array(json(j.value)) FROM json_each(preferences.value) j WHERE json_extract(j.value,'$.time')>=?1) WHERE key='permission_history'",[cutoff])?;
    db.execute("UPDATE preferences SET value=json_set(value,'$.logs',json((SELECT json_group_array(json(j.value)) FROM json_each(preferences.value,'$.logs') j WHERE json_extract(j.value,'$.time')>=?1))) WHERE key='ai_stats'",[cutoff])?;
    Ok(())
}
/// 按设置的天数执行历史保留策略。
pub(super) fn retain(db: &Connection, days: u16) -> Result<()> {
    if days > 0 {
        prune(db, chrono::Utc::now().timestamp() - i64::from(days) * 86400)?;
    }
    Ok(())
}
impl Store {
    /// 读取当前累计用量供预算界面展示。
    pub fn ledger(&self) -> oneshot::Receiver<Result<Ledger>> {
        self.run(|db| ledger(db))
    }
    /// 统计调用记录的字节占用。
    pub fn log_bytes(&self) -> oneshot::Receiver<Result<i64>> {
        self.run(|db|Ok(db.query_row("SELECT
        (SELECT coalesce(sum(length(cast(detail||label||source||id||account||kind||state as blob))),0) FROM task_runs)+
        (SELECT coalesce(sum(length(cast(detail||run||state as blob))),0) FROM task_events)+
        (SELECT coalesce(sum(length(cast(CASE key WHEN 'ai_stats' THEN json_extract(value,'$.logs') ELSE value END as blob))),0) FROM preferences WHERE key IN ('permission_history','ai_stats'))",[],|r|r.get(0))?))
    }
    /// 清理展示历史而不重置预算。
    pub fn clear_history(&self) -> oneshot::Receiver<Result<()>> {
        self.run(|db| {
            let tx = db.transaction()?;
            prune(&tx, i64::MAX)?;
            tx.commit()?;
            Ok(())
        })
    }
}
