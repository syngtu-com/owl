//! 各邮箱独立同步。取消后不会提交新批次，也不会覆盖其他邮箱的状态。
//! @author Andersen
use crate::{
    model::{Account, Mail},
    protocol,
    store::Store,
};
use anyhow::Result;
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::runtime::Runtime;

/// 仅提供诊断快照，同步模块保留账号标识和任务句柄。
static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 追踪正在进行的同步任务。
struct Active;
impl Active {
    /// 登记一次活跃同步。
    fn enter() -> Self {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Active {
    /// 退出或中断时释放活跃计数。
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
/// 判断当前是否正执行同步。
pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed) != 0
}

/// 协调多个邮箱的收信任务。
pub async fn receive(
    db: Store,
    rt: Arc<Runtime>,
    account: Account,
    stop: Arc<AtomicBool>,
    id: String,
    manual: bool,
) -> Result<(Vec<Mail>, protocol::SyncInfo)> {
    let route = db.mail_route(&account).await??;
    fetch_one(
        db,
        rt,
        account.clone(),
        stop.clone(),
        (id.clone(), route.clone()),
        move |a, known, flag| {
            let secret = if manual {
                crate::oauth::load(a, &id, &route)?
            } else {
                crate::oauth::load_background(a, &id, &route)?
            };
            protocol::receive(a, &secret, &route, known, flag)
        },
    )
    .await
}
/// 智能收信只公开取消句柄和经过分类的拒绝信息。
pub use crate::protocol::{
    FolderResult, FolderSelection, SkipReason, Skipped, SyncInfo, folder_key, folder_label,
    inbox::{Interrupt, Limited, Rejected, interrupted, sync_reason},
};

/// 跨轮复用的 IMAP 连接，与当前服务器、路由及凭据引用绑定。
pub struct Connection {
    /// 不持有凭据明文。
    account: Account,
    /// 当前凭据索引。
    credential: String,
    /// 代理路径变化必须重连。
    route: crate::network::Route,
    /// 只读协议状态。
    inner: protocol::inbox::Inbox,
}
impl Connection {
    /// 收信完成后是否允许尝试监听。
    pub fn can_listen(&self) -> bool {
        self.inner.can_listen()
    }
    /// 首次监听前探测能力，出错时丢弃连接。
    pub fn probe_idle(&mut self) -> Result<bool> {
        self.inner.probe_idle()
    }
    /// 只用来主动中断阻塞的监听。
    pub fn interrupt(&self) -> Result<Interrupt> {
        self.inner.interrupt()
    }
    /// 监听期间不持有数据库或应用锁。
    pub fn wait(&mut self, timeout: std::time::Duration, ready: impl FnOnce()) -> Result<bool> {
        self.inner.wait(timeout, ready)
    }
}

/// 单邮箱同步计划，由原生调度器生成。
pub struct Check {
    /// 账号快照。
    pub account: Account,
    /// 已有凭据索引。
    pub credential: String,
    /// 只有用户明确触发时才允许前台读取授权。
    pub manual: bool,
    /// 定期补偿或手动刷新包含已发送。
    pub full: bool,
    /// 仅由宿主加载当前授权范围内的可选目录。
    pub folders: FolderSelection,
    /// 允许对新连接探测 IDLE。
    pub listen: bool,
    /// 指定补收只能来自用户选中的原信。
    pub selected: Option<Skipped>,
}
/// 增量检查完成后仅保留已入库记录和可继续使用的连接。
pub async fn check(
    db: Store,
    rt: Arc<Runtime>,
    request: Check,
    stop: Arc<AtomicBool>,
    reuse: Option<Connection>,
) -> Result<(Vec<Mail>, protocol::SyncInfo, Connection)> {
    let Check {
        account,
        credential,
        manual,
        full,
        folders,
        listen,
        selected,
    } = request;
    anyhow::ensure!(manual || selected.is_none(), "只有手动操作允许补同步");
    let route = db.mail_route(&account).await??;
    let a = account.clone();
    let flag = stop.clone();
    let store = db.clone();
    let (incoming, mut info, connection) = rt
        .spawn_blocking(move || -> Result<_> {
            let _active = Active::enter();
            anyhow::ensure!(
                !flag.load(Ordering::Acquire) && crate::credentials_available(),
                "收信已暂停"
            );
            let mut connection = match reuse
                .filter(|c| c.account == a && c.credential == credential && c.route == route)
            {
                Some(c) => c,
                None => {
                    let auth = if manual {
                        crate::oauth::load(&a, &credential, &route)?
                    } else {
                        crate::oauth::load_background(&a, &credential, &route)?
                    };
                    let inner = protocol::inbox::Inbox::open(&a, &auth, &route, listen)?;
                    Connection {
                        account: a.clone(),
                        credential,
                        route,
                        inner,
                    }
                }
            };
            let (mails, info) = if let Some(item) = selected {
                connection.inner.recover_with_folders(
                    &item,
                    &folders,
                    &flag,
                    store.known(&a).blocking_recv()??,
                )?
            } else {
                connection
                    .inner
                    .check_with_folders(full, &folders, &flag, || {
                        store.known(&a).blocking_recv()?
                    })?
            };
            Ok((mails, info, connection))
        })
        .await??;
    anyhow::ensure!(
        !stop.load(Ordering::Acquire) && crate::credentials_available(),
        "收信已暂停"
    );
    // 桌面端图片按阅读权限另行获取，释放原信中的图片源信息。
    info.images.clear();
    let (added, changed) = if incoming.is_empty() && info.snapshots.is_empty() {
        (vec![], false)
    } else {
        db.ingest_snapshot(
            account,
            incoming,
            Some((connection.credential.clone(), connection.route.clone())),
            std::mem::take(&mut info.snapshots),
        )
        .await??
    };
    info.reconciled = changed;
    Ok((added, info, connection))
}

/// 拉取单个邮箱的增量数据，提交前按发起时的凭据标识和路由复核授权。
async fn fetch_one(
    db: Store,
    runtime: Arc<Runtime>,
    account: Account,
    stop: Arc<AtomicBool>,
    binding: (String, crate::network::Route),
    fetch: impl FnOnce(
        &Account,
        HashSet<String>,
        &AtomicBool,
    ) -> Result<(Vec<Mail>, protocol::SyncInfo)>
    + Send
    + 'static,
) -> Result<(Vec<Mail>, protocol::SyncInfo)> {
    let known = db.known(&account).await??;
    let (a, flag) = (account.clone(), stop.clone());
    let initial = known.is_empty();
    let (incoming, mut info) = runtime
        .spawn_blocking(move || {
            anyhow::ensure!(!flag.load(Ordering::Relaxed), "已取消");
            let _active = Active::enter();
            fetch(&a, known, &flag)
        })
        .await??;
    anyhow::ensure!(!stop.load(Ordering::Relaxed), "已取消");
    info.initial = initial;
    let (added, changed) = db
        .ingest_snapshot(
            account,
            incoming,
            Some(binding),
            std::mem::take(&mut info.snapshots),
        )
        .await??;
    info.reconciled = changed;
    Ok((added, info))
}

/// 每次从数据库重新核对权限及凭据编号。网络阻塞在工作线程，移动成功后即使取消也要记录新 UID。
pub async fn write_one(
    db: &Store,
    rt: &Runtime,
    account: &Account,
    after: i64,
    stop: Arc<AtomicBool>,
) -> Result<Option<(i64, Result<()>)>> {
    let Some(job) = db.next_action(account.clone(), after).await?? else {
        return Ok(None);
    };
    let route = db.mail_route(&job.account).await??;
    let seq = job.seq;
    let store = db.clone();
    let result = async {
        let (job, location) = rt
            .spawn_blocking(move || -> Result<_> {
                anyhow::ensure!(!stop.load(Ordering::Relaxed), "联动已取消");
                let _active = Active::enter();
                let secret = crate::oauth::load_background(&job.account, &job.credential, &route)?;
                let location = protocol::link::apply(&job, &secret, &route, &stop, || {
                    anyhow::ensure!(
                        !stop.load(Ordering::Relaxed)
                            && store.begin_submission(&job).blocking_recv()??,
                        "写回权限已变化或审批已过期"
                    );
                    Ok(())
                })?;
                Ok((job, location))
            })
            .await??;
        let missing = location.as_ref().is_some_and(|l| l.uid == 0);
        db.finish_action(job, location).await??;
        anyhow::ensure!(
            !missing,
            "服务商已执行移动但未返回新编号，后续操作请在服务商处核对"
        );
        Ok(())
    }
    .await;
    if result.is_err() {
        db.fail_action(seq).await??;
    }
    Ok(Some((seq, result)))
}

#[cfg(test)]
mod tests {
    use super::fetch_one;
    use crate::{
        model::{Account, Mail},
        store::Store,
    };
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };
    use tokio::runtime::Runtime;

