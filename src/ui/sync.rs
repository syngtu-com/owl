//! 每个邮箱独立拉取并提交，网络等待期间可以继续读写邮件。
use super::*;
use std::{collections::HashSet, time::Duration};

const INTERVAL: Duration = Duration::from_secs(300);

async fn fetch_one(
    db: Store,
    runtime: Arc<Runtime>,
    account: Account,
    stop: Arc<AtomicBool>,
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
    let (incoming, info) = runtime
        .spawn_blocking(move || {
            anyhow::ensure!(!flag.load(Ordering::Relaxed), "已取消");
            fetch(&a, known, &flag)
        })
        .await??;
    anyhow::ensure!(!stop.load(Ordering::Relaxed), "已取消");
    let added = db.ingest(account, incoming).await??;
    Ok((added, info))
}

impl Owl {
    pub(super) fn schedule(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(delay) = this.update(cx, |this, cx| {
                    if this.busy {
                        return Duration::from_secs(5);
                    }
                    this.sync_enabled(false, cx);
                    INTERVAL
                }) else {
                    break;
                };
                cx.background_executor().timer(delay).await;
            }
        })
        .detach();
    }

    pub(super) fn cancel_all(&mut self) {
        for (_, flag) in self.jobs.drain() {
            flag.store(true, Ordering::Relaxed)
        }
    }

    pub(super) fn sync_enabled(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let targets = self
            .profiles
            .enabled()
            .filter_map(|(_, a)| Some((a.clone(), self.profiles.vault.get(&a.key())?.clone())))
            .collect::<Vec<_>>();
        if manual && targets.is_empty() {
            self.page = Some(Page::Accounts);
            self.status = "请启用邮箱并保存授权码".into();
            return;
        }
        for (account, id) in targets {
            if self.jobs.contains_key(&account) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            self.jobs.insert(account.clone(), stop.clone());
            let db = self.db.clone();
            let rt = self.runtime.clone();
            cx.spawn(async move |this, cx| {
                let result = fetch_one(
                    db,
                    rt,
                    account.clone(),
                    stop.clone(),
                    move |a, known, flag| {
                        let secret = crate::vault::load(a, &id)?;
                        protocol::receive(a, &secret, known, flag)
                    },
                )
                .await;
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let _ = this.update(cx, |this, cx| {
                    this.jobs.remove(&account);
                    let now = Local::now().format("%H:%M").to_string();
                    let message = match result {
                        Ok((incoming, info)) => {
                            let n = incoming.len();
                            // 新信追加，不移动当前行索引。显示顺序由 visible 按时间维护。
                            if this.profiles.includes(&account) {
                                // 切换视图的查询可能已包含本批次。
                                for m in incoming {
                                    if !this
                                        .mails
                                        .iter()
                                        .any(|old| old.owner == m.owner && old.id == m.id)
                                    {
                                        this.mails.push(m);
                                    }
                                }
                                if this.selected.is_none() {
                                    this.first()
                                }
                            }
                            Ok(format!("{now} {}", info.status(n)))
                        }
                        Err(e) => Err(format!("{now} 同步失败 · {e:#}")),
                    };
                    this.reports.insert(account, message);
                    cx.notify()
                });
            })
            .detach();
        }
        cx.notify()
    }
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
        // 三个邮箱都开始拉取后才允许任一任务返回。
        for _ in 0..3 {
            ready.recv_timeout(Duration::from_secs(5))?;
        }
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
