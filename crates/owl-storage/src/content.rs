//! 内容授权和脱敏操作记录。改变规则及其审计事件共用一个事务。
//! @author Andersen
use super::*;
use owl_core::safety::content::{Kind, Rule, Scope};

/// 受控内容的本地访问记录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// 资源所属邮箱。
    pub owner: Option<String>,
    /// 触发访问的邮件编号。
    pub mail_id: Option<String>,
    /// 操作发生时间戳。
    pub at: i64,
    /// 被处理的内容类型。
    pub kind: Kind,
    /// 用户或策略采取的动作。
    pub action: String,
}

/// 持久化的内容规则和访问历史。
#[derive(Default)]
pub struct Book {
    /// 按来源匹配的规则集合。
    pub rules: Vec<Rule>,
    /// 可供复核的最近事件。
    pub events: Vec<Event>,
}

/// 阅读前必须核对规则，不连带查询访问历史。
fn rules_for_reading(db: &Connection) -> Result<Vec<Rule>> {
    let mut rules = vec![];
    let mut stmt = db.prepare("SELECT payload FROM content_rules ORDER BY id DESC")?;
    for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let rule: Rule = serde_json::from_str(&row?)?;
        anyhow::ensure!(rule.valid(), "内容规则无效");
        rules.push(rule);
    }
    Ok(rules)
}
/// 兼容读取已有的规则与事件。
fn read(db: &Connection) -> Result<Book> {
    let rules = rules_for_reading(db)?;
    let mut events = vec![];
    let mut stmt = db.prepare(
        "SELECT account,mail_id,at,kind,action FROM content_events ORDER BY id DESC LIMIT 500",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        events.push(Event {
            owner: row.get(0)?,
            mail_id: row.get(1)?,
            at: row.get(2)?,
            kind: serde_json::from_str(&row.get::<_, String>(3)?)?,
            action: row.get(4)?,
        });
    }
    Ok(Book { rules, events })
}

/// 写入单次内容处置结果。
fn record(
    db: &Connection,
    owner: Option<&str>,
    mail: Option<&str>,
    kind: Kind,
    action: &'static str,
) -> Result<()> {
    if let Some(id) = mail {
        let live: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE account=? AND id=?)",
            params![owner, id],
            |r| r.get(0),
        )?;
        anyhow::ensure!(live, "邮件已移除");
    }
    db.execute(
        "INSERT INTO content_events(account,mail_id,at,kind,action) VALUES(?,?,unixepoch(),?,?)",
        params![owner, mail, serde_json::to_string(&kind)?, action],
    )?;
    db.execute("DELETE FROM content_events WHERE id <= (SELECT id FROM content_events ORDER BY id DESC LIMIT 1 OFFSET 500)",[])?;
    Ok(())
}

impl Store {
    /// 列出当前有效内容规则。损坏的规则仍阻止相关资源操作。
    pub fn content_rules(&self) -> oneshot::Receiver<Result<Vec<Rule>>> {
        self.run(|db| rules_for_reading(db))
    }
    /// 恢复当前内容安全设置和记录。
    pub fn content_book(&self) -> oneshot::Receiver<Result<Book>> {
        self.run(|db| read(db))
    }

