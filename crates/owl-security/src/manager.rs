//! 协调并发解锁、缓存失效与历史凭据迁移。
//! @author Andersen
use super::{
    platform::Provider,
    store::{self, Encryptor},
};
use anyhow::{Result, anyhow, ensure};
use rusqlite::{Connection, OptionalExtension};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use zeroize::Zeroizing;

/// 凭据准备过程中的可见阶段。
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 尚未发起访问。
    #[default]
    Cold,
    /// 正在打开本地库。
    Opening,
    /// 等待系统解锁。
    Unlocking,
    /// 可以读取加密记录。
    Ready,
    /// 当前会话已锁定。
    Locked,
    /// 本次准备未能完成。
    Unavailable,
}
/// 不包含凭据内容的解锁状态。
#[derive(Default, Clone, Copy)]
pub struct UnlockStatus {
    /// 当前所处的准备阶段。
    pub phase: Phase,
    /// 打开数据库耗时，单位为毫秒。
    pub database_ms: u64,
    /// 系统解锁耗时，单位为毫秒。
    pub unlock_ms: u64,
    /// 本次运行向系统请求主密钥的累计次数，包含被拒绝的请求。
    pub master_reads: u64,
    /// 本次运行向系统请求旧版凭据的累计次数。
    pub legacy_reads: u64,
    /// 本次运行清理旧版凭据的累计尝试次数。
    pub cleanup_attempts: u64,
    /// 本次准备的起始时间。
    started: Option<std::time::Instant>,
}

/// 旧版系统条目只允许用户主动操作访问，设置页还需报告清理失败。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    /// 启动同步和后台写回。
    Background,
    /// 交互操作兼容旧凭据。
    Interactive,
    /// 设置页明确要求迁移或重试清理。
    Migration,
}

/// 需要同步访问的解锁状态。
#[derive(Default)]
struct State {
    /// 是否已有线程负责初始化。
    opening: bool,
    /// 已打开的本机存储连接。
    db: Option<Connection>,
    /// 解锁后才可使用的记录处理器。
    cipher: Option<Arc<Encryptor>>,
    /// 用于识别锁屏前完成事件的代次。
    epoch: u64,
    /// 重试控制状态。
    retry: [u64; 2],
    /// 暂时禁止重复请求的范围。
    blocked: HashSet<String>,
    /// 本轮已尝试清理的历史记录。
    cleanup_attempted: HashSet<String>,
}

