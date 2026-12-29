//! Local AI output. Mail identity always includes the mailbox. Never infer a source from a title.
//! @author Andersen
use super::*;
use anyhow::ensure;
use owl_core::model::Folder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// 可单独查看和清理的本地结果类别。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// 按目标语言区分的邮件译文。
    Translation,
    /// 对单封原信的概括。
    Summary,
    /// 按天汇总的邮件报告。
    Daily,
    /// 按周汇总的邮件报告。
    Weekly,
}
impl Kind {
    /// 判断是否属于跨邮件报告。
    pub fn report(self) -> bool {
        matches!(self, Self::Daily | Self::Weekly)
    }
    /// 展示结果类型的中文名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Translation => "译文与摘要",
            Self::Summary => "AI 摘要",
            Self::Daily => "日报",
            Self::Weekly => "周报",
        }
    }
    /// 持久化时使用的稳定代号。
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Translation => "translate",
            Self::Summary => "summary",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }
}

/// 关联原信或报告范围的结果版本。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    /// 可继续执行的翻译进度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<owl_ai::TranslationProgress>,
    /// 此次修订所依据的旧结果编号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revises: Option<Uuid>,
    /// 单份结果的唯一标识。
    pub id: Uuid,
    /// 结果归属的邮箱范围。
    pub owner: String,
    /// 决定展示与保留策略的类别。
    pub kind: Kind,
    /// 写入时间戳。
    pub created: i64,
    /// 列表和详情显示的标题。
    pub title: String,
    /// 实际生成的文本内容。
    pub body: String,
    /// 译文对齐及语言元数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<owl_ai::Translation>,
    /// 生成时的默认语言与模板版本，历史未知记录不推断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<owl_ai::Generation>,
    /// 阅读摘要的模型、权限与隐私范围摘要，不保存授权或原始输入。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_scope: Option<String>,
    /// 与主要结果配套的补充文字。
    #[serde(skip)]
    pub companion: Option<String>,
    /// 对应的来源邮件集合。
    pub sources: Vec<String>,
    /// 生成结果的调用来源。
    pub origin: Option<owl_ai::Source>,
    /// 生成时使用的模型。
    pub model: String,
    /// 提供生成服务的连接方。
    pub provider: String,
    /// 结果格式的版本号。
    pub version: u16,
    /// 关联的任务运行标识。
    pub run: Option<String>,
    /// 核对原始输入是否一致的标记。
    fingerprint: Option<[u8; 32]>,
    /// 保留旧版归档中的标记和未知字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legacy: Option<serde_json::Value>,
}
/// 根据来源内容形成可比对的标识。
pub fn fingerprint(mail: &Mail) -> [u8; 32] {
    let mut digest = Sha256::new();
    for part in [
        &mail.from,
        &mail.to,
        &mail.subject,
        &mail.body,
        &mail.message_id,
    ] {
        digest.update((part.len() as u64).to_le_bytes());
        digest.update(part.as_bytes());
    }
    digest.finalize().into()
}
impl Artifact {
    /// 初始化独立的分析结果版本。
    pub fn new(
        kind: Kind,
        mail: &Mail,
        body: String,
        origin: owl_ai::Source,
        config: &owl_ai::Config,
    ) -> Self {
        Self {
            progress: None,
            generation: None,
            summary_scope: None,
            revises: None,
            id: Uuid::new_v4(),
            owner: mail.owner.clone(),
            kind,
            created: chrono::Utc::now().timestamp(),
            title: mail.title().to_string(),
            body,
            sources: if kind.report() {
                vec![]
            } else {
                vec![mail.id.clone()]
            },
            origin: Some(origin),
            model: config.model.clone(),
            provider: config.provider.clone(),
            version: 1,
            run: None,
            translation: None,
            companion: None,
            legacy: None,
            fingerprint: (!kind.report()).then(|| fingerprint(mail)),
        }
    }
    /// 绑定对应的翻译元数据。
    pub fn set_translation(&mut self, plan: owl_ai::TranslationPlan, raw: &str) {
        let (info, translated, summary) = plan.finish(raw);
        self.version = if info.blocks.is_empty() { 2 } else { 3 };
        self.translation = Some(info);
        self.body = translated;
        self.companion = summary;
    }
    /// 判断结果能否用于当前原信。
    pub fn matches(&self, m: &Mail) -> bool {
        !self.kind.report()
            && self.owner == m.owner
            && self.sources.first() == Some(&m.id)
            && self
                .fingerprint
                .as_ref()
                .is_none_or(|v| *v == fingerprint(m))
    }
    /// 将结果和来源关系写入事务。
    pub(super) fn insert(&self, db: &Connection) -> Result<()> {
        ensure!(self.progress.is_none(), "未完成的翻译不能作为正式结果");
        ensure!(
            !self.body.trim().is_empty() && !self.owner.is_empty(),
            "AI 结果为空"
        );
        let source = if self.kind.report() {
            None
        } else {
            ensure!(self.sources.len() == 1, "单封邮件结果需要唯一来源");
            self.sources.first()
        };
        db.execute(
            "INSERT INTO ai_results(account,id,mail_id,kind,created,payload) VALUES(?,?,?,?,?,?)",
            params![
                self.owner,
                self.id.to_string(),
                source,
                self.kind.code(),
                self.created,
                serde_json::to_string(self)?
            ],
        )?;
        // Both rows are written under the caller's existing workflow transaction.
        if self.kind == Kind::Translation
            && let Some(summary) = &self.companion
        {
            let mut sibling: Self = serde_json::from_value(serde_json::to_value(self)?)?;
            sibling.id = Uuid::new_v4();
            sibling.kind = Kind::Summary;
            sibling.translation = None;
            sibling.body = summary.clone();
            sibling.insert(db)?;
        }
        Ok(())
    }
}
/// 将历史流程产物迁入独立结果表。
pub(super) fn migrate(db: &Connection) -> Result<()> {
    // Skip edited/moved messages, ambiguous runs and referenced local mail. Deleting those
    // rows would orphan existing links or cascade through message deletion triggers.
    let mut q=db.prepare("SELECT w.account,w.source,w.action,w.result_id,m.payload
        FROM workflow_runs w JOIN messages m ON m.account=w.account AND m.id=w.result_id
        WHERE w.action IN ('translate','daily','weekly') AND w.source<>w.result_id
        AND (w.action<>'translate' OR EXISTS(SELECT 1 FROM messages s WHERE s.account=w.account AND s.id=w.source))
        AND (w.account,w.result_id) IN (SELECT account,result_id FROM workflow_runs WHERE result_id IS NOT NULL GROUP BY account,result_id HAVING count(*)=1)
        AND NOT EXISTS(SELECT 1 FROM workflow_runs r WHERE r.account=w.account AND r.source=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM ai_chats WHERE instr(metadata,w.result_id)>0)
        AND NOT EXISTS(SELECT 1 FROM todos WHERE instr(payload,w.result_id)>0)
        AND NOT EXISTS(SELECT 1 FROM approvals WHERE account=w.account AND (source=w.result_id OR instr(payload,w.result_id)>0))
        AND NOT EXISTS(SELECT 1 FROM provider_queue WHERE account=w.account AND mail_id=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM provider_locations WHERE account=w.account AND mail_id=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM content_rules WHERE account=w.account AND mail_id=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM content_events WHERE account=w.account AND mail_id=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM image_slots WHERE account=w.account AND mail=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM skill_queue WHERE account=w.account AND mail_id=w.result_id)
        AND NOT EXISTS(SELECT 1 FROM mail_analysis WHERE account=w.account AND mail_id=w.result_id)")?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (owner, source, action, id, raw) in rows {
        let (Ok(m), Ok(uuid)) = (serde_json::from_str::<Mail>(&raw), Uuid::parse_str(&id)) else {
            continue;
        };
        if m.id != id
            || owner.is_empty()
            || source.is_empty()
            || m.folder != Folder::Archive
            || m.previous.is_some()
            || m.name != "Owl 工作流"
            || m.from != "workflow@owl.invalid"
            || !m.files.is_empty()
            || m.body.trim().is_empty()
            || !m.message_id.is_empty()
            || m.starred
            || m.unread
            || m.restricted()
            || m.web.is_some()
            || m.reading.is_some()
        {
            continue;
        }
        let kind = match action.as_str() {
            "translate" => Kind::Translation,
            "daily" => Kind::Daily,
            "weekly" => Kind::Weekly,
            _ => continue,
        };
        let mut metadata: serde_json::Value = serde_json::from_str(&raw)?;
        metadata.as_object_mut().unwrap().remove("body");
        let result = Artifact {
            progress: None,
            generation: None,
            summary_scope: None,
            revises: None,
            id: uuid,
            owner: owner.clone(),
            kind,
            created: m.time,
            title: m.subject,
            body: m.body,
            sources: if kind.report() { vec![] } else { vec![source] },
            origin: None,
            model: String::new(),
            provider: String::new(),
            version: 0,
            run: None,
            translation: None,
            companion: None,
            legacy: Some(metadata),
            fingerprint: None,
        };
        result.insert(db)?;
        let saved: String = db.query_row(
            "SELECT payload FROM ai_results WHERE account=? AND id=?",
            params![owner, uuid.to_string()],
            |r| r.get(0),
        )?;
        let restored: Artifact = serde_json::from_str(&saved)?;
        let mut original = restored.legacy.context("缺少旧归档元数据")?;
        original["body"] = restored.body.into();
        ensure!(
            original == serde_json::from_str::<serde_json::Value>(&raw)?,
            "旧归档校验失败"
        );
        ensure!(
            db.execute(
                "DELETE FROM messages WHERE account=? AND id=? AND payload=?",
                params![owner, id, raw]
            )? == 1,
            "旧归档已变更"
        );
    }
    Ok(())
}

