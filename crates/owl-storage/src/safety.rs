//! 检测结果、复核记录随邮件缓存清理。名单独立存储，不包含邮件内容。
use super::*;
use owl_core::safety::{Findings, SenderRules, Stage};

impl Store {
    pub fn sender_rules(&self) -> oneshot::Receiver<Result<SenderRules>> {
        self.run(|db| {
            let value: Option<String> = db
                .query_row(
                    "SELECT value FROM preferences WHERE key='security_senders'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value
                .map(|s| serde_json::from_str(&s))
                .transpose()?
                .unwrap_or_default())
        })
    }

    pub fn record_security(
        &self,
        mail: &Mail,
        result: &Findings,
        run: &str,
    ) -> oneshot::Receiver<Result<bool>> {
        let (owner, id, run, previous, result) = (
            mail.owner.clone(),
            mail.id.clone(),
            run.to_owned(),
            mail.security.clone(),
            result.clone(),
        );
        self.run(move |db| {
            let tx = db.transaction()?;
            // 只在原状态仍然匹配时提交，避免覆盖已恢复的误报或并发检测。
            let Some(old) = current(&tx, &owner, &id, true)? else {
                return Ok(false);
            };
            if old != previous || old.as_ref().is_some_and(Findings::blocked) {
                return Ok(false);
            }
            persist(&tx, &owner, &id, &result)?;
            let stage = result
                .history
                .last()
                .map_or("本机检测", |e| e.stage.label());
            let note = if result.blocked() {
                format!("{} · 跳过后续收件规则", result.reason())
            } else if result.remote_images {
                "未加载远程图片".into()
            } else if result.trusted {
                "白名单 · 跳过垃圾分类".into()
            } else {
                "未命中风险规则".into()
            };
            tracking::mark(
                &tx,
                &run,
                "done",
                &format!("邮件安全检测 · {stage} · {note}"),
            )?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn review_security(
        &self,
        mail: &Mail,
        release: bool,
    ) -> oneshot::Receiver<Result<Findings>> {
        let (owner, id, expected) = (mail.owner.clone(), mail.id.clone(), mail.security.clone());
        self.run(move |db| {
            let tx = db.transaction()?;
            let mut result = current(&tx, &owner, &id, false)?
                .flatten()
                .context("原邮件已移除")?;
            anyhow::ensure!(
                Some(&result) == expected.as_ref()
                    && !result.risks.is_empty()
                    && result.released != release,
                "风险状态已变化，请重新核对"
            );
            result.released = release;
            result.record(if release {
                Stage::Release
            } else {
                Stage::Reinstate
            });
            persist(&tx, &owner, &id, &result)?;
            tx.commit()?;
            Ok(result)
        })
    }
}
fn current(
    db: &Connection,
    owner: &str,
    id: &str,
    inbox: bool,
) -> Result<Option<Option<Findings>>> {
    let raw:Option<Option<String>> = db.query_row("SELECT json_extract(payload,'$.security') FROM messages WHERE account=?1 AND id=?2 AND (?3=0 OR json_extract(payload,'$.folder')='Inbox')", params![owner,id,inbox], |r|r.get(0)).optional()?;
    Ok(raw
        .map(|s| s.map(|s| serde_json::from_str(&s)).transpose())
        .transpose()?)
}
fn persist(db: &Connection, owner: &str, id: &str, f: &Findings) -> Result<()> {
    db.execute("UPDATE messages SET payload=json_set(payload,'$.security',json(?3)) WHERE account=?1 AND id=?2",params![owner,id,serde_json::to_string(f)?])?;
    Ok(())
}
