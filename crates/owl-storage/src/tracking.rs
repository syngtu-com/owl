//! 按运行编号保存状态和事件。只记录固定的操作说明，网络返回及邮件内容不写入日志。
use super::*;
use approvals::Ticket;
#[derive(Debug)]
pub struct TaskRun {
    pub id: String,
    pub account: String,
    pub title: String,
    pub label: String,
    pub state: String,
    pub detail: String,
    pub updated: i64,
    pub remote: bool,
    pub parent: Option<String>,
    pub events: Vec<Event>,
}
#[derive(Debug)]
pub struct Event {
    pub at: i64,
    pub state: String,
    pub detail: String,
}

pub(super) fn mark(db: &Connection, id: &str, state: &str, detail: &str) -> Result<()> {
    db.execute(
        "UPDATE task_runs SET state=?,detail=? WHERE id=?",
        params![state, detail, id],
    )?;
    Ok(())
}
pub(super) fn recover(db: &Connection) -> Result<()> {
    db.execute("UPDATE task_runs SET state='uncertain',detail='上次提交中断，请先在服务商处核对，未自动重放' WHERE state='submitting'",[])?;
    db.execute("UPDATE task_runs SET state='interrupted',detail='应用退出时执行未结束，请先核对已有结果' WHERE state IN ('running','retrying') OR (state='approved' AND kind!='provider')",[])?;
    db.execute(
        "DELETE FROM approvals WHERE json_extract(payload,'$.expires')<=unixepoch()",
        [],
    )?;
    db.execute("DELETE FROM task_runs WHERE id IN (SELECT id FROM task_runs WHERE state IN ('done','partial','rejected','skipped','cancelled','expired','interrupted','failed') AND NOT EXISTS(SELECT 1 FROM provider_queue WHERE run=id) ORDER BY updated DESC,rowid DESC LIMIT -1 OFFSET 2000)",[])?;
    Ok(())
}
impl Store {
    pub fn report_waiting(
        &self,
        owner: String,
        source: String,
        kind: &'static str,
    ) -> oneshot::Receiver<Result<bool>> {
        self.run(move|db|Ok(db.prepare("SELECT 1 FROM approvals WHERE account=? AND source=? AND kind=? AND json_extract(payload,'$.expires')>unixepoch()")?.exists(params![owner,source,kind])?))
    }
    pub fn start_history(&self, t: &Ticket) -> oneshot::Receiver<Result<bool>> {
        let t = t.clone();
        self.run(move|db|{
            Ok(db.execute("INSERT INTO task_runs(id,account,source,kind,label,state,detail)
                SELECT ?1,?2,?3,'mail',?4,'running','手动处理历史收件'
                WHERE NOT EXISTS (SELECT 1 FROM approvals WHERE account=?2 AND source=?3 AND kind='mail' AND json_extract(payload,'$.expires')>unixepoch())
                AND NOT EXISTS (SELECT 1 FROM skill_queue WHERE account=?2 AND mail_id=?3)
                AND NOT EXISTS (SELECT 1 FROM task_runs WHERE account=?2 AND source=?3 AND kind='mail' AND state IN ('running','retrying','approved'))",
                params![t.run,t.owner,t.source,t.label()])?>0)
        })
    }
    pub fn start_report(&self, t: &Ticket) -> oneshot::Receiver<Result<()>> {
        let t = t.clone();
        self.run(move|db|{
            db.execute("INSERT OR IGNORE INTO task_runs(id,account,source,kind,label,state,detail) VALUES(?,?,?,'report',?,'running',?)",params![t.run,t.owner,t.source,t.label(),t.origin().label()])?;
            Ok(())
        })
    }
    pub fn trace(
        &self,
        run: &str,
        state: &'static str,
        detail: impl Into<String>,
    ) -> oneshot::Receiver<Result<()>> {
        let (id, detail) = (run.to_string(), detail.into());
        self.run(move |db| mark(db, &id, state, &detail))
    }
    pub fn end_run(&self, run: &str, failed: bool) -> oneshot::Receiver<Result<()>> {
        let id = run.to_string();
        self.run(move|db|{
            let (state,note)=if failed{("failed","本机处理失败，请核对已完成步骤")}else{("skipped","无可执行步骤、已处理或范围已变化")};
            db.execute("UPDATE task_runs SET state=?,detail=? WHERE id=? AND state IN ('running','retrying','approved')",params![state,note,id])?;
            db.execute("UPDATE task_runs SET state='partial',detail='部分步骤失败，已完成的结果仍保留' WHERE id=? AND kind!='provider' AND state IN ('done','failed','skipped','rejected') AND EXISTS(SELECT 1 FROM task_events WHERE run=?1 AND state='done') AND EXISTS(SELECT 1 FROM task_events WHERE run=?1 AND state='failed')",[id])?;
            Ok(())
        })
    }
    pub fn task_runs(&self) -> oneshot::Receiver<Result<Vec<TaskRun>>> {
        self.run(move|db|{
            let mut stmt=db.prepare("SELECT t.id,t.account,coalesce(json_extract(m.payload,'$.subject'),''),t.label,t.state,t.detail,t.updated,t.kind='provider',t.parent
            FROM task_runs t LEFT JOIN messages m ON t.kind!='report' AND m.account=t.account AND m.id=t.source
            ORDER BY t.updated DESC, t.rowid DESC LIMIT 2000")?;
            let mut events=db.prepare("SELECT at,state,detail FROM task_events WHERE run=? ORDER BY seq")?;
            let items=stmt.query_map([],|r|Ok(TaskRun{id:r.get(0)?,account:r.get(1)?,title:r.get(2)?,label:r.get(3)?,state:r.get(4)?,detail:r.get(5)?,updated:r.get(6)?,remote:r.get(7)?,parent:r.get(8)?,events:vec![]}))?;
            let mut runs=Vec::new();
            for item in items{
                let mut run=item?;
                run.events=events.query_map([&run.id],|r|Ok(Event{at:r.get(0)?,state:r.get(1)?,detail:r.get(2)?}))?.collect::<rusqlite::Result<_>>()?;
                runs.push(run);
            }
            Ok(runs)
        })
    }
}