/// 阅读器只需判断已保存版本和暂停进度，文本和排版映射留在 SQLite。
#[derive(Deserialize)]
pub struct ReaderEntry {
    /// 历史版本缺少快照时只能作为档案显示。
    pub generation: Option<owl_ai::Generation>,
    /// 只供宿主比对，永不传给网页。
    pub summary_scope: Option<String>,
    /// 版本主键。
    pub id: Uuid,
    /// 邮箱和原信编号仍从产物核对，避免损坏的索引跨账号串用。
    owner: String,
    /// 原始关联列表，首项必须是当前原信。
    sources: Vec<String>,
    /// 旧版可能没有指纹。
    fingerprint: Option<[u8; 32]>,
    /// 区分摘要和翻译。
    pub kind: Kind,
    /// 保存时间，单位秒。
    pub created: i64,
    /// 模型名称。
    pub model: String,
    /// 译文语言，旧版本可以缺少。
    pub translation: Option<ReaderTarget>,
    /// 暂停进度只取数量，不读取已生成的片段。
    pub progress: Option<ReaderProgress>,
}
/// 已保存译文的语言标识。
#[derive(Deserialize)]
pub struct ReaderTarget {
    /// 语言代码。
    pub target: String,
}
/// 可恢复的翻译进度。
#[derive(Deserialize)]
pub struct ReaderProgress {
    /// 目标语言。
    pub target: String,
    /// 已完成段数。
    pub done: usize,
    /// 总段数。
    pub total: usize,
}
impl ReaderEntry {
    /// 同一封信的多份记录共用一次原文校验。
    pub fn matches(&self, m: &Mail, stamp: &[u8; 32]) -> bool {
        !self.kind.report()
            && self.owner == m.owner
            && self.sources.first() == Some(&m.id)
            && self.fingerprint.as_ref().is_none_or(|v| v == stamp)
    }
}

