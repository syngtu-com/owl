//! 邮箱验证、配置提交与凭据替换。先保存新凭据，提交数据库后再回收旧凭据。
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
pub enum Change {
    Save {
        account: Account,
        secret: String,
        oauth: Option<Arc<crate::oauth::Authorized>>,
        connect: bool,
    },
    Forget,
    Switch,
    Toggle,
    Link(usize),
    Clear,
}

pub enum Progress<'a> {
    Validated,
    Committing(&'a Profiles, &'a HashMap<String, String>),
}
pub struct Updated {
    pub mails: Vec<Mail>,
    pub info: Option<String>,
    pub scan: Vec<(String, String)>,
}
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
        let mut incoming = vec![];
        let mut info = None;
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
                let grant = oauth.clone();
                let known = db.known(account).await??;
                let (a, code, flag) = (account.clone(), secret.clone(), stop.clone());
                let stored = next.vault.get(&account.key()).cloned();
                let (messages, summary) = rt
                    .spawn_blocking(move || {
                        let code = if let Some(grant) = grant {
                            grant.auth(&a)?
                        } else if !code.is_empty() {
                            crate::model::MailAuth::Password(code)
                        } else {
                            crate::oauth::load(&a, &stored.unwrap_or_default())?
                        };
                        protocol::receive(&a, &code, known, &flag)
                    })
                    .await??;
                info = Some(summary.status(messages.len()));
                incoming = messages;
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
        let mut scan = Vec::new();
        if !incoming.is_empty() {
            let owner = next
                .current()
                .ok_or_else(|| anyhow::anyhow!("没有启用的邮箱"))?
                .key();
            scan.extend(
                incoming
                    .iter()
                    .filter(|m| m.can_scan())
                    .map(|m| (owner.clone(), m.id.clone())),
            );
        }
        let mails = db.activate(next.clone(), incoming).await??;
        Ok(Updated { mails, info, scan })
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
