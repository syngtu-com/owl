//! 本地变更和联动请求在同一个事务中提交。移动后只修改服务端定位，保留会话、待办引用。
//! @author Andersen
use super::*;
use owl_core::link::{Location, Operation, Pending};

/// 检查当前邮箱是否仍允许指定联动。
fn allowed(profiles: &Profiles, key: &str, op: Operation) -> bool {
    profiles.enabled().any(|(_, a)| a.key() == key)
        && profiles.vault.contains_key(key)
        && profiles.links.get(key).is_some_and(|s| s.allows(op))
}

/// 扩展同步目录只读。以库中当前归属和权限为准，不能由旧窗口提交的操作提升权限。
fn writable(db: &Connection, owner: &str, id: &str) -> Result<bool> {
    Ok(db
        .prepare_cached(
            "SELECT 1 FROM messages m WHERE account=? AND id=?
                AND NOT coalesce(json_extract(payload,'$.server_read_only'),0)
                AND NOT EXISTS(SELECT 1 FROM sync_sources s WHERE s.account=m.account AND s.mail_id=m.id AND s.read_only)",
        )?
        .exists(params![owner, id])?)
}

/// 清理已禁用范围内的联动任务。
pub(super) fn discard_disabled(tx: &Connection, profiles: &Profiles) -> Result<()> {
    let mut query = tx.prepare("SELECT q.seq,q.account,q.operation,q.automatic,q.requires_review FROM provider_queue q JOIN task_runs t ON t.id=q.run WHERE t.state NOT IN ('submitting','uncertain')")?;
    let mut remove = vec![];
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let op = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let owner = row.get::<_, String>(1)?;
        if !allowed(profiles, &owner, op)
            || (!row.get::<_, bool>(3)?
                && profiles.links[&owner].confirm[op.slot()] != row.get::<_, bool>(4)?)
        {
            remove.push(row.get::<_, i64>(0)?)
        }
    }
    for seq in remove {
        tx.execute("DELETE FROM provider_queue WHERE seq=?", [seq])?;
    }
    Ok(())
}

/// 从数据库恢复当前邮箱配置。
pub(super) fn profiles(db: &Connection) -> Result<Profiles> {
    let raw: String = db.query_row(
        "SELECT value FROM preferences WHERE key='profiles'",
        [],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&raw)?)
}

use approvals::{Remote, Ticket};
use owl_ai::{Capability, Decision, RuleId, Settings, Source};

/// 读取联动执行时适用的权限设置。
pub(super) fn policy(db: &Connection) -> Result<Settings> {
    let raw: Option<String> = db
        .query_row(
            "SELECT value FROM preferences WHERE key='ai_config'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|s| Settings::decode(&s))
        .unwrap_or_else(|| Ok(Settings::default()))
}
/// 判断自动联动需满足的约束。
fn automatic(s: &Settings, owner: &str, op: Operation) -> Decision {
    let (cap, rule) = match op {
        Operation::Star(true) => (Capability::ProviderStar, RuleId::Client),
        Operation::Junk(true) => (Capability::ProviderJunk, RuleId::Spam),
        _ => return Decision::Deny,
    };
    let access = s.access.scoped([owner], Source::Incoming);
    if !s.automation.enabled.contains(&rule)
        || !s.automation.includes(rule, owner)
        || !rule.missing(&access).is_empty()
    {
        return Decision::Deny;
    }
    s.scoped([owner], Source::Incoming)
        .evaluate(&[cap])
        .decision
}

/// 标记本次授权和服务器操作的对应关系。
fn stamp(s: &Settings, owner: &str, op: Operation) -> String {
    let access = s.access.scoped([owner], Source::Incoming);
    owl_ai::revision((
        access.allowed,
        access.ask,
        access.controls.privacy,
        op,
        s.current().map(|c| (c.target(), c.usage_id())),
    ))
}
/// 撤权后清除不能再提交的操作。
pub(super) fn revoke(tx: &Connection, s: &Settings) -> Result<()> {
    let mut query=tx.prepare("SELECT q.seq,q.account,q.operation,q.requires_review,q.policy_revision FROM provider_queue q JOIN task_runs t ON q.run=t.id WHERE automatic=1 AND t.state NOT IN ('submitting','uncertain')")?;
    let mut remove = vec![];
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let op = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let d = automatic(s, &row.get::<_, String>(1)?, op);
        if d == Decision::Deny
            || (d == Decision::Ask) != row.get::<_, bool>(3)?
            || row.get::<_, Option<String>>(4)? != Some(stamp(s, &row.get::<_, String>(1)?, op))
        {
            remove.push(row.get::<_, i64>(0)?);
        }
    }
    for seq in remove {
        tx.execute("DELETE FROM provider_queue WHERE seq=?", [seq])?;
    }
    Ok(())
}

