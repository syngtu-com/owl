//! Only referenced records participate. No enumeration of the OS store.
use super::{
    decode, decode_ai, manager, manager::CredentialManager, parts, platform::Provider, store, valid,
};
use anyhow::Result;
use owl_core::model::Account;
use rusqlite::OptionalExtension;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Encrypted,
    // A reference without a local row is a candidate, not proof an OS item exists.
    Pending,
    Cleanup,
    Invalid,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Reference {
    Mail(Account, String),
    Ai(Option<String>, String),
}

impl Reference {
    fn index(&self) -> Result<(&'static str, &str)> {
        match self {
            Self::Mail(_, id) => parts(id),
            Self::Ai(Some(_), id) => Ok(("ai", valid(id)?)),
            Self::Ai(None, _) => anyhow::bail!("无效的 API 地址"),
        }
    }

    // No credential value or provider error can cross the settings boundary.
    pub fn migrate(&self) -> Result<()> {
        self.migrate_with(manager()?)
            .map_err(|_| anyhow::anyhow!("凭据迁移未完成"))
    }

    pub(super) fn migrate_with(&self, m: &CredentialManager<impl Provider>) -> Result<()> {
        let (kind, id) = self.index()?;
        m.read_record(kind, id, true, |bytes| {
            let _secret = Zeroizing::new(match self {
                Self::Mail(account, _) => decode(account, bytes)?,
                Self::Ai(Some(url), _) => decode_ai(url, bytes)?,
                Self::Ai(None, _) => anyhow::bail!("无效的 API 地址"),
            });
            Ok(())
        })
    }
}

pub fn inspect(entries: &[Reference]) -> Result<Vec<Status>> {
    inspect_with(manager()?, entries)
}

pub(super) fn inspect_with(
    m: &CredentialManager<impl Provider>,
    entries: &[Reference],
) -> Result<Vec<Status>> {
    let db = store::inspect(&m.path)?;
    let mut query = db
        .as_ref()
        .map(|db| db.prepare("SELECT version, pending FROM secrets WHERE kind=?1 AND id=?2"))
        .transpose()?;
    entries
        .iter()
        .map(|entry| {
            let Ok(index) = entry.index() else {
                return Ok(Status::Invalid);
            };
            let Some(query) = &mut query else {
                return Ok(Status::Pending);
            };
            let row = query
                .query_row(index, |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })
                .optional()?;
            Ok(match row {
                Some((1, 0)) => Status::Encrypted,
                Some((1, 1)) => Status::Cleanup,
                Some(_) => anyhow::bail!("不支持的凭据记录"),
                None => Status::Pending,
            })
        })
        .collect()
}
