//! 等待点与排队任务分开。后台不持有接收端，重启后由用户显式领取一次。
//! @author Andersen
use super::*;
use chrono::Utc;
use owl_ai::{RuleId, Settings, Source};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 本次报告审核绑定的时间窗口。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    /// 统计起点时间戳。
    pub start: i64,
    /// 统计终点时间戳。
    pub end: i64,
    /// 用于标记报告日期的本地日期。
    pub date: String,
}
/// 等待批准的服务商联动。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Remote {
    /// 需要在服务器执行的动作。
    pub op: owl_core::link::Operation,
    /// 是否由后台规则发起。
    pub automatic: bool,
}
/// 可跨重启恢复的单次审批。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ticket {
    /// 新请求固定语言及模板版本。缺字段的旧记录使用旧签名和原始中文默认值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<owl_ai::Generation>,
    /// 仅允许执行的历史处理技能。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<owl_ai::HistorySkill>,
    /// 原执行流程的关联标识。
    pub run: String,
    /// 可选的服务商联动请求。
    #[serde(default)]
    pub remote: Option<Remote>,
    /// 防止重复消费的审批编号。
    pub id: Uuid,
    /// 审批所属的邮箱。
    pub owner: String,
    /// 触发处理的来源标识。
    pub source: String,
    /// 是否只执行垃圾邮件复核。
    pub spam_only: bool,
    /// 本次申请对应的目标。
    pub target: String,
    /// 原始自动化规则。
    pub rule: Option<RuleId>,
    /// 需要用户确认的操作描述。
    pub requested: String,
    /// 是否需要将内容交给模型。
    pub uses_model: bool,
    /// 本次报告的统计区间。
    pub report: Option<Window>,
    /// 审批失效时间戳。
    pub expires: i64,
    /// 审批时固定的目标集合。
    pub targets: Vec<String>,
    /// 绑定授权状态的范围校验值。
    scope: String,
}
impl Ticket {
    /// 不从当前界面猜测历史请求的语言。
    pub fn output(&self) -> owl_ai::Output {
        self.generation
            .map_or(owl_ai::Output::LEGACY, |g| g.language)
    }

    /// 续建审批时更新有效信息。
    pub fn renew(&mut self) {
        self.id = Uuid::new_v4();
        self.expires = Utc::now().timestamp() + 7 * 86400;
    }
    /// 为单封收件任务建立审批。
    pub fn mail(job: &jobs::JobRef, settings: &Settings) -> Self {
        let mut t = Self {
            generation: Some(settings.output.generation()),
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
    /// 限定为一次历史技能处理的审批。
    pub fn history(job: &jobs::JobRef, s: &Settings, skill: owl_ai::HistorySkill) -> Self {
        let mut t = Self::mail(job, s);
        t.history = Some(skill);
        t.scope = t.signature(s);
        t
    }
    /// 为指定统计窗口建立报告审批。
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
    /// 还原用于权限判断的请求来源。
    pub fn origin(&self) -> Source {
        if self.report.is_none() {
            Source::Incoming
        } else if self.source.starts_with("manual/") {
            Source::ManualReport
        } else {
            Source::Scheduled
        }
    }
    /// 展示当前待确认的业务动作。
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
    /// 区分持久化审批的业务类别。
    fn kind(&self) -> &'static str {
        match (&self.report, self.rule) {
            (None, _) => "mail",
            (_, Some(RuleId::Daily)) => "daily",
            _ => "weekly",
        }
    }
    /// 根据有效设置构造审批范围标记。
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
        let base = match self.history {
            Some(skill) => owl_ai::revision((
                base,
                skill,
                s.automation.includes(skill.rule(), &self.owner),
                &self.owner,
                &self.source,
            )),
            None => base,
        };
        if let Some(generation) = self.generation {
            owl_ai::revision((base, generation))
        } else {
            base
        }
    }
    /// 判断配置变更后审批是否仍可使用。
    pub fn valid(&self, s: &Settings) -> bool {
        self.expires > Utc::now().timestamp()
            && self.generation.is_none_or(|g| g == g.language.generation())
            && (self.remote.as_ref().is_some_and(|r| !r.automatic)
                || self.scope == self.signature(s))
    }
}
/// 未带版本的旧审批仍按原授权读取。未知模板不能使用旧授权。
#[test]
fn legacy_approval_preserves_output_and_signature() -> Result<()> {
    let s = Settings::default().with_output(owl_ai::Output::parse("en").unwrap());
    let job = jobs::JobRef {
        owner: "qa".into(),
        id: "1".into(),
        spam_only: false,
    };
    let mut ticket = Ticket::mail(&job, &s);
    ticket.generation = None;
    ticket.scope = ticket.signature(&s);
    let value = serde_json::to_value(ticket)?;
    assert!(value.get("generation").is_none());
    let mut old: Ticket = serde_json::from_value(value)?;
    assert!(old.valid(&s));
    assert_eq!(old.output(), owl_ai::Output::LEGACY);
    let mut invalid = s.output.generation();
    invalid.version += 1;
    old.generation = Some(invalid);
    old.scope = old.signature(&s);
    assert!(!old.valid(&s));
    Ok(())
}
/// 未知语言或版本只隔离当前审批，禁止按旧版消费或在清理时删除。其他存储错误继续上报。
fn supported_ticket(raw: &str) -> Result<Option<Ticket>> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    if let Some(generation) = value.get("generation") {
        let Ok(g) = serde_json::from_value::<owl_ai::Generation>(generation.clone()) else {
            return Ok(None);
        };
        if g != g.language.generation() {
            return Ok(None);
        }
    }
    // 仍从原串解析，保留重复字段等检查。
    Ok(Some(serde_json::from_str(raw)?))
}

