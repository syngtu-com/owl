//! 签名和模板不存储收件人、授权凭据、原邮件引用或一般附件。
//! @author Andersen
use super::*;
use owl_core::model::reading::Node;

/// 模板或签名的列表索引。
#[derive(Clone, Debug)]
pub struct Entry {
    /// 条目的唯一标识。
    pub id: i64,
    /// 可选的专属发件账号。
    pub owner: String,
    /// 在编辑器选择列表显示的名称。
    pub name: String,
}
/// 可重复插入的写信内容。
pub struct Content {
    /// 模板可选的预设主题。
    pub subject: String,
    /// 包含格式的正文节点。
    pub nodes: Vec<Node>,
    /// 引用的本机附件。
    pub files: Vec<File>,
}

impl Store {
    /// 枚举当前范围可使用的模板与签名。
    pub fn stationery(&self, account: String) -> oneshot::Receiver<Result<Vec<Entry>>> {
        self.run(move |db| {
            let mut stmt = db.prepare(
                "SELECT id,owner,name FROM stationery WHERE owner='' OR owner=? ORDER BY id DESC",
            )?;
            Ok(stmt
                .query_map([account], |row| {
                    Ok(Entry {
                        id: row.get(0)?,
                        owner: row.get(1)?,
                        name: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
    /// 一次性保存正文和相关资源。
    pub fn save_stationery(
        &self,
        owner: String,
        name: String,
        content: Content,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            anyhow::ensure!(
                !name.trim().is_empty() && name.chars().count() <= 80,
                "名称需为 1 至 80 字"
            );
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO stationery(owner,name,subject,nodes) VALUES(?,?,?,?)",
                params![
                    owner,
                    name,
                    content.subject,
                    serde_json::to_string(&content.nodes)?
                ],
            )
            .context("名称已存在或保存失败，请更换名称")?;
            let id = tx.last_insert_rowid();
            for (i, file) in content.files.into_iter().enumerate() {
                let data = match file.bytes {
                    Some(b) => (*b).clone(),
                    None => {
                        tx.query_row("SELECT content FROM files WHERE id=?", [file.id], |row| {
                            row.get(0)
                        })?
                    }
                };
                anyhow::ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "图片不可用");
                tx.execute(
                    "INSERT INTO stationery_images VALUES(?,?,?,?)",
                    params![id, i as i64, file.name, data],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }
    /// 恢复完整的可编辑内容。
    pub fn load_stationery(&self, id: i64, account: String) -> oneshot::Receiver<Result<Content>> {
        self.run(move |db| {
            let (subject, raw): (String, String) = db.query_row(
                "SELECT subject,nodes FROM stationery WHERE id=? AND (owner='' OR owner=?)",
                params![id, account],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let mut stmt = db
                .prepare("SELECT name,content FROM stationery_images WHERE entry=? ORDER BY pos")?;
            let files = stmt
                .query_map([id], |r| Ok(File::new(&r.get::<_, String>(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Content {
                subject,
                nodes: serde_json::from_str(&raw)?,
                files,
            })
        })
    }
    /// 删除条目及对应的资源关联。
    pub fn remove_stationery(&self, id: i64, account: String) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            anyhow::ensure!(
                db.execute(
                    "DELETE FROM stationery WHERE id=? AND (owner='' OR owner=?)",
                    params![id, account]
                )? == 1,
                "条目不存在"
            );
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::model::reading::{ImageSource, Width};

    /// 构建带图片的写信样例。
    fn sample() -> Content {
        Content {
            subject: "活动主题".into(),
            nodes: vec![Node::Image {
                source: ImageSource::Embedded,
                index: 0,
                width: Some(Width::Px(390)),
                height: None,
                alt: "封面".into(),
            }],
            files: vec![File::new("cover.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        }
    }
    /// 验证旧库升级保留账号签名和全局模板。
    #[test]
    fn upgrades_v10_and_preserves_account_bound_signatures_and_global_templates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mail.sqlite");
        let (db, _, rows) = Store::open(&path)?;
        drop(db);
        Connection::open(&path)?.execute_batch(
            "DROP TABLE stationery; DROP TABLE stationery_images; PRAGMA user_version=10;",
        )?;
        let (store, _, mails) = Store::open(&path)?;
        assert_eq!(mails.len(), rows.len());
        for owner in ["a", "b", ""] {
            store
                .save_stationery(owner.into(), "常用".into(), sample())
                .blocking_recv()??;
        }
        assert!(
            store
                .save_stationery("a".into(), "常用".into(), sample())
                .blocking_recv()?
                .is_err()
        );
        drop(store);
        let (store, _, _) = Store::open(&path)?;
        let entries = store.stationery("a".into()).blocking_recv()??;
        assert_eq!(entries.len(), 2);
        let id = entries.iter().find(|item| item.owner == "a").unwrap().id;
        assert!(
            store
                .load_stationery(id, "b".into())
                .blocking_recv()?
                .is_err()
        );
        assert!(
            store
                .remove_stationery(id, "b".into())
                .blocking_recv()?
                .is_err()
        );
        let template = entries.iter().find(|item| item.owner.is_empty()).unwrap();
        let first = store
            .load_stationery(template.id, "b".into())
            .blocking_recv()??;
        let next = store
            .load_stationery(template.id, "a".into())
            .blocking_recv()??;
        assert_eq!(first.subject, "活动主题");
        assert_ne!(first.files[0].id, next.files[0].id);
        assert!(matches!(
            first.nodes[0],
            Node::Image {
                width: Some(Width::Px(390)),
                ..
            }
        ));
        store.remove_stationery(id, "a".into()).blocking_recv()??;
        assert_eq!(
            Connection::open(&path)?.query_row(
                "SELECT COUNT(*) FROM stationery_images",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            2
        );
        Ok(())
    }
    /// 图片缺失时回滚整项保存。
    #[test]
    fn missing_picture_rolls_back_entire_entry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, _, _) = Store::open(&dir.path().join("test.sqlite"))?;
        let mut data = sample();
        data.files[0].bytes = None;
        assert!(
            store
                .save_stationery("".into(), "模板".into(), data)
                .blocking_recv()?
                .is_err()
        );
        assert!(store.stationery("a".into()).blocking_recv()??.is_empty());
        Ok(())
    }
}
