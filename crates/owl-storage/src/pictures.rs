//! 按邮箱、原信身份、清洗文档与当前规则绑定。存储线程永远不接触远程地址。
use super::*;
use owl_core::{
    model::{Folder, reading::WebDocument},
    safety::content::{Decision, Item, Kind, decide},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use storage::Policy;

pub type Pixels = Vec<(usize, Vec<u8>)>;
pub type Asset = Option<[u8; 32]>;
#[derive(Clone)]
pub struct Document {
    owner: String,
    id: String,
    mid: String,
    web: Arc<WebDocument>,
}
impl Document {
    pub fn new(m: &Mail) -> Option<Self> {
        if m.restricted()
            || matches!(m.folder, Folder::Drafts | Folder::Spam)
            || m.message_id.is_empty()
        {
            return None;
        }
        Some(Self {
            owner: m.owner.clone(),
            id: m.id.clone(),
            mid: m.message_id.clone(),
            web: m.web.clone()?,
        })
    }
    fn verify(
        &self,
        db: &Connection,
    ) -> Result<(Mail, Vec<owl_core::safety::content::Rule>, Vec<u8>)> {
        let payload: String = db.query_row(
            "SELECT payload FROM messages WHERE account=? AND id=?",
            params![self.owner, self.id],
            |r| r.get(0),
        )?;
        let mut m: Mail = serde_json::from_str(&payload)?;
        m.owner = self.owner.clone();
        anyhow::ensure!(
            Self::new(&m).is_some()
                && m.message_id == self.mid
                && m.web.as_ref() == Some(&self.web),
            "邮件已变更"
        );
        let mut stmt = db.prepare("SELECT payload FROM content_rules ORDER BY id DESC")?;
        let mut rules = vec![];
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let rule: owl_core::safety::content::Rule = serde_json::from_str(&row?)?;
            anyhow::ensure!(rule.valid(), "内容规则无效");
            rules.push(rule);
        }
        let hash = Sha256::digest(serde_json::to_vec(&(&self.mid, &m.from, &self.web))?).to_vec();
        Ok((m, rules, hash))
    }
}

// 按相同发件人及完全相同的授权范围共享无查询参数的静态资源。
fn scope(
    m: &Mail,
    rules: &[owl_core::safety::content::Rule],
    item: &Item,
    key: Asset,
) -> Result<Option<Vec<u8>>> {
    let Some(key) = key else { return Ok(None) };
    let matched = rules
        .iter()
        .filter(|r| r.matches(m, item))
        .collect::<Vec<_>>();
    Ok(Some(
        Sha256::digest(serde_json::to_vec(&(&m.from, matched, key))?).to_vec(),
    ))
}

pub(crate) fn trim(db: &Connection, p: Policy) -> Result<()> {
    if p.image_mib == 0 {
        db.execute("DELETE FROM image_slots", [])?;
        return Ok(());
    }
    db.execute(
        "DELETE FROM image_slots WHERE created<=unixepoch()-? OR created>unixepoch()",
        [i64::from(p.image_days) * 86400],
    )?;
    let max = i64::from(p.image_mib) * 1024 * 1024;
    let size: i64 = db.query_row(
        "SELECT coalesce(sum(length(data)),0) FROM image_blobs",
        [],
        |r| r.get(0),
    )?;
    if size > max {
        db.execute(
            "DELETE FROM image_slots WHERE (account,digest) IN (
          SELECT account,digest FROM (SELECT b.account,b.digest,
          sum(length(b.data)) OVER (ORDER BY max(s.created) DESC,b.rowid DESC) AS used
          FROM image_blobs b JOIN image_slots s ON b.account=s.account AND b.digest=s.digest
          GROUP BY b.account,b.digest) WHERE used>?)",
            [max],
        )?;
    }
    Ok(())
}
fn allowed(m: &Mail, rules: &[owl_core::safety::content::Rule], item: &Item) -> bool {
    item.kind == Kind::Image
        && !item.host.is_empty()
        && (1..=12).contains(&item.count)
        && decide(rules, m, item, false) == Decision::Allow
}

