//! Only credentials and client construction are allowed on these workers.
//! The caller retains the request, admission check and network dispatch.
//! @author Andersen
use super::*;
use tokio::sync::{Semaphore, oneshot, watch};

/// 准备阶段等待上限。
pub(super) const LIMIT: Duration = Duration::from_secs(8);
/// 凭据操作的独立并发名额。
pub(super) static VAULT: Semaphore = Semaphore::const_new(1);
/// 客户端准备的独立并发名额。
pub(super) static CLIENT: Semaphore = Semaphore::const_new(1);

// Mail sync can occupy the shared blocking pool. Dedicated short-lived workers
// are bounded even when the OS keeps a Keychain dialog open after cancellation.
pub(super) async fn worker<T: Send + 'static>(
    lane: Option<&'static Semaphore>,
    task: impl FnOnce() -> T + Send + 'static,
) -> Result<oneshot::Receiver<T>> {
    let (send, receive) = oneshot::channel();
    let run = move || {
        if !send.is_closed() {
            let _ = send.send(task());
        }
    };
    if let Some(lane) = lane {
        let permit = lane.acquire().await?;
        let runtime = tokio::runtime::Handle::current();
        std::thread::Builder::new()
            .name("owl-translation-setup".into())
            .spawn(move || {
                let _permit = permit;
                let _runtime = runtime.enter();
                run();
            })
            .map_err(|_| anyhow!("翻译准备线程不可用"))?;
    } else {
        tokio::task::spawn_blocking(run);
    }
    Ok(receive)
}

/// 联合处理任务完成、超时与取消。
pub(super) async fn wait<T>(
    mut stop: Option<watch::Receiver<bool>>,
    deadline: Instant,
    task: impl Future<Output = Result<T>>,
) -> Result<T> {
    let cancelled = async move {
        if let Some(stop) = stop.as_mut()
            && stop.wait_for(|v| *v).await.is_ok()
        {
            return;
        }
        std::future::pending::<()>().await
    };
    let mut cancel = std::pin::pin!(cancelled);
    let mut task = std::pin::pin!(task);
    let timeout = || anyhow!("翻译准备超时，未发送邮件内容。请确认系统授权后重试");
    tokio::time::timeout_at(
        deadline.into(),
        std::future::poll_fn(|cx| {
            if cancel.as_mut().poll(cx).is_ready() {
                return std::task::Poll::Ready(Err(anyhow!("已取消翻译")));
            }
            if Instant::now() >= deadline {
                return std::task::Poll::Ready(Err(timeout()));
            }
            task.as_mut().poll(cx)
        }),
    )
    .await
    .map_err(|_| timeout())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    /// 构建可模拟线程池饱和的测试环境。
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap()
    }
    /// 邮件任务占满线程池不能阻塞翻译准备。
    #[test]
    fn saturated_mail_pool_does_not_queue_translation_setup() {
        runtime().block_on(async {
            let (hold, release) = mpsc::channel();
            let (signal, started) = oneshot::channel();
            let mail = tokio::task::spawn_blocking(move || {
                signal.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            });
            started.await.unwrap();
            let started = Instant::now();
            let result = wait(None, started + Duration::from_secs(1), async {
                let vault = worker(Some(&VAULT), || 1).await?;
                let client = worker(Some(&CLIENT), || 2).await?;
                Ok(vault.await? + client.await?)
            })
            .await;
            eprintln!(
                "dedicated setup with busy mail worker {:?}",
                started.elapsed()
            );
            hold.send(()).unwrap();
            mail.await.unwrap();
            assert_eq!(result.unwrap(), 3);
        });
    }

    /// 超时或取消后丢弃延迟返回的结果。
    #[test]
    fn expiry_and_cancel_can_never_dispatch_a_late_result() {
        runtime().block_on(async {
            for cancel in [false, true] {
                let (stop, rx) = watch::channel(false);
                let (held, release) = mpsc::channel();
                let (tx, ready) = oneshot::channel();
                let late = worker(Some(&VAULT), move || {
                    tx.send(()).unwrap();
                    let _ = release.recv_timeout(Duration::from_secs(5));
                })
                .await
                .unwrap();
                ready.await.unwrap();
                if cancel {
                    stop.send(true).unwrap();
                }
                let start = Instant::now();
                let result = wait(Some(rx), start + Duration::from_millis(60), async {
                    late.await?;
                    Ok(())
                })
                .await;
                held.send(()).unwrap();
                let msg = result.unwrap_err().to_string();
                assert!(msg.contains(if cancel { "取消" } else { "超时" }));
                assert!(start.elapsed() < Duration::from_secs(1));
            }
        });
    }

    /// 凭据通道繁忙时到期不得继续提交。
    #[test]
    fn occupied_credential_lane_expires_before_dispatch() {
        runtime().block_on(async {
            let _hold = VAULT.acquire().await.unwrap();
            let mut key = Config::preset(4);
            key.endpoint = "http://127.0.0.1:1/v1".into();
            key.model = "test".into();
            key.secret = Some("unreachable-test-id".into());
            let mut input = key.test_request().unwrap().into_input();
            input.kind = Kind::TranslateMail;
            let started = Instant::now();
            // Count time already spent queued against the same deadline.
            let out = dispatch(input, None, started - (LIMIT - Duration::from_millis(100))).await;
            assert!(out.result.unwrap_err().to_string().contains("超时"));
            let log = &out.logs[0];
            let timing = log.trace.timing.unwrap();
            assert!(matches!(timing.waiting, Some(SetupWait::Credential)));
            assert!(log.trace.blocked);
            assert_eq!(timing.http_ms, 0);
            assert!(started.elapsed() < Duration::from_secs(1));
        })
    }

    /// 过期或取消的翻译不发请求也不扣预算。
    #[test]
    fn expired_or_cancelled_translation_never_charges_or_contacts_server() {
        runtime().block_on(async {
            let mut key = Config::preset(4);
            key.endpoint = "http://127.0.0.1:1/v1".into();
            key.model = "test".into();
            for expired in [false, true] {
                let mut req = key.test_request().unwrap();
                let stop = req.cancellation();
                let mut input = req.into_input();
                input.kind = Kind::TranslateMail;
                let out = if expired {
                    dispatch(input, None, Instant::now() - LIMIT).await
                } else {
                    stop.send(true).unwrap();
                    RigBackend.execute(input, None).await
                };
                assert!(out.result.unwrap_err().to_string().contains(if expired {
                    "超时"
                } else {
                    "取消"
                }));
                let mut stats = Stats::default();
                assert!(out.logs[0].trace.blocked);
                assert_eq!(out.logs[0].ms, 0);
                for log in out.logs {
                    stats.add(log);
                }
                assert_eq!(stats.logs.len(), 1);
                assert!(stats.keys.is_empty());
            }
        })
    }
}
