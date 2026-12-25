//! 仅维护正式客户端自己创建的更新文件。磁盘记录不能指定目录或任意文件名。
//! @author Andersen
use super::*;
use serde::Serialize;
use std::{
    fs::{self, Metadata},
    path::Path,
};

/// 按最后一次写入计时，未完成下载和取消安装至少保留一天。
const EXPIRES: Duration = Duration::from_secs(86400);
/// 专用目录中的登记文件也是下载存活锁。
const RECEIPT: &str = "owl-download-v1.json";
/// 未验证的内容不使用可执行文件扩展名。
const PART: &str = "download.part";

/// 只有通过归属检查的下载才参与统计，单位为字节。
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub struct CacheUsage {
    /// 已下载的安装包，包含使用中的文件。
    pub packages: u64,
    /// 中断或仍在写入的文件。
    pub partial: u64,
    /// 当前可以回收的文件大小。
    pub reclaimable: u64,
    /// 本次实际移除的文件大小。
    pub removed: u64,
    /// 权限异常、未知文件或损坏记录均保留原样。
    pub skipped: usize,
}

/// 不把来自磁盘的字符串直接用作路径。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    /// 随机目录名，防止误用复制的记录。
    directory: String,
    /// 目标稳定版本。
    version: String,
    /// 下载文件的卷及文件编号。
    id: (u64, u64),
    /// 成品的预期长度。
    size: u64,
    /// 成品的预期摘要。
    hash: String,
}

/// 拒绝符号链接和 Windows 目录联接，避免跨入其他数据目录。
pub(super) fn plain(path: &Path, dir: bool) -> Result<Metadata> {
    let m = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(m.file_attributes() & 0x400 == 0, "跳过重解析点");
    }
    ensure!(if dir { m.is_dir() } else { m.is_file() }, "路径类型异常");
    Ok(m)
}

/// 限制为当前用户、单一链接的普通文件。
#[cfg(unix)]
pub(super) fn identity(file: &File) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    // SAFETY: geteuid 只查询当前进程的有效用户编号。
    ensure!(
        m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() },
        "文件归属异常"
    );
    Ok((m.dev(), m.ino()))
}

/// 读取句柄标识，拒绝多重硬链接及重解析点。
#[cfg(windows)]
pub(super) fn identity(file: &File) -> Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file 在调用期间存活，info 是可写的完整结构体。
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0,
        "无法读取文件标识"
    );
    ensure!(
        info.nNumberOfLinks == 1 && info.dwFileAttributes & 0x400 == 0,
        "文件归属异常"
    );
    Ok((
        info.dwVolumeSerialNumber as u64,
        ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
    ))
}

/// 不使用邮箱、下载目录或用户配置的存储路径。
fn root() -> PathBuf {
    std::env::temp_dir().join("com.owl.desktop.updates-v1")
}

/// 只接受本模块产生的随机目录格式。
pub(super) fn valid_dir(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|s| s.len() == 16 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

/// 生命周期覆盖下载、校验、等待用户确认和安装准备。
pub(super) struct Download {
    /// 唯一工作目录。
    path: PathBuf,
    /// 保持共享锁，清理任务必须取得独占锁。
    lease: Option<File>,
    /// 仅 Windows 安装器接管之后留待下一次回收。
    handed_off: bool,
}

impl Download {
    /// 创建仅用于当前应用的私有缓存目录。
    pub(super) fn start(update: &Update) -> Result<(Self, File)> {
        let root = root();
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if let Err(e) = builder.create(&root) {
            ensure!(
                e.kind() == std::io::ErrorKind::AlreadyExists,
                "无法创建升级缓存"
            );
        }
        Self::create(&root, update)
    }

    /// 先记录身份再写入网络数据。放弃递归删除，目录中意外增加的文件必须保留。
    pub(super) fn create(root: &Path, update: &Update) -> Result<(Self, File)> {
        plain(root, true)?;
        let path = tempfile::Builder::new()
            .prefix("job-")
            .rand_bytes(16)
            .tempdir_in(root)?
            .keep();
        let file = File::create_new(path.join(PART))?;
        let mut lease = File::create_new(path.join(RECEIPT))?;
        let receipt = Receipt {
            directory: path.file_name().unwrap().to_string_lossy().into_owned(),
            version: update.version(),
            id: identity(&file)?,
            size: update.size,
            hash: update.hash.clone(),
        };
        serde_json::to_writer(&mut lease, &receipt)?;
        lease.sync_all()?;
        lease.try_lock_shared()?;
        Ok((
            Self {
                path,
                lease: Some(lease),
                handed_off: false,
            },
            file,
        ))
    }

    /// 校验后才启用安装程序的正式扩展名，不覆盖已有文件。
    pub(super) fn finish(&self, update: &Update) -> Result<()> {
        verify_file(File::open(self.path.join(PART))?, update.size, &update.hash)?;
        let dest = self.path.join(&update.name);
        ensure!(
            dest.symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "安装包路径已占用"
        );
        // 同卷硬链接以原子方式拒绝同名目标，移除临时名称后才允许交付。
        let part = self.path.join(PART);
        fs::hard_link(&part, &dest)?;
        fs::remove_file(part)?;
        Ok(())
    }

    /// 返回唯一下载目录。
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Windows 安装期间不可移除可执行文件。
    #[cfg(any(windows, test))]
    pub(super) fn keep(mut self) {
        self.handed_off = true;
    }
}

impl Drop for Download {
    /// 仅回收本任务自己的下载。删除失败交给下次启动再检查。
    fn drop(&mut self) {
        drop(self.lease.take());
        if !self.handed_off {
            let _ = visit(&self.path, Mode::Release, &mut CacheUsage::default());
        }
    }
}

/// 只读统计、按到期规则清理、当前下载持有者主动释放。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// 仅读取元数据。
    Inspect,
    /// 跳过未到期或正在使用的文件。
    Sweep,
    /// 任务失败、用户放弃或安装准备完成。
    Release,
}

