//! 助手历史与邮件使用同一 SQLite 工作队列。会话仅引用原邮件，不复制原文或附件。
//! @author Andersen
use super::*;
use owl_ai::Turn;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 按邮箱和邮件编号定位会话来源。
pub type MailRef = (String, String);

/// 生成与当前邮件绑定的持久化引用。
pub fn mail_ref(mail: &Mail) -> MailRef {
    (mail.owner.clone(), mail.id.clone())
}

/// 兼容旧版元数据中的 `mail: null` 或 `[owner, id]`。
fn read_links<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<MailRef>, D::Error> {
    /// 兼容新旧会话的来源格式。
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Links {
        /// 单封原信的旧记录。
        Single(MailRef),
        /// 多封邮件的引用列表。
        Many(Vec<MailRef>),
    }
    Ok(match Option::<Links>::deserialize(d)? {
        None => vec![],
        Some(Links::Single(key)) => vec![key],
        Some(Links::Many(keys)) => keys,
    })
}

/// 可在窗口间恢复的助手会话。
#[derive(Serialize, Deserialize, Default)]
pub struct Session {
    /// 会话唯一标识。
    pub id: Uuid,
    /// 会话列表显示名称。
    pub title: String,
    /// 最后变更时间戳。
    pub updated: i64,
    /// 是否优先展示。
    pub pinned: bool,
    /// 关联的邮件引用集合。
    #[serde(default, alias = "mail", deserialize_with = "read_links")]
    pub mails: Vec<MailRef>,
    /// 当前上下文可见的起始轮次。
    #[serde(default)]
    context_start: usize,
    /// 按需读取的对话记录。
    #[serde(skip)]
    pub turns: Option<Vec<Turn>>,
    /// 是否尚有请求等待完成。
    #[serde(skip)]
    pub pending: bool,
    /// 未提交的输入文字。
    #[serde(skip)]
    pub draft: String,
}

impl Session {
    /// 创建独立的空会话。
    pub fn new(mail: Option<&Mail>) -> Self {
        Self::with_mails(mail.map(mail_ref).into_iter().collect())
    }
    /// 创建带指定邮件上下文的新会话。
    pub fn with_mails(mails: Vec<MailRef>) -> Self {
        Self {
            id: Uuid::new_v4(),
            mails,
            turns: Some(Vec::new()),
            ..Self::default()
        }
    }
    /// 根据已有内容提供会话标题。
    pub fn title(&self) -> &str {
        if self.title.is_empty() {
            "新会话"
        } else {
            &self.title
        }
    }
    /// 判断当前会话是否关联目标邮件。
    pub fn linked(&self, m: &Mail) -> bool {
        self.mails
            .iter()
            .any(|(owner, id)| owner == &m.owner && id == &m.id)
    }
    /// 一次校验整个选择，超出上限时保留原关联和上下文。
    pub fn append_mails(&mut self, keys: &[MailRef]) -> Result<bool> {
        let mut merged = self.mails.clone();
        for key in keys {
            if !merged.contains(key) {
                merged.push(key.clone());
            }
        }
        if merged == self.mails {
            return Ok(false);
        }
        self.set_mails(merged)?;
        Ok(true)
    }
    /// 更新邮件集合并划定上下文边界。
    pub fn set_mails(&mut self, mails: Vec<MailRef>) -> Result<()> {
        anyhow::ensure!(!self.pending && self.turns.is_some(), "请等待本次请求结束");
        anyhow::ensure!(
            mails.len() <= owl_ai::MAX_CHAT_MAILS,
            "最多附带 {} 封邮件",
            owl_ai::MAX_CHAT_MAILS
        );
        if self.mails != mails {
            // 保留界面上的旧对话，但禁止在移除或更换邮件后携带旧回答。
            self.context_start = self.turns().len();
            self.mails = mails;
        }
        Ok(())
    }
    /// 只返回可复用的历史对话。
    pub fn context_turns(&self) -> &[Turn] {
        self.turns().get(self.context_start..).unwrap_or_default()
    }
    /// 用原始位置核查回放轮次，避免分页后重新编号使旧回复跨越上下文边界。
    pub fn in_context(&self, index: usize) -> bool {
        index >= self.context_start
    }
    /// 检查回复是否属于当前会话目标。
    pub fn can_reply_to(&self, index: usize) -> bool {
        self.mails.len() == 1
            && index >= self.context_start
            && self.turns().get(index).is_some_and(|t| t.used_mail)
    }
    /// 读取已载入的历史轮次。
    pub fn turns(&self) -> &[Turn] {
        self.turns.as_deref().unwrap_or_default()
    }
    /// 将会话标记为等待本轮结果。
    pub fn begin(&mut self, turn: Turn, title: &str) {
        if self.title.is_empty() {
            self.title = title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(40)
                .collect();
        }
        self.updated = chrono::Local::now().timestamp_millis();
        self.pending = true;
        self.turns.as_mut().expect("loaded session").push(turn);
    }
    /// 结束当前请求并保留对话记录。
    pub fn finish(&mut self, result: Result<String>) {
        self.pending = false;
        if let Some(t) = self.turns.as_mut().and_then(|items| items.last_mut()) {
            match result {
                Ok(answer) => t.answer = answer,
                Err(e) => t.error = Some(e.to_string()),
            }
        }
    }
}

