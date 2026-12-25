//! 使用受控替身验证本机凭据生命周期和失败恢复。
//! @author Andersen
use super::*;
/// 保持历史服务名且禁止运行中切换域。
#[test]
fn original_service_names_are_stable_and_cannot_be_rebound() {
    assert_eq!(service("mail"), "com.owl.desktop.mail");
    assert_eq!(service("oauth"), "com.owl.desktop.oauth");
    assert_eq!(service("ai"), "com.owl.desktop.ai");
    assert!(initialize("another.product").is_err());
}

/// 更换服务器后不可沿用旧凭据。
#[test]
fn never_reuse_after_server_change() {
    let mut a = Account {
        email: "one@example.com".into(),
        imap: "imap.example.com".into(),
        smtp: "smtp.example.com".into(),
    };
    let value = serde_json::to_string(&Secret {
        account: a.clone(),
        password: "mock".into(),
    })
    .unwrap();
    assert_eq!(decode(&a, value.as_bytes()).unwrap(), "mock");
    a.smtp = "other.example.com".into();
    assert!(decode(&a, value.as_bytes()).is_err());
}
/// 在受控环境验证系统凭据往返。
#[test]
#[ignore = "使用独立随机条目验证本机系统凭据库"]
fn platform_roundtrip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // Isolated random test services. Never use any real product domain.
    let domain = Box::leak(format!("test.owl.vault.{}", Uuid::new_v4()).into_boxed_str());
    configure(domain, dir.path())?;
    /// 测试结束后清理临时凭据。
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        /// 释放测试创建的系统条目。
        fn drop(&mut self) {
            if let Ok(db) = store::open(&self.0)
                && let Ok(id) =
                    db.query_row("SELECT key_id FROM vault", [], |r| r.get::<_, String>(0))
            {
                System
                    .remove("vault", &id)
                    .expect("temporary master cleanup");
            }
        }
    }
    let _cleanup = Cleanup(dir.path().join("credentials.sqlite"));
    let a = Account {
        email: "test@example.invalid".into(),
        imap: "imap.example.invalid".into(),
        smtp: "smtp.example.invalid".into(),
    };
    let fake = uuid::Uuid::new_v4().to_string();
    for kind in ["mail", "oauth", "ai"] {
        let id = Uuid::new_v4().to_string();
        let item = keyring::Entry::new(&service(kind), &id)?;
        let raw = if kind == "ai" {
            value()
        } else {
            serde_json::to_vec(&Secret {
                account: a.clone(),
                password: fake.clone(),
            })?
        };
        if cfg!(windows) && kind == "oauth" {
            item.set_secret(&raw)?;
        } else {
            item.set_password(std::str::from_utf8(&raw)?)?;
        }
        let reference = if kind == "oauth" {
            format!("oauth:{id}")
        } else {
            id.clone()
        };
        let entry = if kind == "ai" {
            inventory::Reference::Ai(Some(URL.into()), id.clone())
        } else {
            inventory::Reference::Mail(a.clone(), reference.clone())
        };
        assert_eq!(
            inventory::inspect(std::slice::from_ref(&entry))?,
            [inventory::Status::Pending]
        );
        entry.migrate()?;
        assert_eq!(
            inventory::inspect(&[entry])?,
            [inventory::Status::Encrypted]
        );
        if kind == "ai" {
            assert_eq!(ai_load(&id, URL)?, "mock-credential-456");
            ai_remove(&id)?;
        } else {
            assert_eq!(load(&a, &reference)?, fake);
            remove(&reference)?;
        }
        assert!(matches!(item.get_secret(), Err(keyring::Error::NoEntry)));
    }
    let id = save(&a, fake.clone())?;
    suspend();
    resume();
    let before = status();
    let loaded = load_background(&a, &id);
    for _ in 0..5 {
        ensure!(load_background(&a, &id)? == fake, "后台回读不一致");
    }
    let after = status();
    assert_eq!(after.master_reads - before.master_reads, 1);
    assert_eq!(after.legacy_reads, before.legacy_reads);
    assert_eq!(after.cleanup_attempts, before.cleanup_attempts);
    remove(&id)?;
    ensure!(loaded? == fake, "凭据回读不一致");
    ensure!(load(&a, &id).is_err(), "凭据未清除");
    let grant = "g".repeat(1600);
    let index = format!("oauth:{}", uuid::Uuid::new_v4());
    write_oauth(&a, &index, grant.clone())?;
    let loaded = load(&a, &index);
    remove(&index)?;
    ensure!(
        loaded? == grant && load(&a, &index).is_err(),
        "OAuth 凭据回读或清理失败"
    );
    let endpoint = "https://provider.example.invalid/v1/chat/completions";
    let index = ai_save(endpoint.into(), fake.clone())?;
    let key = ai_load(&index, endpoint);
    let wrong = ai_load(&index, "https://other.example.invalid/v1/chat/completions");
    ai_remove(&index)?;
    ensure!(key? == fake && wrong.is_err(), "API 密钥地址校验失败");
    ensure!(ai_load(&index, endpoint).is_err(), "API 密钥未清除");
    Ok(())
}

