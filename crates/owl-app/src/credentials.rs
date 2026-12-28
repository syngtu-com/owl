//! Inventory is scoped to saved settings, independent of enabled/active filters.
//! @author Andersen
use crate::{ai::Config, model::Profiles};
pub use owl_security::inventory::Status;
use owl_security::inventory::{self, Reference};

/// 凭据安全页的来源分类。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 邮箱密码或授权码。
    Password,
    /// 浏览器授权令牌。
    OAuth,
    /// 模型连接密钥。
    ApiKey,
}

/// 不包含敏感明文的凭据索引。
#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    /// 凭据所属的业务类别。
    pub kind: Kind,
    /// 在对应配置列表中的位置。
    pub position: usize,
    /// 本机存储引用。
    reference: Reference,
}

/// 收集所有已绑定的凭据引用。
pub fn items(profiles: &Profiles, keys: &[Config]) -> Vec<Item> {
    let mut items = Vec::new();
    for (position, account) in profiles.accounts.iter().enumerate() {
        if let Some(id) = profiles.vault.get(&account.key()) {
            items.push(Item {
                position,
                kind: if id.starts_with("oauth:") {
                    Kind::OAuth
                } else {
                    Kind::Password
                },
                reference: Reference::Mail(account.clone(), id.clone()),
            });
        }
    }
    for (position, key) in keys.iter().enumerate() {
        if let Some(id) = &key.secret {
            items.push(Item {
                position,
                kind: Kind::ApiKey,
                reference: Reference::Ai(key.chat_url().ok().map(Into::into), id.clone()),
            });
        }
    }
    items
}

/// 只检查本机凭据状态。
pub fn inspect(items: &[Item]) -> anyhow::Result<Vec<Status>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    inventory::inspect(
        &items
            .iter()
            .map(|item| item.reference.clone())
            .collect::<Vec<_>>(),
    )
}

impl Item {
    /// 按选定引用迁移历史凭据。
    pub fn migrate(&self) -> anyhow::Result<()> {
        self.reference.migrate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Account;

    /// 空白配置不初始化或访问系统凭据库。
    #[test]
    fn empty_inventory_requires_no_vault() {
        assert!(inspect(&[]).unwrap().is_empty());
    }

    /// 包含停用配置并跳过未绑定项。
    #[test]
    fn includes_disabled_accounts_and_inactive_keys_but_skips_empty_slots() {
        let a = Account {
            email: "test@example.invalid".into(),
            ..Account::default()
        };
        let b = Account {
            email: "second@example.invalid".into(),
            ..Account::default()
        };
        let mut profiles = Profiles::from_legacy(a.clone());
        profiles.upsert(None, b.clone()).unwrap();
        profiles.toggle(0).unwrap();
        profiles.vault.insert(a.key(), "mail".into());
        profiles.vault.insert(b.key(), "oauth:token".into());
        profiles.vault.insert("orphan".into(), "unused".into());
        let mut config = Config {
            id: String::new(),
            usage_id: None,
            name: String::new(),
            provider: "custom".into(),
            endpoint: "https://example.invalid/v1/".into(),
            model: "test".into(),
            secret: None,
        };
        let no_key = config.clone();
        config.secret = Some("key".into());
        let rows = items(&profiles, &[no_key, config]);
        assert_eq!(
            rows.iter()
                .map(|r| (r.kind, r.position))
                .collect::<Vec<_>>(),
            [(Kind::Password, 0), (Kind::OAuth, 1), (Kind::ApiKey, 1)]
        );
        assert!(
            matches!(&rows[2].reference,Reference::Ai(Some(url),_) if url=="https://example.invalid/v1/chat/completions")
        );
    }
}