    /// 单个邮箱失败或取消不影响其他任务。
    #[test]
    fn parallel_fetch_isolates_failure_and_cancellation() -> anyhow::Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let rt = Arc::new(Runtime::new()?);
        let (started, ready) = mpsc::channel();
        let mut tasks = Vec::new();
        let mut gates = Vec::new();
        for i in 0..3 {
            let account = Account {
                email: format!("{i}@example.invalid"),
                ..Default::default()
            };
            let stop = Arc::new(AtomicBool::new(false));
            let (release, wait) = mpsc::channel();
            let signal = started.clone();
            let job = rt.spawn(fetch_one(
                db.clone(),
                rt.clone(),
                account.clone(),
                stop.clone(),
                ("test".into(), crate::network::Route::Direct),
                move |_, known, _| {
                    assert!(known.is_empty());
                    signal.send(i)?;
                    wait.recv_timeout(Duration::from_secs(5))?;
                    anyhow::ensure!(i != 1, "模拟连接失败");
                    Ok((
                        vec![Mail {
                            id: "imap-1-1".into(),
                            ..Default::default()
                        }],
                        Default::default(),
                    ))
                },
            ));
            gates.push((stop, release));
            tasks.push((account, job));
        }
        // 合成账号只授予成功分支，未授权的连接不应有任何落库副作用。
        let mut profiles = crate::model::Profiles::from_legacy(tasks[0].0.clone());
        profiles.vault.insert(tasks[0].0.key(), "test".into());
        db.activate(profiles, vec![]).blocking_recv()??;
        // 三个邮箱都开始拉取后才允许任一任务返回。
        for _ in 0..3 {
            ready.recv_timeout(Duration::from_secs(5))?;
        }
        assert!(super::active());
        // Admission and mail store access must not wait for network fetches.
        let read = db.known(&tasks[0].0);
        assert!(
            rt.block_on(async { tokio::time::timeout(Duration::from_secs(1), read).await })???
                .is_empty()
        );
        gates[2].0.store(true, Ordering::Relaxed);
        for (_, release) in gates {
            release.send(())?;
        }
        for (i, (account, job)) in tasks.into_iter().enumerate() {
            let result = rt.block_on(job)?;
            if i == 0 {
                let (added, _) = result?;
                assert_eq!(added[0].owner, account.key());
            } else {
                assert_eq!(
                    result.err().unwrap().to_string(),
                    if i == 1 {
                        "模拟连接失败"
                    } else {
                        "已取消"
                    }
                );
            }
            assert_eq!(
                db.known(&account).blocking_recv()??.contains("imap-1-1"),
                i == 0
            );
        }
        Ok(())
    }
}