use crate::platform::Provider;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
/// 模拟操作系统的授权与清理行为。
#[derive(Default)]
struct Mock {
    /// 模拟待迁移的旧记录。
    legacy: HashMap<String, Vec<u8>>,
    /// 测试专用主密钥材料。
    master: Option<Vec<u8>>,
    /// 统计主密钥请求次数。
    reads: usize,
    /// 统计历史记录读取次数。
    legacy_reads: usize,
    /// 统计旧项清理次数。
    deletes: usize,
    /// 模拟用户拒绝读取。
    deny: bool,
    /// 模拟用户拒绝清理。
    deny_delete: bool,
}
/// 可供多个任务共享的系统存储替身。
type ProviderMock = Arc<Mutex<Mock>>;
impl Provider for ProviderMock {
    /// 创建测试专用的主密钥。
    fn create(&self, _: &str, key: &[u8]) -> Result<()> {
        let mut os = self.lock().unwrap();
        assert!(os.master.is_none());
        os.master = Some(key.to_vec());
        Ok(())
    }
    /// 记录模拟解锁次数并响应拒绝条件。
    fn master(&self, _: &str) -> Result<Zeroizing<Vec<u8>>> {
        let mut os = self.lock().unwrap();
        os.reads += 1;
        ensure!(!os.deny, "拒绝访问");
        Ok(Zeroizing::new(
            os.master.clone().ok_or_else(|| anyhow!("主密钥丢失"))?,
        ))
    }
    /// 模拟访问历史系统记录。
    fn legacy(&self, kind: &str, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        let mut os = self.lock().unwrap();
        os.legacy_reads += 1;
        ensure!(!os.deny, "拒绝访问");
        Ok(Zeroizing::new(
            os.legacy
                .get(&format!("{kind}/{id}"))
                .cloned()
                .ok_or_else(|| anyhow!("不存在"))?,
        ))
    }
    /// 验证删除请求和清理重试。
    fn remove(&self, kind: &str, id: &str) -> Result<()> {
        let mut os = self.lock().unwrap();
        os.deletes += 1;
        ensure!(!os.deny_delete, "拒绝删除");
        os.legacy.remove(&format!("{kind}/{id}"));
        Ok(())
    }
}

/// 用于验证端点绑定的测试地址。
const URL: &str = "https://example.invalid/v1";
/// 构造可辨识的邮箱凭据内容。
fn value() -> Vec<u8> {
    serde_json::to_vec(&(URL, "mock-credential-456")).unwrap()
}
/// 构造仅供测试的模型配置。
fn ai(m: &CredentialManager<ProviderMock>) -> Result<String> {
    m.load("ai", "1", |b| decode_ai(URL, b))
}

