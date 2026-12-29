//! 队列只存邮件引用和授权范围，不保存邮件快照、正文、密钥或凭据索引。
//! @author Andersen
use super::*;
use anyhow::Context;
use owl_ai::Settings;

/// 后台队列中的邮件引用。
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct JobRef {
    /// 邮件所属账号键。
    pub owner: String,
    /// 账号内的目标邮件编号。
    pub id: String,
    /// 是否仅执行垃圾邮件检查。
    pub spam_only: bool,
}

/// 绑定入队时授权和模型的范围标记。
#[derive(Clone, PartialEq, Eq)]
pub struct Scope(String, owl_ai::Output);

impl Scope {
    /// 根据当前设置计算任务适用范围。
    pub fn of(settings: &Settings) -> Option<Self> {
        let c = settings.current();
        let p = settings.candidates(None);
        if !(p.security
            || p.images
            || (p.threat && c.is_some())
            || p.invoice
            || p.calendar
            || (c.is_some()
                && (p.meeting || p.spam || p.extract || p.prioritize || p.translate || p.client)))
        {
            return None;
        }
        // usage_id 是随机计量标识，更换密钥会轮换。变更授权、模型或供应商后不恢复旧队列。
        let mut access = settings.access.clone();
        access.controls.days = 0;
        access.controls.budget = Default::default();
        access.controls.keys.clear();
        let base = (
            c.map(|c| {
                (
                    c.usage_id(),
                    &c.id,
                    &c.provider,
                    c.url().ok().map(|u| u.to_string()),
                    &c.model,
                )
            }),
            &settings.customers,
            &access,
            p,
        );
        // 仅恢复有效权限和适用范围未改变的任务。
        Some(Self(
            owl_ai::revision(if settings.automation.scopes.is_empty() {
                serde_json::to_string(&base).ok()?
            } else {
                serde_json::to_string(&(base, &settings.automation.scopes)).ok()?
            }),
            settings.output,
        ))
    }
    /// 入队时持久化非敏感的语言与模板代号，保留原权限摘要作为不可缺省的前缀。
    fn stored(&self, language: owl_ai::Output) -> Result<String> {
        Ok(format!(
            "{}|{}",
            self.0,
            serde_json::to_string(&language.generation())?
        ))
    }
    /// 只匹配完整授权摘要及受支持的版本。旧队列无后缀，保持旧中文语义。
    fn accepted(&self) -> Result<Vec<String>> {
        let mut values = vec![self.0.clone()];
        for &lang in owl_ai::Output::ALL {
            values.push(self.stored(lang)?);
        }
        Ok(values)
    }
}

