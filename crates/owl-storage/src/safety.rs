//! 检测结果、复核记录随邮件缓存清理。名单独立存储，不包含邮件内容。
use super::*;
use owl_core::safety::{Findings, RiskReview, SenderRules};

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
        action: RiskReview,
    ) -> oneshot::Receiver<Result<Findings>> {
        let (owner, id, expected) = (mail.owner.clone(), mail.id.clone(), mail.security.clone());
        self.run(move |db| {
            let tx = db.transaction()?;
            let mut result = current(&tx, &owner, &id, false)?
                .flatten()
                .context("原邮件已移除")?;
            anyhow::ensure!(
                Some(&result) == expected.as_ref(),
                "风险状态已变化，请重新核对"
            );
            result.review(action)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::safety::{Risk, Stage};

    #[test]
    fn acknowledgement_is_local_to_one_mail_and_survives_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, _, _) = Store::open(&path)?;
        let a = Account {
            email: "a@example.com".into(),
            ..Default::default()
        };
        let b = Account {
            email: "b@example.com".into(),
            ..Default::default()
        };
        let mut finding = Findings::default();
        finding.risks.insert(Risk::Download);
        finding.record(Stage::Local);
        let mail = Mail {
            id: "same-id".into(),
            from: "sender@example.com".into(),
            unread: true,
            starred: true,
            time: 42,
            body: "https://example.com/test.exe".into(),
            security: Some(finding.clone()),
            ..Default::default()
        };
        let mut other = mail.clone();
        other.id = "different-id".into();
        let first = db
            .ingest(a.clone(), vec![mail.clone(), other.clone()])
            .blocking_recv()??
            .remove(0);
        db.ingest(b.clone(), vec![mail]).blocking_recv()??;
        assert!(first.needs_security_review());
        db.review_security(&first, RiskReview::Acknowledge)
            .blocking_recv()??;
        // 旧页面迟到的恢复请求和邮件字段回写都不能覆盖已知晓状态。
        assert!(
            db.review_security(&first, RiskReview::Release)
                .blocking_recv()?
                .is_err()
        );
        db.put(&a, &first).blocking_recv()??;
        drop(db);

        let (db, _, _) = Store::open(&path)?;
        let read = |account: &Account, id: &str| -> Result<Mail> {
            db.inbox_mail(false, account.key(), id.into())
                .blocking_recv()??
                .context("未找到邮件")
        };
        let mut acknowledged = read(&a, &first.id)?;
        assert!(acknowledged.restricted() && !acknowledged.needs_security_review());
        assert!(acknowledged.unread && acknowledged.starred && !acknowledged.can_scan());
        assert_eq!(acknowledged.display_body(), "〔已屏蔽外链〕");
        assert_eq!(
            acknowledged.security.as_ref().unwrap().history,
            finding.history
        );
        assert_eq!(db.sender_rules().blocking_recv()??, SenderRules::default());
        assert!(
            db.report_rows(a.key(), 0, 100, false, vec![], None)
                .blocking_recv()??
                .is_empty()
        );
        assert!(read(&a, &other.id)?.needs_security_review());
        assert!(read(&b, &first.id)?.needs_security_review());
        acknowledged.security = Some(
            db.review_security(&acknowledged, RiskReview::Reopen)
                .blocking_recv()??,
        );
        assert!(acknowledged.needs_security_review() && acknowledged.restricted());
        assert!(read(&a, &first.id)?.needs_security_review());
        Ok(())
    }

    #[test]
    fn legacy_risks_need_review_and_reinstatement_prompts_again() -> Result<()> {
        let mut f: Findings =
            serde_json::from_str(r#"{"risks":["attachment"],"remote_images":false}"#)?;
        assert!(f.needs_review());
        f.review(RiskReview::Acknowledge)?;
        assert!(f.review(RiskReview::Acknowledge).is_err());
        f.review(RiskReview::Release)?;
        assert!(!f.blocked() && !f.needs_review() && f.acknowledged_at.is_none());
        assert!(f.review(RiskReview::Acknowledge).is_err());
        f.review(RiskReview::Reinstate)?;
        assert!(f.needs_review());
        f.review(RiskReview::Acknowledge)?;
        f.record(Stage::Model);
        assert!(f.needs_review());
        assert!(Findings::default().review(RiskReview::Acknowledge).is_err());
        Ok(())
    }
}
