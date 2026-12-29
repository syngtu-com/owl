//! 按账号和本轮服务器快照核对位置。未覆盖的目录、单纯消失或无法证明的匹配不改动旧信。
//! @author Andersen
use super::*;
use owl_core::{
    link::{Location, Snapshot},
    model::Folder,
    network::Route,
};
use std::collections::HashSet;

impl Store {
    /// 同一事务接收多目录邮件并校验授权。仅返回新信；已有邮件状态变化时另行通知界面。
    pub fn ingest_snapshot(
        &self,
        a: Account,
        incoming: Vec<Mail>,
        binding: Option<(String, Route)>,
        snapshots: Vec<Snapshot>,
    ) -> oneshot::Receiver<Result<(Vec<Mail>, bool)>> {
        self.run(move |db| ingest(db, a, incoming, binding, &snapshots))
    }
}

/// 旧收信入口不提供快照，仍然只插入新信。失败时整批状态和附件一并回滚。
pub(super) fn ingest(
    db: &mut Connection,
    account: Account,
    incoming: Vec<Mail>,
    binding: Option<(String, Route)>,
    snapshots: &[Snapshot],
) -> Result<(Vec<Mail>, bool)> {
    let tx = db.transaction()?;
    let owner = account.key();
    if let Some((id, route)) = binding {
        let p = link::profiles(&tx)?;
        anyhow::ensure!(
            p.enabled().any(|(_, live)| live == &account)
                && p.vault.get(&owner) == Some(&id)
                && p.network.route(&account)? == route,
            "收信授权或网络已变化"
        );
    }
    let mut distinct = HashSet::new();
    let duplicates: HashSet<_> = incoming
        .iter()
        .filter_map(|m| m.wire_digest)
        .filter(|digest| !distinct.insert(*digest))
        .collect();
    let mut changed = false;
    let mut added = Vec::new();
    for mut m in incoming {
        if let Some(digest) = m.wire_digest
            && !snapshots.is_empty()
            && !duplicates.contains(&digest)
            && relocate(&tx, &owner, &m, &digest, snapshots)?
        {
            changed = true;
            continue;
        }
        if write(&tx, &account, std::slice::from_ref(&m), true)? > 0 {
            m.owner = owner.clone();
            m.wire_digest = None;
            for f in &mut m.files {
                f.bytes = None;
            }
            added.push(m);
        }
    }
    for snapshot in snapshots {
        if matches!(
            snapshot.kind,
            Folder::Spam | Folder::Archive | Folder::Trash
        ) {
            changed |= refresh_seen(&tx, &owner, snapshot, snapshots)?;
        }
    }
    tx.commit()?;
    Ok((added, changed))
}

/// 目录名须唯一。拒绝重置后的 UID、观察窗口之外的旧信和重复映射。
fn covered<'a>(location: &Location, snapshots: &'a [Snapshot]) -> Option<&'a Snapshot> {
    let mut matches = snapshots.iter().filter(|s| s.folder == location.folder);
    let s = matches.next()?;
    (matches.next().is_none()
        && s.validity != 0
        && s.validity == location.validity
        && s.first_uid != 0
        && location.uid >= s.first_uid
        && matches!(
            s.kind,
            Folder::Inbox | Folder::Spam | Folder::Archive | Folder::Trash
        )
        && (s.kind == Folder::Inbox) == s.folder.eq_ignore_ascii_case("INBOX"))
    .then_some(s)
}