impl Store {
    /// 仅投影菜单所需数据，SQLite 不将历史结果正文、对照表和分段内容传回宿主。
    pub fn reader_index(
        &self,
        mail: chats::MailRef,
    ) -> oneshot::Receiver<Result<Vec<ReaderEntry>>> {
        self.run(move|db|{
            let mut q=db.prepare_cached("SELECT json_object(
                'id',json_extract(payload,'$.id'),'owner',json_extract(payload,'$.owner'),
                'generation',json_extract(payload,'$.generation'),'summary_scope',json_extract(payload,'$.summary_scope'),
                'sources',json_extract(payload,'$.sources'),'fingerprint',json_extract(payload,'$.fingerprint'),
                'kind',json_extract(payload,'$.kind'),'created',created,'model',json_extract(payload,'$.model'),
                'translation',CASE WHEN json_extract(payload,'$.translation.target') IS NOT NULL THEN json_object('target',json_extract(payload,'$.translation.target')) END,
                'progress',CASE WHEN json_extract(payload,'$.progress.target') IS NOT NULL THEN json_object('target',json_extract(payload,'$.progress.target'),'done',json_array_length(payload,'$.progress.values'),'total',json_extract(payload,'$.progress.total')) END)
                FROM ai_results WHERE account=? AND mail_id=? ORDER BY seq DESC")?;
            let mut rows=q.query(params![mail.0,mail.1])?;
            let mut result=vec![];
            while let Some(r)=rows.next()?{result.push(serde_json::from_str(r.get_ref(0)?.as_str()?)?);}
            Ok(result)
        })
    }
    /// 打开一个已完成版本，不允许用进度或其他邮件的结果替代。
    pub fn reader_item(
        &self,
        mail: chats::MailRef,
        id: Uuid,
    ) -> oneshot::Receiver<Result<Artifact>> {
        self.run(move|db|{
            let raw:String=db.query_row("SELECT payload FROM ai_results WHERE account=? AND mail_id=? AND id=? AND kind NOT LIKE 'pending:%'",params![mail.0,mail.1,id.to_string()],|r|r.get(0))?;
            let item:Artifact=serde_json::from_str(&raw)?;
            ensure!(item.id==id && item.progress.is_none(),"版本已变化");
            Ok(item)
        })
    }
    /// 只取授权范围内指定的报告，正文与来源从同一条记录读取。
    pub fn report(&self, owners: Vec<String>, id: Uuid) -> oneshot::Receiver<Result<Artifact>> {
        self.run(move|db|{
            let raw:String=db.query_row("SELECT payload FROM ai_results WHERE account IN (SELECT value FROM json_each(?)) AND id=? AND mail_id IS NULL AND kind IN ('daily','weekly')",params![serde_json::to_string(&owners)?,id.to_string()],|r|r.get(0)).context("报告已不可用")?;
            let r:Artifact=serde_json::from_str(&raw)?;
            ensure!(r.id==id && r.kind.report() && owners.contains(&r.owner),"报告已变化");
            Ok(r)
        })
    }