    /// 追加一条受控资源访问记录。
    pub fn content_event(
        &self,
        owner: String,
        id: String,
        kind: Kind,
        action: &'static str,
    ) -> oneshot::Receiver<Result<Book>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            record(&tx, Some(&owner), Some(&id), kind, action)?;
            let result = read(&tx)?;
            tx.commit()?;
            Ok(result)
        })
    }

    /// 原子调整指定范围的访问规则。
    pub fn set_content_rule(
        &self,
        previous: Option<Rule>,
        next: Option<Rule>,
    ) -> oneshot::Receiver<Result<Book>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let rule = next.as_ref().or(previous.as_ref()).context("缺少规则")?;
            anyhow::ensure!(
                rule.valid() && previous.as_ref().is_none_or(|p| p.same_target(rule)),
                "无效的授权范围"
            );
            let old = read(&tx)?;
            anyhow::ensure!(
                old.rules.iter().find(|r| r.same_target(rule)) == previous.as_ref(),
                "规则已变化，请刷新"
            );
            if let Some(r) = &previous {
                anyhow::ensure!(
                    tx.execute(
                        "DELETE FROM content_rules WHERE payload=?",
                        [serde_json::to_string(r)?]
                    )? == 1,
                    "原规则已变更"
                );
            }
            let mail = match &rule.scope {
                Scope::Message(id) => Some(id.as_str()),
                _ => None,
            };
            if rule.kind==Kind::Image {
                tx.execute("DELETE FROM image_slots WHERE (?1 IS NULL OR account=?1) AND (?2='' OR host=?2)",params![rule.owner,rule.host])?;
            }
            let action = if next.is_some() {
                tx.execute(
                    "INSERT INTO content_rules(account,mail_id,payload) VALUES(?,?,?)",
                    params![rule.owner, mail, serde_json::to_string(rule)?],
                )?;
                if rule.paused {
                    "暂停规则"
                } else if rule.block {
                    "设为阻止"
                } else {
                    "设为允许"
                }
            } else {
                "撤销规则"
            };
            record(&tx, rule.owner.as_deref(), mail, rule.kind, action)?;
            let result = read(&tx)?;
            tx.commit()?;
            Ok(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::safety::content::{Decision, Item, decide};

    /// 从旧库升级并核验规则、历史与清理范围。
    #[test]
    fn upgrades_v9_and_scopes_rules_events_and_cleanup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let a = Account {
            email: "a@example.com".into(),
            ..Default::default()
        };
        let m = Mail {
            owner: a.key(),
            id: "same".into(),
            from: "billing@example.com".into(),
            ..Default::default()
        };
        {
            let (db, _, _) = Store::open(&path)?;
            db.put(&a, &m).blocking_recv()??;
        }
        Connection::open(&path)?.execute_batch("DROP TRIGGER remove_content_state; DROP TABLE content_events; DROP TABLE content_rules; PRAGMA user_version=9")?;
        let (db, _, _) = Store::open(&path)?;
        let item = Item::new(Kind::Image, "cdn.example.com");
        let rule = Rule::message(&m, &item);
        let sender = Rule::sender(&m, &item).unwrap();
        db.set_content_rule(None, Some(rule.clone()))
            .blocking_recv()??;
        db.set_content_rule(None, Some(sender.clone()))
            .blocking_recv()??;
        assert!(
            db.set_content_rule(None, Some(rule.clone()))
                .blocking_recv()?
                .is_err()
        );
        db.content_event(a.key(), m.id.clone(), Kind::Image, "临时预览")
            .blocking_recv()??;
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        let book = db.content_book().blocking_recv()??;
        assert_eq!(book.events.len(), 3);
        assert_eq!(decide(&book.rules, &m, &item, false), Decision::Allow);
        let mut paused = sender.clone();
        paused.paused = true;
        db.set_content_rule(Some(sender), Some(paused.clone()))
            .blocking_recv()??;
        db.run(|db| Ok(db.execute("DELETE FROM messages WHERE id='same'", [])?))
            .blocking_recv()??;
        let book = db.content_book().blocking_recv()??;
        assert_eq!(book.rules, [paused.clone()]);
        assert!(book.events.iter().all(|e| e.mail_id.is_none()));
        assert!(
            db.set_content_rule(None, Some(rule))
                .blocking_recv()?
                .is_err()
        );
        assert_eq!(decide(&book.rules, &m, &item, false), Decision::Ask);
        assert!(
            db.set_content_rule(Some(paused), None)
                .blocking_recv()??
                .rules
                .is_empty()
        );
        Ok(())
    }
}
