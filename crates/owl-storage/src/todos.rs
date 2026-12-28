//! 在同一存储任务中维护待办与来源邮件的分析标记。
//! @author Andersen
use super::*;
#[cfg(test)]
use owl_tasks::Analysis;
use owl_tasks::Todo;
pub use owl_tasks::{Change, PlannerData};

impl Store {
    /// 恢复任务列表及邮件标签。
    pub fn planner(&self) -> oneshot::Receiver<Result<PlannerData>> {
        self.run(|db| {
            let mut data = PlannerData::default();
            let mut stmt = db.prepare("SELECT payload FROM todos")?;
            for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
                data.todos.push(serde_json::from_str(&row?)?);
            }
            let mut stmt = db.prepare("SELECT account,mail_id,payload FROM mail_analysis")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                data.labels.insert(
                    (r.get(0)?, r.get(1)?),
                    serde_json::from_str(&r.get::<_, String>(2)?)?,
                );
            }
            Ok(data)
        })
    }
    /// 在一个存储任务里认领已到期的提醒，返回编号和秒级截止时间。原位标记，禁止重建已删的待办。
    pub fn claim_due(&self, now: i64) -> oneshot::Receiver<Result<Vec<(String, i64)>>> {
        self.run(move |db| {
            let tx=db.transaction()?;
            let mut due=Vec::new();
            {
                let mut q=tx.prepare("SELECT payload FROM todos
                      WHERE json_extract(payload,'$.due')<=?1 AND json_extract(payload,'$.notified')=0")?;
                for row in q.query_map([now],|r|r.get::<_,String>(0))? {
                    let task:Todo=serde_json::from_str(&row?)?;
                    if let Some(at)=task.due && task.needs_alert(now) {
                        due.push((task.id.to_string(),at));
                    }
                }
            }
            for (id,_) in &due {
                tx.execute("UPDATE todos SET payload=json_set(payload,'$.notified',json('true')) WHERE id=?1",[id])?;
            }
            tx.commit()?;
            Ok(due)
        })
    }

    /// 系统通知提交失败时归还本批提醒，不覆盖用户修改的内容和新截止时间。
    pub fn retry_due(&self, due: Vec<(String, i64)>) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            for (id, at) in due {
                tx.execute(
                    "UPDATE todos SET payload=json_set(payload,'$.notified',json('false'))
                            WHERE id=?1 AND json_extract(payload,'$.due')=?2",
                    params![id, at],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 持久化用户确认的任务变化。
    pub fn save_todos(&self, change: Change) -> oneshot::Receiver<Result<()>> {
        self.save_analysis(change, None)
    }
    /// 同一事务保存分析标记与候选待办。
    pub fn save_analysis(
        &self,
        change: Change,
        trace: Option<(String, &'static str)>,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            for t in change.put {
                t.validate()?;
                tx.execute(
                    "INSERT OR REPLACE INTO todos VALUES(?,?)",
                    params![t.id.to_string(), serde_json::to_string(&t)?],
                )?;
            }
            if let Some(id) = change.delete {
                tx.execute("DELETE FROM todos WHERE id=?", [id.to_string()])?;
            }
            if let Some((owner, id, label)) = change.label {
                tx.execute(
                    "INSERT OR REPLACE INTO mail_analysis VALUES(?,?,?)",
                    params![owner, id, serde_json::to_string(&label)?],
                )?;
            }
            if let Some((run, label)) = trace {
                tracking::mark(&tx, &run, "done", &format!("{label} · 已保存本机结果"))?;
            }
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_tasks::Quadrant;
    /// 并发认领只命中一次，迟到的失败回调不能复活已删除项目、还原旧标题或重置新的提醒。
    #[test]
    fn due_claim_is_atomic_and_does_not_restore_user_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (db, _, _) = Store::open(&dir.path().join("test.sqlite"))?;
        let mut put: Vec<_> = (0..6)
            .map(|_| {
                let mut t = Todo::new(Quadrant::Q1, None);
                t.title = "提醒".into();
                t.due = Some(100);
                t
            })
            .collect();
        put[3].remind = false;
        put[4].suggested = true;
        put[5].done = true;
        db.save_todos(Change {
            put: put.clone(),
            ..Default::default()
        })
        .blocking_recv()??;
        assert!(db.claim_due(99).blocking_recv()??.is_empty());
        let a = db.claim_due(100);
        let b = db.claim_due(100);
        let rows = a.blocking_recv()??;
        assert_eq!(rows.len(), 3);
        assert!(b.blocking_recv()??.is_empty());
        put[0].notified = true;
        put[0].title = "已修改".into();
        put[1].due = Some(101);
        put[1].notified = true;
        db.save_todos(Change {
            put: put[..2].to_vec(),
            delete: Some(put[2].id),
            label: None,
        })
        .blocking_recv()??;
        db.retry_due(rows).blocking_recv()??;
        let all = db.planner().blocking_recv()??.todos;
        assert_eq!(all.len(), 5);
        assert!(all.iter().any(|t| t.title == "已修改" && !t.notified));
        assert_eq!(
            db.claim_due(101).blocking_recv()??,
            vec![(put[0].id.to_string(), 100)]
        );
        Ok(())
    }

    /// 任务与来源标签应一同提交并可跨重启恢复。
    #[test]
    fn task_and_label_commit_together_and_survive_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, _, _) = Store::open(&path)?;
        let mut t = Todo::new(Quadrant::Q2, None);
        t.title = "核对".into();
        t.notified = true;
        let label = Some((
            "a".into(),
            "1".into(),
            Analysis {
                extracted: true,
                quadrant: Some(Quadrant::Q3),
            },
        ));
        assert!(
            db.save_todos(Change {
                put: vec![t.clone(), Todo::new(Quadrant::Q1, None)],
                label: label.clone(),
                delete: None
            })
            .blocking_recv()?
            .is_err()
        );
        let empty = db.planner().blocking_recv()??;
        assert!(empty.todos.is_empty() && empty.labels.is_empty());
        db.save_todos(Change {
            put: vec![t.clone()],
            delete: None,
            label,
        })
        .blocking_recv()??;
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        let data = db.planner().blocking_recv()??;
        assert_eq!(data.todos.len(), 1);
        assert!(data.todos[0].notified);
        let mut m = Mail {
            owner: "a".into(),
            id: "1".into(),
            ..Default::default()
        };
        assert_eq!(data.analysis(&m).quadrant, Some(Quadrant::Q3));
        m.owner = "b".into();
        assert!(!data.analysis(&m).extracted);
        db.save_todos(Change {
            delete: Some(t.id),
            ..Default::default()
        })
        .blocking_recv()??;
        assert!(db.planner().blocking_recv()??.todos.is_empty());
        Ok(())
    }
}
