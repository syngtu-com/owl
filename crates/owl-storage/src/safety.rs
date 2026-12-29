//! 检测结果、复核记录随邮件缓存清理。名单独立存储，不包含邮件内容。
//! @author Andersen
use super::*;
use owl_core::safety::{Findings, RiskReview, SenderRules};

impl Store {
    /// 读取本机发件人规则。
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

    /// 保存单封邮件的安全检查状态。
    pub fn record_security(
        &self,
        mail: &Mail,
        result: &Findings,
        run: &str,
    ) -> oneshot::Receiver<Result<bool>> {
        let revision = mail.server_revision;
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
            let Some(old) = current(&tx, &owner, &id, true, revision)? else {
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

    /// 提交指定邮件的人工复核操作。
    pub fn review_security(
        &self,
        mail: &Mail,
        action: RiskReview,
    ) -> oneshot::Receiver<Result<Findings>> {
        let (owner, id, expected) = (mail.owner.clone(), mail.id.clone(), mail.security.clone());
        self.run(move |db| {
            let tx = db.transaction()?;
            let result = apply_review(&tx, &owner, &id, expected.as_ref(), action)?;
            tx.commit()?;
            Ok(result)
        })
    }

    /// 只批量切换提醒。保留单封误报恢复的确认流程。任一旧状态失效时整批回滚。
    pub fn review_security_batch(
        &self,
        mails: &[&Mail],
        action: RiskReview,
    ) -> oneshot::Receiver<Result<ReviewResults>> {
        let targets: Vec<_> = mails
            .iter()
            .map(|m| (m.owner.clone(), m.id.clone(), m.security.clone()))
            .collect();
        self.run(move |db| {
            anyhow::ensure!(
                !targets.is_empty()
                    && matches!(action, RiskReview::Acknowledge | RiskReview::Reopen),
                "请选择需要调整提醒的邮件"
            );
            let tx = db.transaction()?;
            let mut results = ReviewResults::with_capacity(targets.len());
            for (owner, id, expected) in targets {
                let result = apply_review(&tx, &owner, &id, expected.as_ref(), action)?;
                results.insert((owner, id), result);
            }
            tx.commit()?;
            Ok(results)
        })
    }
}

/// 批量复核后可用于更新界面的结果集。
type ReviewResults = std::collections::HashMap<(String, String), Findings>;

/// 在当前事务内应用复核决定。
fn apply_review(
    tx: &rusqlite::Transaction<'_>,
    owner: &str,
    id: &str,
    expected: Option<&Findings>,
    action: RiskReview,
) -> Result<Findings> {
    let mut result = current(tx, owner, id, false, None)?
        .flatten()
        .context("原邮件已移除")?;
    anyhow::ensure!(Some(&result) == expected, "风险状态已变化，请重新核对");
    result.review(action)?;
    persist(tx, owner, id, &result)?;
    Ok(result)
}

/// 重新读取目标邮件的最新安全状态。收件检测还要求邮件未离开过本轮收件箱。
fn current(
    db: &Connection,
    owner: &str,
    id: &str,
    inbox: bool,
    revision: Option<i64>,
) -> Result<Option<Option<Findings>>> {
    let raw:Option<Option<String>> = db.query_row("SELECT json_extract(payload,'$.security') FROM messages WHERE account=?1 AND id=?2 AND (?3=0 OR (json_extract(payload,'$.folder')='Inbox' AND json_extract(payload,'$.server_revision') IS ?4))", params![owner,id,inbox,revision], |r|r.get(0)).optional()?;
    Ok(raw
        .map(|s| s.map(|s| serde_json::from_str(&s)).transpose())
        .transpose()?)
}
/// 将复核后的状态写回原有记录。
fn persist(db: &Connection, owner: &str, id: &str, f: &Findings) -> Result<()> {
    db.execute("UPDATE messages SET payload=json_set(payload,'$.security',json(?3)) WHERE account=?1 AND id=?2",params![owner,id,serde_json::to_string(f)?])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::safety::{Risk, Stage};

    /// 仅确认当前邮件且重启后仍保持已阅。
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

    /// 跨邮箱和分页的批量复核必须原子提交。
    #[test]
    fn batch_review_is_atomic_across_accounts_and_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, _, _) = Store::open(&path)?;
        let mut all = Vec::new();
        for name in ["one@example.com", "two@example.com"] {
            let account = Account {
                email: name.into(),
                ..Default::default()
            };
            let items = (0..17)
                .map(|idx| Mail {
                    id: format!("imap-2-{idx}"),
                    security: Some(Findings {
                        risks: [Risk::Payment].into(),
                        ..Default::default()
                    }),
                    unread: true,
                    ..Default::default()
                })
                .collect();
            all.extend(db.ingest(account, items).blocking_recv()??);
        }
        let batch = all.iter().take(33).collect::<Vec<_>>();
        for op in [RiskReview::Release, RiskReview::Reinstate] {
            assert!(
                db.review_security_batch(&batch, op)
                    .blocking_recv()?
                    .is_err()
            );
        }
        assert!(
            db.review_security_batch(&[], RiskReview::Reopen)
                .blocking_recv()?
                .is_err()
        );
        let changed = db
            .review_security_batch(&batch, RiskReview::Acknowledge)
            .blocking_recv()??;
        assert_eq!(changed.len(), 33);
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        let read = |m: &Mail| -> Result<Mail> {
            db.inbox_mail(false, m.owner.clone(), m.id.clone())
                .blocking_recv()??
                .context("邮件已移除")
        };
        let cached = all.iter().map(read).collect::<Result<Vec<_>>>()?;
        assert!(cached.iter().all(|m| m.unread && m.restricted()));
        assert_eq!(
            cached.iter().filter(|m| m.needs_security_review()).count(),
            1
        );
        assert!(cached[33].needs_security_review());
        // 最后一封已被另一操作处理，前面的更新也必须撤销。
        db.review_security(&cached[32], RiskReview::Reopen)
            .blocking_recv()??;
        assert!(
            db.review_security_batch(&cached[..33].iter().collect::<Vec<_>>(), RiskReview::Reopen)
                .blocking_recv()?
                .is_err()
        );
        assert!(!read(&cached[0])?.needs_security_review());
        let changed = db
            .review_security_batch(&cached[..32].iter().collect::<Vec<_>>(), RiskReview::Reopen)
            .blocking_recv()??;
        assert_eq!(changed.len(), 32);
        assert!(changed.values().all(Findings::needs_review));
        Ok(())
    }

    /// 旧风险需要复核且恢复限制后重新提醒。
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
