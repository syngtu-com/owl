//! SQLite 列表投影。正式表不保存第二份正文，连接内只保留一套排序序号与搜索命中键。
//! @author Andersen
use super::*;
use crate::layout::MailSort;
use serde_json::{Value, json};
use std::sync::Arc;

/// 每批交还工作队列，让后台收件、通知和规则写入在两批之间执行。
const BATCH: usize = 192;
/// 每次交还队列前最多扫描约 4 MiB，单封超大邮件独立完成。
const SCAN_BYTES: usize = 4 * 1024 * 1024;
/// 只反序列化搜索与展示所需字段。避免为历史扫描构造 HTML 文档、阅读树和 Markdown 草稿。
#[derive(serde::Deserialize)]
struct Projection {
    /// 邮件所在文件夹。
    folder: owl_core::model::Folder,
    /// 移入已删除前的目录，用于延续垃圾邮件保护。
    previous: Option<owl_core::model::Folder>,
    /// 发件人名称。
    name: String,
    /// 发件地址。
    from: String,
    /// 收件地址。
    to: String,
    /// 抄送地址。
    cc: String,
    /// 原始主题。
    subject: String,
    /// 临时借助纯文本生成摘要或匹配关键词。
    body: String,
    /// 邮件时间，单位秒。
    time: i64,
    /// 未读标记。
    unread: bool,
    /// 星标标记。
    starred: bool,
    /// 待确认草稿。
    #[serde(default)]
    awaiting_confirmation: bool,
    /// 风险状态，列表必须与阅读区共用过滤规则。
    security: Option<owl_core::safety::Findings>,
    /// 附件索引，不读取附件表中的字节。
    files: Vec<File>,
}
/// 仅用于投影，不能将不完整对象用于写回或模型调用。
fn projected(payload: &str) -> Result<Mail> {
    let m: Projection = serde_json::from_str(payload)?;
    Ok(Mail {
        folder: m.folder,
        previous: m.previous,
        name: m.name,
        from: m.from,
        to: m.to,
        cc: m.cc,
        subject: m.subject,
        body: m.body,
        time: m.time,
        unread: m.unread,
        starred: m.starred,
        awaiting_confirmation: m.awaiting_confirmation,
        security: m.security,
        files: m.files,
        ..Default::default()
    })
}
/// 列表和关联原信使用相同的字符截断及风险遮挡。
pub fn snippet(body: &str) -> &str {
    let s = body.trim();
    &s[..s.char_indices().nth(105).map_or(s.len(), |(i, _)| i)]
}

/// 仅接收宿主重新验证过的双键，单封读取不污染分页窗口。
fn decode(owner: String, payload: &str) -> Result<Mail> {
    let mut m: Mail = serde_json::from_str(payload)?;
    m.owner = owner;
    Ok(m)
}

/// 用户主动运行历史处理或安全复核时，独占临时序号，不占用后台收信事务。
pub struct MailBatches<'a> {
    /// 串行数据库入口。
    db: &'a Store,
    /// 持有期间不能从同一调用再次翻页。
    _guard: tokio::sync::MutexGuard<'a, ()>,
    /// 最近处理的序号，起点为零。
    after: i64,
}
impl MailBatches<'_> {
    /// 限制同时驻留的正文数量及原始字节数，单封大邮件仍独立交付。
    pub async fn next_batch(&mut self) -> Result<Vec<Mail>> {
        let after = self.after;
        let (last,batch)=self.db.run(move|db|{
            let mut stmt=db.prepare_cached("SELECT o.n,c.account,m.payload FROM ordered o CROSS JOIN mail_cards c ON c.uid=o.uid CROSS JOIN messages m ON m.account=c.account AND m.id=c.id WHERE n>? ORDER BY n LIMIT 32")?;
            let mut rows=stmt.query([after])?;
            let mut batch=vec![];
            let mut bytes=0;
            let mut last=after;
            while let Some(r)=rows.next()?{
                let payload=r.get_ref(2)?.as_str()?;
                last=r.get(0)?;
                batch.push(decode(r.get(1)?,payload)?);
                bytes+=payload.len();
                if bytes>=2*1024*1024{break}
            }
            Ok((last,batch))
        }).await??;
        self.after = last;
        Ok(batch)
    }
}

