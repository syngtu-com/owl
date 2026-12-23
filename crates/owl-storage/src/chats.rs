//! 助手历史与邮件使用同一 SQLite 工作队列。会话仅引用原邮件，不复制原文或附件。
use super::*;
use owl_ai::Turn;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type MailRef = (String, String);

pub fn mail_ref(mail: &Mail) -> MailRef {
    (mail.owner.clone(), mail.id.clone())
}

// 兼容旧版元数据中的 mail: null 或 [owner, id]。
fn read_links<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<MailRef>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Links {
        Single(MailRef),
        Many(Vec<MailRef>),
    }
    Ok(match Option::<Links>::deserialize(d)? {
        None => vec![],
        Some(Links::Single(key)) => vec![key],
        Some(Links::Many(keys)) => keys,
    })
}

#[derive(Serialize, Deserialize, Default)]
pub struct Session {
    pub id: Uuid,
    pub title: String,
    pub updated: i64,
    pub pinned: bool,
    #[serde(default, alias = "mail", deserialize_with = "read_links")]
    pub mails: Vec<MailRef>,
    #[serde(default)]
    context_start: usize,
    #[serde(skip)]
    pub turns: Option<Vec<Turn>>,
    #[serde(skip)]
    pub pending: bool,
    #[serde(skip)]
    pub draft: String,
}

impl Session {
    pub fn new(mail: Option<&Mail>) -> Self {
        Self::with_mails(mail.map(mail_ref).into_iter().collect())
    }
    pub fn with_mails(mails: Vec<MailRef>) -> Self {
        Self {
            id: Uuid::new_v4(),
            mails,
            turns: Some(Vec::new()),
            ..Self::default()
        }
    }
    pub fn title(&self) -> &str {
        if self.title.is_empty() {
            "新会话"
        } else {
            &self.title
        }
    }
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
    pub fn context_turns(&self) -> &[Turn] {
        self.turns().get(self.context_start..).unwrap_or_default()
    }
    pub fn can_reply_to(&self, index: usize) -> bool {
        self.mails.len() == 1
            && index >= self.context_start
            && self.turns().get(index).is_some_and(|t| t.used_mail)
    }
    pub fn turns(&self) -> &[Turn] {
        self.turns.as_deref().unwrap_or_default()
    }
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
    pub fn sessions(&self) -> oneshot::Receiver<Result<Vec<Session>>> {
        self.run(|db| {
            let mut statement = db.prepare("SELECT metadata FROM ai_chats")?;
            let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
        })
    }

    pub fn turns(&self, id: Uuid) -> oneshot::Receiver<Result<Vec<Turn>>> {
        self.run(move |db| {
            let mut statement =
                db.prepare("SELECT payload FROM ai_turns WHERE chat=? ORDER BY position")?;
            let rows = statement.query_map([id.to_string()], |r| r.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
        })
    }

    // 提问和回复写入相同位置。异常退出后可查看未完成的提问，不自动重发。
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

    fn question(ask: &str) -> Turn {
        Turn {
            ask: ask.into(),
            key_name: "工作".into(),
            model: "example".into(),
            ..Turn::default()
        }
    }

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