impl Store {
    pub fn clear_pictures(&self, owner: String) -> oneshot::Receiver<Result<String>> {
        self.run(move |db| {
            db.execute("DELETE FROM image_slots WHERE account=?", [owner])?;
            Ok("已清除该邮箱的图片缓存，空闲页可通过整理回收".into())
        })
    }
    pub fn cached_pictures(
        &self,
        doc: Document,
        items: Vec<(Item, Vec<Asset>)>,
    ) -> oneshot::Receiver<Result<Vec<(Item, Pixels)>>> {
        self.run(move|db|{
            let policy=Policy::load(db)?;
            let mut out=Vec::new();
            if policy.image_mib==0{return Ok(out)}
            let (mail,rules,hash)=doc.verify(db)?;
            let mut remaining = 32 * 1024 * 1024usize;
            for (mut item,keys) in items {
                if !allowed(&mail,&rules,&item){continue}
                let mut pics=Vec::new();
                let mut expected=item.count;
                for pos in 0..12 {
                    let asset=scope(&mail,&rules,&item,keys.get(pos).copied().flatten())?;
                    let hit=db.query_row("SELECT s.total,b.data,b.digest FROM image_slots s JOIN image_blobs b ON b.account=s.account AND b.digest=s.digest
                        WHERE s.account=?1 AND s.host=?2 AND s.created>unixepoch()-?3 AND s.created<=unixepoch()
                        AND ((s.mail=?4 AND s.document=?5 AND s.slot=?6) OR (?7 IS NOT NULL AND s.asset=?7))
                        AND length(b.data) BETWEEN 24 AND ?8 ORDER BY (s.mail=?4 AND s.slot=?6) DESC,s.created DESC LIMIT 1",
                        params![doc.owner,item.host,i64::from(policy.image_days)*86400,doc.id,hash,pos as i64,asset,remaining.min(4*1024*1024) as i64],
                        |r| Ok((r.get::<_,u32>(0)? as usize,r.get::<_,Vec<u8>>(1)?,r.get::<_,Vec<u8>>(2)?))).optional()?;
                    let Some((n,data,digest))=hit else{break};
                    if pos==0 && keys.is_empty(){expected=n;}
                    if !(1..=12).contains(&expected)||Sha256::digest(&data).as_slice()!=digest||!data.starts_with(b"\x89PNG\r\n\x1a\n"){break;}
                    remaining-=data.len();
                    pics.push((pos,data));
                    if pics.len()==expected {break;}
                }
                if pics.len()==expected {item.count=expected;out.push((item,pics));}
            }
            Ok(out)
        })
    }
    pub fn put_pictures(
        &self,
        doc: Document,
        item: Item,
        keys: Vec<Asset>,
        pics: Pixels,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let policy = Policy::load(&tx)?;
            if policy.image_mib == 0 {
                return Ok(());
            }
            let (mail, rules, hash) = doc.verify(&tx)?;
            anyhow::ensure!(
                allowed(&mail, &rules, &item) && pics.len() == item.count,
                "图片未获持续授权或不完整"
            );
            tx.execute(
                "DELETE FROM image_slots WHERE account=? AND mail=? AND host=?",
                params![doc.owner, doc.id, item.host],
            )?;
            for (pos, (index, data)) in pics.into_iter().enumerate() {
                anyhow::ensure!(
                    pos == index
                        && (24..=4 * 1024 * 1024).contains(&data.len())
                        && data.starts_with(b"\x89PNG\r\n\x1a\n"),
                    "缓存格式异常"
                );
                let digest = Sha256::digest(&data).to_vec();
                let asset = scope(&mail, &rules, &item, keys.get(index).copied().flatten())?;
                tx.execute(
                    "INSERT OR IGNORE INTO image_blobs VALUES(?,?,?)",
                    params![doc.owner, digest, data],
                )?;
                tx.execute(
                    "INSERT INTO image_slots VALUES(?,?,?,?,?,?,?,?,unixepoch())",
                    params![
                        doc.owner,
                        doc.id,
                        hash,
                        item.host,
                        index as i64,
                        item.count as i64,
                        asset,
                        digest
                    ],
                )?;
            }
            trim(&tx, policy)?;
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::safety::content::Rule;

    fn mail(email: &str) -> (Account, Mail) {
        let a = Account {
            email: email.into(),
            ..Default::default()
        };
        let m = Mail {
            owner: a.key(),
            id: "same".into(),
            message_id: "mid".into(),
            from: "news@example.org".into(),
            web: Some(Arc::new(WebDocument::default())),
            ..Default::default()
        };
        (a, m)
    }
    fn pixels() -> Pixels {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.resize(64, 1);
        vec![(0, b)]
    }
    #[test]
    fn upgrades_and_rechecks_rule_identity_and_expiry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (a, m) = mail("a@example.com");
        {
            let (db, _, _) = Store::open(&path)?;
            db.put(&a, &m).blocking_recv()??;
        }
        Connection::open(&path)?.execute_batch("DROP TRIGGER remove_image_slots; DROP TABLE image_slots; DROP TABLE image_blobs; PRAGMA user_version=11")?;
        let (db, _, _) = Store::open(&path)?;
        let item = Item::new(Kind::Image, "cdn.example.org");
        let doc = Document::new(&m).unwrap();
        let rule = Rule::sender(&m, &item).unwrap();
        let save = || {
            db.put_pictures(doc.clone(), item.clone(), vec![Some([1; 32])], pixels())
                .blocking_recv()?
        };
        let read = |mail: &Mail, keys| {
            db.cached_pictures(Document::new(mail).unwrap(), vec![(item.clone(), keys)])
                .blocking_recv()?
        };
        assert!(save().is_err());
        db.set_content_rule(None, Some(rule.clone()))
            .blocking_recv()??;
        save()?;
        assert_eq!(read(&m, vec![])?[0].1, pixels());
        let mut other = m.clone();
        other.message_id = "new".into();
        assert!(read(&other, vec![]).is_err());
        other.id = "next".into();
        db.put(&a, &other).blocking_recv()??;
        assert!(read(&other, vec![])?.is_empty());
        assert_eq!(read(&other, vec![Some([1; 32])])?.len(), 1);
        other.folder = Folder::Spam;
        assert!(Document::new(&other).is_none());
        db.run(|db| {
            db.execute("UPDATE image_slots SET created=1", [])?;
            Ok(())
        })
        .blocking_recv()??;
        assert!(read(&m, vec![])?.is_empty());
        save()?;
        db.set_content_rule(Some(rule), None).blocking_recv()??;
        assert!(read(&m, vec![])?.is_empty());
        assert_eq!(
            db.run(
                |db| Ok(db.query_row("SELECT count(*) FROM image_blobs", [], |r| r
                    .get::<_, i64>(0))?)
            )
            .blocking_recv()??,
            0
        );
        Ok(())
    }
    #[test]
    fn deduplicates_within_each_account_and_clears_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (db, _, _) = Store::open_managed(dir.path())?;
        let item = Item::new(Kind::Image, "cdn.example.org");
        for email in ["a@example.com", "b@example.com"] {
            let (a, mut m) = mail(email);
            db.set_content_rule(None, Rule::sender(&m, &item))
                .blocking_recv()??;
            for id in ["one", "two"] {
                m.id = id.into();
                db.put(&a, &m).blocking_recv()??;
                db.put_pictures(Document::new(&m).unwrap(), item.clone(), vec![], pixels())
                    .blocking_recv()??;
            }
        }
        let count = || {
            db.run(|db| {
                Ok(db.query_row("SELECT count(*) FROM image_blobs", [], |r| {
                    r.get::<_, i64>(0)
                })?)
            })
            .blocking_recv()
        };
        assert_eq!(count()??, 2);
        db.clear_pictures(mail("a@example.com").1.owner)
            .blocking_recv()??;
        assert_eq!(count()??, 1);
        db.set_maintenance(Policy {
            image_mib: 0,
            ..Policy::default()
        })
        .blocking_recv()??;
        assert_eq!(count()??, 0);
        Ok(())
    }
}
