//! Credentials are referenced by the existing random IDs. Only the OS adapter
//! can access the master key and legacy entries. There is no plaintext fallback.
pub mod inventory;
mod manager;
mod platform;
mod store;
#[cfg(test)]
mod tests;

use anyhow::{Result, anyhow, ensure};
use manager::CredentialManager;
use owl_core::model::Account;
use platform::System;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::OnceLock};
use uuid::Uuid;
use zeroize::Zeroizing;

static NAMESPACE: OnceLock<&'static str> = OnceLock::new();
static MANAGER: OnceLock<CredentialManager<System>> = OnceLock::new();
pub fn initialize(identifier: &'static str) -> Result<()> {
    ensure!(
        !identifier.is_empty() && *NAMESPACE.get_or_init(|| identifier) == identifier,
        "凭据域冲突"
    );
    Ok(())
}
pub fn configure(identifier: &'static str, home: &Path) -> Result<()> {
    initialize(identifier)?;
    MANAGER
        .set(CredentialManager::new(
            home.join("credentials.sqlite"),
            identifier,
            System,
        ))
        .map_err(|_| anyhow!("凭据库已初始化"))
}
fn manager() -> Result<&'static CredentialManager<System>> {
    MANAGER.get().ok_or_else(|| anyhow!("凭据库未初始化"))
}
pub use manager::{Phase, UnlockStatus};
pub fn status() -> UnlockStatus {
    MANAGER
        .get()
        .map(CredentialManager::status)
        .unwrap_or_default()
}
pub fn prewarm() {
    if let Some(m) = MANAGER.get()
        && m.path.is_file()
        && m.status().phase == Phase::Cold
    {
        let _ = std::thread::Builder::new()
            .name("owl-vault-unlock".into())
            .spawn(move || {
                let _ = m.warm();
            });
    }
}
pub fn retry_mail() {
    if let Some(m) = MANAGER.get() {
        m.retry(false);
    }
}
pub fn retry_ai() {
    if let Some(m) = MANAGER.get() {
        m.retry(true);
    }
}
pub fn suspend() {
    if let Some(m) = MANAGER.get() {
        m.suspend();
    }
}
pub fn resume() {
    if let Some(m) = MANAGER.get() {
        m.resume();
    }
}
pub fn available() -> bool {
    MANAGER.get().is_some_and(|m| m.available())
}
fn service(kind: &str) -> String {
    format!("{}.{kind}", NAMESPACE.get_or_init(|| "com.owl.desktop"))
}

#[derive(Deserialize, Serialize)]
struct Secret {
    account: Account,
    password: String,
}
fn valid(id: &str) -> Result<&str> {
    ensure!(Uuid::parse_str(id).is_ok(), "无效凭据标识");
    Ok(id)
}
fn parts(id: &str) -> Result<(&'static str, &str)> {
    match id.strip_prefix("oauth:") {
        Some(id) => Ok(("oauth", valid(id)?)),
        None => Ok(("mail", valid(id)?)),
    }
}
pub fn save(account: &Account, password: String) -> Result<String> {
    ensure!(
        !account.email.is_empty() && !password.is_empty(),
        "授权码不能为空"
    );
    let id = Uuid::new_v4().to_string();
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
    let (kind, id) = parts(id)?;
    manager()?.save(kind, id, encode(account, password)?)
}
pub fn rotation<'a>(
    account: &'a Account,
    id: &'a str,
) -> Result<impl FnOnce(String) -> Result<()> + 'a> {
    let (kind, id) = parts(id)?;
    ensure!(kind == "oauth", "OAuth 凭据标识无效");
    let write = manager()?.rotation(id)?;
    Ok(move |grant| write(encode(account, grant)?))
}
fn encode(account: &Account, password: String) -> Result<Zeroizing<Vec<u8>>> {
    let password = Zeroizing::new(password);
    #[derive(Serialize)]
    struct Record<'a> {
        account: &'a Account,
        password: &'a str,
    }
    Ok(Zeroizing::new(serde_json::to_vec(&Record {
        account,
        password: &password,
    })?))
}
fn decode(account: &Account, value: &[u8]) -> Result<String> {
    let stored: Secret =
        serde_json::from_slice(value).map_err(|_| anyhow!("授权码格式无效，原凭据已保留"))?;
    ensure!(
        &stored.account == account && !stored.password.is_empty(),
        "邮箱或服务器已变更，请重新填写授权码"
    );
    Ok(stored.password)
}
pub fn load(a: &Account, id: &str) -> Result<String> {
    let (kind, id) = parts(id)?;
    manager()?.load(kind, id, |b| decode(a, b))
}
pub fn remove(id: &str) -> Result<()> {
    let (kind, id) = parts(id)?;
    manager()?.remove(kind, id)
}
pub fn ai_save(url: String, key: String) -> Result<String> {
    let key = Zeroizing::new(key);
    ensure!(!url.is_empty() && !key.is_empty(), "密钥和地址不能为空");
    let id = Uuid::new_v4().to_string();
    manager()?.save(
        "ai",
        &id,
        Zeroizing::new(serde_json::to_vec(&(url, key.as_str()))?),
    )?;
    Ok(id)
}
fn decode_ai(url: &str, value: &[u8]) -> Result<String> {
    let (bound, key): (String, String) =
        serde_json::from_slice(value).map_err(|_| anyhow!("API Key 数据无效"))?;
    ensure!(
        bound == url && !key.is_empty(),
        "API 地址已变更，请重新填写密钥"
    );
    Ok(key)
}
pub fn ai_load_measured(id: &str, url: &str, record_us: &mut Option<u64>) -> Result<String> {
    manager()?.measured_record("ai", valid(id)?, false, record_us, |b| decode_ai(url, b))
}
pub fn ai_load(id: &str, url: &str) -> Result<String> {
    manager()?.load("ai", valid(id)?, |b| decode_ai(url, b))
}
pub fn ai_remove(id: &str) -> Result<()> {
    manager()?.remove("ai", valid(id)?)
}