/// 跨重启验证旧凭据迁移与轮换。
#[test]
fn legacy_migration_and_rotation_across_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    let a = Account {
        email: "demo@example.invalid".into(),
        imap: "imap.invalid".into(),
        smtp: "smtp.invalid".into(),
    };
    let seed = |password: &str| {
        serde_json::to_vec(&Secret {
            account: a.clone(),
            password: password.into(),
        })
        .unwrap()
    };
    let large = "r".repeat(8192);
    os.lock().unwrap().legacy = HashMap::from([
        ("ai/1".into(), value()),
        ("mail/1".into(), seed("中文授权码")),
        ("oauth/1".into(), seed(&large)),
    ]);
    let new = || CredentialManager::new(path.clone(), "test", os.clone());
    let m = new();
    assert!(!path.exists());
    assert!(
        m.load("ai", "1", |b| decode_ai("https://other.invalid", b))
            .is_err()
    );
    assert_eq!(os.lock().unwrap().legacy.len(), 3);
    assert_eq!(ai(&m)?, "mock-credential-456");
    assert_eq!(m.load("mail", "1", |b| decode(&a, b))?, "中文授权码");
    assert_eq!(m.load("oauth", "1", |b| decode(&a, b))?, large);
    assert!(os.lock().unwrap().legacy.is_empty());
    m.save("oauth", "1", Zeroizing::new(seed("rotated")))?;
    drop(m);
    let m = new();
    assert_eq!(m.load("oauth", "1", |b| decode(&a, b))?, "rotated");
    let mut changed = a.clone();
    changed.smtp = "other.invalid".into();
    assert!(m.load("mail", "1", |b| decode(&changed, b)).is_err());
    assert_eq!(ai(&m)?, "mock-credential-456");
    assert_eq!(os.lock().unwrap().reads, 2);
    let raw = std::fs::read(&path)?;
    for text in [
        "mock-credential-456",
        "中文授权码",
        "rotated",
        URL,
        "demo@example.invalid",
    ] {
        assert!(!raw.windows(text.len()).any(|part| part == text.as_bytes()));
    }
    m.remove("ai", "1")?;
    assert!(ai(&m).is_err());
    assert_eq!(m.load("mail", "1", |b| decode(&a, b))?, "中文授权码");
    Ok(())
}
/// 合并并发解锁并限制重复弹窗。
#[test]
fn parallel_unlock_and_repeated_denial() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let os = ProviderMock::default();
    let m = CredentialManager::new(dir.path().join("db"), "test", os.clone());
    os.lock().unwrap().legacy.insert("ai/1".into(), value());
    std::thread::scope(|s| {
        for _ in 0..20 {
            s.spawn(|| assert_eq!(ai(&m).unwrap(), "mock-credential-456"));
        }
    });
    assert_eq!(os.lock().unwrap().reads, 1);
    assert_eq!(os.lock().unwrap().legacy_reads, 1);
    m.suspend();
    assert!(ai(&m).is_err());
    m.resume();
    os.lock().unwrap().deny = true;
    for _ in 0..12 {
        assert!(ai(&m).is_err());
    }
    assert_eq!(os.lock().unwrap().reads, 2);
    os.lock().unwrap().deny = false;
    m.retry(true);
    ai(&m)?;
    assert_eq!(os.lock().unwrap().reads, 3);
    Ok(())
}
/// 模拟全新进程，旧版缺项、待清理记录与并发读取均不得额外请求系统。
#[test]
fn startup_sync_reads_only_one_master_and_leaves_legacy_untouched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    let new = || CredentialManager::new(path.clone(), "test", os.clone());
    let seed = new();
    os.lock().unwrap().legacy.insert("mail/old".into(), vec![3]);
    assert!(seed.load_background("mail", "old", |_| Ok(())).is_err());
    assert!(!path.exists());
    assert!(os.lock().unwrap().master.is_none());
    for kind in ["mail", "oauth", "ai"] {
        seed.save(kind, "1", Zeroizing::new(vec![42]))?;
    }
    drop(seed);
    store::open(&path)?.execute("UPDATE secrets SET pending=1 WHERE kind='oauth'", [])?;
    os.lock().unwrap().reads = 0;
    let m = new();
    assert!(m.load_background("mail", "old", |_| Ok(())).is_err());
    assert_eq!(m.status().master_reads, 0);
    let read = |kind: &str| m.load_background(kind, "1", |v| Ok(v[0]));
    std::thread::scope(|scope| {
        for kind in ["mail", "oauth", "ai"].into_iter().cycle().take(24) {
            scope.spawn(move || assert_eq!(read(kind).unwrap(), 42));
        }
    });
    assert!(m.load_background("mail", "old", |_| Ok(())).is_err());
    let stats = m.status();
    assert_eq!(
        (
            stats.master_reads,
            stats.legacy_reads,
            stats.cleanup_attempts
        ),
        (1, 0, 0)
    );
    {
        let state = os.lock().unwrap();
        assert_eq!((state.reads, state.legacy_reads, state.deletes), (1, 0, 0));
    }
    assert_eq!(m.load("mail", "old", |v| Ok(v[0]))?, 3);
    m.load("oauth", "1", |_| Ok(()))?;
    let stats = m.status();
    assert_eq!(
        (
            stats.master_reads,
            stats.legacy_reads,
            stats.cleanup_attempts
        ),
        (1, 1, 2)
    );
    m.suspend();
    m.resume();
    assert_eq!(m.status().master_reads, 1);
    assert_eq!(read("mail")?, 42);
    assert_eq!(read("oauth")?, 42);
    assert_eq!(m.status().master_reads, 2);
    Ok(())
}
/// 中断的迁移在重启后由交互操作重试清理。
#[test]
fn interrupted_migration_retries_cleanup_only_after_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    os.lock().unwrap().legacy.insert("ai/1".into(), value());
    os.lock().unwrap().deny_delete = true;
    let new = || CredentialManager::new(path.clone(), "test", os.clone());
    let m = new();
    ai(&m)?;
    ai(&m)?;
    assert_eq!(os.lock().unwrap().deletes, 1);
    assert_eq!(os.lock().unwrap().legacy.len(), 1);
    drop(m);
    os.lock().unwrap().deny_delete = false;
    ai(&new())?;
    assert!(os.lock().unwrap().legacy.is_empty());
    assert_eq!(os.lock().unwrap().legacy_reads, 1);
    Ok(())
}
/// 损坏、缺少密钥或服务域不符时不得回退。
#[test]
fn corruption_missing_key_and_wrong_namespace_never_fall_back() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    let new = |domain| CredentialManager::new(path.clone(), domain, os.clone());
    new("test").save("ai", "1", Zeroizing::new(value()))?;
    assert!(ai(&new("different")).is_err());
    let saved = os.lock().unwrap().master.take();
    assert!(ai(&new("test")).is_err());
    assert!(os.lock().unwrap().master.is_none());
    os.lock().unwrap().master = Some(vec![9; 32]);
    assert!(ai(&new("test")).is_err());
    os.lock().unwrap().master = saved;
    ai(&new("test"))?;
    let db = store::open(&path)?;
    db.execute("UPDATE secrets SET id='2'", [])?;
    assert!(new("test").load("ai", "2", |b| decode_ai(URL, b)).is_err());
    db.execute(
        "UPDATE secrets SET id='1',payload=zeroblob(length(payload))",
        [],
    )?;
    assert!(ai(&new("test")).is_err());
    assert_eq!(os.lock().unwrap().legacy_reads, 0);
    Ok(())
}
/// 事务失败保留原记录且限制反复请求。
#[test]
fn failed_commit_keeps_original_and_denied_legacy_is_throttled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    os.lock().unwrap().legacy.insert("ai/1".into(), value());
    let m = CredentialManager::new(path.clone(), "test", os.clone());
    m.save("ai", "2", Zeroizing::new(value()))?;
    os.lock().unwrap().deny = true;
    assert!(ai(&m).is_err());
    assert!(ai(&m).is_err());
    assert_eq!(os.lock().unwrap().legacy_reads, 1);
    os.lock().unwrap().deny = false;
    m.retry(true);
    let db = store::open(&path)?;
    db.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON secrets BEGIN SELECT RAISE(ABORT,'test'); END;",
    )?;
    assert!(ai(&m).is_err());
    assert_eq!(os.lock().unwrap().legacy.len(), 1);
    db.execute_batch("DROP TRIGGER fail")?;
    ai(&m)?;
    assert!(os.lock().unwrap().legacy.is_empty());
    Ok(())
}