/// 核验审批与当前联动目标一致。
pub(super) fn valid_review(tx: &Connection, t: &Ticket) -> Result<bool> {
    let Some(r) = &t.remote else { return Ok(false) };
    let p = profiles(tx)?;
    if !allowed(&p, &t.owner, r.op) || !writable(tx, &t.owner, &t.source)? {
        return Ok(false);
    }
    if r.automatic && automatic(&policy(tx)?, &t.owner, r.op) != Decision::Ask {
        return Ok(false);
    }
    Ok(tx.prepare("SELECT 1 FROM provider_queue q JOIN task_runs t ON q.run=t.id WHERE q.run=? AND q.account=? AND q.mail_id=? AND q.operation=? AND q.automatic=? AND t.state='waiting'")?.exists(params![t.run,t.owner,t.source,serde_json::to_string(&r.op)?,r.automatic])?)
}

/// 在本地变更事务中登记联动动作。
pub(super) fn enqueue(
    tx: &Connection,
    owner: &str,
    id: &str,
    op: Operation,
    parent: Option<&str>,
) -> Result<bool> {
    let p = profiles(tx)?;
    let auto = parent.is_some();
    let s = if auto {
        policy(tx)?
    } else {
        Settings::default()
    };
    let enabled =
        Location::original(id).is_some() && allowed(&p, owner, op) && writable(tx, owner, id)?;
    let decision = if !enabled {
        Decision::Deny
    } else if auto {
        automatic(&s, owner, op)
    } else if p.links[owner].confirm[op.slot()] {
        Decision::Ask
    } else {
        Decision::Allow
    };
    // 新标记替代尚未提交的旧标记，移出原文件夹也取消未批准的移动。
    if !auto {
        let mut stmt=tx.prepare("SELECT seq,operation,state FROM provider_queue q JOIN task_runs t ON t.id=q.run WHERE q.account=? AND q.mail_id=? AND state NOT IN ('submitting','uncertain') ORDER BY seq DESC")?;
        let mut rows = stmt.query(params![owner, id])?;
        let mut remove = vec![];
        while let Some(r) = rows.next()? {
            let old: Operation = serde_json::from_str(&r.get::<_, String>(1)?)?;
            let pending = r.get::<_, String>(2)? == "waiting";
            if (old.slot() == op.slot() && (op.slot() < 2 || pending))
                || (pending && old.slot() >= 2 && op.slot() >= 2)
            {
                remove.push(r.get::<_, i64>(0)?);
            }
        }
        for seq in remove {
            tx.execute("DELETE FROM provider_queue WHERE seq=?", [seq])?;
        }
    }
    if decision == Decision::Deny {
        if let Some(run) = parent {
            tracking::mark(
                tx,
                run,
                "done",
                if enabled {
                    "本机已完成 · 服务商写回未授权"
                } else {
                    "本机已完成 · 无可用联动"
                },
            )?;
        }
        return Ok(false);
    }
    let mut t = Ticket::mail(
        &jobs::JobRef {
            owner: owner.into(),
            id: id.into(),
            spam_only: false,
        },
        &s,
    );
    t.run = t.id.to_string();
    t.target = tx.query_row(
        "SELECT json_extract(payload,'$.subject') FROM messages WHERE account=? AND id=?",
        params![owner, id],
        |r| r.get(0),
    )?;
    t.remote = Some(Remote {
        op,
        automatic: auto,
    });
    t.requested = op.label().into();
    let label = format!(
        "{} · {}",
        if auto { "自动联动" } else { "手动联动" },
        op.label()
    );
    tx.execute("INSERT INTO task_runs(id,account,source,kind,label,state,detail,parent) VALUES(?,?,?,'provider',?,'queued','本机已完成，等待服务商写回',?)",params![t.run,owner,id,label,parent])?;
    let ask = decision == Decision::Ask;
    tx.execute("INSERT INTO provider_queue(account,mail_id,operation,run,automatic,requires_review,expires,policy_revision) VALUES(?,?,?,?,?,?,?,?)",params![owner,id,serde_json::to_string(&op)?,t.run,auto,ask,ask.then_some(t.expires),auto.then(||stamp(&s,owner,op))])?;
    if ask {
        tx.execute(
            "INSERT INTO approvals VALUES(?,?,?,?,?)",
            params![
                t.run,
                owner,
                id,
                format!("provider-{}", t.run),
                serde_json::to_string(&t)?
            ],
        )?;
    }
    Ok(!ask)
}

