//! 邮箱验证、配置提交与凭据替换。先保存新凭据，提交数据库后再回收旧凭据。
//! @author Andersen
use crate::{
    model::{Account, Mail, Profiles},
    protocol,
    store::Store,
    vault,
};
use anyhow::Result;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::runtime::Runtime;
/// 使用已保存的邮箱与代理诊断权限，协议错误仅返回本地说明，不显示远端响应。
pub fn verify_oauth(
    a: &Account,
    id: &str,
    route: &crate::network::Route,
    smtp: bool,
) -> Result<()> {
    anyhow::ensure!(id.starts_with("oauth:"), "请先完成 OAuth 授权");
    let auth = crate::oauth::load(a, id, route)?;
    if smtp {
        protocol::verify_smtp(a, &auth, route)
            .map_err(|_| anyhow::anyhow!("SMTP 认证失败，请检查网络、发件权限及 SMTP AUTH 策略"))
    } else {
        protocol::verify_inbox(a, &auth, route)
            .map_err(|_| anyhow::anyhow!("IMAP 验证失败，请检查网络、收件权限及 IMAP 开关"))
    }
}
/// 需要串行提交的邮箱变更。
pub enum Change {
    /// 仅更新邮箱网络选择，不替换凭据。
    Network,
    /// 保存新增或编辑的账号。
    Save {
        /// 待验证的连接配置。
        account: Account,
        /// 本次替换的认证材料。
        secret: String,
        /// 浏览器授权结果。
        oauth: Option<Arc<crate::oauth::Authorized>>,
        /// 保存前是否验证连接。
        connect: bool,
    },
    /// 移除邮箱配置并保留已下载的本地邮件。
    Forget,
    /// 切换活动邮箱。
    Switch,
    /// 切换邮箱启用状态。
    Toggle,
    /// 调整服务器联动范围。
    Link(usize),
    /// 清除登录凭据，保留邮箱和邮件。
    Clear,
}

/// 邮箱变更的提交阶段。
pub enum Progress<'a> {
    /// 参数检查完成，尚可取消。
    Validated,
    /// 即将提交持久化更改。
    Committing(&'a Profiles, &'a HashMap<String, String>),
}
/// 提交后交给界面的状态快照。
pub struct Updated {
    /// 变更后可见的本机邮件。
    pub mails: Vec<Mail>,
}
/// 协调连接验证、凭据交接和配置提交。
pub async fn update(
    db: &Store,
    rt: &Runtime,
    previous: HashMap<String, String>,
    next: &mut Profiles,
    change: &Change,
    stop: Arc<AtomicBool>,
    mut notify: impl FnMut(Progress<'_>) -> Result<()>,
) -> (Result<Updated>, bool) {
    if matches!(change, Change::Save { .. }) {
        vault::retry_mail();
    }
    let connect = matches!(change, Change::Save { connect: true, .. });
    let mut created = None;
    let result: Result<_> = async {
        if let Change::Save {
            account,
            secret,
            oauth,
            ..
        } = change
        {
            anyhow::ensure!(
                oauth.is_none() || (connect && secret.is_empty()),
                "授权登录参数无效"
            );
            if connect {
                let route = next.network.route(account)?;
                let grant = oauth.clone();

                let (a, code, flag) = (account.clone(), secret.clone(), stop.clone());
                let stored = next.vault.get(&account.key()).cloned();
                rt.spawn_blocking(move || {
                    let code = if let Some(grant) = grant {
                        grant.auth(&a)?
                    } else if !code.is_empty() {
                        crate::model::MailAuth::Password(code)
                    } else {
                        crate::oauth::load(&a, &stored.unwrap_or_default(), &route)?
                    };
                    anyhow::ensure!(!flag.load(Ordering::Relaxed), "连接验证已取消");
                    protocol::verify_inbox(&a, &code, &route)
                })
                .await??;
            }
            anyhow::ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
            notify(Progress::Validated)?;
            if !secret.is_empty() || oauth.is_some() {
                let (a, p, grant) = (account.clone(), secret.clone(), oauth.clone());
                let id = rt
                    .spawn_blocking(move || match grant {
                        Some(grant) => grant.save(&a),
                        None => vault::save(&a, p),
                    })
                    .await??;
                next.vault.insert(account.key(), id.clone());
                created = Some(id);
            }
        }
        // 先让失效会话停止提交，再排入串行事务，保留其他邮箱的拉取任务。
        notify(Progress::Committing(next, &previous))?;
        // 凭据提交成功后由独立同步任务拉取，登录阶段不会覆盖草稿或写入半批邮件。
        let mails = db.activate(next.clone(), vec![]).await??;
        Ok(Updated { mails })
    }
    .await;

    // 新凭据提交失败时撤销新条目，提交成功后才能清除被替换的旧条目。
    let cleanup: Vec<String> = if result.is_ok() {
        previous
            .into_iter()
            .filter(|(key, id)| next.vault.get(key) != Some(id))
            .map(|(_, id)| id)
            .collect()
    } else {
        created.into_iter().collect()
    };
    if result.is_ok() {
        for a in &next.accounts {
            if !next.enabled().any(|(_, enabled)| enabled == a)
                && let Some(id) = next.vault.get(&a.key())
            {
                crate::oauth::invalidate(id);
            }
        }
    }
    let mut cleanup_failed = false;
    for id in cleanup {
        if !matches!(
            rt.spawn_blocking(move || crate::oauth::remove(&id)).await,
            Ok(Ok(()))
        ) {
            cleanup_failed = true;
        }
    }

    use crate::store::diagnostics::Event;
    if !stop.load(Ordering::Relaxed)
        && let Err(e) = &result
    {
        let i = if let Change::Save { account, .. } = change {
            next.accounts.iter().position(|a| a == account)
        } else {
            None
        };
        db.log_event(
            if connect {
                Event::Login
            } else {
                Event::Profiles
            },
            Some(e),
            i,
        );
    }
    if cleanup_failed {
        db.note(Event::Vault);
    }
    (result, cleanup_failed)
}
