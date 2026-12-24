//! Only this adapter touches OS secrets. The service names and legacy wire
//! formats are also used by pre-vault versions of the application.
//! @author Andersen
use anyhow::{Result, anyhow, ensure};
use keyring::{Entry, Error};
use zeroize::Zeroizing;

/// 主密钥与历史凭据的系统接口。
pub(super) trait Provider: Send + Sync {
    /// 创建系统保存的主密钥。
    fn create(&self, id: &str, key: &[u8]) -> Result<()>;
    /// 按服务域取回现有主密钥。
    fn master(&self, id: &str) -> Result<Zeroizing<Vec<u8>>>;
    /// 读取待迁移的历史条目。
    fn legacy(&self, kind: &str, id: &str) -> Result<Zeroizing<Vec<u8>>>;
    /// 移除完成迁移的系统条目。
    fn remove(&self, kind: &str, id: &str) -> Result<()>;
}

/// 使用当前操作系统的凭据服务。
pub(super) struct System;

/// 按服务名定位独立的系统条目。
fn entry(kind: &str, id: &str) -> Result<Entry> {
    ensure!(
        cfg!(any(target_os = "macos", windows)),
        "当前系统不支持安全凭据存储"
    );
    uuid::Uuid::parse_str(id).map_err(|_| anyhow!("无效凭据标识"))?;
    Entry::new(&super::service(kind), id).map_err(|_| anyhow!("系统凭据库不可用"))
}

/// 区分用户拒绝与其他系统错误。
fn denied(_: Error) -> anyhow::Error {
    anyhow!("系统凭据库访问未获允许或已锁定，请解锁后手动重试")
}
impl Provider for System {
    /// 首次使用时登记主密钥。
    fn create(&self, id: &str, key: &[u8]) -> Result<()> {
        entry("vault", id)?.set_secret(key).map_err(denied)
    }
    /// 解锁指定服务的主密钥。
    fn master(&self, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        // Read the existing, non-synchronizing login item by service and account.
        // Never fall back to a second prompt after denial or a missing item.
        #[cfg(target_os = "macos")]
        {
            let id = super::valid(id)?;
            security_framework::passwords::get_generic_password(&super::service("vault"), id)
                .map(Zeroizing::new)
                .map_err(|e| {
                    if e.code() == -25300 {
                        anyhow!("找不到本机凭据库主密钥，请检查当前系统账户和原钥匙串。已保留密文")
                    } else {
                        anyhow!("系统凭据库访问未获允许或已锁定，请解锁后手动重试")
                    }
                })
        }
        #[cfg(not(target_os = "macos"))]
        entry("vault", id)?
            .get_secret()
            .map(Zeroizing::new)
            .map_err(|e| match e {
                Error::NoEntry => {
                    anyhow!("找不到本机凭据库主密钥，请检查当前系统账户和原钥匙串。已保留密文")
                }
                _ => denied(e),
            })
    }
    /// 查找与历史服务名对应的旧记录。
    fn legacy(&self, kind: &str, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        let item = entry(kind, id)?;
        // Legacy Windows OAuth used raw UTF-8, mail and AI used UTF-16.
        let bytes = if cfg!(windows) && kind == "oauth" {
            item.get_secret()
        } else {
            item.get_password().map(String::into_bytes)
        };
        bytes.map(Zeroizing::new).map_err(|e| match e {
            Error::NoEntry => anyhow!("未找到旧版凭据，请检查原系统账户和存储目录"),
            _ => denied(e),
        })
    }
    /// 清理指定的系统凭据项。
    fn remove(&self, kind: &str, id: &str) -> Result<()> {
        match entry(kind, id)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err(anyhow!("未能清除旧凭据，请检查系统凭据库权限")),
        }
    }
}