    /// 首次分批生成预览；后续浏览不读取正文。仅搜索时逐条比较正文，避免将历史正文发给界面。
    pub async fn report_headers(
        &self,
        owners: Vec<String>,
        query: String,
    ) -> Result<Vec<serde_json::Value>> {
        use serde_json::{Value, json};
        let owners = serde_json::to_string(&owners)?;
        let query = query.trim().to_lowercase();
        let mut result = vec![];
        let mut end = i64::MAX;
        loop {
            let args = (owners.clone(), query.clone());
            let (mut rows,next)=self.run(move|db|{
                let tx=db.transaction()?;
                let mut out=vec![];
                let mut next=None;
                {
                    let mut stmt=tx.prepare_cached("SELECT r.seq,h.header,CASE WHEN h.seq IS NULL OR ?3<>'' THEN r.payload END FROM ai_results r LEFT JOIN report_cards h ON h.seq=r.seq WHERE r.account IN (SELECT value FROM json_each(?1)) AND r.mail_id IS NULL AND r.kind IN ('daily','weekly') AND r.seq<?2 ORDER BY r.seq DESC LIMIT 100")?;
                    let mut rows=stmt.query(params![args.0,end,args.1])?;
                    let mut bytes=0;
                    while let Some(row)=rows.next()?{
                        let seq:i64=row.get(0)?;
                        next=Some(seq);
                        let raw:Option<String>=row.get(2)?;
                        bytes+=raw.as_ref().map_or(0,String::len);
                        let item=raw.as_deref().map(serde_json::from_str::<Artifact>).transpose()?;
                        let mut header:Value=if let Some(s)=row.get::<_,Option<String>>(1)?{
                            serde_json::from_str(&s)?
                        }else{
                            let r=item.as_ref().context("报告已变化")?;
                            let v=json!({"id":r.id,"time":r.created,"owner":r.owner,"title":r.title,"origin":r.origin.map(|v|v.label()),"originId":r.origin,"preview":owl_core::model::markup::report_preview(&r.body),"sources":r.sources.len(),"kind":r.kind,"model":r.model});
                            tx.execute("INSERT INTO report_cards VALUES(?,?)",params![seq,v.to_string()])?;
                            v
                        };
                        if !args.1.is_empty() && item.is_some_and(|r|r.body.to_lowercase().contains(&args.1)){
                            header["bodyMatch"]=Value::Bool(true);
                        }
                        out.push(header);
                        if bytes>=2*1024*1024{break}
                    }
                }
                tx.commit()?;
                Ok((out,next))
            }).await??;
            result.append(&mut rows);
            let Some(cursor) = next else { break };
            end = cursor;
        }
        result.sort_by_key(|r| std::cmp::Reverse(r["time"].as_i64()));
        Ok(result)
    }