/// 必须同时有完整原信指纹、相同邮件头、唯一旧信和双侧位置证据。否则保留独立副本。
fn relocate(
    tx: &Connection,
    owner: &str,
    m: &Mail,
    digest: &[u8; 32],
    snapshots: &[Snapshot],
) -> Result<bool> {
    let Some(target) = Location::original(&m.id) else {
        return Ok(false);
    };
    let Some(dst) = covered(&target, snapshots) else {
        return Ok(false);
    };
    if m.message_id.trim().is_empty()
        || dst.kind != m.folder
        || target.download_id() != m.id
        || !dst.uids.contains(&target.uid)
    {
        return Ok(false);
    }
    let mut query =
        tx.prepare_cached("SELECT mail_id FROM sync_sources WHERE account=? AND digest=? LIMIT 2")?;
    let mut rows = query.query(params![owner, digest.as_slice()])?;
    let Some(row) = rows.next()? else {
        return Ok(false);
    };
    let id: String = row.get(0)?;
    if rows.next()?.is_some()
        || tx
            .prepare_cached(
                "SELECT 1 FROM provider_queue WHERE account=?1 AND mail_id=?2
         UNION ALL SELECT 1 FROM provider_locations WHERE account=?1 AND download_id=?3
         UNION ALL SELECT 1 FROM messages WHERE account=?1 AND id=?3",
            )?
            .exists(params![owner, id, m.id])?
    {
        return Ok(false);
    }
    let raw: Option<String> = tx
        .query_row(
            "SELECT location FROM provider_locations WHERE account=? AND mail_id=?",
            params![owner, id],
            |r| r.get(0),
        )
        .optional()?;
    let old = match raw {
        Some(raw) => serde_json::from_str::<Location>(&raw).ok(),
        None => Location::original(&id),
    };
    let Some(old) = old else { return Ok(false) };
    let Some(src) = covered(&old, snapshots) else {
        return Ok(false);
    };
    if old.folder == target.folder || src.uids.contains(&old.uid) {
        return Ok(false);
    }
    let payload: String = tx.query_row(
        "SELECT payload FROM messages WHERE account=? AND id=?",
        params![owner, id],
        |r| r.get(0),
    )?;
    let original: Mail = serde_json::from_str(&payload)?;
    if original.message_id != m.message_id
        || original.from != m.from
        || original.subject != m.subject
        || original.body != m.body
        || matches!(original.folder, Folder::Drafts | Folder::Sent)
    {
        return Ok(false);
    }
    // 手动移动、模型隔离和本机删除优先。未解除的垃圾邮件不能借归档取消保护。
    let follow = original.folder == src.kind
        && (!original.is_junk()
            || (original.server_spam && !original.ai_spam && dst.kind != Folder::Archive));
    let read_only = dst.kind != Folder::Inbox || (!follow && original.server_read_only);
    let revision: i64 = tx.query_row(
        "UPDATE sync_sources SET read_only=?,revision=revision+1 WHERE account=? AND mail_id=? RETURNING revision",
        params![read_only, owner, id],
        |row|row.get(0),
    )?;
    // 待领取的任务只绑定本地双键。跨夹时取消旧批次，返回收件箱后不能继续处理。
    tx.execute(
        "DELETE FROM skill_queue WHERE account=? AND mail_id=?",
        params![owner, id],
    )?;
    // 只修改受影响的字段，保留旧版和扩展字段的顺序，避免改变原信排版校验的 JSON。
    if follow {
        let previous = (dst.kind == Folder::Trash).then_some(src.kind);
        let junk = dst.kind == Folder::Spam || (dst.kind == Folder::Trash && original.is_junk());
        let checked = junk || (!original.server_spam && original.spam_checked);
        tx.execute(
            "UPDATE messages SET payload=json_set(payload,'$.folder',json(?),'$.previous',json(?),
               '$.server_spam',json(?),'$.ai_spam',json('false'),'$.spam_checked',json(?),
               '$.server_read_only',json(?),'$.server_revision',?) WHERE account=? AND id=?",
            params![
                serde_json::to_string(&dst.kind)?,
                serde_json::to_string(&previous)?,
                junk.to_string(),
                checked.to_string(),
                read_only.to_string(),
                revision,
                owner,
                id
            ],
        )?;
    } else {
        tx.execute(
            "UPDATE messages SET payload=json_set(payload,'$.server_read_only',json(?),'$.server_revision',?) WHERE account=? AND id=?",
            params![read_only.to_string(),revision,owner,id],
        )?;
    }
    tx.execute("INSERT OR REPLACE INTO provider_locations(account,mail_id,download_id,location) VALUES(?,?,?,?)",
        params![owner,id,m.id,serde_json::to_string(&target)?])?;
    Ok(true)
}

/// 仅采纳附加只读目录明确返回的已读标记。空 FLAGS、手动修改或联动在途时保留本机状态。
fn refresh_seen(
    tx: &Connection,
    owner: &str,
    snapshot: &Snapshot,
    snapshots: &[Snapshot],
) -> Result<bool> {
    let mut changed = false;
    let mut query = tx.prepare_cached(
        "SELECT mail_id FROM sync_sources WHERE account=?1 AND read_only=1 AND unread=1
         AND mail_id IN (SELECT mail_id FROM provider_locations WHERE account=?1 AND download_id=?2
            UNION ALL SELECT ?2 WHERE NOT EXISTS (SELECT 1 FROM provider_locations WHERE account=?1 AND mail_id=?2))
         AND NOT EXISTS(SELECT 1 FROM provider_queue q WHERE q.account=?1 AND q.mail_id=sync_sources.mail_id) LIMIT 2"
    )?;
    for &uid in snapshot.seen.intersection(&snapshot.uids) {
        let loc = Location {
            folder: snapshot.folder.clone(),
            uid,
            validity: snapshot.validity,
            before_trash: None,
        };
        if covered(&loc, snapshots).is_none() {
            continue;
        }
        let mut rows = query.query(params![owner, loc.download_id()])?;
        let Some(r) = rows.next()? else { continue };
        let id: String = r.get(0)?;
        if rows.next()?.is_some() {
            continue;
        }
        tx.execute(
            "UPDATE sync_sources SET unread=0 WHERE account=? AND mail_id=?",
            params![owner, id],
        )?;
        changed |= tx.execute("UPDATE messages SET payload=json_set(payload,'$.unread',json('false')) WHERE account=? AND id=?",params![owner,id])?>0;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