/// 只串行化凭据库和本机数据库操作。网络请求不持锁，界面操作仅访问原子状态。
pub(super) struct CredentialManager<P> {
    /// 本机凭据文件位置。
    pub(super) path: PathBuf,
    /// 应用所属的系统服务域。
    domain: &'static str,
    /// 对接系统凭据存储的实现。
    provider: P,
    /// 先锁定凭据类别，再访问内部状态。只有首次解锁主密钥时同时限制两类操作，旧系统对话框不持有内部锁。
    operations: [Mutex<()>; 2],
    /// 受互斥保护的内部状态。
    inner: Mutex<State>,
    /// 通知等待中的并发读取者。
    ready: std::sync::Condvar,
    /// 独立保存的准备阶段统计。
    metrics: Mutex<UnlockStatus>,
    /// 只统计系统调用，不记录条目标识、内容或授权结果。
    master_reads: AtomicU64,
    /// 读取旧系统条目的次数。
    legacy_reads: AtomicU64,
    /// 删除旧系统条目的次数。
    cleanup_attempts: AtomicU64,
    /// 按业务入口控制再次尝试。
    retry: [AtomicU64; 2],
    /// 会话是否已暂停。
    suspended: AtomicBool,
    /// 使暂停前的请求失效的代次。
    epoch: AtomicU64,
}
impl<P: Provider> CredentialManager<P> {
    /// 以固定路径和服务域创建管理器。
    pub fn new(path: PathBuf, domain: &'static str, provider: P) -> Self {
        Self {
            path,
            domain,
            provider,
            operations: Default::default(),
            inner: Mutex::default(),
            ready: Default::default(),
            metrics: Default::default(),
            master_reads: Default::default(),
            legacy_reads: Default::default(),
            cleanup_attempts: Default::default(),
            retry: Default::default(),
            suspended: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        }
    }
    /// 串行化同类凭据操作。
    fn operation(&self, kind: &str) -> Result<std::sync::MutexGuard<'_, ()>> {
        let guard = self.operations[usize::from(kind == "ai")]
            .lock()
            .map_err(|_| anyhow!("凭据库状态异常"))?;
        ensure!(self.available(), "凭据库已锁定");
        Ok(guard)
    }
    /// 用户主动重试后解除对应限制。
    pub fn retry(&self, ai: bool) {
        self.retry[ai as usize].fetch_add(1, Ordering::SeqCst);
    }
    /// 暂停访问并作废既有解锁状态。
    pub fn suspend(&self) {
        self.suspended.store(true, Ordering::SeqCst);
        self.epoch.fetch_add(1, Ordering::SeqCst);
        *self.metrics.lock().unwrap() = UnlockStatus::default();
        if let Ok(mut state) = self.inner.try_lock() {
            state.cipher.take();
        }
    }
    /// 恢复后允许新的操作。
    pub fn resume(&self) {
        self.suspended.store(false, Ordering::SeqCst);
    }
    /// 检查当前会话的可用性。
    pub fn available(&self) -> bool {
        !self.suspended.load(Ordering::SeqCst)
    }
    /// 返回不涉及敏感值的耗时与状态。
    pub fn status(&self) -> UnlockStatus {
        let mut snapshot = *self.metrics.lock().unwrap();
        snapshot.master_reads = self.master_reads.load(Ordering::Relaxed);
        snapshot.legacy_reads = self.legacy_reads.load(Ordering::Relaxed);
        snapshot.cleanup_attempts = self.cleanup_attempts.load(Ordering::Relaxed);
        if !self.available() {
            snapshot.phase = Phase::Locked;
        }
        if let Some(t) = snapshot.started {
            let elapsed = t.elapsed().as_millis() as u64;
            match snapshot.phase {
                Phase::Opening => snapshot.database_ms = elapsed,
                Phase::Unlocking => snapshot.unlock_ms = elapsed,
                _ => (),
            }
        }
        snapshot
    }
    /// 在有效会话中协调数据库和解锁操作。
    fn run<T>(
        &self,
        requested: Option<&str>,
        f: impl FnOnce(&mut State, &mut Connection, &Encryptor) -> Result<T>,
    ) -> Result<T> {
        let mut state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
        let epoch = self.epoch.load(Ordering::SeqCst);
        ensure!(self.available(), "凭据库已锁定");
        if state.epoch != epoch {
            state.cipher.take();
            state.epoch = epoch;
        }
        for (i, request) in self.retry.iter().enumerate() {
            let retry = request.load(Ordering::SeqCst);
            if retry != state.retry[i] {
                state
                    .blocked
                    .retain(|key| key != "master" && key.starts_with("ai/") != (i == 1));
                state.retry[i] = retry;
            }
        }
        // Explicit migration retries only this reference, never the whole category.
        if let Some(index) = requested {
            state.blocked.remove("master");
            state.blocked.remove(index);
            state.cleanup_attempted.remove(index);
        }
        // Share a single initialization flight. The OS can block on user interaction
        // for an arbitrary time. Keep both state and SQLite transactions free then.
        while state.opening {
            state = self
                .ready
                .wait(state)
                .map_err(|_| anyhow!("凭据库状态异常"))?;
            ensure!(
                self.available() && self.epoch.load(Ordering::SeqCst) == epoch,
                "凭据库已锁定"
            );
        }
        ensure!(
            !state.blocked.contains("master"),
            "系统凭据库暂不可用，请解锁后手动重试"
        );
        if state.cipher.is_none() {
            use std::time::Instant;
            state.opening = true;
            drop(state);
            *self.metrics.lock().unwrap() = UnlockStatus {
                phase: Phase::Opening,
                started: Some(Instant::now()),
                ..Default::default()
            };
            let init = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<_> {
                let db = store::open(&self.path)?;
                let mut snapshot = self.status();
                ensure!(
                    self.available() && self.epoch.load(Ordering::SeqCst) == epoch,
                    "凭据库已锁定"
                );
                snapshot.phase = Phase::Unlocking;
                snapshot.started = Some(Instant::now());
                *self.metrics.lock().unwrap() = snapshot;
                let cipher =
                    Encryptor::unlock(&db, &self.provider, self.domain, &self.master_reads)?;
                Ok((db, Arc::new(cipher)))
            }))
            .unwrap_or_else(|_| Err(anyhow!("凭据库初始化失败")));
            state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
            state.opening = false;
            self.ready.notify_all();
            let mut snapshot = self.status();
            snapshot.started = None;
            let valid = self.available() && self.epoch.load(Ordering::SeqCst) == epoch;
            snapshot.phase = if !valid {
                Phase::Cold
            } else if init.is_ok() {
                Phase::Ready
            } else {
                Phase::Unavailable
            };
            *self.metrics.lock().unwrap() = snapshot;
            ensure!(valid, "凭据库已锁定");
            let (db, cipher) = init.inspect_err(|_| {
                state.blocked.insert("master".into());
            })?;
            state.db.get_or_insert(db);
            state.cipher = Some(cipher);
        }
        let mut db = state.db.take().ok_or_else(|| anyhow!("凭据库未初始化"))?;
        let result = (|| {
            let cipher = state.cipher.take().ok_or_else(|| anyhow!("凭据库已锁定"))?;
            ensure!(self.epoch.load(Ordering::SeqCst) == epoch, "凭据库已锁定");
            let out = f(&mut state, &mut db, &cipher);
            state.cipher = Some(cipher);
            out
        })();
        state.db = Some(db);
        if self.epoch.load(Ordering::SeqCst) != epoch {
            state.cipher.take();
            // A committed write must still return its ID for later cleanup.
            if result.is_err() {
                state.blocked.clear();
            }
        }
        result
    }
    /// 提交加密记录后处理旧项。
    pub fn save(&self, kind: &str, id: &str, bytes: Zeroizing<Vec<u8>>) -> Result<()> {
        let _op = self.operation(kind)?;
        self.run(None, |_, db, cipher| {
            cipher.write(db, kind, id, &bytes, false)
        })
    }
    /// 自动同步只读本地密文，缺失时不创建主密钥、不探测或清理旧系统条目。
    pub fn load_background<T>(
        &self,
        kind: &str,
        id: &str,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.read_record(kind, id, Access::Background, decode)
    }
    /// 读取绑定的记录并按需升级历史格式。
    pub fn load<T>(
        &self,
        kind: &str,
        id: &str,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.read_record(kind, id, Access::Interactive, decode)
    }
    /// 在调用方提供的校验约束下读取记录。
    pub(super) fn read_record<T>(
        &self,
        kind: &str,
        id: &str,
        access: Access,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.measured_record(kind, id, access, &mut None, decode)
    }
    /// 同时报告读取及解锁耗时。
    pub(super) fn measured_record<T>(
        &self,
        kind: &str,
        id: &str,
        access: Access,
        record_us: &mut Option<u64>,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let epoch = self.epoch.load(Ordering::SeqCst);
        let _op = self.operation(kind)?;
        let manual = access == Access::Migration;
        let background = access == Access::Background;
        let missing = || {
            if kind == "ai" {
                anyhow!("请在「设置 → 凭据安全」迁移旧版 AI 密钥")
            } else {
                anyhow!("请手动同步或在「设置 → 凭据安全」迁移旧版凭据")
            }
        };
        // 冷启动先检查引用，避免只存在旧版凭据时创建新库并弹出授权框。
        if background && self.status().phase == Phase::Cold {
            let db = store::inspect(&self.path)?.ok_or_else(missing)?;
            ensure!(
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM secrets WHERE kind=?1 AND id=?2)",
                    [kind, id],
                    |r| r.get::<_, bool>(0)
                )?,
                missing()
            );
        }
        let index = format!("{kind}/{id}");
        let active = || {
            ensure!(
                self.epoch.load(Ordering::SeqCst) == epoch && self.available(),
                "凭据库已锁定"
            );
            Ok::<_, anyhow::Error>(())
        };
        active()?;
        let record = self.run(manual.then_some(index.as_str()), |state, db, cipher| {
            active()?;
            let tick = std::time::Instant::now();
            let record = cipher.read(db, kind, id)?;
            if record.is_some() {
                *record_us = Some(tick.elapsed().as_micros() as u64);
            }
            ensure!(!background || record.is_some(), missing());
            ensure!(
                record.is_some() || !state.blocked.contains(&index),
                "旧版凭据访问已暂停，请手动重试"
            );
            Ok(record)
        })?;
        active()?;
        let (result, pending) = match record {
            Some((bytes, pending)) => (decode(&bytes)?, pending),
            None => {
                self.legacy_reads.fetch_add(1, Ordering::Relaxed);
                let bytes = self.provider.legacy(kind, id).inspect_err(|_| {
                    if let Ok(mut state) = self.inner.lock() {
                        state.blocked.insert(index.clone());
                    }
                })?;
                active()?;
                let value = decode(&bytes)?;
                self.run(None, |_, db, cipher| {
                    active()?;
                    cipher.write(db, kind, id, &bytes, true)?;
                    ensure!(
                        cipher
                            .read(db, kind, id)?
                            .is_some_and(|(v, p)| p && *v == *bytes),
                        "迁移后校验失败，旧凭据已保留"
                    );
                    Ok(())
                })?;
                (value, true)
            }
        };
        // A crash on either side of deletion leaves a verified encrypted row.
        if pending
            && !background
            && self
                .inner
                .lock()
                .map_err(|_| anyhow!("凭据库状态异常"))?
                .cleanup_attempted
                .insert(index)
        {
            active()?;
            self.cleanup_attempts.fetch_add(1, Ordering::Relaxed);
            match self.provider.remove(kind, id) {
                Ok(()) => {
                    let state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
                    state
                        .db
                        .as_ref()
                        .ok_or_else(|| anyhow!("凭据库未初始化"))?
                        .execute(
                            "UPDATE secrets SET pending=0 WHERE kind=?1 AND id=?2",
                            [kind, id],
                        )?;
                }
                Err(e) if manual => return Err(e),
                Err(_) => (),
            }
        }
        active()?;
        Ok(result)
    }
    /// 锁屏后只允许已授权的刷新任务写回轮换令牌，写入无需再次读取凭据或触发系统提示。
    pub fn rotation(&self, id: &str) -> Result<impl FnOnce(Zeroizing<Vec<u8>>) -> Result<()> + '_> {
        let cipher = self
            .inner
            .lock()
            .map_err(|_| anyhow!("凭据库状态异常"))?
            .cipher
            .clone()
            .ok_or_else(|| anyhow!("凭据库已锁定"))?;
        ensure!(self.available(), "凭据库已锁定");
        let id = id.to_owned();
        Ok(move |raw: Zeroizing<Vec<u8>>| {
            // A rotation already authorized before suspension can still finish.
            let _op = self.operations[0]
                .lock()
                .map_err(|_| anyhow!("凭据库状态异常"))?;
            let mut state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
            let db = state.db.as_mut().ok_or_else(|| anyhow!("凭据库未初始化"))?;
            ensure!(cipher.read(db, "oauth", &id)?.is_some(), "OAuth 凭据已移除");
            cipher.write(db, "oauth", &id, &raw, false)
        })
    }
    /// 清除本地记录及对应旧引用。
    pub fn remove(&self, kind: &str, id: &str) -> Result<()> {
        let _op = self.operation(kind)?;
        let mut state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
        ensure!(self.available(), "凭据库已锁定");
        if state.db.is_none() {
            state.db = Some(store::open(&self.path)?);
        }
        let db = state.db.as_ref().unwrap();
        let pending: Option<bool> = db
            .query_row(
                "SELECT pending FROM secrets WHERE kind=?1 AND id=?2",
                [kind, id],
                |r| r.get(0),
            )
            .optional()?;
        if pending != Some(false) {
            drop(state);
            self.cleanup_attempts.fetch_add(1, Ordering::Relaxed);
            self.provider.remove(kind, id)?;
            state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
        }
        let db = state.db.as_ref().ok_or_else(|| anyhow!("凭据库未初始化"))?;
        db.execute("DELETE FROM secrets WHERE kind=?1 AND id=?2", [kind, id])?;
        Ok(())
    }
}