impl Store {
    /// 批量登记待执行任务。
    pub fn queue_jobs(&self, jobs: Vec<JobRef>, scope: Scope) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            {
                let mut insert = tx.prepare(
                    "INSERT OR IGNORE INTO skill_queue(account,mail_id,spam_only,scope)
                     SELECT ?1,?2,?3,?4 WHERE EXISTS
                     (SELECT 1 FROM messages WHERE account=?1 AND id=?2) AND NOT EXISTS (SELECT 1 FROM approvals WHERE account=?1 AND source=?2 AND kind='mail')",
                )?;
                let saved=scope.stored(scope.1)?;
                for job in jobs {
                    insert.execute(params![job.owner, job.id, job.spam_only, saved])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 读取重启后可恢复的任务。
    pub fn pending_jobs(&self, scope: Option<Scope>) -> oneshot::Receiver<Result<Vec<JobRef>>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            discard_stale(&tx, scope)?;
            let jobs = tx
                .prepare("SELECT account,mail_id,spam_only FROM skill_queue ORDER BY seq")?
                .query_map([], |row| {
                    Ok(JobRef {
                        owner: row.get(0)?,
                        id: row.get(1)?,
                        spam_only: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            tx.commit()?;
            Ok(jobs)
        })
    }
    /// 原子认领单个排队任务。
    pub fn claim_job(&self, job: JobRef, scope: Scope) -> oneshot::Receiver<Result<bool>> {
        self.run(move |db| Ok(claim(db, job, scope)?.is_some()))
    }
    /// 关联运行记录并认领任务。
    pub fn claim_tracked(
        &self,
        job: JobRef,
        scope: Scope,
    ) -> oneshot::Receiver<Result<Option<(String, owl_ai::Output)>>> {
        self.run(move |db| claim(db, job, scope))
    }
    /// 作废指定范围内的排队项。
    pub fn cancel_jobs(&self) -> oneshot::Receiver<Result<()>> {
        self.run(|db| {
            db.execute("DELETE FROM skill_queue", [])?;
            Ok(())
        })
    }
}
/// 在事务中检查任务是否仍可执行。
fn claim(
    db: &mut Connection,
    job: JobRef,
    scope: Scope,
) -> Result<Option<(String, owl_ai::Output)>> {
    let tx = db.transaction()?;
    let accepted = scope.accepted()?;
    let run: Option<(String, String)> = tx
        .query_row(
            "SELECT run,scope FROM skill_queue WHERE account=? AND mail_id=? AND spam_only=? AND scope IN (SELECT value FROM json_each(?))",
            params![job.owner, job.id, job.spam_only, serde_json::to_string(&accepted)?],
            |r| Ok((r.get(0)?,r.get(1)?)),
        )
        .optional()?;
    let Some((id, saved)) = run else {
        return Ok(None);
    };
    let language = if saved == scope.0 {
        owl_ai::Output::LEGACY
    } else {
        serde_json::from_str::<owl_ai::Generation>(
            saved
                .strip_prefix(&format!("{}|", scope.0))
                .context("无法识别任务语言")?,
        )?
        .language
    };
    {
        let id = &id;
        tracking::mark(&tx, id, "running", "核对邮箱与规则")?;
        tx.execute("DELETE FROM skill_queue WHERE run=?", [id])?;
    }
    tx.commit()?;
    Ok(Some((id, language)))
}
/// 移除上下文已经变化的任务。
pub(super) fn discard_stale(tx: &Connection, scope: Option<Scope>) -> Result<()> {
    let accepted = scope
        .as_ref()
        .map(Scope::accepted)
        .transpose()?
        .unwrap_or_default();
    tx.execute("DELETE FROM skill_queue WHERE scope NOT IN (SELECT value FROM json_each(?1)) OR NOT EXISTS
                (SELECT 1 FROM messages WHERE account=skill_queue.account AND id=skill_queue.mail_id)",
                [serde_json::to_string(&accepted)?])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_ai::{Access, Capability, Config, RuleId};

    /// 构造可切换授权的测试配置。
    fn settings() -> Settings {
        let mut c = Config::preset(0);
        c.secret = Some("vault-test-index".into());
        Settings {
            output: Default::default(),
            translation: Default::default(),
            customers: String::new(),
            active: Some(c.id.clone()),
            keys: vec![c],
            access: Access {
                controls: Default::default(),
                ask: Default::default(),
                mailboxes: Default::default(),
                sources: Default::default(),
                allowed: [Capability::MailRead, Capability::Analyze, Capability::Move].into(),
                on_demand: false,
            },
            automation: {
                let mut a = owl_ai::Automation::default();
                a.enabled.extend([RuleId::Spam]);
                a
            },
        }
    }
    /// 为目标邮箱建立任务样例。
    fn job(mail: &Mail) -> JobRef {
        JobRef {
            owner: mail.owner.clone(),
            id: mail.id.clone(),
            spam_only: false,
        }
    }

    /// 旧库升级保留数据且不重领已启动任务。
    #[test]
    fn v3_upgrade_preserves_data_and_never_reclaims_started_jobs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let s = settings().with_output(owl_ai::Output::parse("en").unwrap());
        let scope = Scope::of(&s).unwrap();
        assert!(!scope.0.contains("vault-test-index"));
        let legacy = Connection::open(&path)?;
        for sql in [
            include_str!("../../../migrations/001.sql"),
            include_str!("../../../migrations/002.sql"),
            include_str!("../../../migrations/003.sql"),
        ] {
            legacy.execute_batch(sql)?;
        }
        let samples = owl_core::sample::letters();
        let a = Account {
            email: "old@example.invalid".into(),
            ..Default::default()
        };
        legacy.execute(
            "INSERT INTO preferences VALUES('active',?)",
            [serde_json::to_string(&a)?],
        )?;
        write(&legacy, &a, &samples, false)?;
        legacy.execute(
            "INSERT INTO preferences VALUES('ai_config',?)",
            [serde_json::to_string(&s)?],
        )?;
        legacy.execute_batch("INSERT INTO files VALUES('blob',x'ffabcd')")?;
        drop(legacy);
        let (db, _, mails) = Store::open(&path)?;
        assert_eq!(mails.len(), samples.len());
        let first = job(&mails[0]);
        let second = job(&mails[1]);
        db.queue_jobs(
            vec![first.clone(), first.clone(), second.clone()],
            scope.clone(),
        )
        .blocking_recv()??;
        assert!(
            db.claim_job(first.clone(), scope.clone())
                .blocking_recv()??
        );
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        assert_eq!(
            db.pending_jobs(Some(scope.clone())).blocking_recv()??,
            vec![second.clone()]
        );
        assert!(!db.claim_job(first, scope).blocking_recv()??);
        let check = Connection::open(&path)?;
        // 跨语言领取保留入队时快照，旧格式按原有中文语义执行。
        let current = Scope::of(&s.clone().with_output(owl_ai::Output::LEGACY)).unwrap();
        assert_eq!(
            db.claim_tracked(second.clone(), current.clone())
                .blocking_recv()??
                .unwrap()
                .1,
            s.output
        );
        db.queue_jobs(vec![second.clone()], current.clone())
            .blocking_recv()??;
        check.execute("UPDATE skill_queue SET scope=?", [&current.0])?;
        assert_eq!(
            db.claim_tracked(second.clone(), Scope::of(&s).unwrap())
                .blocking_recv()??
                .unwrap()
                .1,
            owl_ai::Output::LEGACY
        );
        db.queue_jobs(vec![second.clone()], current)
            .blocking_recv()??;
        assert_eq!(
            check.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
            15
        );
        assert_eq!(
            check.query_row("SELECT hex(content) FROM files WHERE id='blob'", [], |r| {
                r.get::<_, String>(0)
            })?,
            "FFABCD"
        );
        assert_eq!(
            check.query_row(
                "SELECT value FROM preferences WHERE key='ai_config'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            serde_json::to_string(&s)?
        );
        check.execute(
            "DELETE FROM messages WHERE account=? AND id=?",
            params![second.owner, second.id],
        )?;
        assert_eq!(
            check.query_row("SELECT count(*) FROM skill_queue", [], |r| r
                .get::<_, i32>(0))?,
            0
        );
        Ok(())
    }
    /// 拒绝直接降级较新格式的数据库。
    #[test]
    fn future_schema_is_rejected_without_downgrade() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA user_version=99")?;
        assert!(Store::open(&path).is_err());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
            99
        );
        Ok(())
    }
    /// 切换授权、密钥或端点后旧任务永久失效。
    #[test]
    fn switching_grants_key_or_endpoint_drops_pending_jobs_permanently() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let mails = db
            .activate(
                Profiles::from_legacy(Account {
                    email: "test@example.invalid".into(),
                    ..Default::default()
                }),
                owl_core::sample::letters(),
            )
            .blocking_recv()??;
        let s = settings();
        let scope = Scope::of(&s).unwrap();
        for i in 0..5 {
            let mut updated = s.clone();
            match i {
                0 => updated.automation.enabled.clear(),
                1 => updated.keys[0].usage_id = Some("rotated".into()),
                2 => updated.keys[0].endpoint = "https://example.invalid/v1".into(),
                3 => updated.keys[0].model = "different".into(),
                _ => updated.active = None,
            }
            db.queue_jobs(vec![job(&mails[0])], scope.clone())
                .blocking_recv()??;
            db.save_preference("ai_config", updated).blocking_recv()??;
            assert!(
                db.pending_jobs(Some(scope.clone()))
                    .blocking_recv()??
                    .is_empty()
            );
        }
        Ok(())
    }
    /// 筛选视图不取消任务，停用只影响对应邮箱。
    #[test]
    fn filtering_keeps_background_work_disabling_only_removes_that_mailbox() -> Result<()> {
        let (db, mut profiles, _) = Store::open(Path::new(":memory:"))?;
        let scope = Scope::of(&settings()).unwrap();
        let mut jobs = vec![];
        for email in ["a@example.com", "b@example.com"] {
            let a = Account {
                email: email.into(),
                ..Default::default()
            };
            profiles.upsert(None, a.clone())?;
            let m = db
                .ingest(
                    a,
                    vec![Mail {
                        id: "same".into(),
                        ..Default::default()
                    }],
                )
                .blocking_recv()??;
            jobs.push(job(&m[0]));
        }
        db.queue_jobs(jobs.clone(), scope.clone())
            .blocking_recv()??;
        profiles.select(0)?;
        db.activate(profiles.clone(), vec![]).blocking_recv()??;
        assert_eq!(db.pending_jobs(Some(scope.clone())).blocking_recv()??, jobs);
        profiles.toggle(0)?;
        db.activate(profiles, vec![]).blocking_recv()??;
        assert_eq!(db.pending_jobs(Some(scope)).blocking_recv()??, jobs[1..]);
        Ok(())
    }
}
