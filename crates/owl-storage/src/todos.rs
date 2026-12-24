//! 在同一存储任务中维护待办与来源邮件的分析标记。
//! @author Andersen
use super::*;
#[cfg(test)]
use owl_tasks::{Analysis, Todo};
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
