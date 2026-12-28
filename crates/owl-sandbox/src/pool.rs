//! 两个惰性串行通道分别服务收件和图片。看门狗不持有业务锁或邮件内容。
//! @author Andersen
#[cfg(windows)]
use super::windows::{Process, spawn};
use super::{ARG, READY, StartupError, read_frame, write_frame};
use anyhow::{Context, Result, ensure};
use std::{
    io::Read,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
#[cfg(windows)]
type Pipes = (std::fs::File, std::fs::File);
#[cfg(target_os = "macos")]
use std::process::{Child as Process, Command, Stdio};
#[cfg(target_os = "macos")]
type Pipes = (std::process::ChildStdin, std::process::ChildStdout);

/// 无流量后关闭管道并回收子进程和监控线程。
const IDLE: Duration = Duration::from_secs(5);
/// 每次处理含输入输出最多占用通道的时间。
const DEADLINE: Duration = Duration::from_secs(12);

/// 直接运行当前程序，不查找 PATH，不传递用户的环境、工作目录或标准错误流。
#[cfg(target_os = "macos")]
fn spawn(
    exe: &std::path::Path,
    arg: &str,
) -> std::io::Result<(Process, std::process::ChildStdin, std::process::ChildStdout)> {
    let mut child = Command::new(exe)
        .arg(arg)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let input = child.stdin.take().expect("已设置输入管道");
    let output = child.stdout.take().expect("已设置输出管道");
    Ok((child, input, output))
}

/// 仅传输时借出管道，因此阻塞的读写不会妨碍看门狗终止超时进程。
struct State {
    /// 超过硬期限后不再复用。
    until: Instant,
    /// 仅空闲时持有两端。
    parked: Option<Pipes>,
    /// 传输损坏、超限、正常回收时均为真。
    closed: bool,
    /// 不跨进程复用序号。
    seq: u8,
    /// 累计帧大小，避免大批量解析长期持有峰值内存。
    volume: usize,
}
/// 进程寿命由独立线程管理，所有管道失效后仅保留轻量的关闭状态。
struct Session {
    state: Mutex<State>,
    changed: Condvar,
}

/// 看门狗退出或启动线程失败均关闭进程，避免遗留僵尸。
struct Managed(Process);
impl Drop for Managed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Session {
    /// 创建新的沙箱。管道在完成系统限制握手之前绝不写入任何邮件字节。
    fn connect() -> Result<Arc<Self>> {
        let (child, input, mut output) =
            spawn(&std::env::current_exe()?, ARG).context("无法启动邮件隔离进程")?;
        let child = Managed(child);
        let session = Arc::new(Self {
            state: Mutex::new(State {
                until: Instant::now() + DEADLINE,
                parked: None,
                closed: false,
                seq: 0,
                volume: 0,
            }),
            changed: Condvar::new(),
        });
        let watch = session.clone();
        std::thread::Builder::new()
            .name("owl-sandbox".into())
            .spawn(move || watch.monitor(child))?;
        let mut ready = [0; 8];
        let read = output.read_exact(&mut ready);
        let mut state = session.state.lock().unwrap();
        if state.closed || Instant::now() >= state.until || read.is_err() || &ready != READY {
            state.closed = true;
            session.changed.notify_one();
            anyhow::bail!("隔离进程未就绪或协议版本不匹配");
        }
        state.parked = Some((input, output));
        drop(state);
        Ok(session)
    }

    /// 空闲时等待唤醒。任务执行中另检查 macOS 的物理内存，Windows 由 Job 强制限制。
    fn monitor(&self, _child: Managed) {
        let mut state = self.state.lock().unwrap();
        loop {
            let now = Instant::now();
            if state.closed || now >= state.until {
                break;
            }
            let delay = state.until - now;
            #[cfg(target_os = "macos")]
            let delay = if state.parked.is_none() {
                if !super::macos::within_budget(_child.0.id()) {
                    break;
                }
                delay.min(Duration::from_millis(100))
            } else {
                delay
            };
            state = self.changed.wait_timeout(state, delay).unwrap().0;
        }
        state.closed = true;
        state.parked.take();
    }

    /// 同一通道同时仅一个调用者。仅在完全未发出任务且空闲期结束时重建。
    fn transfer(&self, kind: u8, bytes: &[u8], max: usize) -> Option<Result<Vec<u8>>> {
        let (mut pipes, seq) = {
            let mut state = self.state.lock().unwrap();
            if state.closed || Instant::now() >= state.until {
                return None;
            }
            state.seq += 1;
            // 首个任务与启动握手共用截止时间。
            if state.seq > 1 {
                state.until = Instant::now() + DEADLINE;
            }
            self.changed.notify_one();
            (state.parked.take()?, state.seq)
        };
        let result = (|| -> Result<_> {
            write_frame(&mut pipes.0, seq, kind, bytes)?;
            let mut reply = [0; 2];
            pipes.1.read_exact(&mut reply)?;
            ensure!(
                reply[0] == seq && (reply[1] == kind || reply[1] == 0),
                "隔离进程响应无效"
            );
            let out = read_frame(&mut pipes.1, if reply[1] == 0 { 0 } else { max })?;
            Ok((reply[1], out))
        })();
        let mut state = self.state.lock().unwrap();
        state.volume += bytes.len() + result.as_ref().map_or(0, |(_, v)| v.len());
        let timed_out = state.closed || Instant::now() >= state.until;
        if result.is_err() || timed_out || seq >= 128 || state.volume >= 32 * 1024 * 1024 {
            state.closed = true;
        } else {
            state.parked = Some(pipes);
            state.until = Instant::now() + IDLE;
        }
        self.changed.notify_one();
        Some(if timed_out {
            Err(anyhow::anyhow!("隔离进程超时或超出资源限制"))
        } else {
            result.and_then(|(status, out)| {
                ensure!(status == kind, "无法安全解析当前内容");
                Ok(out)
            })
        })
    }
}

/// 两个通道仅在冷启动到握手完成之间共享此锁。已就绪的通道继续独立处理。
#[derive(Default)]
struct Backoff {
    /// 单调时钟截止点，空值表示允许尝试。
    retry_at: Option<Instant>,
    /// 连续创建或握手失败次数，正常内容拒绝不计入。
    failures: u8,
}

impl Backoff {
    /// 仅在有新请求时重试，等待期内不创建进程、不休眠、不延长等待时间。
    fn attempt<T>(&mut self, now: Instant, launch: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.retry_at.is_some_and(|until| now < until) {
            return Err(StartupError::CoolingDown.into());
        }
        match launch() {
            Ok(value) => {
                *self = Self::default();
                Ok(value)
            }
            Err(error) => {
                let delay = (30u64 << self.failures.min(4)).min(300);
                self.failures = self.failures.saturating_add(1);
                self.retry_at = Some(Instant::now().max(now) + Duration::from_secs(delay));
                Err(error.context(StartupError::Failed))
            }
        }
    }
}

/// 不创建无界任务队列，不复制输入。图片转码不能阻塞邮件增量同步。
pub(super) fn exchange(kind: u8, bytes: &[u8], max: usize) -> Result<Vec<u8>> {
    static MAIL: Mutex<Option<Arc<Session>>> = Mutex::new(None);
    static IMAGE: Mutex<Option<Arc<Session>>> = Mutex::new(None);
    let mut lane = if matches!(kind, 1 | 2 | 5) {
        &MAIL
    } else {
        &IMAGE
    }
    .lock()
    .unwrap();
    if let Some(active) = lane.as_ref()
        && let Some(result) = active.transfer(kind, bytes, max)
    {
        return result;
    }
    static START: Mutex<Backoff> = Mutex::new(Backoff {
        retry_at: None,
        failures: 0,
    });
    let session = START
        .lock()
        .unwrap()
        .attempt(Instant::now(), Session::connect)?;
    let result = session
        .transfer(kind, bytes, max)
        .context("隔离进程不可用")?;
    *lane = Some(session);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 在模拟时间下验证等待期不会被请求刷新，连续失败最多等五分钟，恢复后清零。
    #[test]
    fn startup_backoff_recovers() {
        let mut gate = Backoff::default();
        let mut now = Instant::now() + Duration::from_secs(10);
        for delay in [30, 60, 120, 240, 300, 300] {
            let err = gate
                .attempt::<()>(now, || anyhow::bail!("spawn"))
                .unwrap_err();
            assert_eq!(err.downcast_ref(), Some(&StartupError::Failed));
            now += Duration::from_secs(delay);
            assert_eq!(gate.retry_at, Some(now));
            for _ in 0..100 {
                let err = gate
                    .attempt::<()>(now - Duration::from_millis(1), || panic!())
                    .unwrap_err();
                assert_eq!(err.downcast_ref(), Some(&StartupError::CoolingDown));
            }
        }
        gate.attempt(now, || Ok(())).unwrap();
        assert!(gate.retry_at.is_none());
        assert_eq!(gate.failures, 0);
    }
}
