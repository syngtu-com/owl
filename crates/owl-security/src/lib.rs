//! Credentials are referenced by the existing random IDs. Only the OS adapter
//! can access the master key and legacy entries. There is no plaintext fallback.
//! @author Andersen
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

/// 进程首次初始化时绑定的凭据服务域。
static NAMESPACE: OnceLock<&'static str> = OnceLock::new();
/// 进程内共用的本地凭据管理器。
static MANAGER: OnceLock<CredentialManager<System>> = OnceLock::new();
/// 固定系统凭据命名空间，拒绝重新绑定。
pub fn initialize(identifier: &'static str) -> Result<()> {
    ensure!(
        !identifier.is_empty() && *NAMESPACE.get_or_init(|| identifier) == identifier,
        "凭据域冲突"
    );
    Ok(())
}
/// 按产品标识和初始目录配置凭据库。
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
/// 要求当前进程已完成凭据初始化。
fn manager() -> Result<&'static CredentialManager<System>> {
    MANAGER.get().ok_or_else(|| anyhow!("凭据库未初始化"))
}
pub use manager::{Phase, UnlockStatus};
/// 读取当前就绪状态，不触发授权。
pub fn status() -> UnlockStatus {
    MANAGER
        .get()
        .map(CredentialManager::status)
        .unwrap_or_default()
}
/// 允许重新尝试邮箱凭据操作。
pub fn retry_mail() {
    if let Some(m) = MANAGER.get() {
        m.retry(false);
    }
}
/// 允许重新尝试模型密钥操作。
pub fn retry_ai() {
    if let Some(m) = MANAGER.get() {
        m.retry(true);
    }
}
/// 锁屏后停止凭据读取并作废缓存。
pub fn suspend() {
    if let Some(m) = MANAGER.get() {
        m.suspend();
    }
}
/// 会话恢复后允许重新解锁。
pub fn resume() {
    if let Some(m) = MANAGER.get() {
        m.resume();
    }
}
/// 判断当前会话能否访问凭据。
pub fn available() -> bool {
    MANAGER.get().is_some_and(|m| m.available())
}
/// 沿用历史服务名定位系统记录。
fn service(kind: &str) -> String {
    format!("{}.{kind}", NAMESPACE.get_or_init(|| "com.owl.desktop"))
}

/// 与账号绑定的登录材料。
#[derive(Deserialize, Serialize)]
struct Secret {
    /// 凭据对应的邮箱及服务器。
    account: Account,
    /// 认证所需的口令内容。
    password: String,
}
/// 检查引用是否符合存储约定。
fn valid(id: &str) -> Result<&str> {
    ensure!(Uuid::parse_str(id).is_ok(), "无效凭据标识");
    Ok(id)
}
/// 从引用中区分凭据类型和编号。
fn parts(id: &str) -> Result<(&'static str, &str)> {
    match id.strip_prefix("oauth:") {
        Some(id) => Ok(("oauth", valid(id)?)),
        None => Ok(("mail", valid(id)?)),
    }
}
/// 为邮箱保存新的凭据引用。
pub fn save(account: &Account, password: String) -> Result<String> {
    ensure!(
        !account.email.is_empty() && !password.is_empty(),
        "授权码不能为空"
    );
    let id = Uuid::new_v4().to_string();
    write(account, &id, password)?;
    Ok(id)
}
/// 记录可续期的浏览器授权。
pub fn write_oauth(account: &Account, id: &str, grant: String) -> Result<()> {
    ensure!(
        id.starts_with("oauth:") && !account.email.is_empty() && !grant.is_empty(),
        "OAuth 凭据无效"
    );
    write(account, id, grant)
}
/// 写入当前账号的凭据数据。
fn write(account: &Account, id: &str, password: String) -> Result<()> {
    let (kind, id) = parts(id)?;
    manager()?.save(kind, id, encode(account, password)?)
}
/// 为已授权的续期操作准备一次写入。
pub fn rotation<'a>(
    account: &'a Account,
    id: &'a str,
) -> Result<impl FnOnce(String) -> Result<()> + 'a> {
    let (kind, id) = parts(id)?;
    ensure!(kind == "oauth", "OAuth 凭据标识无效");
    let write = manager()?.rotation(id)?;
    Ok(move |grant| write(encode(account, grant)?))
}
/// 将账号与认证材料编码为存储记录。
fn encode(account: &Account, password: String) -> Result<Zeroizing<Vec<u8>>> {
    let password = Zeroizing::new(password);
    /// 兼容历史格式的序列化结构。
    #[derive(Serialize)]
    struct Record<'a> {
        /// 保存时绑定的账号。
        account: &'a Account,
        /// 保存时的口令材料。
        password: &'a str,
    }
    Ok(Zeroizing::new(serde_json::to_vec(&Record {
        account,
        password: &password,
    })?))
}
/// 解析并核对记录对应的邮箱。
fn decode(account: &Account, value: &[u8]) -> Result<String> {
    let stored: Secret =
        serde_json::from_slice(value).map_err(|_| anyhow!("授权码格式无效，原凭据已保留"))?;
    ensure!(
        &stored.account == account && !stored.password.is_empty(),
        "邮箱或服务器已变更，请重新填写授权码"
    );
    Ok(stored.password)
}
/// 根据当前账号读取可用凭据。
pub fn load(a: &Account, id: &str) -> Result<String> {
    let (kind, id) = parts(id)?;
    manager()?.load(kind, id, |b| decode(a, b))
}
/// 启动和后台同步限用已加密的本地记录。
pub fn load_background(a: &Account, id: &str) -> Result<String> {
    let (kind, id) = parts(id)?;
    manager()?.load_background(kind, id, |b| decode(a, b))
}
/// 删除指定的邮箱凭据。
pub fn remove(id: &str) -> Result<()> {
    let (kind, id) = parts(id)?;
    manager()?.remove(kind, id)
}
/// 单独保存模型连接的认证材料。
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
/// 校验模型密钥的绑定关系。
fn decode_ai(url: &str, value: &[u8]) -> Result<String> {
    let (bound, key): (String, String) =
        serde_json::from_slice(value).map_err(|_| anyhow!("API Key 数据无效"))?;
    ensure!(
        bound == url && !key.is_empty(),
        "API 地址已变更，请重新填写密钥"
    );
    Ok(key)
}
/// 读取模型凭据并记录各阶段耗时。
pub fn ai_load_measured(
    id: &str,
    url: &str,
    background: bool,
    record_us: &mut Option<u64>,
) -> Result<String> {
    manager()?.measured_record(
        "ai",
        valid(id)?,
        if background {
            manager::Access::Background
        } else {
            manager::Access::Interactive
        },
        record_us,
        |b| decode_ai(url, b),
    )
}
/// 读取指定配置的密钥。
pub fn ai_load(id: &str, url: &str) -> Result<String> {
    manager()?.load("ai", valid(id)?, |b| decode_ai(url, b))
}
/// 清除指定连接的本机密钥。
pub fn ai_remove(id: &str) -> Result<()> {
    manager()?.remove("ai", valid(id)?)
}