impl Store {
    /// 在数据库线程读取该账号最近一次已提交的网络设置。查询失败时停止连接。
    pub fn mail_route(
        &self,
        account: &Account,
    ) -> oneshot::Receiver<Result<owl_core::network::Route>> {
        let account = account.clone();
        self.run(move |db| profiles(db)?.network.route(&account))
    }

    /// 在实际发出 UID STORE 或 MOVE 前执行最后一次授权检查并持久化提交意图。
    pub fn begin_submission(&self, job: &Pending) -> oneshot::Receiver<Result<bool>> {
        let mail_id = job.mail_id.clone();
        let (seq, key, op, reference) = (
            job.seq,
            job.account.key(),
            job.operation,
            job.credential.clone(),
        );
        self.run(move|db|{
            let tx=db.transaction()?;
            let p=profiles(&tx)?;
            if !allowed(&p,&key,op)||p.vault[&key]!=reference||!writable(&tx,&key,&mail_id)?{return Ok(false);}
            let Some((run,auto,review,revision))=tx.query_row("SELECT run,automatic,requires_review,policy_revision FROM provider_queue WHERE seq=? AND account=? AND mail_id=? AND operation=? AND (expires IS NULL OR expires>unixepoch())",params![seq,key,mail_id,serde_json::to_string(&op)?],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,bool>(2)?,r.get::<_,Option<String>>(3)?))).optional()? else{return Ok(false)};
            if auto{
                let s=policy(&tx)?;if revision!=Some(stamp(&s,&key,op)){return Ok(false);}let d=automatic(&s,&key,op);
                if d==Decision::Deny||(d==Decision::Ask)!=review{return Ok(false);}
 let cap=match op{Operation::Star(true)=>Capability::ProviderStar,Operation::Junk(true)=>Capability::ProviderJunk,_=>return Ok(false)};
 let scoped=s.scoped([key.as_str()],Source::Incoming);
 let Some(grant)=scoped.for_approved_operation(&[cap]) else{return Ok(false)};
 grant.execute(cap,||())?;
            }
            let ok=tx.execute("UPDATE task_runs SET state='submitting',detail='已核验授权，正在提交服务商' WHERE id=? AND state IN ('approved','queued','failed')",[run])?==1;
            tx.commit()?;
            Ok(ok)
        })
    }
    /// 保留失败状态供后续核对。
    pub fn fail_action(&self, seq: i64) -> oneshot::Receiver<Result<()>> {
        self.run(move|db|{
            db.execute("UPDATE task_runs SET state=CASE WHEN state='submitting' THEN 'uncertain' ELSE 'failed' END,
               detail=CASE WHEN state='submitting' THEN '服务商未确认，请先核对远端结果' ELSE '提交前失败，请检查网络、授权码或服务商文件夹' END
               WHERE id=(SELECT run FROM provider_queue WHERE seq=?) AND state IN ('submitting','queued','approved','failed')",[seq])?;
            Ok(())
        })
    }
    /// 只查询当前邮箱仍在队列中且需处理的写回，不受执行记录分页和历史失败影响。
    pub fn link_attention(&self, owner: String) -> oneshot::Receiver<Result<bool>> {
        self.run(move |db| {
            Ok(db
                .prepare_cached(
                    "SELECT 1 FROM provider_queue q JOIN task_runs t ON t.id=q.run
                 WHERE q.account=? AND t.state IN ('failed','uncertain')",
                )?
                .exists([owner])?)
        })
    }
    /// 按人工确认结果处理结果不明的提交。
    pub fn resolve_submission(&self, run: String, retry: bool) -> oneshot::Receiver<Result<()>> {
        self.run(move|db|{
            let tx=db.transaction()?;
            let (key,mail,raw,state):(String,String,String,String)=tx.query_row("SELECT q.account,q.mail_id,q.operation,t.state FROM provider_queue q JOIN task_runs t ON t.id=q.run WHERE q.run=? AND t.state IN ('uncertain','failed')",[&run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            if retry{
                anyhow::ensure!(state=="failed","提交结果不确定，不允许重放");
                tracking::mark(&tx,&run,"queued","仅重试服务商写回")?;
            }else{
                let op:Operation=serde_json::from_str(&raw)?;
                tracking::mark(&tx,&run,"cancelled","用户已核对，停止写回")?;
                tx.execute("DELETE FROM provider_queue WHERE run=?",[run])?;
                if state=="uncertain"&&op.slot()>=2{
                    tx.execute("DELETE FROM provider_queue WHERE account=? AND mail_id=?",params![key,mail])?;
                    // 远端移动可能已经更换 UID。旧定位不可继续使用。
                    tx.execute("INSERT OR REPLACE INTO provider_locations VALUES(?,?,?,?)",params![key,mail,mail,serde_json::to_string(&Location{folder:String::new(),uid:0,validity:0,before_trash:None})?])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 保存本地动作及获准的联动任务。
    pub fn save_action(
        &self,
        a: &Account,
        m: &Mail,
        op: Operation,
    ) -> oneshot::Receiver<Result<bool>> {
        let (a, m) = (a.clone(), m.clone());
        self.run(move |db| {
            let tx = db.transaction()?;
            let key = a.key();
            anyhow::ensure!(m.owner == key, "邮件归属已改变");
            write(&tx, &a, std::slice::from_ref(&m), false)?;
            let queued = enqueue(&tx, &key, &m.id, op, None)?;
            tx.commit()?;
            Ok(queued)
        })
    }

    /// 仅为用户手动查看原信定位，优先使用邮箱联动移动后的 UID。
    pub fn original_location(
        &self,
        account: Account,
        id: String,
    ) -> oneshot::Receiver<Result<(Location, String)>> {
        self.run(move |db| {
            let profiles = profiles(db)?;
            let key = account.key();
            anyhow::ensure!(profiles.enabled().any(|(_,a)| a == &account), "该邮箱未启用");
            let credential = profiles.vault.get(&key).context("未保存邮箱凭据")?.clone();
            let moved: Option<String> = db.query_row(
                "SELECT l.location FROM messages m LEFT JOIN provider_locations l ON m.account=l.account AND m.id=l.mail_id WHERE m.account=?1 AND m.id=?2",
                params![key,id], |row| row.get(0))?;
            let location = match moved {
                Some(raw) => serde_json::from_str::<Location>(&raw)?,
                None => Location::original(&id).context("没有服务器原信定位")?,
            };
            anyhow::ensure!(location.uid != 0 && location.validity != 0 && !location.folder.is_empty() && !location.folder.chars().any(char::is_control), "服务器定位失效");
            Ok((location, credential))
        })
    }

    /// 单个邮箱串行，同一封信前面的动作失败时先跳过后续动作，其他邮件仍可处理。
    pub fn next_action(
        &self,
        account: Account,
        after: i64,
    ) -> oneshot::Receiver<Result<Option<Pending>>> {
        self.run(move|db|{
            let key=account.key();
            db.execute("UPDATE task_runs SET state='expired',detail='已超过审批有效期' WHERE id IN (SELECT run FROM provider_queue WHERE expires<=unixepoch()) AND state IN ('waiting','approved','failed','queued')",[])?;
            db.execute("DELETE FROM provider_queue WHERE run IN (SELECT id FROM task_runs WHERE state='expired')",[])?;
            let row:Option<(i64,String,String,Option<String>)>=db.query_row(
                "SELECT q.seq,q.mail_id,q.operation,l.location FROM provider_queue q
                 JOIN task_runs t ON t.id=q.run AND t.state IN ('queued','approved','failed') JOIN messages m ON m.account=q.account AND m.id=q.mail_id
                 LEFT JOIN provider_locations l ON l.account=q.account AND l.mail_id=q.mail_id
                 WHERE q.account=? AND q.seq>? AND NOT coalesce(json_extract(m.payload,'$.server_read_only'),0)
                 AND NOT EXISTS(SELECT 1 FROM sync_sources s WHERE s.account=m.account AND s.mail_id=m.id AND s.read_only)
                 AND NOT EXISTS (
                    SELECT 1 FROM provider_queue p WHERE p.account=q.account AND p.mail_id=q.mail_id AND p.seq<q.seq)
                 ORDER BY q.seq LIMIT 1",params![key,after],
                 |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
            let Some((seq,mail_id,raw,location))=row else{return Ok(None)};
            let profiles=profiles(db)?;
            let operation=serde_json::from_str(&raw)?;
            if account.email.is_empty() || !allowed(&profiles,&key,operation) || !profiles.enabled().any(|(_,a)|*a==account) {return Ok(None)}
            let location=match location {
                Some(raw)=>serde_json::from_str(&raw)?,
                None=>Location::original(&mail_id).context("无法定位服务器邮件")?,
            };
            Ok(Some(Pending{seq,account,mail_id,operation,location,credential:profiles.vault[&key].clone()}))
        })
    }

    /// 落盘服务器回执并更新原信位置。
    pub fn finish_action(
        &self,
        job: Pending,
        moved: Option<Location>,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move|db|{
            let tx=db.transaction()?;
            let key=job.account.key();
            // 请求在途时用户可能又改变了目标状态。远端 UID 仍须记录，但不能删除后续请求。
            let missing=moved.as_ref().is_some_and(|l|l.uid==0);
            if let Some(loc)=moved {
                tx.execute("INSERT OR REPLACE INTO provider_locations(account,mail_id,download_id,location)
                    SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM messages WHERE account=?1 AND id=?2)",
                    params![key,job.mail_id,loc.download_id(),serde_json::to_string(&loc)?])?;
            }
            let (state,detail)=if missing{("uncertain","服务商已移动，未返回新编号，请核对位置")}else{("done","服务商已确认，本机与远端处理完成")};
            tx.execute("UPDATE task_runs SET state=?,detail=? WHERE id=(SELECT run FROM provider_queue WHERE seq=?)",params![state,detail,job.seq])?;
            if !missing{tx.execute("DELETE FROM provider_queue WHERE seq=? AND account=? AND mail_id=?",params![job.seq,key,job.mail_id])?;}
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::link::LinkSettings;

    /// 创建联动测试的账号配置。
    fn account(name: &str) -> Account {
        Account {
            email: format!("{name}@example.com"),
            imap: "imap.example.com".into(),
            smtp: "smtp.example.com".into(),
        }
    }
    /// 构造带服务器位置的原信。
    fn mail(a: &Account, id: &str) -> Mail {
        Mail {
            owner: a.key(),
            id: id.into(),
            ..Mail::default()
        }
    }
    /// 建立明确允许联动的测试条件。
    fn enabled(a: &Account) -> Profiles {
        let mut p = Profiles::from_legacy(a.clone());
        p.vault.insert(a.key(), "credential-ref".into());
        p.links.insert(
            a.key(),
            LinkSettings {
                enabled: true,
                ..Default::default()
            },
        );
        p
    }

    /// 本地阅读状态跨重启且默认不写回。
    #[test]
    fn reading_persists_across_restart_without_writeback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, _, _) = Store::open(&path)?;
        let a = account("offline");
        let letters = db
            .activate(
                Profiles::from_legacy(a.clone()),
                vec![Mail {
                    unread: true,
                    ..mail(&a, "imap-1-1")
                }],
            )
            .blocking_recv()??;
        let mut opened = letters.into_iter().find(|m| m.unread).unwrap();
        opened.unread = false;
        assert!(
            !db.save_action(&a, &opened, Operation::Seen(true))
                .blocking_recv()??
        );
        drop(db);
        let (db, _, restored) = Store::open(&path)?;
        assert!(!restored.iter().find(|m| m.id == opened.id).unwrap().unread);
        assert!(db.next_action(a, 0).blocking_recv()??.is_none());
        Ok(())
    }

    /// 仅为已授权的下载邮件变更排队。
    #[test]
    fn only_authorized_changes_on_downloaded_mail_are_queued() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let a = account("first");
        let b = account("second");
        let mut p = enabled(&a);
        p.upsert(None, b.clone())?;
        p.vault.insert(b.key(), "b-secret-ref".into());
        db.activate(p.clone(), vec![]).blocking_recv()??;
        let star = Operation::Star(true);
        let m = mail(&a, "imap-2-1");
        assert!(
            !db.save_action(
                &account("unknown"),
                &mail(&account("unknown"), "imap-1-1"),
                star
            )
            .blocking_recv()??
        );
        assert!(
            !db.save_action(&a, &Mail::draft(&a), star)
                .blocking_recv()??
        );
        assert!(
            !db.save_action(&b, &mail(&b, &m.id), star)
                .blocking_recv()??
        );
        assert!(
            !db.save_action(&a, &m, Operation::Trash(true))
                .blocking_recv()??
        );
        assert!(db.save_action(&a, &m, star).blocking_recv()??);
        assert!(db.next_action(b.clone(), 0).blocking_recv()??.is_none());
        p.links.get_mut(&a.key()).unwrap().star = false;
        db.activate(p.clone(), vec![]).blocking_recv()??;
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        assert!(
            db.save_action(&a, &m, Operation::Seen(true))
                .blocking_recv()??
        );
        p.toggle(0)?;
        db.activate(p.clone(), vec![]).blocking_recv()??;
        p.toggle(0)?;
        db.activate(p.clone(), vec![]).blocking_recv()??;
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        p.vault.clear();
        db.activate(p.clone(), vec![]).blocking_recv()??;
        assert!(
            !db.save_action(&a, &m, Operation::Seen(true))
                .blocking_recv()??
        );
        p.remove(0)?;
        assert!(!p.links.contains_key(&a.key()));
        Ok(())
    }

    /// 队列跨重启跟踪移动后的编号并避免重复下载。
    #[test]
    fn queue_survives_restart_and_tracks_new_uids_without_duplicate_downloads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let a = account("one");
        let (db, _, _) = Store::open(&path)?;
        let p = enabled(&a);
        db.activate(p.clone(), vec![]).blocking_recv()??;
        let mut m = mail(&a, "imap-23-42");
        m.folder = owl_core::model::Folder::Archive;
        db.save_action(&a, &m, Operation::Archive(true))
            .blocking_recv()??;
        db.save_action(&a, &m, Operation::Star(true))
            .blocking_recv()??;
        db.save_action(&a, &m, Operation::Star(false))
            .blocking_recv()??;
        let first = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        assert!(
            db.next_action(a.clone(), first.seq)
                .blocking_recv()??
                .is_none()
        );
        drop(db);
        let (db, persisted, _) = Store::open(&path)?;
        assert_eq!(persisted.links, p.links);
        let next = || {
            db.next_action(a.clone(), 0)
                .blocking_recv()
                .unwrap()
                .unwrap()
                .unwrap()
        };
        assert_eq!(first.seq, next().seq);
        let archived = Location {
            folder: "Archive".into(),
            uid: 6,
            validity: 17,
            before_trash: None,
        };
        db.finish_action(first, Some(archived.clone()))
            .blocking_recv()??;
        let second = next();
        assert_eq!(second.operation, Operation::Star(false));
        assert_eq!(second.location, archived);
        db.finish_action(second, None).blocking_recv()??;
        db.save_action(&a, &m, Operation::Archive(false))
            .blocking_recv()??;
        db.finish_action(next(), Location::original("imap-23-88"))
            .blocking_recv()??;
        assert!(db.known(&a).blocking_recv()??.contains("imap-23-88"));
        assert!(
            db.ingest(a.clone(), vec![mail(&a, "imap-23-88")])
                .blocking_recv()??
                .is_empty()
        );
        db.save_action(&a, &m, Operation::Star(true))
            .blocking_recv()??;
        assert_eq!(next().location.uid, 88);
        db.clean(storage::Cleanup::Mailbox(a.key()), p)
            .blocking_recv()??;
        assert!(db.known(&a).blocking_recv()??.is_empty());
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        Ok(())
    }

    /// 审核范围持久化且避免重复提交。
    #[test]
    fn review_is_durable_scoped_and_prevents_duplicate_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("link.db");
        let a = account("work");
        let (db, _, _) = Store::open(&path)?;
        let mut p = enabled(&a);
        p.links.get_mut(&a.key()).unwrap().confirm[0] = true;
        db.activate(p, vec![]).blocking_recv()??;
        let mut m = mail(&a, "imap-2-1");
        m.starred = true;
        assert!(
            !db.save_action(&a, &m, Operation::Star(true))
                .blocking_recv()??
        );
        db.save_action(&a, &mail(&a, "imap-2-2"), Operation::Seen(true))
            .blocking_recv()??;
        let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        assert_eq!(job.mail_id, "imap-2-2");
        assert!(db.begin_submission(&job).blocking_recv()??);
        db.finish_action(job, None).blocking_recv()??;
        drop(db);
        let (db, _, mails) = Store::open(&path)?;
        assert!(mails.iter().any(|x| x.id == m.id && x.starred));
        let t = db.waiting(Settings::default()).blocking_recv()??.remove(0);
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        assert!(
            db.take_approval(t.id, Settings::default(), true)
                .blocking_recv()??
                .is_some()
        );
        assert!(
            db.take_approval(t.id, Settings::default(), true)
                .blocking_recv()??
                .is_none()
        );
        let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        assert!(db.begin_submission(&job).blocking_recv()??);
        assert!(!db.begin_submission(&job).blocking_recv()??);
        db.finish_action(job, None).blocking_recv()??;
        let runs = db.task_runs().blocking_recv()??;
        let run = runs.iter().find(|r| r.id == t.run).unwrap();
        assert_eq!(
            run.events
                .iter()
                .map(|e| e.state.as_str())
                .collect::<Vec<_>>(),
            ["queued", "waiting", "approved", "submitting", "done"]
        );
        assert!(db.next_action(a, 0).blocking_recv()??.is_none());
        Ok(())
    }

    /// 本机垃圾判定不授予远端移动权，撤权取消认领。
    #[test]
    fn local_spam_decision_never_grants_remote_move_and_revocation_cancels_claim() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let a = account("spam");
        let mut p = enabled(&a);
        p.links.get_mut(&a.key()).unwrap().junk = true;
        db.activate(p, vec![]).blocking_recv()??;
        let mut s = Settings::default();
        s.automation.enabled.insert(RuleId::Spam);
        s.access.allowed.extend(RuleId::Spam.required());
        let run = |n: &str| -> Result<()> {
            let m = mail(&a, n);
            db.ingest(a.clone(), vec![m]).blocking_recv()??;
            assert!(
                db.record_spam(
                    a.key(),
                    n.into(),
                    true,
                    Some(uuid::Uuid::new_v4().to_string())
                )
                .blocking_recv()??
            );
            Ok(())
        };
        db.save_preference("ai_config", s.clone())
            .blocking_recv()??;
        run("imap-1-1")?;
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        s.access.set(Capability::ProviderJunk, Decision::Allow);
        s.access
            .mailboxes
            .insert(a.key(), [(Capability::ProviderJunk, Decision::Ask)].into());
        db.save_preference("ai_config", s.clone())
            .blocking_recv()??;
        run("imap-1-2")?;
        run("imap-1-3")?;
        let items = db.waiting(s.clone()).blocking_recv()??;
        assert_eq!(items.len(), 2);
        assert!(items[0].remote.as_ref().unwrap().automatic);
        db.take_approval(items[0].id, s.clone(), false)
            .blocking_recv()??;
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        db.take_approval(items[1].id, s.clone(), true)
            .blocking_recv()??;
        let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        assert_eq!(job.operation, Operation::Junk(true));
        s.access.set(Capability::ProviderJunk, Decision::Deny);
        db.save_preference("ai_config", s).blocking_recv()??;
        assert!(!db.begin_submission(&job).blocking_recv()??);
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        let runs = db.task_runs().blocking_recv()??;
        assert!(runs.iter().any(|r| r.state == "rejected"));
        assert!(runs.iter().any(|r| r.state == "cancelled"));
        Ok(())
    }

    /// 单封待核对不能阻止关闭联动。取消未提交任务后仍要逐封核对，不能重放已提交操作。
    #[test]
    fn link_settings_remain_editable_during_review() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let a = account("review");
        let mut profiles = enabled(&a);
        db.activate(profiles.clone(), vec![]).blocking_recv()??;
        for id in ["imap-2-1", "imap-2-2", "imap-2-3"] {
            db.save_action(&a, &mail(&a, id), Operation::Seen(true))
                .blocking_recv()??;
            let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
            if id != "imap-2-3" {
                assert!(db.begin_submission(&job).blocking_recv()??);
            }
            db.fail_action(job.seq).blocking_recv()??;
        }
        assert!(db.link_attention(a.key()).blocking_recv()??);
        assert!(
            !db.link_attention(account("other").key())
                .blocking_recv()??
        );
        profiles.links.get_mut(&a.key()).unwrap().enabled = false;
        db.activate(profiles, vec![]).blocking_recv()??;
        let mut tasks = db.task_runs().blocking_recv()??;
        assert_eq!(tasks.iter().filter(|r| r.state == "cancelled").count(), 1);
        tasks.retain(|r| r.state == "uncertain");
        assert_eq!(tasks.len(), 2);
        for task in tasks {
            assert!(db.link_attention(a.key()).blocking_recv()??);
            db.resolve_submission(task.id, false).blocking_recv()??;
        }
        assert!(!db.link_attention(a.key()).blocking_recv()??);
        assert!(db.next_action(a, 0).blocking_recv()??.is_none());
        Ok(())
    }

    /// 崩溃后不重放结果不明的移动操作。
    #[test]
    fn crash_during_submission_never_replays_unknown_move() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("interrupted.db");
        let a = account("archive");
        let (db, _, _) = Store::open(&path)?;
        db.activate(enabled(&a), vec![]).blocking_recv()??;
        db.save_action(&a, &mail(&a, "imap-2-1"), Operation::Archive(true))
            .blocking_recv()??;
        let job = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        db.fail_action(job.seq).blocking_recv()??;
        let run = db.task_runs().blocking_recv()??.remove(0);
        assert_eq!(run.state, "failed");
        db.resolve_submission(run.id.clone(), true)
            .blocking_recv()??;
        let retry = db.next_action(a.clone(), 0).blocking_recv()??.unwrap();
        assert_eq!(job.seq, retry.seq);
        assert!(db.begin_submission(&retry).blocking_recv()??);
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        assert!(db.next_action(a.clone(), 0).blocking_recv()??.is_none());
        assert_eq!(db.task_runs().blocking_recv()??[0].state, "uncertain");
        assert!(
            db.resolve_submission(run.id.clone(), true)
                .blocking_recv()?
                .is_err()
        );
        db.resolve_submission(run.id, false).blocking_recv()??;
        assert!(db.next_action(a, 0).blocking_recv()??.is_none());
        Ok(())
    }
}
