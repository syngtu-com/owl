//! 等待点与排队任务分开。后台不持有接收端，重启后由用户显式领取一次。
use super::*;
use chrono::Utc;
use owl_ai::{RuleId, Settings, Source};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub start: i64,
    pub end: i64,
    pub date: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Remote {
    pub op: owl_core::link::Operation,
    pub automatic: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ticket {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<owl_ai::HistorySkill>,
    pub run: String,
    #[serde(default)]
    pub remote: Option<Remote>,
    pub id: Uuid,
    pub owner: String,
    pub source: String,
    pub spam_only: bool,
    pub target: String,
    pub rule: Option<RuleId>,
    pub requested: String,
    pub uses_model: bool,
    pub report: Option<Window>,
    pub expires: i64,
    pub targets: Vec<String>,
    scope: String,
}
impl Ticket {
    pub fn renew(&mut self) {
        self.id = Uuid::new_v4();
        self.expires = Utc::now().timestamp() + 7 * 86400;
    }
    pub fn mail(job: &jobs::JobRef, settings: &Settings) -> Self {
        let mut t = Self {
            run: Uuid::new_v4().to_string(),
            remote: None,
            history: None,
            id: Uuid::new_v4(),
            owner: job.owner.clone(),
            source: job.id.clone(),
            spam_only: job.spam_only,
            target: String::new(),
            rule: None,
            requested: String::new(),
            uses_model: false,
            report: None,
            expires: Utc::now().timestamp() + 7 * 86400,
            targets: vec![],
            scope: String::new(),
        };
        t.scope = t.signature(settings);
        t
    }
    pub fn history(job: &jobs::JobRef, s: &Settings, skill: owl_ai::HistorySkill) -> Self {
        let mut t = Self::mail(job, s);
        t.history = Some(skill);
        t.scope = t.signature(s);
        t
    }
    pub fn timed(
        owner: String,
        source: String,
        window: Window,
        rule: RuleId,
        settings: &Settings,
    ) -> Self {
        let mut t = Self::mail(
            &jobs::JobRef {
                owner,
                id: source,
                spam_only: false,
            },
            settings,
        );
        t.report = Some(window);
        t.rule = Some(rule);
        t.scope = t.signature(settings);
        t
    }
    pub fn origin(&self) -> Source {
        if self.report.is_none() {
            Source::Incoming
        } else if self.source.starts_with("manual/") {
            Source::ManualReport
        } else {
            Source::Scheduled
        }
    }
    pub fn label(&self) -> &'static str {
        if let Some(r) = &self.remote {
            return r.op.label();
        }
        self.rule.map_or_else(
            || {
                self.history
                    .map_or("读取收件并匹配规则", owl_ai::HistorySkill::label)
            },
            RuleId::label,
        )
    }
    fn kind(&self) -> &'static str {
        match (&self.report, self.rule) {
            (None, _) => "mail",
            (_, Some(RuleId::Daily)) => "daily",
            _ => "weekly",
        }
    }
    fn signature(&self, s: &Settings) -> String {
        let mut access = s.access.scoped([self.owner.as_str()], self.origin());
        access.controls.days = 0;
        access.controls.budget = Default::default();
        access.controls.keys.clear();
        let rules: Vec<_> = RuleId::ALL
            .into_iter()
            .filter(|&r| {
                s.automation.includes(r, &self.owner)
                    && (self.origin() == Source::ManualReport || s.automation.enabled.contains(&r))
                    && if self.report.is_some() {
                        Some(r) == self.rule
                    } else {
                        !matches!(r, RuleId::Daily | RuleId::Weekly)
                    }
            })
            .collect();
        let model = s.current().map(|c| {
            (
                c.usage_id(),
                &c.provider,
                c.url().ok().map(|u| u.to_string()),
                &c.model,
            )
        });
        let timing = if self.origin() == Source::Scheduled {
            Some(if self.rule == Some(RuleId::Daily) {
                s.automation.daily
            } else {
                s.automation.weekly
            })
        } else {
            None
        };
        let base = owl_ai::revision((access, rules, model, &s.customers, timing));
        match self.history {
            Some(skill) => owl_ai::revision((
                base,
                skill,
                s.automation.includes(skill.rule(), &self.owner),
                &self.owner,
                &self.source,
            )),
            None => base,
        }
    }
    pub fn valid(&self, s: &Settings) -> bool {
        self.expires > Utc::now().timestamp()
            && (self.remote.as_ref().is_some_and(|r| !r.automatic)
                || self.scope == self.signature(s))
    }
}
fn read_all(db: &Connection) -> Result<Vec<Ticket>> {
    let rows = db
        .prepare("SELECT payload FROM approvals ORDER BY rowid")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|raw| Ok(serde_json::from_str(&raw)?))
        .collect()
}
pub(super) fn prune(db: &Connection, settings: &Settings) -> Result<Vec<Ticket>> {
    let mut pending = vec![];
    for t in read_all(db)? {
        if t.valid(settings) {
            pending.push(t)
        } else {
            db.execute("DELETE FROM approvals WHERE token=?", [t.id.to_string()])?;
        }
    }
    Ok(pending)
}
fn active(db: &Connection, t: &Ticket) -> Result<bool> {
    let raw: String = db.query_row(
        "SELECT value FROM preferences WHERE key='profiles'",
        [],
        |r| r.get(0),
    )?;
    let profiles: Profiles = serde_json::from_str(&raw)?;
    if !profiles.can_process(&t.owner) {
        return Ok(false);
    }
    if t.report.is_some() {
        return Ok(true);
    }
    Ok(db.prepare("SELECT 1 FROM messages WHERE account=? AND id=? AND json_extract(payload,'$.folder')='Inbox'")?.exists(params![t.owner,t.source])?)
}
impl Store {
    pub fn waiting(&self, settings: Settings) -> oneshot::Receiver<Result<Vec<Ticket>>> {
        self.run(move |db| prune(db, &settings))
    }
    pub fn park(
        &self,
        mut t: Ticket,
        customers: Vec<String>,
    ) -> oneshot::Receiver<Result<Option<Ticket>>> {
        self.run(move |db| {
            let tx=db.transaction()?;
            if !active(&tx,&t)?{return Ok(None);}
            let saved:Option<String>=tx.query_row("SELECT value FROM preferences WHERE key='ai_config'",[],|r|r.get(0)).optional()?;
            if let Some(raw)=saved && !t.valid(&Settings::decode(&raw)?){return Ok(None);}
            let now=Utc::now().timestamp();
            let key=params![t.owner,t.source,t.kind()];
            tx.execute("DELETE FROM approvals WHERE account=?1 AND source=?2 AND kind=?3 AND json_extract(payload,'$.expires')<=?4",params![t.owner,t.source,t.kind(),now])?;
            if tx.prepare("SELECT 1 FROM approvals WHERE account=? AND source=? AND kind=?")?.exists(key)?{return Ok(None);}
            if let Some(w)=&t.report{
                let daily=t.rule==Some(RuleId::Daily);
                t.targets=tx.prepare(&workflows::report_query("m.id"))?
                    .query_map(params![t.owner,w.start,w.end,daily,serde_json::to_string(&customers)?,Option::<String>::None],|r|r.get(0))?
                    .take(50).collect::<rusqlite::Result<_>>()?;
                if t.targets.is_empty(){return Ok(None);}
                t.target=format!("{} · {} 封 · 保存到智能报告",w.date,t.targets.len());
            }else if t.history.is_none(){
                tx.execute("DELETE FROM skill_queue WHERE account=? AND mail_id=?",params![t.owner,t.source])?;
            }
            tx.execute("INSERT INTO approvals VALUES(?,?,?,?,?)",params![t.id.to_string(),t.owner,t.source,t.kind(),serde_json::to_string(&t)?])?;
            tx.commit()?;
            Ok(Some(t))
        })
    }
    pub fn take_approval(
        &self,
        id: Uuid,
        settings: Settings,
        approve: bool,
    ) -> oneshot::Receiver<Result<Option<Ticket>>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let raw: Option<String> = tx
                .query_row(
                    "SELECT payload FROM approvals WHERE token=?",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(raw) = raw else { return Ok(None) };
            let t: Ticket = serde_json::from_str(&raw)?;
            let valid = t.id == id
                && t.valid(&settings)
                && if t.remote.is_some() {
                    link::valid_review(&tx, &t)?
                } else {
                    active(&tx, &t)?
                };
            if valid {
                let (state, note) = if approve {
                    ("approved", "用户已批准本次操作")
                } else {
                    ("rejected", "用户拒绝本次操作")
                };
                tracking::mark(
                    &tx,
                    &t.run,
                    state,
                    format!("{} · {}", t.label(), note).as_str(),
                )?;
            }
            tx.execute("DELETE FROM approvals WHERE token=?", [id.to_string()])?;
            tx.commit()?;
            Ok(valid.then_some(t))
        })
    }
}
