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

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Cold,
    Opening,
    Unlocking,
    Ready,
    Locked,
    Unavailable,
}
#[derive(Default, Clone, Copy)]
pub struct UnlockStatus {
    pub phase: Phase,
    pub database_ms: u64,
    pub unlock_ms: u64,
    started: Option<std::time::Instant>,
}

#[derive(Default)]
struct State {
    opening: bool,
    db: Option<Connection>,
    cipher: Option<Arc<Encryptor>>,
    epoch: u64,
    retry: [u64; 2],
    blocked: HashSet<String>,
    cleanup_attempted: HashSet<String>,
}

// Only key store and local database work is serialized. Network operations
// never hold this mutex. UI actions only touch atomics.
pub(super) struct CredentialManager<P> {
    pub(super) path: PathBuf,
    domain: &'static str,
    provider: P,
    // Acquire the family gate before inner. Only the initial master unlock
    // must serialize both families. Legacy OS dialogs never hold inner.
    operations: [Mutex<()>; 2],
    inner: Mutex<State>,
    ready: std::sync::Condvar,
    metrics: Mutex<UnlockStatus>,
    retry: [AtomicU64; 2],
    suspended: AtomicBool,
    epoch: AtomicU64,
}
impl<P: Provider> CredentialManager<P> {
    pub fn new(path: PathBuf, domain: &'static str, provider: P) -> Self {
        Self {
            path,
            domain,
            provider,
            operations: Default::default(),
            inner: Mutex::default(),
            ready: Default::default(),
            metrics: Default::default(),
            retry: Default::default(),
            suspended: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        }
    }
    fn operation(&self, kind: &str) -> Result<std::sync::MutexGuard<'_, ()>> {
        let guard = self.operations[usize::from(kind == "ai")]
            .lock()
            .map_err(|_| anyhow!("凭据库状态异常"))?;
        ensure!(self.available(), "凭据库已锁定");
        Ok(guard)
    }
    pub fn retry(&self, ai: bool) {
        self.retry[ai as usize].fetch_add(1, Ordering::SeqCst);
    }
    pub fn suspend(&self) {
        self.suspended.store(true, Ordering::SeqCst);
        self.epoch.fetch_add(1, Ordering::SeqCst);
        *self.metrics.lock().unwrap() = UnlockStatus::default();
        if let Ok(mut state) = self.inner.try_lock() {
            state.cipher.take();
        }
    }
    pub fn resume(&self) {
        self.suspended.store(false, Ordering::SeqCst);
    }
    pub fn available(&self) -> bool {
        !self.suspended.load(Ordering::SeqCst)
    }
    pub fn status(&self) -> UnlockStatus {
        let mut snapshot = *self.metrics.lock().unwrap();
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
    pub fn warm(&self) -> Result<()> {
        self.run(None, |_, _, _| Ok(()))
    }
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
                let cipher = Encryptor::unlock(&db, &self.provider, self.domain)?;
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
    pub fn save(&self, kind: &str, id: &str, bytes: Zeroizing<Vec<u8>>) -> Result<()> {
        let _op = self.operation(kind)?;
        self.run(None, |_, db, cipher| {
            cipher.write(db, kind, id, &bytes, false)
        })
    }
    pub fn load<T>(
        &self,
        kind: &str,
        id: &str,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.read_record(kind, id, false, decode)
    }
    pub(super) fn read_record<T>(
        &self,
        kind: &str,
        id: &str,
        manual: bool,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.measured_record(kind, id, manual, &mut None, decode)
    }
    pub(super) fn measured_record<T>(
        &self,
        kind: &str,
        id: &str,
        manual: bool,
        record_us: &mut Option<u64>,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let epoch = self.epoch.load(Ordering::SeqCst);
        let _op = self.operation(kind)?;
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
            && self
                .inner
                .lock()
                .map_err(|_| anyhow!("凭据库状态异常"))?
                .cleanup_attempted
                .insert(index)
        {
            active()?;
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
    // Only an already-authorized refresh may finish writing a rotated token
    // after screen lock. No new reads or OS prompts are needed for this write.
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
            self.provider.remove(kind, id)?;
            state = self.inner.lock().map_err(|_| anyhow!("凭据库状态异常"))?;
        }
        let db = state.db.as_ref().ok_or_else(|| anyhow!("凭据库未初始化"))?;
        db.execute("DELETE FROM secrets WHERE kind=?1 AND id=?2", [kind, id])?;
        Ok(())
    }
}