    /// 未指定邮件时查询报告库，指定时同时按账号和本地邮件标识限定范围。
    pub fn results(
        &self,
        mail: Option<chats::MailRef>,
    ) -> oneshot::Receiver<Result<Vec<Artifact>>> {
        self.read_results(mail, false)
    }
    /// 查询可供当前阅读器展示的结果。
    pub fn reader_results(
        &self,
        mail: Option<chats::MailRef>,
    ) -> oneshot::Receiver<Result<Vec<Artifact>>> {
        self.read_results(mail, true)
    }
    /// 按选定范围读取分析与报告。
    fn read_results(
        &self,
        mail: Option<chats::MailRef>,
        include_pending: bool,
    ) -> oneshot::Receiver<Result<Vec<Artifact>>> {
        self.run(move |db| {
            let mut q=db.prepare(if mail.is_some() && !include_pending{
                "SELECT payload FROM ai_results WHERE account=?1 AND mail_id=?2 AND kind NOT LIKE 'pending:%' ORDER BY seq DESC"
            } else if mail.is_some(){
                "SELECT payload FROM ai_results WHERE account=?1 AND mail_id=?2 ORDER BY seq DESC"
            }else{
                "SELECT payload FROM ai_results WHERE mail_id IS NULL AND kind IN ('daily','weekly') ORDER BY created DESC,seq DESC"
            })?;
            let mut rows=match mail {Some((owner,id))=>q.query(params![owner,id])?,None=>q.query([])?};
            let mut results=vec![];
            while let Some(row)=rows.next()? { results.push(serde_json::from_str(&row.get::<_,String>(0)?)?); }
            Ok(results)
        })
    }
    /// 保存指定原信的分析结果。
    pub fn save_mail_result(&self, item: Artifact) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            ensure!(
                !item.kind.report() && item.origin == Some(owl_ai::Source::Assistant),
                "无效的邮件分析"
            );
            let raw: String = tx.query_row(
                "SELECT payload FROM messages WHERE account=? AND id=?",
                params![item.owner, item.sources.first()],
                |r| r.get(0),
            )?;
            let mut mail: Mail = serde_json::from_str(&raw)?;
            mail.owner = item.owner.clone();
            ensure!(
                item.matches(&mail)
                    && !mail.restricted()
                    && !matches!(mail.folder, Folder::Trash | Folder::Spam | Folder::Drafts),
                "原邮件已变化"
            );
            if let Some(ref p)=item.progress {
                let (done,total)=p.counts();
                ensure!(item.kind==Kind::Translation && done>0 && done<total && total<=180 && owl_ai::Language::parse(&p.target).is_some(),"无效翻译进度");
                let kind=format!("pending:{}",p.target);
                tx.execute("DELETE FROM ai_results WHERE account=? AND mail_id=? AND kind=?", params![item.owner,mail.id,kind])?;
                tx.execute("INSERT INTO ai_results(account,id,mail_id,kind,created,payload) VALUES(?,?,?,?,?,?)",
                 params![item.owner,item.id.to_string(),mail.id,kind,chrono::Utc::now().timestamp(),serde_json::to_string(&item)?])?;
            }else{
                if let Some(t)=&item.translation && item.revises.is_none() {
                    tx.execute("DELETE FROM ai_results WHERE account=? AND mail_id=? AND kind=?",
                        params![item.owner,mail.id,format!("pending:{}",t.target)])?;
                }
                item.insert(&tx)?;
            }
            tx.commit()?;
            Ok(())
        })
    }
    /// 移除指定版本与关联索引。
    pub fn delete_result(&self, owner: String, id: Uuid) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            ensure!(
                db.execute(
                    "DELETE FROM ai_results WHERE account=? AND id=?",
                    params![owner, id.to_string()]
                )? == 1,
                "结果已不存在"
            );
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Category, Policy};

    /// 按语言保留译文版本并单独存放摘要。
    #[test]
    fn translations_keep_per_language_versions_and_separate_the_summary() -> Result<()> {
        use owl_ai::{Language, TranslationPlan};
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE ai_results(account,id PRIMARY KEY,mail_id,kind,created,payload)",
        )?;
        let m = Mail {
            owner: "a".into(),
            id: "1".into(),
            body: "hello".into(),
            ..Default::default()
        };
        let item = || {
            Artifact::new(
                Kind::Translation,
                &m,
                "旧版".into(),
                owl_ai::Source::Incoming,
                &owl_ai::Config::preset(0),
            )
        };
        item().insert(&db)?;
        for (target, automatic, reply) in [
            (Language::English, false, "[[1]] Hello"),
            (Language::Chinese, true, "[[0]] 摘要\n[[1]] 你好"),
        ] {
            let mut v = item();
            v.set_translation(TranslationPlan::new(&m.body, target, automatic), reply);
            v.insert(&db)?;
        }
        let mut stmt = db.prepare("SELECT payload FROM ai_results ORDER BY rowid")?;
        let mut rows = vec![];
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            rows.push(serde_json::from_str::<Artifact>(&row?)?);
        }
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.matches(&m)));
        assert!(rows[0].translation.is_none());
        assert_eq!(rows[1].translation.as_ref().unwrap().target, "en");
        assert_eq!(rows[2].translation.as_ref().unwrap().target, "zh-Hans");
        assert_eq!(rows[2].body, "你好");
        assert_eq!(rows[3].kind, Kind::Summary);
        assert_eq!(rows[3].body, "摘要");
        Ok(())
    }
    /// 构造迁移前的历史分析内容。
    fn legacy() -> Mail {
        Mail {
            id: Uuid::new_v4().to_string(),
            folder: Folder::Archive,
            name: "Owl 工作流".into(),
            from: "workflow@owl.invalid".into(),
            subject: "重复标题".into(),
            body: "测试摘要\n\n完整译文  📩".into(),
            time: 12345,
            ..Default::default()
        }
    }
    /// 建立旧版数据库结构。
    fn v12(path: &Path) -> Result<Connection> {
        let (store, _, _) = Store::open(path)?;
        drop(store);
        let db = Connection::open(path)?;
        db.execute_batch("DROP TABLE ai_results;PRAGMA user_version=12;")?;
        Ok(db)
    }
    /// 为迁移场景写入已知记录。
    fn put(db: &Connection, m: &Mail, owner: &str, source: &str, action: &str) -> Result<()> {
        let mut json = serde_json::to_value(m)?;
        json["unknown_v12_field"] = "不丢失".into();
        db.execute(
            "INSERT INTO messages VALUES(?,?,?)",
            params![owner, m.id, json.to_string()],
        )?;
        if !action.is_empty() {
            db.execute(
                "INSERT INTO workflow_runs VALUES(?,?,?,?)",
                params![owner, source, action, m.id],
            )?;
        }
        Ok(())
    }
    /// 迁移只关联唯一匹配的历史结果且保留原字段。
    #[test]
    fn upgrade_matches_only_unique_local_workflow_results_and_preserves_legacy_fields() -> Result<()>
    {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("db");
        let db = v12(&path)?;
        let owner = "a@example.invalid|server";
        let original = Mail {
            id: "imap-1".into(),
            ..Default::default()
        };
        put(&db, &original, owner, "", "")?;
        let translation = legacy();
        put(&db, &translation, owner, "imap-1", "translate")?;
        put(&db, &legacy(), owner, "2026-01-02", "daily")?;
        put(&db, &legacy(), owner, "manual/1", "weekly")?;
        put(&db, &legacy(), owner, "missing", "translate")?;
        put(&db, &legacy(), "b|server", "imap-1", "translate")?;
        put(&db, &legacy(), owner, "", "")?;
        put(&db, &legacy(), owner, "imap-1", "invoice")?;
        put(
            &db,
            &Mail {
                starred: true,
                ..legacy()
            },
            owner,
            "star",
            "weekly",
        )?;
        put(
            &db,
            &Mail {
                from: "real@example.invalid".into(),
                ..legacy()
            },
            owner,
            "spoof",
            "daily",
        )?;
        let duplicate = legacy();
        put(&db, &duplicate, owner, "dup", "daily")?;
        db.execute(
            "INSERT INTO workflow_runs VALUES(?,'dup','weekly',?)",
            (owner, &duplicate.id),
        )?;
        let linked = legacy();
        put(&db, &linked, owner, "linked", "daily")?;
        db.execute(
            "INSERT INTO ai_chats VALUES('test',?)",
            [format!(r#"{{"mails":[["{owner}","{}"]]}}"#, linked.id)],
        )?;
        drop(db);
        for _ in 0..2 {
            let (store, _, _) = Store::open(&path)?;
            let rows = store
                .results(Some((owner.into(), "imap-1".into())))
                .blocking_recv()??;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id.to_string(), translation.id);
            assert_eq!(rows[0].body, translation.body);
            assert_eq!(
                rows[0].legacy.as_ref().unwrap()["unknown_v12_field"],
                "不丢失"
            );
            let reports = store.results(None).blocking_recv()??;
            assert_eq!(reports.len(), 2);
            assert!(
                reports
                    .iter()
                    .all(|r| r.sources.is_empty() && r.body == translation.body)
            );
            let db = Connection::open(&path)?;
            assert_eq!(
                db.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))?,
                9
            );
            assert_eq!(
                db.query_row("SELECT count(*) FROM workflow_runs", [], |r| r
                    .get::<_, i64>(0))?,
                11
            );
            assert_eq!(
                db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
                "ok"
            );
        }
        Ok(())
    }
    /// 迁移失败时回滚来源数据和库版本。
    #[test]
    fn migration_failure_rolls_back_source_rows_and_database_version() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("db");
        let db = v12(&path)?;
        put(&db, &legacy(), "x|y", "day", "daily")?;
        db.execute_batch("CREATE TRIGGER reject_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT,'abort'); END;")?;
        drop(db);
        assert!(Store::open(&path).is_err());
        let db = Connection::open(&path)?;
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
            12
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))?,
            1
        );
        Ok(())
    }
    /// 清理只影响快照范围内已到期的结果。
    #[test]
    fn results_are_scoped_to_source_and_cleanup_respects_snapshot_and_retention() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (db, _, _) = Store::open_managed(tmp.path())?;
        let a = Account {
            email: "test@example.invalid".into(),
            ..Default::default()
        };
        let m = Mail {
            id: "imap-1".into(),
            owner: a.key(),
            folder: Folder::Inbox,
            body: "original".into(),
            ..Default::default()
        };
        db.put(&a, &m).blocking_recv()??;
        let key = owl_ai::Config::preset(0);
        let create =
            |kind| Artifact::new(kind, &m, "result".into(), owl_ai::Source::Assistant, &key);
        let mut first = create(Kind::Summary);
        first.created = 1;
        assert!(!first.matches(&Mail {
            body: "modified".into(),
            ..m.clone()
        }));
        assert!(!first.matches(&Mail {
            owner: "other".into(),
            ..m.clone()
        }));
        db.save_mail_result(first).blocking_recv()??;
        let mut report = create(Kind::Daily);
        report.created = 1;
        let id = report.id;
        db.run(move |db| report.insert(db)).blocking_recv()??;
        let rt = tokio::runtime::Builder::new_current_thread().build()?;
        let list = rt.block_on(db.report_headers(vec![a.key()], String::new()))?;
        assert_eq!(list.len(), 1);
        assert!(list[0].get("body").is_none());
        assert_eq!(
            rt.block_on(db.report_headers(vec![a.key()], "RESULT".into()))?[0]["bodyMatch"],
            true
        );
        assert!(db.report(vec![], id).blocking_recv()?.is_err());
        assert_eq!(
            db.report(vec![a.key()], id).blocking_recv()??.body,
            "result"
        );
        let usage = db.usage().blocking_recv()??;
        assert_eq!((usage.analyses, usage.reports), (1, 1));
        assert!(usage.report_bytes > 0 && usage.analysis_bytes > 0);
        assert_eq!(
            usage
                .mailboxes
                .iter()
                .find(|row| row.key == a.key())
                .unwrap()
                .results,
            2
        );
        db.save_mail_result(create(Kind::Translation))
            .blocking_recv()??;
        db.clear_category(Category::Analyses(usage.result_seq))
            .blocking_recv()??;
        assert_eq!(db.usage().blocking_recv()??.analyses, 1);
        db.set_maintenance(Policy {
            enabled: true,
            ..Default::default()
        })
        .blocking_recv()??;
        db.maintain_storage(true).blocking_recv()??;
        assert_eq!(db.results(None).blocking_recv()??.len(), 1);
        db.set_maintenance(Policy {
            enabled: true,
            report_days: 30,
            ..Default::default()
        })
        .blocking_recv()??;
        db.maintain_storage(true).blocking_recv()??;
        assert!(db.results(None).blocking_recv()??.is_empty());
        let rows = db.results(Some(chats::mail_ref(&m))).blocking_recv()??;
        assert_eq!(rows.len(), 1);
        assert!(
            db.delete_result("wrong".into(), rows[0].id)
                .blocking_recv()?
                .is_err()
        );
        db.delete_result(a.key(), rows[0].id).blocking_recv()??;
        let usage = db.usage().blocking_recv()??;
        assert_eq!((usage.analyses, usage.reports, usage.messages), (0, 0, 1));
        Ok(())
    }
}