impl Store {
    /// 读取单封原信，邮件被移除时不回落到其他账号。
    pub fn message(&self, owner: String, id: String) -> oneshot::Receiver<Result<Option<Mail>>> {
        self.run(move |db| {
            let payload = db
                .query_row(
                    "SELECT payload FROM messages WHERE account=? AND id=?",
                    params![owner, id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            payload.map(|s| decode(owner, &s)).transpose()
        })
    }

    /// 托盘模式释放排序和搜索临时数据，保留业务表与收件队列。
    pub async fn release_pages(&self) -> Result<()> {
        let _guard = self.pages.lock().await;
        self.run(|db| {
            db.execute_batch(
                "DROP TRIGGER IF EXISTS temp.invalidate_cards;
                DROP TABLE IF EXISTS temp.hits;
                DROP TABLE IF EXISTS temp.ordered;
                DROP TABLE IF EXISTS temp.scope;",
            )?;
            // 待办与四象限触发器仍可能写入状态表，只清空记录。
            if db.table_exists(Some("temp"), "view_state")? {
                db.execute("DELETE FROM temp.view_state", [])?;
            }
            db.execute_batch("PRAGMA shrink_memory")?;
            Ok(())
        })
        .await?
    }
    /// 每次只保留一个查询。跨批次不持有 SQLite 事务，末批在同一快照读取计数、锚点和页面。
    pub async fn mail_page(&self, profiles: &Profiles, p: Value) -> Result<Value> {
        self.mail_page_while(profiles, p, || true).await
    }
    /// 搜索词或可见邮箱切换时，下一批开始前停止扫描，保留已提交的摘要。
    pub async fn mail_page_while(
        &self,
        profiles: &Profiles,
        p: Value,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let _guard = self.pages.lock().await;
        anyhow::ensure!(current(), "查询已更新");
        self.query_page(profiles, p, current).await
    }
    /// 沿用列表范围、最新优先及同秒顺序，历史操作可以随时提前停止。
    pub async fn mail_batches(&self, profiles: &Profiles, inbox: bool) -> Result<MailBatches<'_>> {
        let guard = self.pages.lock().await;
        self.query_page(
            profiles,
            json!({"folder":if inbox{"Inbox"}else{"All"}}),
            || true,
        )
        .await?;
        Ok(MailBatches {
            db: self,
            _guard: guard,
            after: 0,
        })
    }
    /// 安全页先按可见范围完成摘要和检索，只有内容与统计页需要判定资源存在性。
    pub async fn security_page(
        &self,
        profiles: &Profiles,
        p: Value,
        limit: usize,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let _guard = self.pages.lock().await;
        self.query_page(
            profiles,
            json!({"countsOnly":true,"query":p["query"]}),
            &current,
        )
        .await?;
        let owner = field(&p, "owner").to_owned();
        if matches!(field(&p, "tab"), "content" | "stats") {
            let mut cursor = 0;
            loop {
                anyhow::ensure!(current(), "安全视图已变化");
                let owner = owner.clone();
                let Some(next) = self
                    .run(move |db| inventory_batch(db, &owner, cursor))
                    .await??
                else {
                    break;
                };
                cursor = next;
            }
        }
        anyhow::ensure!(current(), "安全视图已变化");
        self.run(move |db| security_rows(db, &p, limit)).await?
    }

    /// 来源和会话沿用双键及列表遮挡；未投影的近期来信按单封补读，缺失来源保留占位。
    pub fn references(
        &self,
        keys: Vec<crate::chats::MailRef>,
    ) -> oneshot::Receiver<Result<Vec<Value>>> {
        self.run(move|db|{
            let mut stmt=db.prepare_cached("SELECT c.id,c.account,folder,title,sender,stamp,starred,unread,files,restricted,review,awaiting,json_extract(a.payload,'$.quadrant'),snippet FROM mail_cards c LEFT JOIN mail_analysis a ON a.account=c.account AND a.mail_id=c.id WHERE c.account=? AND c.id=?")?;
            let mut out=Vec::with_capacity(keys.len());
            for (owner,id) in keys {
                if let Some(row)=stmt.query([&owner,&id])?.next()?{
                    out.push(card(db,row)?);
                } else {
                    let payload:Option<String>=db.query_row("SELECT payload FROM messages WHERE account=? AND id=?",params![owner,id],|r|r.get(0)).optional()?;
                    if let Some(raw)=payload{
                        let m=projected(&raw)?;
                        let q:Option<String>=db.query_row("SELECT json_extract(payload,'$.quadrant') FROM mail_analysis WHERE account=? AND mail_id=?",params![owner,id],|r|r.get(0)).optional()?.flatten();
                        out.push(display_fields(&m,json!({"id":id,"owner":owner,"folder":m.folder,"title":m.filtered(m.title()),"sender":m.filtered(m.contact()),"time":m.time,"starred":m.starred,"unread":m.unread,"files":m.files.len(),"restricted":m.restricted(),"review":m.needs_security_review(),"awaiting":m.awaiting_confirmation,"quadrant":q,"snippet":if m.restricted(){"受限内容"}else{snippet(&m.body)}}),false));
                    }else{out.push(Value::Null)}
                }
            }
            Ok(out)
        })
    }

    /// 调用方须持有分页锁，单次事务只处理一个批次。
    async fn query_page(
        &self,
        profiles: &Profiles,
        p: Value,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let owners = profiles
            .enabled()
            .filter(|(_, a)| profiles.includes(a))
            .map(|(_, a)| a.key())
            .collect::<Vec<_>>();
        let scope = serde_json::to_string(&owners)?;
        let query = field(&p, "query").trim().to_lowercase();
        self.run(move |db| setup(db, &scope, &query)).await??;
        let request = Arc::new(p);
        loop {
            anyhow::ensure!(current(), "查询已更新");
            let p = request.clone();
            let result = self
                .run(move |db| {
                    let tx = db.transaction()?;
                    let result = if fill(&tx)? || search(&tx)? {
                        None
                    } else {
                        Some(page(&tx, &p)?)
                    };
                    tx.commit()?;
                    Ok(result)
                })
                .await??;
            if let Some(v) = result {
                return Ok(v);
            }
        }
    }
}

/// 每个连接一份可丢弃的临时索引，按账号顺序消除同秒排序歧义。
fn setup(db: &mut Connection, scope: &str, query: &str) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS scope(account TEXT PRIMARY KEY,rank INTEGER);
        CREATE TEMP TABLE IF NOT EXISTS hits(uid INTEGER PRIMARY KEY);
        CREATE TEMP TABLE IF NOT EXISTS ordered(n INTEGER PRIMARY KEY,uid INTEGER UNIQUE,q TEXT);
        CREATE TEMP TABLE IF NOT EXISTS view_state(scope TEXT,query TEXT,cursor INTEGER,ordering TEXT,counts TEXT);
        INSERT INTO view_state SELECT NULL,NULL,0,NULL,NULL WHERE NOT EXISTS(SELECT 1 FROM view_state);
        CREATE TEMP TRIGGER IF NOT EXISTS invalidate_cards AFTER DELETE ON main.mail_cards BEGIN
          DELETE FROM hits WHERE uid=old.uid;
          UPDATE view_state SET ordering=NULL,counts=NULL WHERE ordering IS NOT NULL OR counts IS NOT NULL;
        END;")?;
    for table in ["todos", "mail_analysis"] {
        for event in ["INSERT", "DELETE", "UPDATE"] {
            let reset = if table == "todos" {
                "counts"
            } else {
                "ordering"
            };
            tx.execute_batch(&format!("CREATE TEMP TRIGGER IF NOT EXISTS invalidate_{table}_{event} AFTER {event} ON main.{table} BEGIN UPDATE view_state SET {reset}=NULL; END;"))?;
        }
    }
    let (changed, new_query): (bool, bool) = tx.query_row(
        "SELECT scope IS NOT ?1,query IS NOT ?2 FROM view_state",
        [scope, query],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if changed {
        tx.execute("DELETE FROM scope", [])?;
        tx.execute(
            "INSERT INTO scope SELECT value,key FROM json_each(?)",
            [scope],
        )?;
        tx.execute("UPDATE view_state SET scope=?, counts=NULL", [scope])?;
    }
    if changed || new_query {
        tx.execute("DELETE FROM hits", [])?;
        tx.execute(
            "UPDATE view_state SET ordering=NULL,query=?,cursor=0",
            [query],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// 旧库分批回填。仅扫描可见邮箱的变更队列，每次只解码一封，异常时整批回滚。
fn fill(db: &Connection) -> Result<bool> {
    let mut pending = db.prepare_cached(
        "SELECT d.account,d.id FROM scope s CROSS JOIN mail_delta d ON d.account=s.account LIMIT ?",
    )?;
    let keys = pending
        .query_map([BATCH as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if keys.is_empty() {
        return Ok(false);
    }
    let mut get = db.prepare_cached("SELECT payload FROM messages WHERE account=? AND id=?")?;
    let mut put=db.prepare_cached("INSERT OR REPLACE INTO mail_cards(account,id,folder,stamp,unread,starred,files,review,restricted,awaiting,title,sender,snippet) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
    let mut facts=db.prepare_cached("INSERT INTO mail_facts(uid,checked,released,images,qr,scored,history) VALUES(?,?,?,?,?,?,?)")?;
    let mut clear = db.prepare_cached("DELETE FROM mail_delta WHERE account=? AND id=?")?;
    let mut bytes = 0;
    for (owner, id) in &keys {
        let mut rows = get.query([owner, id])?;
        if let Some(r) = rows.next()? {
            let payload = r.get_ref(0)?.as_str()?;
            bytes += payload.len();
            let m = projected(payload)?;
            let folder = serde_json::to_value(m.folder)?;
            put.execute(params![
                owner,
                id,
                folder.as_str(),
                m.time,
                m.unread,
                m.starred,
                m.files.len() as i64,
                m.needs_security_review(),
                m.restricted(),
                m.awaiting_confirmation,
                m.filtered(m.title()).as_ref(),
                m.filtered(m.contact()).as_ref(),
                if m.restricted() {
                    "受限内容"
                } else {
                    snippet(&m.body)
                }
            ])?;
            // 沿用已解析的检测结论。此处不构建资源目录，也不再次执行检测。
            let uid = db.last_insert_rowid();
            if m.folder == owl_core::model::Folder::Trash && m.is_junk() {
                db.execute("INSERT INTO trashed_junk(uid) VALUES(?)", [uid])?;
            }
            let f = m.security.as_ref();
            let history = f
                .map(|f| {
                    f.history
                        .iter()
                        .filter(|v| v.stopped || f.released)
                        .map(|e| json!([e.at, e.stage.label(), e.stopped]))
                        .collect::<Vec<_>>()
                })
                .filter(|v| !v.is_empty())
                .map(|v| json!(v).to_string());
            facts.execute(params![
                uid,
                f.is_some(),
                f.is_some_and(|v| v.released),
                f.is_some_and(|v| v.images),
                f.is_some_and(|v| v.qr),
                f.is_some_and(|v| v.ai_score.is_some()),
                history
            ])?;
        }
        clear.execute([owner, id])?;
        if bytes >= SCAN_BYTES {
            break;
        }
    }
    db.execute("UPDATE view_state SET ordering=NULL,counts=NULL", [])?;
    Ok(keys.len() == BATCH || bytes >= SCAN_BYTES)
}

/// 保留 Unicode 子串及附件名语义。只在关键词或范围改变时重新扫描，修改的投影总有更大的 uid。
fn search(db: &Connection) -> Result<bool> {
    let (query, cursor): (String, i64) =
        db.query_row("SELECT query,cursor FROM view_state", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if query.is_empty() {
        return Ok(false);
    }
    let mut stmt=db.prepare_cached("SELECT c.uid,m.payload FROM mail_cards c CROSS JOIN scope s ON c.account=s.account CROSS JOIN messages m ON m.account=c.account AND m.id=c.id WHERE c.uid>? ORDER BY c.uid LIMIT ?")?;
    let mut rows = stmt.query(params![cursor, BATCH as i64])?;
    let mut insert = db.prepare_cached("INSERT INTO hits VALUES(?)")?;
    let mut last = cursor;
    let mut bytes = 0;
    let mut n = 0;
    while let Some(r) = rows.next()? {
        last = r.get(0)?;
        let payload = r.get_ref(1)?.as_str()?;
        bytes += payload.len();
        let m = projected(payload)?;
        if m.contains(&query) {
            insert.execute([last])?;
        }
        n += 1;
        if bytes >= SCAN_BYTES {
            break;
        }
    }
    if last != cursor {
        db.execute("UPDATE view_state SET cursor=?", [last])?;
    }
    Ok(n == BATCH || bytes >= SCAN_BYTES)
}

/// 每批只写资源存在性，不保留域名、链接、图片等原始数据。下次仅处理变更过的邮件。
fn inventory_batch(db: &mut Connection, owner: &str, cursor: i64) -> Result<Option<i64>> {
    let tx = db.transaction()?;
    let keys = {
        let mut stmt=tx.prepare_cached("SELECT f.uid,c.account,c.id FROM mail_facts f INDEXED BY pending_inventory CROSS JOIN mail_cards c ON c.uid=f.uid CROSS JOIN scope s ON s.account=c.account WHERE f.resources IS NULL AND (?1='' OR c.account=?1) AND f.uid>?3 ORDER BY f.uid LIMIT ?2")?;
        stmt.query_map(params![owner, BATCH as i64, cursor], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut bytes = 0;
    let mut last = None;
    for (uid, account, id) in &keys {
        last = Some(*uid);
        let raw: String = tx.query_row(
            "SELECT payload FROM messages WHERE account=? AND id=?",
            params![account, id],
            |r| r.get(0),
        )?;
        bytes += raw.len();
        let mail = decode(account.clone(), &raw)?;
        let any = !owl_core::safety::content::inventory(&mail).is_empty();
        tx.execute(
            "UPDATE mail_facts SET resources=? WHERE uid=?",
            params![any, uid],
        )?;
        if bytes >= SCAN_BYTES {
            break;
        }
    }
    tx.commit()?;
    Ok(if keys.len() == BATCH || bytes >= SCAN_BYTES {
        last
    } else {
        None
    })
}

/// 先在窄表聚合、分页，再读取当前页的原因。仅内容页列出具体资源。
fn security_rows(db: &Connection, p: &Value, limit: usize) -> Result<Value> {
    let owner = field(p, "owner");
    let tab = field(p, "tab");
    let hits = if field(p, "query").trim().is_empty() {
        ""
    } else {
        "JOIN hits h ON h.uid=c.uid"
    };
    let from = format!(
        " FROM scope s CROSS JOIN mail_cards c ON s.account=c.account CROSS JOIN mail_facts f ON f.uid=c.uid {hits} WHERE (?1='' OR c.account=?1)"
    );
    let mut counts = [0i64; 8];
    db.query_row(&format!("SELECT sum(checked),sum(review),sum(resources),sum(released AND NOT review AND NOT restricted),sum(restricted AND NOT review),sum(images),sum(qr),sum(scored){from}"),[owner],|r|{
        for (i,n) in counts.iter_mut().enumerate(){*n=r.get::<_,Option<i64>>(i)?.unwrap_or(0);}
        Ok(())
    })?;
    let mut history = vec![];
    if tab == "history" {
        let mut q=db.prepare(&format!("SELECT title,value,account,mail_key FROM (SELECT stamp,s.rank,c.id AS mail_key,c.account,title,history{from} AND history IS NOT NULL),json_each(history) ORDER BY json_extract(value,'$[0]') DESC,stamp DESC,rank,mail_key,key LIMIT 100"))?;
        let mut cursor = q.query([owner])?;
        while let Some(r) = cursor.next()? {
            let e: Value = serde_json::from_str(r.get_ref(1)?.as_str()?)?;
            let title = r.get::<_, String>(0)?;
            let mut row = json!({"time":e[0],"title":title,"stage":e[1],"blocked":e[2]});
            if title == "(无主题)" || title.contains("〔已屏蔽外链〕") {
                let raw: String = db
                    .prepare_cached("SELECT payload FROM messages WHERE account=? AND id=?")?
                    .query_row(
                        params![r.get::<_, String>(2)?, r.get::<_, String>(3)?],
                        |r| r.get(0),
                    )?;
                title_fields(&projected(&raw)?, &mut row);
            }
            history.push(row);
        }
    }
    let (filter, total) = match tab {
        "review" => ("review", counts[1]),
        "ack" => ("restricted AND NOT review", counts[4]),
        "released" => ("released AND NOT review AND NOT restricted", counts[3]),
        "content" => ("resources", counts[2]),
        _ => ("0", 0),
    };
    let mut recent = vec![];
    if total > 0 {
        let mut stmt=db.prepare(&format!("SELECT c.account,c.id{from} AND {filter} ORDER BY stamp DESC,s.rank,c.id LIMIT ?2 OFFSET ?3"))?;
        let mut keys = stmt.query(params![
            owner,
            limit as i64,
            p["offset"].as_i64().unwrap_or_default().max(0)
        ])?;
        let mut source =
            db.prepare_cached("SELECT payload FROM messages WHERE account=? AND id=?")?;
        while let Some(r) = keys.next()? {
            let account: String = r.get(0)?;
            if p["keysOnly"] == true {
                recent.push(json!([account, r.get::<_, String>(1)?]));
                continue;
            }
            let raw: String =
                source.query_row(params![account, r.get::<_, String>(1)?], |r| r.get(0))?;
            let m = decode(account, &raw)?;
            let items = if tab == "content" {
                owl_core::safety::content::inventory(&m)
            } else {
                vec![]
            };
            let status = if m.needs_security_review() {
                "review"
            } else if m.restricted() {
                "ack"
            } else if m.security.as_ref().is_some_and(|v| v.released) {
                "released"
            } else {
                "normal"
            };
            recent.push(display_fields(&m,json!({"owner":m.owner,"id":m.id,"status":status,"title":m.filtered(m.title()),"from":m.filtered(m.sender()),"risks":m.security.as_ref().map(|f|&f.risks),"reason":m.security.as_ref().map(|f|f.reason()),"time":m.time,
            "items":items.iter().map(|v|json!({"kind":v.kind.label(),"resource":v.kind,"image":v.kind==owl_core::safety::content::Kind::Image,"host":v.host,"count":v.count})).collect::<Vec<_>>() }),true));
        }
    }
    Ok(json!({"counts":counts,"rows":recent,"total":total,"senders":null,"history":history}))
}

/// 非字符串参数视为空值，不参与 SQL 拼接。
fn field<'a>(p: &'a Value, name: &str) -> &'a str {
    p[name].as_str().unwrap_or_default()
}

/// 侧栏与搜索和排序无关。待办只按来源范围和待处理状态计数。
fn counts(db: &Connection) -> Result<Value> {
    if let Some(s) = db.query_row("SELECT counts FROM view_state", [], |r| {
        r.get::<_, Option<String>>(0)
    })? {
        return Ok(serde_json::from_str(&s)?);
    }
    let mut v=db.query_row("SELECT sum(folder='Inbox' AND unread),sum(folder='Drafts'),sum(folder='Sent'),sum(folder='Trash'),sum(folder='Archive'),sum(folder='Spam'),
        sum(folder NOT IN ('Trash','Spam') AND unread),sum(folder NOT IN ('Trash','Spam') AND starred),sum(folder NOT IN ('Trash','Spam') AND files>0),
        sum(folder='Drafts' AND awaiting),sum(review OR restricted),sum(folder='Spam' AND unread)
        FROM scope s CROSS JOIN mail_cards c ON s.account=c.account",[],|r|{
            let mut v=json!({});
            for (i,k) in ["Inbox","Drafts","Sent","Trash","Archive","Spam","Unread","Starred","Files","ReviewDrafts","Security","SpamUnread"].into_iter().enumerate(){
                if let Some(n)=r.get::<_,Option<i64>>(i)? && n>0{v[k]=json!(n);}
            }
            Ok(v)
        })?;
    v["Tasks"]=json!(db.query_row("SELECT count(*) FROM todos WHERE NOT coalesce(json_extract(payload,'$.done'),0) AND NOT coalesce(json_extract(payload,'$.suggested'),0) AND (json_extract(payload,'$.source') IS NULL OR json_extract(payload,'$.source.owner') IN (SELECT account FROM scope))",[],|r|r.get::<_,i64>(0))?);
    db.execute("UPDATE view_state SET counts=?", [v.to_string()])?;
    Ok(v)
}

/// 仅筛选和顺序发生变化时重建序号。序号连续，翻到历史位置直接范围查找，不逐页丢弃前缀。
fn order(db: &Connection, p: &Value) -> Result<()> {
    let folder = field(p, "folder");
    let matrix = p["matrix"] == true;
    let sort: MailSort = match p.get("sort") {
        Some(v) => serde_json::from_value(v.clone())?,
        None if p["oldest"] == true => MailSort::Oldest,
        _ => MailSort::Newest,
    };
    let pin = if !matrix && folder == "Unread" {
        &p["pin"]
    } else {
        &Value::Null
    };
    let held = if !matrix && sort == MailSort::Unread && p["holdUnread"] == true {
        &p["focus"]
    } else {
        &Value::Null
    };
    let awaiting = folder == "Drafts" && p["awaiting"] == true;
    let q = field(p, "quadrant");
    let signature = json!([folder, sort, matrix, pin, held, awaiting, q]).to_string();
    if db.query_row("SELECT ordering IS ? FROM view_state", [&signature], |r| {
        r.get::<_, bool>(0)
    })? {
        return Ok(());
    }
    let filter = match folder {
        "All" => "1",
        "Inbox" | "Drafts" | "Sent" | "Trash" | "Spam" | "Archive" => "c.folder=?1",
        "Unread" => "c.folder NOT IN ('Spam','Trash') AND (c.unread OR (c.account=?2 AND c.id=?3))",
        "Starred" => "c.folder NOT IN ('Spam','Trash') AND c.starred",
        "Files" => "c.folder NOT IN ('Spam','Trash') AND c.files>0",
        "Security" => "c.review OR c.restricted",
        "Chat" => "NOT c.restricted AND c.folder!='Spam'",
        _ => "0",
    };
    let ordering = match sort {
        MailSort::Oldest => "c.stamp ASC",
        MailSort::Priority if !matrix => "coalesce(q,'Z'),c.stamp DESC",
        MailSort::Unread => "(c.unread OR (c.account=?4 AND c.id=?5)) DESC,c.stamp DESC",
        _ => "c.stamp DESC",
    };
    let hits = if field(p, "query").trim().is_empty() {
        ""
    } else {
        "JOIN hits h ON h.uid=c.uid"
    };
    db.execute("DELETE FROM ordered", [])?;
    let sql = format!(
        "INSERT INTO ordered(uid,q) SELECT c.uid,json_extract(a.payload,'$.quadrant') AS q
        FROM scope s CROSS JOIN mail_cards c ON c.account=s.account {hits}
        LEFT JOIN mail_analysis a ON a.account=c.account AND a.mail_id=c.id
        WHERE ({filter}) AND (?6=0 OR c.awaiting) AND (?7='' OR q=?7)
        ORDER BY {ordering},s.rank,c.id"
    );
    db.execute(
        &sql,
        params![
            folder,
            field(pin, "owner"),
            field(pin, "id"),
            field(held, "owner"),
            field(held, "id"),
            awaiting,
            q
        ],
    )?;
    db.execute("UPDATE view_state SET ordering=?", [signature])?;
    Ok(())
}

/// 邮箱和邮件双键定位。同时返回真实目录，便于阅读行在滚动窗口外时识别跨夹变化。
fn position(db: &Connection, key: &Value) -> Result<Option<(i64, String)>> {
    if !key.is_object() {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT n-1,c.folder FROM mail_cards c JOIN ordered o ON o.uid=c.uid WHERE account=? AND id=?",
            [field(key, "owner"), field(key, "id")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// 列表与看板均只从投影表读取请求窗口。
/// 旧索引与安全历史只按原始主题的空值和检测结果识别系统生成的片段。
fn title_fields(m: &Mail, row: &mut Value) {
    if m.subject.trim().is_empty() {
        row["title"] = json!("");
    }
    if let Some(parts) = m.blocked_parts(&m.subject) {
        row["titleParts"] = json!(parts);
    }
}
/// 仅向宿主标明系统占位与已脱敏片段，不按文字猜测用户输入。
fn display_fields(m: &Mail, mut row: Value, security: bool) -> Value {
    title_fields(m, &mut row);
    if !security && m.folder == owl_core::model::Folder::Trash && m.is_junk() {
        row["junk"] = json!(true);
    }
    if !security
        && matches!(
            m.folder,
            owl_core::model::Folder::Sent | owl_core::model::Folder::Drafts
        )
        && m.to.is_empty()
    {
        row["sender"] = json!("");
    }
    let (key, text) = if security {
        ("fromParts", m.sender())
    } else {
        ("senderParts", m.contact())
    };
    if let Some(parts) = m.blocked_parts(text) {
        row[key] = json!(parts);
    }
    row
}
/// 旧索引已写入中文占位，仅对歧义项按邮箱及邮件编号回查。普通列表不追加读取。
fn card(db: &Connection, r: &rusqlite::Row<'_>) -> Result<Value> {
    let mut row = json!({"id":r.get::<_,String>(0)?,"owner":r.get::<_,String>(1)?,"folder":r.get::<_,String>(2)?,"title":r.get::<_,String>(3)?,"sender":r.get::<_,String>(4)?,"time":r.get::<_,i64>(5)?,"starred":r.get::<_,bool>(6)?,"unread":r.get::<_,bool>(7)?,"files":r.get::<_,i64>(8)?,"restricted":r.get::<_,bool>(9)?,"review":r.get::<_,bool>(10)?,"awaiting":r.get::<_,bool>(11)?,"quadrant":r.get::<_,Option<String>>(12)?,"snippet":r.get::<_,String>(13)?});
    if row["folder"] == "Trash"
        && db.prepare_cached("SELECT 1 FROM mail_cards c JOIN trashed_junk j ON j.uid=c.uid WHERE account=? AND id=?")?
            .exists(params![r.get::<_, String>(1)?, r.get::<_, String>(0)?])?
    {
        row["junk"] = json!(true);
    }
    if row["title"] == "(无主题)"
        || row["sender"] == "未填写收件人"
        || (row["restricted"] == true
            && ["title", "sender"].iter().any(|k| {
                row[*k]
                    .as_str()
                    .is_some_and(|v| v.contains("〔已屏蔽外链〕"))
            }))
    {
        let raw: String = db
            .prepare_cached("SELECT payload FROM messages WHERE account=? AND id=?")?
            .query_row(
                params![r.get::<_, String>(1)?, r.get::<_, String>(0)?],
                |r| r.get(0),
            )?;
        return Ok(display_fields(&projected(&raw)?, row, false));
    }
    Ok(row)
}
fn rows(db: &Connection, start: i64, bucket: Option<&str>) -> Result<Vec<Value>> {
    let tail = if bucket.is_some() {
        "WHERE o.q IS ?2 ORDER BY n LIMIT 50 OFFSET ?1"
    } else {
        "WHERE n>?1 ORDER BY n LIMIT 100"
    };
    let mut stmt=db.prepare_cached(&format!("SELECT id,account,folder,title,sender,stamp,starred,unread,files,restricted,review,awaiting,q,snippet FROM ordered o CROSS JOIN mail_cards c ON c.uid=o.uid {tail}"))?;
    stmt.raw_bind_parameter(1, start)?;
    if let Some(q) = bucket {
        stmt.raw_bind_parameter(2, (q != "none").then_some(q))?;
    }
    let mut cursor = stmt.raw_query();
    let mut out = vec![];
    while let Some(r) = cursor.next()? {
        out.push(card(db, r)?);
    }
    Ok(out)
}

/// 计算展示总数及滚动位置，未读视图的已读固定行只占位置。
fn page(db: &Connection, p: &Value) -> Result<Value> {
    if p["countsOnly"] == true {
        return Ok(json!({"counts":counts(db)?,"rows":[],"total":0,"count":0,"offset":0}));
    }
    order(db, p)?;
    if p["matrix"] == true {
        anyhow::ensure!(
            matches!(field(p, "folder"), "Inbox" | "Unread"),
            "该文件夹没有四象限"
        );
        let mut v = json!({});
        for q in ["Q1", "Q2", "Q3", "Q4", "none"] {
            let total: i64 = db.query_row(
                "SELECT count(*) FROM ordered WHERE q IS ?",
                [(q != "none").then_some(q)],
                |r| r.get(0),
            )?;
            let offset = (p["offsets"][q].as_u64().unwrap_or(0) as i64)
                .min(total.saturating_sub(1) / 50 * 50);
            v[q] = json!({"total":total,"offset":offset,"rows":rows(db,offset,Some(q))?});
        }
        return Ok(v);
    }
    let total: i64 = db.query_row("SELECT coalesce(max(n),0) FROM ordered", [], |r| r.get(0))?;
    let (focus, focus_folder) = position(db, &p["focus"])?.unzip();
    let anchor = position(db, &p["anchor"])?.map(|(index, _)| index);
    let target = if p["locate"] == true { focus } else { anchor };
    let offset = target
        .map_or_else(
            || p["offset"].as_u64().unwrap_or(0).min(i64::MAX as u64) as i64,
            |i| (i - 20).max(0),
        )
        .min((total - 100).max(0));
    let pinned = field(p, "folder") == "Unread"
        && p["matrix"] != true
        && position(db, &p["pin"])?.is_some()
        && db.query_row(
            "SELECT NOT unread FROM mail_cards WHERE account=? AND id=?",
            [field(&p["pin"], "owner"), field(&p["pin"], "id")],
            |r| r.get::<_, bool>(0),
        )?;
    Ok(
        json!({"total":total,"count":total.saturating_sub(i64::from(pinned)),"offset":offset,"rows":rows(db,offset,None)?,"counts":counts(db)?,"position":focus,"focusFolder":focus_folder,"anchor":anchor}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::Folder;

    /// 只用临时数据库生成多邮箱，同一编号在不同邮箱重复，时间戳也有并列。
    fn sample(n: usize, rich: bool) -> Result<(tempfile::TempDir, Store, Profiles)> {
        let dir = tempfile::tempdir()?;
        let (db, mut profiles, empty) = Store::open_paged(dir.path())?;
        assert!(empty.is_empty());
        for i in 0..4 {
            let a = Account {
                email: format!("qa{i}@example.invalid"),
                imap: "demo".into(),
                ..Default::default()
            };
            profiles.accounts.push(a.clone());
            db.run(move |db| {
                let tx = db.transaction()?;
                let mut m = Mail {
                    folder: Folder::Inbox,
                    body: "邮件 abc ".repeat(80) + "École",
                    ..Default::default()
                };
                if rich {
                    use owl_core::model::reading::WebDocument;
                    m.web = Some(Arc::new(WebDocument {
                        version: WebDocument::VERSION,
                        markup: "<p>Long HTML layout</p>".repeat(1400),
                        images: vec![],
                    }));
                }
                for j in 0..n {
                    m.id = format!("{j:06}");
                    m.time = j as i64;
                    m.unread = j % 2 == 0;
                    write(&tx, &a, std::slice::from_ref(&m), true)?;
                }
                tx.commit()?;
                Ok(())
            })
            .blocking_recv()??;
        }
        profiles.all();
        assert!(
            db.activate(profiles.clone(), vec![])
                .blocking_recv()??
                .is_empty()
        );
        Ok((dir, db, profiles))
    }

    /// 垃圾邮件总数与未读单列，切换账号和移入已删除不改变普通未读数。
    #[test]
    fn junk_counts_and_trashed_protection_follow_scope() -> Result<()> {
        let (_dir, db, mut profiles) = sample(0, false)?;
        let rt = tokio::runtime::Runtime::new()?;
        for a in profiles.accounts.iter().take(2) {
            let junk = Mail {
                id: "sent-Junk-3-1".into(),
                folder: Folder::Spam,
                server_spam: true,
                spam_checked: true,
                server_read_only: true,
                unread: true,
                ..Default::default()
            };
            let read = Mail {
                id: "sent-Junk-3-2".into(),
                unread: false,
                ..junk.clone()
            };
            db.ingest(a.clone(), vec![junk, read]).blocking_recv()??;
        }
        let page =
            |p: &Profiles, folder: &str| rt.block_on(db.mail_page(p, json!({"folder":folder})));
        let all = page(&profiles, "Spam")?;
        assert_eq!(all["counts"]["Spam"], 4);
        assert_eq!(all["counts"]["SpamUnread"], 2);
        assert!(all["counts"]["Unread"].is_null());
        profiles.select(0)?;
        let a = &profiles.accounts[0];
        assert_eq!(page(&profiles, "Spam")?["counts"]["SpamUnread"], 1);
        let mut m = db
            .message(a.key(), "sent-Junk-3-1".into())
            .blocking_recv()??
            .unwrap();
        m.trash_or_restore();
        db.put(a, &m).blocking_recv()??;
        let trash = page(&profiles, "Trash")?;
        assert_eq!(trash["rows"][0]["junk"], true);
        assert!(trash["counts"]["SpamUnread"].is_null());
        assert_eq!(trash["counts"]["Spam"], 1);
        m.trash_or_restore();
        db.put(a, &m).blocking_recv()??;
        let spam = page(&profiles, "Spam")?;
        assert_eq!(spam["counts"]["SpamUnread"], 1);
        assert!(spam["rows"][0]["junk"].is_null());
        Ok(())
    }

    /// 风险浏览不建资源清单，内容首次读取后复用，原信改变使旧结论失效。
    #[test]
    fn deferred_security_scope() -> Result<()> {
        let (_dir, db, profiles) = sample(4, false)?;
        let rt = tokio::runtime::Runtime::new()?;
        let owner = profiles.accounts[0].key();
        let mut m = db
            .message(owner.clone(), "000001".into())
            .blocking_recv()??
            .unwrap();
        m.security = Some(owl_core::safety::Findings {
            remote_images: true,
            ..Default::default()
        });
        db.put(&profiles.accounts[0], &m).blocking_recv()??;
        let read = |tab| {
            rt.block_on(db.security_page(&profiles, json!({"tab":tab,"owner":owner}), 50, || true))
        };
        assert_eq!(read("review")?["counts"][0], 1);
        assert_eq!(read("history")?["history"], json!([]));
        let pending = || {
            db.run(|db| {
                Ok(db.query_row(
                    "SELECT count(*) FROM mail_facts WHERE resources IS NULL",
                    [],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .blocking_recv()
            .unwrap()
            .unwrap()
        };
        assert_eq!(pending(), 16);
        assert!(
            rt.block_on(db.security_page(&profiles, json!({"tab":"stats"}), 50, || false))
                .is_err()
        );
        assert_eq!(pending(), 16);
        assert_eq!(read("content")?["total"], 1);
        assert_eq!(pending(), 12);
        assert_eq!(read("stats")?["counts"][2], 1);
        // 普通写回保留已有安全判断，草稿独立排除在资源目录外。
        m.folder = Folder::Drafts;
        db.put(&profiles.accounts[0], &m).blocking_recv()??;
        assert_eq!(read("content")?["total"], 0);
        let cards = db
            .references(vec![(owner.clone(), m.id), (owner, "missing".into())])
            .blocking_recv()??;
        assert_eq!(cards[0]["id"], "000001");
        assert!(cards[1].is_null());
        Ok(())
    }

    /// 多页滚动、同名跨账号、搜索后新增与删除、账号切换和重启均不依赖正文常驻。
    #[test]
    fn pages_follow_scope_and_changes() -> Result<()> {
        let (_dir, db, mut profiles) = sample(115, false)?;
        let rt = tokio::runtime::Runtime::new()?;
        let owner = profiles.accounts[2].key();
        let key = json!({"owner":owner,"id":"000044"});
        let p = json!({"folder":"Inbox","query":" ÉCOLE ","anchor":key,"focus":key});
        let keys = profiles.enabled().map(|(_, a)| a.key()).collect::<Vec<_>>();
        let (version, count) = db
            .desktop_unread(keys.clone(), None)
            .blocking_recv()??
            .unwrap();
        assert_eq!(count, 232);
        let steps = std::cell::Cell::new(0);
        assert!(
            rt.block_on(db.mail_page_while(&profiles, p.clone(), || {
                steps.set(steps.get() + 1);
                steps.get() < 3
            }))
            .is_err()
        );
        let page = rt.block_on(db.mail_page(&profiles, p.clone()))?;
        assert!(
            db.desktop_unread(keys, Some(version))
                .blocking_recv()??
                .is_none()
        );
        rt.block_on(db.release_pages())?;
        assert_eq!(page, rt.block_on(db.mail_page(&profiles, p.clone()))?);
        assert_eq!(page["total"], 460);
        assert_eq!(page["counts"]["Inbox"], 232);
        assert_eq!(page["position"], 282);
        assert_eq!(page["focusFolder"], "Inbox");
        assert_eq!(page["rows"][20]["owner"], owner);
        assert_eq!(
            page["rows"][20]["snippet"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            105
        );
        let a = &profiles.accounts[0];
        db.put(
            a,
            &Mail {
                folder: Folder::Inbox,
                time: 200,
                id: "new".into(),
                body: "École".into(),
                ..Default::default()
            },
        )
        .blocking_recv()??;
        let next = rt.block_on(db.mail_page(&profiles, p.clone()))?;
        assert_eq!(next["anchor"], 283);
        db.run(|db| {
            db.execute("DELETE FROM messages WHERE id='new'", [])?;
            Ok(())
        })
        .blocking_recv()??;
        assert_eq!(
            rt.block_on(db.mail_page(&profiles, p.clone()))?["total"],
            460
        );
        profiles.select(1)?;
        let page = rt.block_on(db.mail_page(&profiles, p))?;
        assert_eq!(page["total"], 115);
        assert!(page["position"].is_null());
        assert!(page["focusFolder"].is_null());
        assert!(page["rows"][0].get("body").is_none());
        Ok(())
    }

    /// 手工性能回归，区分一次性回填、冷启动、滚动与首次正文搜索。耗时单位毫秒。
    #[test]
    #[ignore]
    fn measure_history() -> Result<()> {
        measure(25000, false)?;
        measure(2500, true)
    }

    /// 同样的四个账号分别覆盖短邮件和长 HTML 版式。
    fn measure(n: usize, rich: bool) -> Result<()> {
        let (dir, db, profiles) = sample(n, rich)?;
        let rt = tokio::runtime::Runtime::new()?;
        let run = |db: &Store, label: &str, p: Value| -> Result<()> {
            let start = std::time::Instant::now();
            let result = rt.block_on(db.mail_page(&profiles, p))?;
            eprintln!("{label}: {:?} / {} rows", start.elapsed(), result["total"]);
            assert_eq!(result["rows"].as_array().unwrap().len(), 100);
            Ok(())
        };
        run(&db, "backfill", json!({"folder":"Inbox"}))?;
        for tab in ["review", "stats", "stats"] {
            let start = std::time::Instant::now();
            let result =
                rt.block_on(db.security_page(&profiles, json!({"tab":tab}), 50, || true))?;
            eprintln!("{tab}: {:?} / {} rows", start.elapsed(), result["total"]);
        }
        drop(db);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let (db, _, empty) = Store::open_paged(dir.path())?;
        assert!(empty.is_empty());
        for (label, p) in [
            ("first", json!({"folder":"Inbox"})),
            ("deep", json!({"folder":"Inbox","offset":99900})),
            ("unread", json!({"folder":"Inbox","sort":"unread"})),
            ("search", json!({"folder":"All","query":"école"})),
            (
                "search_deep",
                json!({"folder":"All","query":"école","offset":99000}),
            ),
        ] {
            run(&db, label, p)?;
        }
        Ok(())
    }
}
