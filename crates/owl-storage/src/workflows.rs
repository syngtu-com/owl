//! 工作流产物和完成标记一起提交。仅更新原信的星标位，保留其它并发修改。
//! @author Andersen
use super::*;
use owl_core::model::Folder;
use owl_tasks::Todo;

/// 用于流程结果去重的业务动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 自动翻译来信。
    Translate,
    /// 提取发票信息。
    Invoice,
    /// 识别会议安排。
    Meeting,
    /// 生成客户回复建议。
    Client,
    /// 生成日报。
    Daily,
    /// 生成周报。
    Weekly,
}
impl Action {
    /// 返回持久化使用的操作编号。
    pub fn id(self) -> &'static str {
        match self {
            Self::Translate => "translate",
            Self::Invoice => "invoice",
            Self::Meeting => "meeting",
            Self::Client => "client",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }
    /// 判断是否由报告计划触发。
    pub fn timed(self) -> bool {
        matches!(self, Self::Daily | Self::Weekly)
    }
}
/// 定位一次处理来源的复合标识。
#[derive(Clone)]
pub struct Origin {
    /// 关联的邮箱范围。
    pub owner: String,
    /// 邮件编号或报告周期标识。
    pub source: String,
    /// 已执行的业务动作。
    pub action: Action,
}
/// 待提交的工作流产物。
pub enum Product {
    /// 邮件分析或报告。
    Result(Box<results::Artifact>),
    /// 新建的本地邮件。
    Mail(Box<Mail>),
    /// 待办提醒。
    Reminder(Box<Todo>),
    /// 无需增加可见内容的完成标记。
    Empty,
}
/// 同一封信可同时匹配多个规则。业务层先判断已有分类和待办，数据库核对其他完成记录。
pub struct Candidate {
    /// 待补处理的邮箱键。
    pub owner: String,
    /// 待处理邮件标识。
    pub source: String,
    /// 是否仍需运行收件技能。
    pub needs_skill: bool,
    /// 尚未完成的操作集合。
    pub actions: Vec<Action>,
}

