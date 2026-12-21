//! 系统凭据库。每次更新使用新条目，配置提交失败时可撤销，绝不回退到明文文件。
use crate::model::Account;
use anyhow::{Result, anyhow, ensure};
use keyring::Entry;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Secret {
    account: Account,
    password: String,
}

fn entry(id: &str) -> Result<Entry> {
    ensure!(
        cfg!(any(target_os = "macos", target_os = "windows")),
        "当前系统不支持保存授权码"
    );
    ensure!(uuid::Uuid::parse_str(id).is_ok(), "无效凭据标识");
    Entry::new("com.owl.desktop.mail", id).map_err(|_| anyhow!("系统凭据库不可用"))
}
pub fn save(account: &Account, password: String) -> Result<String> {
    ensure!(!account.demo() && !password.is_empty(), "授权码不能为空");
    let id = uuid::Uuid::new_v4().to_string();
    let value = serde_json::to_string(&Secret {
        account: account.clone(),
        password,
    })?;
    entry(&id)?
        .set_password(&value)
        .map_err(|_| anyhow!("无法保存授权码，请检查系统凭据库权限"))?;
    Ok(id)
}
fn decode(account: &Account, value: &str) -> Result<String> {
    let stored: Secret =
        serde_json::from_str(value).map_err(|_| anyhow!("授权码格式无效，请重新填写"))?;
    ensure!(
        &stored.account == account,
        "邮箱或服务器已变更，请重新填写授权码"
    );
    Ok(stored.password)
}
pub fn load(a: &Account, id: &str) -> Result<String> {
    let value = entry(id)?
        .get_password()
        .map_err(|_| anyhow!("无法读取授权码，请检查系统权限或重新填写"))?;
    decode(a, &value)
}
pub fn remove(id: &str) -> Result<()> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(anyhow!("系统凭据库未能清除旧授权码")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_reuse_after_server_change() {
        let mut a = Account {
            email: "one@example.com".into(),
            imap: "imap.example.com".into(),
            smtp: "smtp.example.com".into(),
        };
        let value = serde_json::to_string(&Secret {
            account: a.clone(),
            password: "mock".into(),
        })
        .unwrap();
        assert_eq!(decode(&a, &value).unwrap(), "mock");
        a.smtp = "other.example.com".into();
        assert!(decode(&a, &value).is_err());
    }
    #[test]
    #[ignore = "使用独立随机条目验证本机系统凭据库"]
    fn platform_roundtrip() -> Result<()> {
        let a = Account {
            email: "test@example.invalid".into(),
            imap: "imap.example.invalid".into(),
            smtp: "smtp.example.invalid".into(),
        };
        let fake = uuid::Uuid::new_v4().to_string();
        let id = save(&a, fake.clone())?;
        let loaded = load(&a, &id);
        remove(&id)?;
        ensure!(loaded? == fake, "凭据回读不一致");
        ensure!(load(&a, &id).is_err(), "凭据未清除");
        Ok(())
    }
}