/// 检查目录是否有额外内容，拒绝异名文件、嵌套目录、链接及重复载荷。
fn payload(dir: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut found = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let key = entry.file_name();
        if key == RECEIPT {
            continue;
        }
        ensure!(
            found.is_none() && (key == PART || key == name),
            "目录含未知文件"
        );
        plain(&entry.path(), false)?;
        found = Some(entry.path());
    }
    Ok(found)
}

/// 统计或逐文件回收。拒绝损坏记录，不把占用中的文件计入可清理容量。
fn visit(dir: &Path, mode: Mode, usage: &mut CacheUsage) -> Result<()> {
    plain(dir.parent().context("缺少缓存根目录")?, true)?;
    plain(dir, true)?;
    let marker = dir.join(RECEIPT);
    ensure!(plain(&marker, false)?.len() <= 1024, "更新记录过大");
    let mut lock = File::open(&marker)?;
    let marker_id = identity(&lock)?;
    let idle = lock.try_lock().is_ok();
    let record: Receipt = serde_json::from_reader((&mut lock).take(1025))?;
    ensure!(
        valid_dir(&record.directory, "job-") && dir.file_name() == Some(record.directory.as_ref()),
        "目录不匹配"
    );
    let version = Version::parse(&record.version)?;
    ensure!(
        version.pre.is_empty()
            && version.build.is_empty()
            && (1..=MAX_SIZE).contains(&record.size)
            && record.hash.len() == 64
            && record.hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "更新记录无效"
    );
    let name = format!("Owl-v{version}-{}", suffix()?);
    if let Some(path) = payload(dir, &name)? {
        let meta = plain(&path, false)?;
        let partial = path.ends_with(PART);
        ensure!(meta.len() <= record.size, "文件大小异常");
        let file = File::open(&path)?;
        ensure!(identity(&file)? == record.id, "文件已替换");
        if partial {
            usage.partial += meta.len();
        } else {
            usage.packages += meta.len();
        }
        let installed = !partial && version <= Version::parse(env!("CARGO_PKG_VERSION"))?;
        let expired = meta.modified()?.elapsed().is_ok_and(|t| t >= EXPIRES);
        if !idle || !(mode == Mode::Release || installed || expired) {
            return Ok(());
        }
        if !partial {
            ensure!(meta.len() == record.size, "安装包不完整");
            verify_file(file, record.size, &record.hash)?;
        } else {
            drop(file);
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Windows 安装器若仍在运行，独占打开会失败，本次跳过。
            options.share_mode(0);
        }
        let current = options.open(&path)?;
        ensure!(identity(&current)? == record.id, "文件已改变");
        current.try_lock()?;
        usage.reclaimable += meta.len();
        if mode == Mode::Inspect {
            return Ok(());
        }
        drop(current);
        plain(dir, true)?;
        plain(&path, false)?;
        ensure!(identity(&File::open(&path)?)? == record.id, "文件已改变");
        fs::remove_file(&path)?;
        usage.removed += meta.len();
    }
    if idle && mode != Mode::Inspect {
        drop(lock);
        plain(&marker, false)?;
        ensure!(identity(&File::open(&marker)?)? == marker_id, "记录已改变");
        fs::remove_file(marker)?;
        fs::remove_dir(dir)?;
    }
    Ok(())
}

/// 不枚举系统临时目录，仅在已知根目录内检查登记的直接子项。
fn scan(root: &Path, mode: Mode) -> Result<CacheUsage> {
    let mut usage = CacheUsage::default();
    if root
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(usage);
    }
    plain(root, true)?;
    for item in fs::read_dir(root)? {
        let entry = item?;
        if valid_dir(&entry.file_name().to_string_lossy(), "job-")
            && visit(&entry.path(), mode, &mut usage).is_err()
        {
            usage.skipped += 1;
        }
    }
    Ok(usage)
}

/// 供存储面板在后台读取，不触发删除。
pub fn cache_usage() -> Result<CacheUsage> {
    scan(&root(), Mode::Inspect)
}

