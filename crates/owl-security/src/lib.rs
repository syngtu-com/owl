//! 系统凭据库。每次更新使用新条目，配置提交失败时可撤销，绝不回退到明文文件。
use anyhow::{Result, anyhow, ensure};
use keyring::Entry;
use owl_core::model::Account;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

// 一个进程只允许一个凭据域。直接使用本库的旧调用者沿用 Owl 原有服务名。
static NAMESPACE: OnceLock<&'static str> = OnceLock::new();

pub fn initialize(identifier: &'static str) -> Result<()> {
    ensure!(
        !identifier.is_empty() && *NAMESPACE.get_or_init(|| identifier) == identifier,
        "凭据域冲突"
    );
    Ok(())
}

fn service(kind: &str) -> String {
    format!("{}.{kind}", NAMESPACE.get_or_init(|| "com.owl.desktop"))
}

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
    let (kind, id) = match id.strip_prefix("oauth:") {
        Some(uuid) => ("oauth", uuid),
        None => ("mail", id),
    };
    ensure!(uuid::Uuid::parse_str(id).is_ok(), "无效凭据标识");
    Entry::new(&service(kind), id).map_err(|_| anyhow!("系统凭据库不可用"))
}
pub fn save(account: &Account, password: String) -> Result<String> {
    ensure!(
        !account.email.is_empty() && !password.is_empty(),
        "授权码不能为空"
    );
    let id = uuid::Uuid::new_v4().to_string();
    write(account, &id, password)?;
    Ok(id)
}
pub fn write_oauth(account: &Account, id: &str, grant: String) -> Result<()> {
    ensure!(
        id.starts_with("oauth:") && !account.email.is_empty() && !grant.is_empty(),
        "OAuth 凭据无效"
    );
    write(account, id, grant)
}
fn write(account: &Account, id: &str, password: String) -> Result<()> {
    let value = serde_json::to_string(&Secret {
        account: account.clone(),
        password,
    })?;
    // Windows 的密码接口把文本转为 UTF-16。OAuth 是新命名空间，按 UTF-8 字节保存，
    // 给较长的刷新令牌留出空间，同时兼容原有密码记录。
    #[cfg(windows)]
    if id.starts_with("oauth:") {
        return entry(id)?
            .set_secret(value.as_bytes())
            .map_err(|e| match e {
                keyring::Error::TooLong(..) => anyhow!("令牌超出 Windows 凭据容量，未保存登录信息"),
                _ => anyhow!("无法保存 OAuth 凭据，请检查系统权限"),
            });
    }
    entry(id)?
        .set_password(&value)
        .map_err(|_| anyhow!("无法保存授权码，请检查系统凭据库权限"))?;
    Ok(())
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
    #[cfg(windows)]
    if id.starts_with("oauth:") {
        let bytes = entry(id)?
            .get_secret()
            .map_err(|_| anyhow!("无法读取 OAuth 凭据，请重新登录"))?;
        return decode(
            a,
            std::str::from_utf8(&bytes).map_err(|_| anyhow!("授权记录不可用，请重新登录"))?,
        );
    }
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

// AI 密钥使用独立命名空间，并绑定请求地址，不能随服务地址变更而转发。
fn ai_entry(id: &str) -> Result<Entry> {
    ensure!(
        cfg!(any(target_os = "macos", target_os = "windows")) && uuid::Uuid::parse_str(id).is_ok(),
        "无法使用 AI 凭据库"
    );
    Entry::new(&service("ai"), id).map_err(|_| anyhow!("系统凭据库不可用"))
}
pub fn ai_save(url: String, key: String) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let value = serde_json::to_string(&(url, key))?;
    ai_entry(&id)?
        .set_password(&value)
        .map_err(|_| anyhow!("无法写入 API Key，请检查系统凭据库权限"))?;
    Ok(id)
}
pub fn ai_load(id: &str, url: &str) -> Result<String> {
    let value = ai_entry(id)?
        .get_password()
        .map_err(|_| anyhow!("无法读取 API Key，请重新填写"))?;
    let (bound, key): (String, String) =
        serde_json::from_str(&value).map_err(|_| anyhow!("API Key 数据无效"))?;
    ensure!(bound == url, "API 地址已变更，请重新填写密钥");
    Ok(key)
}
pub fn ai_remove(id: &str) -> Result<()> {
    match ai_entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(anyhow!("旧 API Key 未能清除，请检查系统凭据库")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_service_names_are_stable_and_cannot_be_rebound() {
        assert_eq!(service("mail"), "com.owl.desktop.mail");
        assert_eq!(service("oauth"), "com.owl.desktop.oauth");
        assert_eq!(service("ai"), "com.owl.desktop.ai");
        assert!(initialize("another.product").is_err());
    }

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
        let grant = "g".repeat(1600);
        let index = format!("oauth:{}", uuid::Uuid::new_v4());
        write_oauth(&a, &index, grant.clone())?;
        let loaded = load(&a, &index);
        remove(&index)?;
        ensure!(
            loaded? == grant && load(&a, &index).is_err(),
            "OAuth 凭据回读或清理失败"
        );
        let endpoint = "https://provider.example.invalid/v1/chat/completions";
        let index = ai_save(endpoint.into(), fake.clone())?;
        let key = ai_load(&index, endpoint);
        let wrong = ai_load(&index, "https://other.example.invalid/v1/chat/completions");
        ai_remove(&index)?;
        ensure!(key? == fake && wrong.is_err(), "API 密钥地址校验失败");
        ensure!(ai_load(&index, endpoint).is_err(), "API 密钥未清除");
        Ok(())
    }
}
