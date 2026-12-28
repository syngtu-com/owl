//! 按运行编号保存状态和事件。只记录固定的操作说明，网络返回及邮件内容不写入日志。
//! @author Andersen
use super::*;
use approvals::Ticket;
/// 用于运行历史展示的一次任务。
#[derive(Debug)]
pub struct TaskRun {
    /// 执行实例唯一标识。
    pub id: String,
    /// 任务关联的邮箱。
    pub account: String,
    /// 来源目标的显示标题。
    pub title: String,
    /// 任务类别的可见名称。
    pub label: String,
    /// 当前执行阶段或结束状态。
    pub state: String,
    /// 可向用户说明的处理结果。
    pub detail: String,
    /// 最近一次更新时间戳。
    pub updated: i64,
    /// 是否涉及服务商联动。
    pub remote: bool,
    /// 所属的上级运行记录。
    pub parent: Option<String>,
    /// 按执行顺序保存的步骤历史。
    pub events: Vec<Event>,
}
/// 一次执行状态变化。
#[derive(Debug)]
pub struct Event {
    /// 变化发生的时间戳。
    pub at: i64,
    /// 当前步骤的结果状态。
    pub state: String,
    /// 解释状态变化的说明。
    pub detail: String,
}

/// 写入任务状态及对应的步骤事件。
pub(super) fn mark(db: &Connection, id: &str, state: &str, detail: &str) -> Result<()> {
    db.execute(
        "UPDATE task_runs SET state=?,detail=? WHERE id=?",
        params![state, detail, id],
    )?;
    Ok(())
}
/// 启动时处理被意外中断的任务。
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
    /// 登记等待审批的报告。
    pub fn report_waiting(
        &self,
        owner: String,
        source: String,
        kind: &'static str,
    ) -> oneshot::Receiver<Result<bool>> {
        self.run(move|db|Ok(db.prepare("SELECT 1 FROM approvals WHERE account=? AND source=? AND kind=? AND json_extract(payload,'$.expires')>unixepoch()")?.exists(params![owner,source,kind])?))
    }
    /// 开始跟踪指定的历史处理批次。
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
    /// 为报告生成建立运行记录。
    pub fn start_report(&self, t: &Ticket) -> oneshot::Receiver<Result<()>> {
        let t = t.clone();
        self.run(move|db|{
            db.execute("INSERT OR IGNORE INTO task_runs(id,account,source,kind,label,state,detail) VALUES(?,?,?,'report',?,'running',?)",params![t.run,t.owner,t.source,t.label(),t.origin().label()])?;
            Ok(())
        })
    }
    /// 追加可追溯的执行步骤。
    pub fn trace(
        &self,
        run: &str,
        state: &'static str,
        detail: impl Into<String>,
    ) -> oneshot::Receiver<Result<()>> {
        let (id, detail) = (run.to_string(), detail.into());
        self.run(move |db| mark(db, &id, state, &detail))
    }
    /// 将运行标记为已结束。
    pub fn end_run(&self, run: &str, failed: bool) -> oneshot::Receiver<Result<()>> {
        let id = run.to_string();
        self.run(move|db|{
            let (state,note)=if failed{("failed","本机处理失败，请核对已完成步骤")}else{("skipped","无可执行步骤、已处理或范围已变化")};
            db.execute("UPDATE task_runs SET state=?,detail=? WHERE id=? AND state IN ('running','retrying','approved')",params![state,note,id])?;
            db.execute("UPDATE task_runs SET state='partial',detail='部分步骤失败，已完成的结果仍保留' WHERE id=? AND kind!='provider' AND state IN ('done','failed','skipped','rejected') AND EXISTS(SELECT 1 FROM task_events WHERE run=?1 AND state='done') AND EXISTS(SELECT 1 FROM task_events WHERE run=?1 AND state='failed')",[id])?;
            Ok(())
        })
    }
    /// 阅读器只查活动中心可见的最近 2000 项，按邮箱和邮件双键取最新一次运行。
    /// 不读取主题、正文和其他邮箱的执行明细。按序号保留最近 32 步，避免长任务撑大读信响应。
    pub fn mail_trace(
        &self,
        owner: String,
        source: String,
    ) -> oneshot::Receiver<Result<Option<TaskRun>>> {
        self.mail_status(owner, source, true)
    }
    /// 默认只读最近处理状态，用户展开后才查询时间线。
    pub fn mail_status(
        &self,
        owner: String,
        source: String,
        details: bool,
    ) -> oneshot::Receiver<Result<Option<TaskRun>>> {
        self.run(move |db| {
            let mut query = db.prepare(
                "SELECT id,label,state,detail,updated,kind,parent FROM (SELECT rowid AS seq,* FROM task_runs ORDER BY updated DESC,rowid DESC LIMIT 2000)
                 WHERE account=? AND source=? AND kind IN ('mail','provider') ORDER BY updated DESC,seq DESC LIMIT 1"
            )?;
            let mut rows = query.query(params![owner, source])?;
            let Some(row) = rows.next()? else {return Ok(None)};
            let id: String = row.get(0)?;
            let events=if details {
            let mut timeline = db.prepare("SELECT at,state,detail FROM task_events WHERE run=? ORDER BY seq DESC LIMIT 32")?;
            let mut events = timeline.query_map([&id],|r|Ok(Event{at:r.get(0)?,state:r.get(1)?,detail:r.get(2)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
            events.reverse();events}else{vec![]};
            Ok(Some(TaskRun{
                id, account:owner, title:String::new(),label:row.get(1)?,state:row.get(2)?,
                detail:row.get(3)?,updated:row.get(4)?,remote:row.get::<_,String>(5)?=="provider",parent:row.get(6)?,events
            }))
        })
    }

    /// 仅展开当前快照中的同一账号与运行，拒绝将后续重试事件拼接到旧摘要。
    pub fn task_steps(
        &self,
        owner: String,
        run: String,
        time: i64,
    ) -> oneshot::Receiver<Result<Vec<Event>>> {
        self.run(move |db| {
            anyhow::ensure!(
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM task_runs WHERE account=? AND id=? AND updated=?)",
                    params![owner, run, time],
                    |r| r.get::<_, bool>(0)
                )?,
                "记录已变化，请刷新"
            );
            let mut stmt =
                db.prepare("SELECT at,state,detail FROM task_events WHERE run=? ORDER BY seq")?;
            Ok(stmt
                .query_map([run], |r| {
                    Ok(Event {
                        at: r.get(0)?,
                        state: r.get(1)?,
                        detail: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
    /// 仅搜索最近快照中的步骤文本，返回命中编号，不将全部时间线带到界面。
    pub fn step_matches(&self, query: String) -> oneshot::Receiver<Result<Vec<String>>> {
        self.run(move |db|{
            let needle=query.trim().to_lowercase();
            if needle.is_empty(){return Ok(vec![])}
            let mut stmt=db.prepare("SELECT run,group_concat(state || ' ' || detail,' ' ORDER BY seq) FROM task_events WHERE run IN (SELECT id FROM task_runs ORDER BY updated DESC,rowid DESC LIMIT 2000) GROUP BY run")?;
            let mut cursor=stmt.query([])?;
            let mut ids=vec![];
            while let Some(r)=cursor.next()?{
                if r.get_ref(1)?.as_str()?.to_lowercase().contains(&needle){ids.push(r.get(0)?);}
            }
            Ok(ids)
        })
    }
    /// 按筛选条件读取任务历史。
    pub fn task_runs(&self) -> oneshot::Receiver<Result<Vec<TaskRun>>> {
        self.task_history(true)
    }
    /// 任务列表不查询各条运行步骤。全文过滤也可选择完整快照。
    pub fn task_history(&self, details: bool) -> oneshot::Receiver<Result<Vec<TaskRun>>> {
        self.run(move|db|{
            let mut stmt=db.prepare("SELECT t.id,t.account,coalesce(c.title,json_extract(m.payload,'$.subject'),''),t.label,t.state,t.detail,t.updated,t.kind='provider',t.parent
            FROM task_runs t LEFT JOIN mail_cards c ON t.kind!='report' AND c.account=t.account AND c.id=t.source LEFT JOIN messages m ON c.uid IS NULL AND t.kind!='report' AND m.account=t.account AND m.id=t.source
            ORDER BY t.updated DESC, t.rowid DESC LIMIT 2000")?;
            let mut events=db.prepare("SELECT at,state,detail FROM task_events WHERE run=? ORDER BY seq")?;
            let items=stmt.query_map([],|r|Ok(TaskRun{id:r.get(0)?,account:r.get(1)?,title:r.get(2)?,label:r.get(3)?,state:r.get(4)?,detail:r.get(5)?,updated:r.get(6)?,remote:r.get(7)?,parent:r.get(8)?,events:vec![]}))?;
            let mut runs=Vec::new();
            for item in items{
                let mut run=item?;
                if details {run.events=events.query_map([&run.id],|r|Ok(Event{at:r.get(0)?,state:r.get(1)?,detail:r.get(2)?}))?.collect::<rusqlite::Result<_>>()?;
                }
                runs.push(run);
            }
            Ok(runs)
        })
    }
}

/// 同 ID 的其他账号和报告不得串入阅读器。相同时间戳按插入顺序选取，事件按执行顺序返回。
#[test]
fn trace_is_bound_to_mail_and_account() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (db, _, _) = Store::open_managed(tmp.path())?;
    db.run(|db| {
        db.execute_batch(
            "INSERT INTO task_runs(id,account,source,kind,label,state,detail) VALUES
        ('a','one','id','mail','rules','done',''),
        ('b','one','id','provider','star','queued',''),
        ('c','two','id','provider','move','failed',''),
        ('d','one','id','report','report','done','');
        UPDATE task_runs SET state='uncertain' WHERE id='b';
        UPDATE task_runs SET updated=10;",
        )?;
        Ok(())
    })
    .blocking_recv()??;
    let run = db
        .mail_trace("one".into(), "id".into())
        .blocking_recv()??
        .unwrap();
    assert!(
        db.mail_status("one".into(), "id".into(), false)
            .blocking_recv()??
            .unwrap()
            .events
            .is_empty()
    );
    assert!(
        db.task_history(false)
            .blocking_recv()??
            .iter()
            .all(|r| r.events.is_empty())
    );
    assert_eq!(
        db.task_steps("one".into(), "b".into(), 10)
            .blocking_recv()??
            .len(),
        2
    );
    assert!(
        db.task_steps("two".into(), "b".into(), 10)
            .blocking_recv()?
            .is_err()
    );
    assert_eq!(db.step_matches("Uncertain".into()).blocking_recv()??, ["b"]);
    assert_eq!(run.id, "b");
    assert!(run.remote);
    assert_eq!(
        run.events
            .iter()
            .map(|e| e.state.as_str())
            .collect::<Vec<_>>(),
        ["queued", "uncertain"]
    );
    assert!(
        db.mail_trace("one".into(), "missing".into())
            .blocking_recv()??
            .is_none()
    );
    Ok(())
}
