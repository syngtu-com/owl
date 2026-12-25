//! Independent of mail.sqlite. The application holds the initial directory's
//! exclusive instance lock, even when the mail store moves.
//! @author Andersen
use super::platform::Provider;
use anyhow::{Result, anyhow, ensure};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

/// 规范化并核对凭据数据库文件位置。
fn canonical_file(path: &Path) -> Result<std::path::PathBuf> {
    // macOS exposes the temporary directory through /var -> /private/var.
    // Resolve the parent only, keeping NOFOLLOW for the credential file.
    let path = path
        .parent()
        .ok_or_else(|| anyhow!("无效的凭据目录"))?
        .canonicalize()?
        .join(
            path.file_name()
                .ok_or_else(|| anyhow!("无效的凭据文件名"))?,
        );
    ensure!(!path.is_symlink(), "凭据文件不能为符号链接");
    Ok(path)
}

/// 设置页统计记录时不得新建或解锁凭据库。
pub(super) fn inspect(path: &Path) -> Result<Option<Connection>> {
    let path = canonical_file(path)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    use rusqlite::OpenFlags as F;
    let db = Connection::open_with_flags(
        path,
        F::SQLITE_OPEN_READ_ONLY | F::SQLITE_OPEN_NO_MUTEX | F::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    ensure!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 1,
        "本机凭据库版本不兼容"
    );
    ensure!(
        db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM vault WHERE version<>1)
        AND (EXISTS(SELECT 1 FROM vault WHERE singleton=1) OR NOT EXISTS(SELECT 1 FROM secrets))",
            [],
            |r| r.get::<_, bool>(0)
        )?,
        "主密钥元数据异常"
    );
    Ok(Some(db))
}

/// 打开专用数据库并验证结构。
pub(super) fn open(path: &Path) -> Result<Connection> {
    let path = canonical_file(path)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(&path)?;
    let db = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON; PRAGMA synchronous=FULL;",
    )?;
    match db.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0))?{
        0=>db.execute_batch("BEGIN IMMEDIATE;
            CREATE TABLE vault(singleton INTEGER PRIMARY KEY CHECK(singleton=1), key_id TEXT NOT NULL, version INTEGER NOT NULL, proof BLOB NOT NULL);
            CREATE TABLE secrets(kind TEXT NOT NULL,id TEXT NOT NULL, version INTEGER NOT NULL, payload BLOB NOT NULL, pending INTEGER NOT NULL, PRIMARY KEY(kind,id));
            PRAGMA user_version=1; COMMIT;")?,
        1=>(),
        _=>anyhow::bail!("本机凭据库版本不兼容，请更新 Owl"),
    }
    Ok(db)
}

/// 负责本机记录的加密读写。
pub(super) struct Encryptor {
    /// 已解锁的加密实例。
    cipher: XChaCha20Poly1305,
    /// 记录所属的应用上下文。
    context: String,
}
impl Encryptor {
    /// 通过系统提供的主密钥准备读写。
    pub fn unlock(
        db: &Connection,
        provider: &dyn Provider,
        domain: &str,
        reads: &std::sync::atomic::AtomicU64,
    ) -> Result<Self> {
        let info = db
            .query_row(
                "SELECT key_id,version,proof FROM vault WHERE singleton=1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                    ))
                },
            )
            .optional()?;
        let (id, proof) = match info {
            Some((id, 1, proof)) => (id, Some(proof)),
            Some(_) => anyhow::bail!("主密钥版本不兼容"),
            None => {
                ensure!(
                    !db.query_row("SELECT EXISTS(SELECT 1 FROM secrets)", [], |r| r
                        .get::<_, bool>(0))?,
                    "凭据库缺少主密钥标识，已保留原始数据"
                );
                (Uuid::new_v4().to_string(), None)
            }
        };
        let from_key = |key: &[u8]| -> Result<Self> {
            Ok(Self {
                cipher: XChaCha20Poly1305::new_from_slice(key)
                    .map_err(|_| anyhow!("主密钥长度无效"))?,
                context: format!("{domain}/{id}/key-v1"),
            })
        };
        let proof = match proof {
            Some(proof) => proof,
            None => {
                let mut initial = Zeroizing::new([0u8; 32]);
                getrandom::fill(&mut initial[..]).map_err(|_| anyhow!("无法生成本机主密钥"))?;
                let proof = from_key(&initial[..])?.encrypt("proof", "", &[])?;
                provider.create(&id, &initial[..])?;
                // Remember the ID before the first OS read, which may be cancelled.
                // Only the empty proof exists until the stored key is verified.
                db.execute("INSERT INTO vault VALUES (1,?1,1,?2)", params![id, proof])?;
                proof
            }
        };
        reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let key = provider.master(&id)?;
        let this = from_key(&key)?;
        this.decrypt("proof", "", &proof)?;
        Ok(this)
    }
    /// 绑定服务域、记录类型和标识。
    fn aad(&self, kind: &str, id: &str) -> String {
        format!("{}/record-v1/{kind}/{id}", self.context)
    }
    /// 将凭据内容封装为密文记录。
    fn encrypt(&self, kind: &str, id: &str, msg: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = XNonce::default();
        getrandom::fill(&mut nonce).map_err(|_| anyhow!("无法生成凭据随机数"))?;
        let data = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg,
                    aad: self.aad(kind, id).as_bytes(),
                },
            )
            .map_err(|_| anyhow!("凭据加密失败"))?;
        let mut out = nonce.to_vec();
        out.extend(data);
        Ok(out)
    }
    /// 仅对绑定信息一致的记录恢复内容。
    fn decrypt(&self, kind: &str, id: &str, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (nonce, msg) = bytes
            .split_first_chunk::<24>()
            .ok_or_else(|| anyhow!("凭据记录不完整"))?;
        self.cipher
            .decrypt(
                &XNonce::from(*nonce),
                Payload {
                    msg,
                    aad: self.aad(kind, id).as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| anyhow!("本机凭据校验失败，已保留原始记录"))
    }
    /// 读取并校验指定凭据。
    pub fn read(
        &self,
        db: &Connection,
        kind: &str,
        id: &str,
    ) -> Result<Option<(Zeroizing<Vec<u8>>, bool)>> {
        db.query_row(
            "SELECT version,payload,pending FROM secrets WHERE kind=?1 AND id=?2",
            [kind, id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()?
        .map(|(v, data, pending)| {
            ensure!(v == 1, "凭据记录版本不兼容");
            Ok((self.decrypt(kind, id, &data)?, pending))
        })
        .transpose()
    }
    /// 写入持久化的加密记录。
    pub fn write(
        &self,
        db: &mut Connection,
        kind: &str,
        id: &str,
        bytes: &[u8],
        migration: bool,
    ) -> Result<()> {
        let payload = self.encrypt(kind, id, bytes)?;
        let tx = db.transaction()?;
        tx.execute(
            "INSERT INTO secrets VALUES (?1,?2,1,?3,?4)
            ON CONFLICT(kind,id) DO UPDATE SET payload=excluded.payload WHERE secrets.version=1",
            params![kind, id, payload, migration],
        )?;
        ensure!(
            self.read(&tx, kind, id)?
                .is_some_and(|(v, _)| v[..] == *bytes),
            "凭据写入校验失败"
        );
        tx.commit()?;
        Ok(())
    }
}