/// 允许已授权轮换完成但不能恢复已删除记录。
#[test]
fn rotated_token_can_finish_during_lock_but_cannot_restore_a_deleted_record() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let os = ProviderMock::default();
    let m = CredentialManager::new(dir.path().join("db"), "test", os.clone());
    m.save("oauth", "token", Zeroizing::new(vec![1]))?;
    let rotate = m.rotation("token")?;
    m.suspend();
    rotate(Zeroizing::new(vec![2]))?;
    assert!(m.rotation("token").is_err());
    assert_eq!(os.lock().unwrap().reads, 1);
    m.resume();
    assert_eq!(m.load("oauth", "token", |v| Ok(v[0]))?, 2);
    let rotate = m.rotation("token")?;
    m.remove("oauth", "token")?;
    assert!(rotate(Zeroizing::new(vec![3])).is_err());
    Ok(())
}

/// 被动检查不请求授权且清理可以续作。
#[test]
fn settings_inspection_is_passive_and_manual_cleanup_is_resumable() -> Result<()> {
    use inventory::{Reference, Status::*, inspect_with};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    let m = CredentialManager::new(path.clone(), "test", os.clone());
    let id = Uuid::new_v4().to_string();
    let entry = Reference::Ai(Some(URL.into()), id.clone());
    let broken = Reference::Ai(None, id.clone());
    let inspect = || inspect_with(&m, &[entry.clone(), broken.clone()]);
    assert_eq!(inspect()?, [Pending, Invalid]);
    assert!(!path.exists());
    assert!(os.lock().unwrap().master.is_none());
    os.lock()
        .unwrap()
        .legacy
        .insert(format!("ai/{id}"), value());
    os.lock().unwrap().deny = true;
    assert!(entry.migrate_with(&m).is_err());
    assert_eq!(inspect()?, [Pending, Invalid]);
    assert_eq!(os.lock().unwrap().reads, 1);
    os.lock().unwrap().deny = false;
    os.lock().unwrap().deny_delete = true;
    assert!(entry.migrate_with(&m).is_err());
    assert_eq!(inspect()?, [Cleanup, Invalid]);
    assert_eq!(os.lock().unwrap().legacy.len(), 1);
    os.lock().unwrap().deny_delete = false;
    entry.migrate_with(&m)?;
    assert_eq!(inspect()?, [Encrypted, Invalid]);
    entry.migrate_with(&m)?;
    m.suspend();
    assert_eq!(inspect()?, [Encrypted, Invalid]);
    assert!(entry.migrate_with(&m).is_err());
    let state = os.lock().unwrap();
    assert_eq!((state.reads, state.legacy_reads, state.deletes), (2, 1, 2));
    assert!(state.legacy.is_empty());
    Ok(())
}

