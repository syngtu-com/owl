//! 模块只能通过自己的命名空间读写一份非敏感 JSON 配置。沿用应用的串行写队列。
//! @author Andersen
use super::Store;
use anyhow::{Result, ensure};
use rusqlite::OptionalExtension;
use serde::{Serialize, de::DeserializeOwned};

/// 以模块标识隔离的非敏感偏好。
#[derive(Clone)]
pub struct ModulePreferences {
    /// 当前应用会话的本地存储。
    store: Store,
    /// 加入模块命名空间的偏好键。
    key: String,
}

impl ModulePreferences {
    /// 为账户级偏好生成稳定的本地索引，不把原始地址、主机或凭据引用写入模块配置。
    pub fn scope(key: &str) -> String {
        use sha2::{Digest, Sha256};
        use std::fmt::Write;
        let mut output = String::with_capacity(64);
        for byte in Sha256::digest(key.as_bytes()) {
            let _ = write!(output, "{byte:02x}");
        }
        output
    }
    /// 验证模块标识的长度与字符范围。
    pub fn valid_id(id: &str) -> bool {
        (1..=80).contains(&id.len())
            && id.split('.').all(|segment| {
                segment.starts_with(|c: char| c.is_ascii_lowercase())
                    && segment
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
    }

    /// 仅为有效的模块标识建立存储入口。
    pub fn new(store: &Store, id: &str) -> Result<Self> {
        ensure!(Self::valid_id(id), "模块标识无效");
        Ok(Self {
            store: store.clone(),
            key: format!("module:{id}"),
        })
    }

    /// 恢复该模块的偏好配置。
    pub async fn load<T: DeserializeOwned + Send + 'static>(&self) -> Result<Option<T>> {
        let key = self.key.clone();
        self.store
            .run(move |db| {
                let raw: Option<String> = db
                    .query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
                        r.get(0)
                    })
                    .optional()?;
                Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
            })
            .await?
    }

    /// 仅保存当前模块拥有的配置。
    pub async fn save<T: Serialize + Send + 'static>(&self, value: T) -> Result<()> {
        let key = self.key.clone();
        self.store
            .run(move |db| {
                let json = serde_json::to_string(&value)?;
                ensure!(json.len() <= 65536, "模块配置超过 64 KiB");
                db.execute(
                    "INSERT OR REPLACE INTO preferences VALUES(?,?)",
                    [key, json],
                )?;
                Ok(())
            })
            .await?
    }

    /// 清除当前模块的偏好记录。
    pub async fn clear(&self) -> Result<()> {
        let key = self.key.clone();
        self.store
            .run(move |db| {
                db.execute("DELETE FROM preferences WHERE key=?", [key])?;
                Ok(())
            })
            .await?
    }
}

/// 验证模块间隔离和跨重启恢复。
#[test]
fn preferences_are_scoped_and_survive_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("modules.sqlite");
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let (db, _, _) = Store::open(&path)?;
        for bad in ["", ".", "ai_config", "module:other", "a..b", "../profiles"] {
            assert!(ModulePreferences::new(&db, bad).is_err());
        }
        let first = ModulePreferences::new(&db, "profiles")?;
        first.save(17).await?;
        assert!(first.save("a".repeat(65537)).await.is_err());
        drop(first);
        drop(db);
        let (db, _, _) = Store::open(&path)?;
        let first = ModulePreferences::new(&db, "profiles")?;
        let second = ModulePreferences::new(&db, "demo.tools")?;
        assert_eq!(second.load::<u32>().await?, None);
        second.save(3).await?;
        assert_eq!(first.load::<u32>().await?, Some(17));
        first.clear().await?;
        assert_eq!(first.load::<u32>().await?, None);
        assert_eq!(second.load::<u32>().await?, Some(3));
        Ok(())
    })
}