impl Store {
    /// 只返回当前仍启用的邮箱。
    pub fn enabled_account(&self, owner: String) -> oneshot::Receiver<Result<Option<Account>>> {
        self.run(move |db| {
            let raw: String = db.query_row(
                "SELECT value FROM preferences WHERE key='profiles'",
                [],
                |r| r.get(0),
            )?;
            let p: Profiles = serde_json::from_str(&raw)?;
            Ok(p.accounts
                .iter()
                .find(|a| a.key() == owner && p.can_process(&owner))
                .cloned())
        })
    }
    /// 查询尚未处理的邮件与动作。
    pub fn unprocessed(
        &self,
        items: Vec<Candidate>,
        limit: usize,
    ) -> oneshot::Receiver<Result<Vec<(String, String)>>> {
        self.run(move |db| {
            let mut query = db
                .prepare("SELECT 1 FROM workflow_runs WHERE account=? AND source=? AND action=?")?;
            let mut waiting =
                db.prepare("SELECT 1 FROM approvals WHERE account=? AND source=? AND kind='mail'")?;
            let mut pending = vec![];
            let mut seen = std::collections::HashSet::new();
            for Candidate {
                owner,
                source,
                needs_skill,
                actions,
            } in items
            {
                if pending.len() >= limit {
                    break;
                }
                if waiting.exists(params![owner, source])? {
                    continue;
                }
                let mut needed = needs_skill;
                for action in actions {
                    if needed || !query.exists(params![owner, source, action.id()])? {
                        needed = true;
                        break;
                    }
                }
                let key = (owner, source);
                if needed && seen.insert(key.clone()) {
                    pending.push(key);
                }
            }
            Ok(pending)
        })
    }
    /// 检查同一来源是否已有完成记录。
    pub fn completed(&self, origin: Origin) -> oneshot::Receiver<Result<bool>> {
        self.run(move |db| {
            Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM workflow_runs WHERE account=? AND source=? AND action=?)",
            params![origin.owner,origin.source,origin.action.id()],|row|row.get(0))?)
        })
    }
    /// 定时器可以多次唤醒。发起模型请求之前占用当天名额，避免超时后每 30 秒重复计费。
    pub fn reserve_report(&self, origin: Origin) -> oneshot::Receiver<Result<bool>> {
        self.run(move |db| {
            anyhow::ensure!(origin.action.timed(), "仅定时报告可以预占");
            Ok(db.execute(
                "INSERT OR IGNORE INTO workflow_runs VALUES(?,?,?,NULL)",
                params![origin.owner, origin.source, origin.action.id()],
            )? == 1)
        })
    }

    /// 提交产物并登记幂等标识。
    pub fn publish(
        &self,
        origin: Origin,
        product: Product,
    ) -> oneshot::Receiver<Result<Option<Product>>> {
        self.publish_tracked(origin, product, None)
    }
    /// 同步保存运行轨迹和本次产物。
    pub fn publish_tracked(
        &self,
        origin: Origin,
        product: Product,
        trace: Option<(String, &'static str)>,
    ) -> oneshot::Receiver<Result<Option<Product>>> {
        self.run(move |db|{
            let tx=db.transaction()?;
            let Origin{owner,source,action}=origin;
            let result_id=match &product{
                Product::Result(item)=>Some(item.id.to_string()),
                Product::Mail(m)=>Some(m.id.clone()),
                Product::Reminder(t)=>Some(t.id.to_string()),
                Product::Empty=>None
            };
            if !action.timed() && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE account=? AND id=? AND json_extract(payload,'$.folder')='Inbox')",
                params![owner,source],|r|r.get::<_,bool>(0))? {return Ok(None);}
            let changed=if action.timed(){
                tx.execute("UPDATE workflow_runs SET result_id=?4 WHERE account=?1 AND source=?2 AND action=?3 AND result_id IS NULL",
                params![owner,source,action.id(),result_id])?
            }else{
                tx.execute("INSERT OR IGNORE INTO workflow_runs VALUES(?,?,?,?)",
                params![owner,source,action.id(),result_id])?
            };
            if changed==0{return Ok(None);}
            let raw:String=tx.query_row("SELECT value FROM preferences WHERE key='profiles'",[],|r|r.get(0))?;
            if !serde_json::from_str::<Profiles>(&raw)?.can_process(&owner){return Ok(None);}
            match &product{
                Product::Result(item)=>{
                    anyhow::ensure!(item.owner==owner && item.kind.code()==action.id(),"AI 结果来源不匹配");
                    if !action.timed() {
                        let json:String=tx.query_row("SELECT payload FROM messages WHERE account=? AND id=?",params![owner,source],|r|r.get(0))?;
                        let mut mail:Mail=serde_json::from_str(&json)?;
                        mail.owner=owner.clone();
                        anyhow::ensure!(!mail.restricted() && item.matches(&mail),"原邮件已变化");
                    }
                    item.insert(&tx)?;
                }
                Product::Mail(m)=>{
                    anyhow::ensure!(matches!(action,Action::Invoice|Action::Client),"仅发票和草稿可写入邮件");
                    let draft=action==Action::Client;
                    anyhow::ensure!(m.owner==owner && m.folder==if draft{Folder::Drafts}else{Folder::Archive},"工作流产物邮箱或文件夹不匹配");
                    for file in &m.files {
                        anyhow::ensure!(action==Action::Invoice && tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM messages m, json_each(m.payload,'$.files') f
                             JOIN files b ON b.id=json_extract(f.value,'$.id') WHERE m.account=? AND m.id=? AND b.id=?)",
                            params![owner,source,file.id],|r|r.get::<_,bool>(0))?,"附件已不可用");
                    }
                    tx.execute("INSERT INTO messages VALUES(?,?,?)",params![owner,m.id,serde_json::to_string(m)?])?;
                    if draft{
                        tx.execute("UPDATE messages SET payload=json_set(payload,'$.starred',json('true')) WHERE account=? AND id=?",params![owner,source])?;
                    }
                }
                Product::Reminder(task)=>{
                    task.validate()?;
                    anyhow::ensure!(action==Action::Meeting && task.source.as_ref().is_some_and(|s|s.id==source && s.owner==owner),"提醒与原邮件不匹配");
                    tx.execute("INSERT INTO todos VALUES(?,?)",params![task.id.to_string(),serde_json::to_string(task)?])?;
                }
                Product::Empty=>{}
            }
            if let Some((run,label))=trace{
                let (state,note)=if matches!(product,Product::Empty){("skipped","无匹配结果")}else{("done","本机已完成")};
                tracking::mark(&tx,&run,state,&format!("{label} · {note}"))?;
                if action==Action::Client && matches!(product,Product::Mail(_)){
                    link::enqueue(&tx,&owner,&source,owl_core::link::Operation::Star(true),Some(&run))?;
                }
            }
            tx.commit()?;
            Ok(Some(product))
        })
    }

    /// 日报按仍在收件箱、无本机回复关联、且星标/重要象限/客户名单之一入选。
    pub fn report_rows(
        &self,
        owner: String,
        start: i64,
        end: i64,
        daily: bool,
        customers: Vec<String>,
        targets: Option<Vec<String>>,
    ) -> oneshot::Receiver<Result<Vec<Mail>>> {
        self.run(move |db| {
            let mut rows = vec![];
            let mut stmt = db.prepare(&report_query("m.payload"))?;
            let mut cursor = stmt.query(params![
                owner,
                start,
                end,
                daily,
                serde_json::to_string(&customers)?,
                targets.map(|ids| serde_json::to_string(&ids)).transpose()?
            ])?;
            while let Some(r) = cursor.next()? {
                let mut m: Mail = serde_json::from_str(&r.get::<_, String>(0)?)?;
                m.owner = owner.clone();
                rows.push(m);
            }
            Ok(rows)
        })
    }
}

/// 审批时只取引用。执行时在原集合内重查，先过滤再限制数量。
pub(super) fn report_query(columns: &str) -> String {
    format!("SELECT {} FROM messages m
                LEFT JOIN mail_analysis a ON m.account=a.account AND m.id=a.mail_id
                WHERE m.account=?1 AND json_extract(m.payload,'$.time')>=?2 AND json_extract(m.payload,'$.time')<?3
                AND (json_extract(m.payload,'$.folder')='Inbox' OR (?4=0 AND json_extract(m.payload,'$.folder')='Sent'))
                AND (coalesce(json_array_length(m.payload,'$.security.risks'),0)=0 OR json_extract(m.payload,'$.security.released')=1)
                AND (?4=0 OR (
                    (json_extract(m.payload,'$.starred')=1 OR json_extract(a.payload,'$.quadrant') IN ('Q1','Q2')
                     OR lower(json_extract(m.payload,'$.from')) IN (SELECT value FROM json_each(?5)))
                    AND NOT EXISTS(SELECT 1 FROM messages r WHERE r.account=m.account AND json_extract(r.payload,'$.folder')='Sent'
                     AND json_extract(r.payload,'$.in_reply_to')<>'' AND json_extract(r.payload,'$.in_reply_to')=json_extract(m.payload,'$.message_id'))))
                AND (?6 IS NULL OR m.id IN (SELECT value FROM json_each(?6)))
                ORDER BY json_extract(m.payload,'$.time') DESC, m.id LIMIT 51",columns)
}