/// 手动迁移校验绑定并拒绝异常结构。
#[test]
fn settings_migration_checks_binding_and_never_falls_back_on_bad_schema() -> Result<()> {
    use inventory::{Reference, Status::*, inspect_with};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    let m = CredentialManager::new(path.clone(), "test", os.clone());
    let a = Account {
        email: "test@example.invalid".into(),
        ..Account::default()
    };
    let mut entries = vec![];
    for kind in ["mail", "oauth"] {
        let id = Uuid::new_v4().to_string();
        os.lock().unwrap().legacy.insert(
            format!("{kind}/{id}"),
            encode(&a, "fixture".into())?.to_vec(),
        );
        let reference = if kind == "oauth" {
            format!("oauth:{id}")
        } else {
            id
        };
        let wrong = Reference::Mail(Account::default(), reference.clone());
        assert!(wrong.migrate_with(&m).is_err());
        assert_eq!(os.lock().unwrap().legacy.len(), 1);
        let entry = Reference::Mail(a.clone(), reference);
        entry.migrate_with(&m)?;
        entries.push(entry);
    }
    assert_eq!(inspect_with(&m, &entries)?, [Encrypted, Encrypted]);
    store::open(&path)?.execute_batch("PRAGMA user_version=2")?;
    assert!(inspect_with(&m, &entries).is_err());
    assert_eq!(os.lock().unwrap().deletes, 2);
    Ok(())
}

/// 模拟邮件凭据提示框持续打开至模型凭据读取完成，全程不访问系统钥匙串。
struct PausedMail {
    /// 模拟系统授权的共享状态。
    os: ProviderMock,
    /// 通知测试线程操作已进入等待。
    entered: std::sync::mpsc::Sender<()>,
    /// 允许等待中的系统调用完成。
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    /// 控制旧凭据清理的时机。
    cleanup: bool,
    /// 是否延迟主密钥解锁。
    pause_unlock: bool,
}
impl PausedMail {
    /// 等待测试线程明确释放。
    fn wait(&self) -> Result<()> {
        self.entered.send(())?;
        self.release
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))?;
        Ok(())
    }
}
impl Provider for PausedMail {
    /// 通过系统替身创建测试记录。
    fn create(&self, id: &str, key: &[u8]) -> Result<()> {
        self.os.create(id, key)
    }
    /// 模拟延迟返回的解锁结果。
    fn master(&self, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        if self.pause_unlock {
            self.wait()?;
        }
        self.os.master(id)
    }
    /// 模拟等待用户同意的旧项读取。
    fn legacy(&self, kind: &str, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        if !self.cleanup && kind == "mail" {
            self.wait()?;
        }
        self.os.legacy(kind, id)
    }
    /// 模拟等待用户确认的清理请求。
    fn remove(&self, kind: &str, id: &str) -> Result<()> {
        if self.cleanup && kind == "mail" {
            self.wait()?;
        }
        self.os.remove(kind, id)
    }
}