/// 自动与手动清理使用相同的保守边界。
pub fn clean_cache() -> Result<CacheUsage> {
    scan(&root(), Mode::Sweep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    /// 测试只在独立目录中创建无执行能力的三个字节，永远不读取真实缓存。
    fn fixture(root: &Path, version: &str, partial: bool) -> Result<(Download, PathBuf)> {
        let update = Update {
            version: Version::parse(version)?,
            size: 3,
            hash: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            name: format!("Owl-v{version}-{}", suffix()?),
        };
        let (dir, mut file) = Download::create(root, &update)?;
        file.write_all(if partial { b"ab" } else { b"abc" })?;
        drop(file);
        if !partial {
            dir.finish(&update)?;
        }
        let path = dir.path.join(if partial { PART } else { &update.name });
        Ok((dir, path))
    }

    /// 使用中的下载、候选新版和未满一天的断点不能被手动或自动清理。
    #[test]
    fn protects_active_and_recent_jobs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let (installed, old) = fixture(root, "0.1.0", false)?;
        let (future, new) = fixture(root, "999.0.0", false)?;
        let (active, part) = fixture(root, "0.1.0", true)?;
        let (abandoned, recent) = fixture(root, "0.1.0", true)?;
        let expire = |p: &Path| -> Result<()> {
            File::options()
                .write(true)
                .open(p)?
                .set_modified(SystemTime::now() - EXPIRES - Duration::from_secs(60))?;
            Ok(())
        };
        expire(&part)?;
        abandoned.keep();
        future.keep();
        let usage = scan(root, Mode::Sweep)?;
        assert_eq!((usage.packages, usage.partial, usage.removed), (6, 4, 0));
        installed.keep();
        assert_eq!(scan(root, Mode::Inspect)?.reclaimable, 3);
        assert!(old.exists());
        assert_eq!(scan(root, Mode::Sweep)?.removed, 3);
        assert!(!old.exists() && part.exists() && recent.exists() && new.exists());
        active.keep();
        expire(&new)?;
        assert_eq!(scan(root, Mode::Sweep)?.removed, 5);
        assert!(recent.exists() && !part.exists() && !new.exists());
        assert_eq!(scan(root, Mode::Sweep)?.removed, 0);
        Ok(())
    }

    /// 夹带用户数据、替换内容、损坏或缺失记录时不删除任何文件。
    #[test]
    fn unknown_and_changed_files_survive() -> Result<()> {
        let root = tempfile::tempdir()?;
        for name in [
            "mail.sqlite",
            "credentials.sqlite",
            "draft.eml",
            "attachments",
            "storage.json",
            "Owl.zip",
        ] {
            let (dir, path) = fixture(root.path(), "0.1.0", false)?;
            let user = dir.path.join(name);
            fs::write(&user, b"user data")?;
            drop(dir);
            scan(root.path(), Mode::Sweep)?;
            assert!(path.exists());
            assert_eq!(fs::read(user)?, b"user data");
        }
        let (dir, tampered) = fixture(root.path(), "0.1.0", false)?;
        dir.keep();
        fs::write(&tampered, b"bad")?;
        let (dir, unknown) = fixture(root.path(), "0.1.0", false)?;
        let marker = dir.path.join(RECEIPT);
        dir.keep();
        fs::write(&marker, b"{}")?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.skipped, 8);
        fs::remove_file(marker)?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.removed, 0);
        assert_eq!(fs::read(tampered)?, b"bad");
        assert!(unknown.exists());
        Ok(())
    }

    /// 活动安装器、硬链接和同名替换文件不得被清除。
    #[test]
    fn locked_and_replaced_files_survive() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (dir, path) = fixture(root.path(), "0.1.0", false)?;
        dir.keep();
        let lock = File::open(&path)?;
        lock.try_lock()?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.removed, 0);
        drop(lock);
        let copy = root.path().join("manual.exe");
        fs::hard_link(&path, &copy)?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.removed, 0);
        fs::remove_file(&path)?;
        fs::write(&path, b"abc")?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.removed, 0);
        assert!(path.exists() && copy.exists());
        Ok(())
    }

    /// 目录与文件链接均不得把清理范围引向下载目录。
    #[cfg(unix)]
    #[test]
    fn never_follows_links() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let (dir, path) = fixture(root.path(), "0.1.0", false)?;
        let elsewhere = tempfile::tempdir()?;
        let link = elsewhere.path().join(dir.path.file_name().unwrap());
        symlink(&dir.path, &link)?;
        dir.keep();
        assert_eq!(scan(elsewhere.path(), Mode::Sweep)?.removed, 0);
        let user = elsewhere.path().join("manual.dmg");
        fs::rename(&path, &user)?;
        symlink(&user, &path)?;
        assert_eq!(scan(root.path(), Mode::Sweep)?.removed, 0);
        assert!(path.is_symlink() && user.exists());
        Ok(())
    }
}