impl Store {
    /// 查询会话列表及排序信息。
    pub fn sessions(&self) -> oneshot::Receiver<Result<Vec<Session>>> {
        self.run(|db| {
            let mut statement = db.prepare("SELECT metadata FROM ai_chats")?;
            let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
        })
    }

    /// 仅获取指定会话的元数据，关联邮件权限由调用方再次核验。
    pub fn session(&self, id: Uuid) -> oneshot::Receiver<Result<Option<Session>>> {
        self.run(move |db| {
            let raw: Option<String> = db
                .query_row(
                    "SELECT metadata FROM ai_chats WHERE id=?",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(raw
                .map(|v| serde_json::from_str::<Session>(&v))
                .transpose()?
                .filter(|v| v.id == id))
        })
    }

    /// 仅用于界面回放，按绝对轮次向前翻页。模型请求仍读取完整的有效上下文。
    pub fn turn_page(
        &self,
        id: Uuid,
        before: i64,
    ) -> oneshot::Receiver<Result<Vec<(usize, Turn)>>> {
        self.run(move |db|{
            let mut stmt=db.prepare_cached("SELECT position,payload FROM ai_turns WHERE chat=? AND position<? ORDER BY position DESC LIMIT 30")?;
            let mut cursor=stmt.query(params![id.to_string(),before])?;
            let mut rows=vec![];
            while let Some(r)=cursor.next()?{rows.push((usize::try_from(r.get::<_,i64>(0)?)?,serde_json::from_str(r.get_ref(1)?.as_str()?)?));}
            rows.reverse();
            Ok(rows)
        })
    }
    /// 按会话编号加载历史内容。
    pub fn turns(&self, id: Uuid) -> oneshot::Receiver<Result<Vec<Turn>>> {
        self.run(move |db| {
            let mut statement =
                db.prepare("SELECT payload FROM ai_turns WHERE chat=? ORDER BY position")?;
            let rows = statement.query_map([id.to_string()], |r| r.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
        })
    }

    /// 提问和回复写入相同位置。异常退出后可查看未完成的提问，不自动重发。
    pub fn save_session(
        &self,
        session: &Session,
        with_turn: bool,
    ) -> oneshot::Receiver<Result<()>> {
        let finishing = with_turn && !session.pending;
        let metadata = serde_json::to_string(session);
        let id = session.id.to_string();
        let turn = if with_turn {
            session
                .turns()
                .iter()
                .enumerate()
                .next_back()
                .map(|(i, t)| (i as i64, t.clone()))
        } else {
            None
        };
        self.run(move |db| {
            let tx = db.transaction()?;
            // 会话可能已在网络请求期间被删除。迟到的回复只更新原消息，不能重建会话。
            if finishing {
                if let Some((index, entry)) = turn {
                    tx.execute(
                        "UPDATE ai_turns SET payload=? WHERE chat=? AND position=?",
                        params![serde_json::to_string(&entry)?, id, index],
                    )?;
                }
                tx.commit()?;
                return Ok(());
            }
            tx.execute(
                "INSERT OR REPLACE INTO ai_chats(id,metadata) VALUES(?,?)",
                params![id, metadata?],
            )?;
            if let Some((index, entry)) = turn {
                tx.execute(
                    "INSERT OR REPLACE INTO ai_turns(chat,position,payload) VALUES(?,?,?)",
                    params![id, index, serde_json::to_string(&entry)?],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 删除指定会话及其记录。
    pub fn delete_sessions(&self, id: Option<Uuid>) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            if let Some(id) = id {
                tx.execute("DELETE FROM ai_turns WHERE chat=?", [id.to_string()])?;
                tx.execute("DELETE FROM ai_chats WHERE id=?", [id.to_string()])?;
            } else {
                tx.execute("DELETE FROM ai_turns", [])?;
                tx.execute("DELETE FROM ai_chats", [])?;
            }
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::Account;

    /// 构造用于持久化验证的测试提问。
    fn question(ask: &str) -> Turn {
        Turn {
            ask: ask.into(),
            key_name: "工作".into(),
            model: "example".into(),
            ..Turn::default()
        }
    }

    /// 跨页保留绝对轮次，窗口回放不得修改会话或丢弃供模型使用的上下文。
    #[test]
    fn replay_pages_are_read_only() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (db, _, _) = Store::open_managed(temp.path())?;
        let mut s = Session::new(None);
        for n in 0..33 {
            s.begin(question(&n.to_string()), "qa");
            db.save_session(&s, true).blocking_recv()??;
            s.finish(Ok("ok".into()));
            db.save_session(&s, true).blocking_recv()??;
        }
        let latest = db.turn_page(s.id, i64::MAX).blocking_recv()??;
        assert_eq!(latest.len(), 30);
        assert_eq!(latest[0].0, 3);
        let older = db.turn_page(s.id, 3).blocking_recv()??;
        assert_eq!(older.len(), 3);
        assert_eq!(older[2].1.ask, "2");
        assert_eq!(db.turns(s.id).blocking_recv()??.len(), 33);
        assert!(db.session(Uuid::new_v4()).blocking_recv()??.is_none());
        Ok(())
    }
    /// 追加记录须原子提交并保留未发送文字。
    #[test]
    fn append_is_atomic_and_preserves_the_open_draft() -> Result<()> {
        let keys: Vec<_> = (0..owl_ai::MAX_CHAT_MAILS)
            .map(|n| (n.to_string(), "same-id".to_string()))
            .collect();
        let mut s = Session::with_mails(keys[..1].to_vec());
        let id = s.id;
        s.draft = "未发出的问题".into();
        s.pending = true;
        assert!(s.append_mails(&keys).is_err());
        s.pending = false;
        assert!(
            s.append_mails(&[keys.clone(), vec![("extra".into(), "id".into())]].concat())
                .is_err()
        );
        assert_eq!(s.mails, keys[..1]);
        assert!(s.append_mails(&keys)?);
        assert_eq!(s.mails, keys);
        assert_eq!(s.id, id);
        assert_eq!(s.draft, "未发出的问题");
        Ok(())
    }

    /// 恢复历史单信引用与变化后的上下文。
    #[test]
    fn old_links_and_changed_context_survive_reload() -> Result<()> {
        let (db, _, mails) = crate::fixture_store(Path::new(":memory:"))?;
        let a = &mails[0];
        let b = &mails[1];
        let mut sess = Session::new(None);
        let mut legacy = serde_json::to_value(&sess)?;
        legacy.as_object_mut().unwrap().remove("mails");
        legacy.as_object_mut().unwrap().remove("context_start");
        legacy["mail"] = serde_json::Value::Null;
        assert!(
            serde_json::from_value::<Session>(legacy.clone())?
                .mails
                .is_empty()
        );
        legacy["mail"] = serde_json::json!(mail_ref(a));
        sess = serde_json::from_value(legacy)?;
        sess.turns = Some(vec![]);
        assert!(sess.linked(a));
        sess.begin(
            Turn {
                used_mail: true,
                ..question("问题")
            },
            "旧标题",
        );
        assert!(sess.set_mails(vec![]).is_err());
        db.save_session(&sess, true).blocking_recv()??;
        sess.finish(Ok("旧回复".into()));
        db.save_session(&sess, true).blocking_recv()??;
        assert!(sess.can_reply_to(0));
        assert!(!sess.append_mails(&[mail_ref(a)])?);
        assert!(sess.can_reply_to(0));
        assert!(sess.append_mails(&[mail_ref(b), mail_ref(a), mail_ref(b)])?);
        assert_eq!(sess.mails, [mail_ref(a), mail_ref(b)]);
        db.save_session(&sess, false).blocking_recv()??;
        let mut loaded = db.sessions().blocking_recv()??.remove(0);
        loaded.turns = Some(db.turns(loaded.id).blocking_recv()??);
        assert_eq!(loaded.mails, sess.mails);
        assert_eq!(loaded.turns()[0].answer, "旧回复");
        assert!(loaded.context_turns().is_empty() && !loaded.can_reply_to(0));
        loaded.set_mails(vec![mail_ref(b)])?;
        assert!(!loaded.can_reply_to(0));
        Ok(())
    }

    /// 会话跨重启保存且与邮件清理解耦。
    #[test]
    fn conversations_persist_separately_across_restart_and_cleanup() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("mail.sqlite");
        let (db, _, mails) = crate::fixture_store(&path)?;
        let mail = &mails[0];
        let mut a = Session::new(Some(mail));
        let mut b = Session::new(None);
        let mut other = mail.clone();
        other.owner = Account {
            email: "other@example.com".into(),
            ..Default::default()
        }
        .key();
        assert!(a.linked(mail) && !a.linked(&other));
        a.begin(question("问题一"), "问题一");
        db.save_session(&a, true).blocking_recv()??;
        b.begin(question("问题二"), "问题二");
        db.save_session(&b, true).blocking_recv()??;
        b.finish(Ok("回答二".into()));
        db.save_session(&b, true).blocking_recv()??;
        a.pinned = true;
        a.title = "改名".into();
        db.save_session(&a, false).blocking_recv()??;
        a.finish(Ok("回答一".into()));
        db.save_session(&a, true).blocking_recv()??;
        a.begin(question("追问"), "不应改名");
        db.save_session(&a, true).blocking_recv()??;
        a.draft = "未发送草稿".into();
        assert!(!serde_json::to_string(&a)?.contains("未发送草稿"));
        db.flush()?;
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        let all = db.sessions().blocking_recv()??;
        assert_eq!(all.len(), 2);
        let first = all.iter().find(|s| s.id == a.id).unwrap();
        assert!(first.pinned && first.linked(mail) && !first.pending && first.turns.is_none());
        assert_eq!(first.title(), "改名");
        let turns = db.turns(a.id).blocking_recv()??;
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].answer, "回答一");
        assert!(turns[1].answer.is_empty() && turns[1].ask == "追问");
        assert_eq!(db.turns(b.id).blocking_recv()??[0].answer, "回答二");
        db.delete_sessions(Some(a.id)).blocking_recv()??;
        a.finish(Ok("迟到的回复".into()));
        db.save_session(&a, true).blocking_recv()??;
        assert!(db.turns(a.id).blocking_recv()??.is_empty());
        assert_eq!(db.sessions().blocking_recv()??.len(), 1);
        assert_eq!(db.turns(b.id).blocking_recv()??.len(), 1);
        db.delete_sessions(None).blocking_recv()??;
        assert!(db.sessions().blocking_recv()??.is_empty());
        assert!(db.turns(b.id).blocking_recv()??.is_empty());
        Ok(())
    }
}