/// 未知审批不能领取，也不能阻断同库正常审批和设置写入。
#[test]
fn future_ticket_stays_inert() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.sqlite");
    let (db, _, _) = Store::open(&path)?;
    let mut settings = db.ai_settings().blocking_recv()??;
    settings
        .access
        .set(owl_ai::Capability::MailRead, owl_ai::Decision::Ask);
    assert_eq!(
        settings.access.decision(owl_ai::Capability::MailRead),
        owl_ai::Decision::Ask
    );
    let sql = Connection::open(path)?;
    for id in ["known", "language", "version"] {
        let t = Ticket::mail(
            &jobs::JobRef {
                owner: "fixture".into(),
                id: id.into(),
                spam_only: false,
            },
            &settings,
        );
        let mut v = serde_json::to_value(&t)?;
        if id == "language" {
            v["generation"]["language"] = "future-locale".into()
        }
        if id == "version" {
            v["generation"]["version"] = 999.into()
        }
        let raw = v.to_string();
        sql.execute(
            "INSERT INTO approvals VALUES(?,?,?,?,?)",
            params![t.id.to_string(), t.owner, id, "mail", raw],
        )?;
        if id != "known" {
            assert!(
                db.take_approval(t.id, settings.clone(), true)
                    .blocking_recv()??
                    .is_none()
            );
            db.save_preference("ai_config", settings.clone())
                .blocking_recv()??;
            assert_eq!(
                sql.query_row(
                    "SELECT payload FROM approvals WHERE token=?",
                    [t.id.to_string()],
                    |r| r.get::<_, String>(0)
                )?,
                raw
            );
        }
    }
    let pending = db.waiting(settings.clone()).blocking_recv()??;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].source, "known");
    // 收紧权限后旧的有效审批失效，隔离记录仍然不可领取。
    let mut restricted = settings;
    restricted
        .access
        .set(owl_ai::Capability::MailRead, owl_ai::Decision::Deny);
    db.save_preference("ai_config", restricted)
        .blocking_recv()??;
    let saved = db.ai_settings().blocking_recv()??;
    assert_eq!(
        saved.access.decision(owl_ai::Capability::MailRead),
        owl_ai::Decision::Deny
    );
    assert!(db.waiting(saved).blocking_recv()??.is_empty());
    assert_eq!(
        sql.query_row("SELECT count(*) FROM approvals", [], |r| r.get::<_, i64>(0))?,
        2
    );
    assert!(supported_ticket("{").is_err());
    Ok(())
}

/// 读取当前库的待处理请求。
fn read_all(db: &Connection) -> Result<Vec<Ticket>> {
    let rows = db
        .prepare("SELECT payload FROM approvals ORDER BY rowid")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .filter_map(|raw| supported_ticket(&raw).transpose())
        .collect()
}
/// 移除不再有效的审批。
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
/// 核对审批仍关联可处理的目标。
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
    /// 返回当前配置下可继续的确认项。
    pub fn waiting(&self, settings: Settings) -> oneshot::Receiver<Result<Vec<Ticket>>> {
        self.run(move |db| prune(db, &settings))
    }
    /// 保存待确认步骤并让出执行队列。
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
    /// 取出并消费对应的单次授权。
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
            let Some(t) = supported_ticket(&raw)? else {
                return Ok(None);
            };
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