/// 邮箱授权等待不能阻塞模型密钥操作。
#[test]
fn mail_prompt_does_not_hold_up_ai() -> Result<()> {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    for cleanup in [false, true] {
        let dir = tempfile::tempdir()?;
        let os = ProviderMock::default();
        os.lock().unwrap().legacy.insert("mail/2".into(), vec![42]);
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let m = CredentialManager::new(
            dir.path().join("db"),
            "test",
            PausedMail {
                pause_unlock: false,
                os: os.clone(),
                entered,
                release: Mutex::new(wait),
                cleanup,
            },
        );
        m.save("ai", "1", Zeroizing::new(value()))?;
        std::thread::scope(|scope| -> Result<()> {
            let mail = scope.spawn(|| m.load("mail", "2", |v| Ok(v[0])));
            started.recv_timeout(Duration::from_secs(2))?;
            let (done, recv) = mpsc::channel();
            let now = Instant::now();
            let reader = &m;
            scope.spawn(move || {
                let _ = done.send(reader.load("ai", "1", |v| decode_ai(URL, v)));
            });
            let ai = recv.recv_timeout(Duration::from_secs(1));
            eprintln!(
                "mail cleanup={cleanup} AI ready={} elapsed={:?}",
                ai.is_ok(),
                now.elapsed()
            );
            release.send(())?;
            assert_eq!(mail.join().unwrap()?, 42);
            assert_eq!(ai??, "mock-credential-456");
            Ok(())
        })?;
        assert_eq!(os.lock().unwrap().reads, 1);
    }
    Ok(())
}

/// 锁屏后丢弃尚未完成的旧项读取。
#[test]
fn locking_during_legacy_prompt_invalidates_pending_read() -> Result<()> {
    use std::sync::mpsc;
    let dir = tempfile::tempdir()?;
    let os = ProviderMock::default();
    os.lock().unwrap().legacy.insert("mail/2".into(), vec![42]);
    let (entered, started) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let m = CredentialManager::new(
        dir.path().join("db"),
        "test",
        PausedMail {
            pause_unlock: false,
            os: os.clone(),
            entered,
            release: Mutex::new(wait),
            cleanup: false,
        },
    );
    std::thread::scope(|scope| -> Result<()> {
        let mail = scope.spawn(|| m.load("mail", "2", |v| Ok(v[0])));
        started.recv_timeout(std::time::Duration::from_secs(2))?;
        m.suspend();
        m.resume();
        release.send(())?;
        assert!(mail.join().unwrap().is_err());
        Ok(())
    })?;
    assert!(os.lock().unwrap().legacy.contains_key("mail/2"));
    assert_eq!(
        store::open(&dir.path().join("db"))?.query_row(
            "SELECT COUNT(*) FROM secrets",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    Ok(())
}

/// 等待系统授权时释放状态锁且锁屏后结果失效。
#[test]
fn unlock_flight_does_not_hold_state_and_cannot_survive_lock() -> Result<()> {
    use std::sync::mpsc;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let os = ProviderMock::default();
    CredentialManager::new(path.clone(), "test", os.clone()).save(
        "ai",
        "1",
        Zeroizing::new(value()),
    )?;
    let (entered, started) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let m = CredentialManager::new(
        path,
        "test",
        PausedMail {
            os,
            entered,
            release: Mutex::new(wait),
            cleanup: false,
            pause_unlock: true,
        },
    );
    std::thread::scope(|scope| -> Result<()> {
        let task = scope.spawn(|| m.load_background("ai", "1", |_| Ok(())));
        started.recv_timeout(std::time::Duration::from_secs(2))?;
        assert_eq!(m.status().phase, Phase::Unlocking);
        m.remove("oauth", "other")?;
        m.suspend();
        assert_eq!(m.status().phase, Phase::Locked);
        m.resume();
        release.send(())?;
        assert!(task.join().unwrap().is_err());
        assert_eq!(m.status().phase, Phase::Cold);
        Ok(())
    })
}
