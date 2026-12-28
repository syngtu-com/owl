//! 只读挂载 DMG，验证应用标识与签名，在同卷原子替换。
//! @author Andersen
use super::*;
use std::{
    ffi::CString,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    process::Command,
};
use tempfile::TempDir;

/// 只读复制 Owl.app，任何异常均先尝试卸载，不递归清理仍在挂载的目录。
fn copy_app(image: &Path, dest: &Path) -> Result<()> {
    let root = tempfile::tempdir()?;
    let mount = root.path().join("volume");
    let status = Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(image)
        .status()?;
    ensure!(status.success(), "无法挂载更新镜像");
    let copy = Command::new("/usr/bin/ditto")
        .arg(mount.join("Owl.app"))
        .arg(dest)
        .status();
    if !Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .status()
        .is_ok_and(|s| s.success())
    {
        let _ = root.keep();
        anyhow::bail!("无法卸载更新镜像");
    }
    ensure!(copy?.success(), "复制应用失败");
    Ok(())
}

/// 确认安装器内容与本次发行匹配。临时签名仅用于检查包完整性。
fn inspect(app: &Path, version: &str) -> Result<()> {
    ensure!(app.symlink_metadata()?.is_dir(), "应用目录无效");
    for (key, expected) in [
        ("CFBundleIdentifier", "com.owl.desktop"),
        ("CFBundleVersion", version),
        ("CFBundleExecutable", "owl"),
    ] {
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist"))
            .output()?;
        ensure!(
            out.status.success() && std::str::from_utf8(&out.stdout)?.trim() == expected,
            "镜像内应用不匹配"
        );
    }
    ensure!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(app)
            .status()?
            .success(),
        "签名完整性检查失败"
    );
    Ok(())
}

/// 只自动替换标准可写安装路径，外置卷、转置运行或非标准名称改用访达。
pub(super) fn stage(package: Package, image: PathBuf) -> Result<Prepared> {
    let exe = std::env::current_exe()?;
    let app = exe.ancestors().nth(3).context("缺少应用目录")?;
    let parent = app.parent().context("缺少安装目录")?;
    if !exe.ends_with("Owl.app/Contents/MacOS/owl")
        || app.starts_with("/Volumes")
        || app
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Ok(Prepared(Kind::Manual(package, image)));
    }
    let Ok(staging) = tempfile::Builder::new()
        .prefix(STAGE)
        .rand_bytes(16)
        .tempdir_in(parent)
    else {
        return Ok(Prepared(Kind::Manual(package, image)));
    };
    let ino = fs::metadata(&exe)?.ino();
    let dest = staging.path().join("Owl.app");
    copy_app(&image, &dest)?;
    inspect(&dest, &package.version())?;
    if register(&staging, app, &package.version()).is_err() {
        return Ok(Prepared(Kind::Manual(package, image)));
    }
    Ok(Prepared(Kind::Bundle(staging, app.to_owned(), ino)))
}

/// 同卷交换目录，失败时原安装保持原位，成功时暂存目录接管旧程序。
pub(super) fn replace(stage: TempDir, app: &Path, ino: u64) -> Result<Finish> {
    ensure!(
        fs::metadata(app.join("Contents/MacOS/owl"))?.ino() == ino,
        "安装位置已变化"
    );
    let old = CString::new(app.as_os_str().as_bytes())?;
    let new = CString::new(stage.path().join("Owl.app").as_os_str().as_bytes())?;
    // SAFETY: 两个路径在同步调用期间存活且已验证不含内嵌 NUL。
    if unsafe { libc::renamex_np(old.as_ptr(), new.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // 旧程序只由新版本正常启动后的维护任务回收，禁止 TempDir 递归删除旧包。
    let _ = stage.keep();
    Ok(Finish::Restart(app.to_owned()))
}

/// 同卷暂存目录的固定前缀。
const STAGE: &str = ".owl-update-";
/// 链接到旧包和新包文件身份的同卷记录。
const SWAP: &str = "owl-swap-v1.json";

/// 路径根据已运行的应用和固定文件名推导，不从记录读取。
#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Swap {
    /// 先前程序的版本和目录编号。
    previous: String,
    /// 原安装目录编号。
    old: u64,
    /// 目标发行版本。
    target: String,
    /// 新安装目录编号。
    new: u64,
    /// 登记暂存目录自身的编号。
    staging: u64,
}

/// 交换前复核旧应用并登记，异常时引导用户手动安装。
fn register(stage: &TempDir, app: &Path, target: &str) -> Result<()> {
    register_from(stage, app, env!("CARGO_PKG_VERSION"), target)
}

/// 旧版进程写入自身编译版本，供替换后的新进程校验。
fn register_from(stage: &TempDir, app: &Path, previous: &str, target: &str) -> Result<()> {
    inspect(app, previous)?;
    let next = stage.path().join("Owl.app");
    let mut entries = Vec::new();
    collect(app, &next, 0, &mut entries)?;
    let swap = Swap {
        previous: previous.into(),
        target: target.into(),
        old: cache::plain(app, true)?.ino(),
        new: cache::plain(&next, true)?.ino(),
        staging: cache::plain(stage.path(), true)?.ino(),
    };
    let mut file = fs::File::create_new(stage.path().join(SWAP))?;
    serde_json::to_writer(&mut file, &swap)?;
    file.sync_all()?;
    Ok(())
}

/// 校验目录树并按子项在前的次序收集，拒绝链接、额外文件和跨卷路径。
fn collect(
    dir: &Path,
    reference: &Path,
    depth: usize,
    entries: &mut Vec<(PathBuf, u64, bool)>,
) -> Result<()> {
    let parent = cache::plain(dir, true)?;
    cache::plain(reference, true)?;
    ensure!(depth < 16, "目录层级异常");
    for child in fs::read_dir(dir)? {
        let child = child?;
        let path = child.path();
        let expected = reference.join(child.file_name());
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.dev() == parent.dev() && entries.len() < 2048,
            "程序包边界异常"
        );
        if meta.is_dir() {
            collect(&path, &expected, depth + 1, entries)?;
        } else {
            ensure!(meta.is_file() && meta.nlink() == 1, "跳过链接");
            // 图标名包含构建时摘要，升级时允许文件名变化。
            let icon = child.file_name().to_str().is_some_and(|s| {
                dir.ends_with("Contents/Resources")
                    && s.strip_prefix("Owl-")
                        .and_then(|s| s.strip_suffix(".icns"))
                        .is_some_and(|v| v.len() == 12 && v.bytes().all(|c| c.is_ascii_hexdigit()))
            });
            if !icon {
                cache::plain(&expected, false)?;
            }
            entries.push((path, meta.ino(), false));
        }
    }
    entries.push((dir.to_owned(), parent.ino(), true));
    Ok(())
}

/// 只清除与当前安装匹配且签名仍有效的旧应用。异常中断的待安装副本至少保留一天。
fn reclaim(stage: &Path, app: &Path) -> Result<()> {
    let folder = cache::plain(stage, true)?;
    let marker = stage.join(SWAP);
    let meta = cache::plain(&marker, false)?;
    ensure!(
        meta.len() <= 1024 && meta.nlink() == 1 && fs::read_dir(stage)?.count() == 2,
        "暂存内容异常"
    );
    let swap: Swap = serde_json::from_reader(File::open(&marker)?.take(1025))?;
    ensure!(
        swap.staging == folder.ino() && swap.old != swap.new,
        "记录与目录不符"
    );
    let bundle = stage.join("Owl.app");
    let retired = cache::plain(&bundle, true)?.ino();
    let live = cache::plain(app, true)?.ino();
    let version = env!("CARGO_PKG_VERSION");
    if live == swap.new && retired == swap.old && swap.target == version {
        inspect(&bundle, &swap.previous)?;
    } else if live == swap.old
        && retired == swap.new
        && swap.previous == version
        && meta
            .modified()?
            .elapsed()
            .is_ok_and(|t| t >= Duration::from_secs(86400))
    {
        inspect(&bundle, &swap.target)?;
    } else {
        return Ok(());
    }
    inspect(app, version)?;
    let mut entries = Vec::new();
    collect(&bundle, app, 0, &mut entries)?;
    for (path, ino, directory) in entries {
        ensure!(
            cache::plain(&path, directory)?.ino() == ino,
            "暂存内容已改变"
        );
        if directory {
            fs::remove_dir(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    fs::remove_file(marker)?;
    fs::remove_dir(stage)?;
    Ok(())
}

/// 仅检查当前正式应用同目录下的登记项，不搜索其他磁盘或邮箱位置。
pub(super) fn maintain() -> Result<()> {
    let exe = std::env::current_exe()?;
    if !exe.ends_with("Owl.app/Contents/MacOS/owl") || exe.starts_with("/Volumes") {
        return Ok(());
    }
    let app = exe.ancestors().nth(3).context("缺少程序包")?;
    for job in fs::read_dir(app.parent().context("缺少安装目录")?)? {
        let job = job?;
        if cache::valid_dir(&job.file_name().to_string_lossy(), STAGE) {
            let _ = reclaim(&job.path(), app);
        }
    }
    Ok(())
}

/// 用真实镜像替换临时目录里的模拟旧程序，绝不接触已安装的客户端。
#[test]
#[ignore = "打包后指定 OWL_TEST_DMG 执行"]
fn upgrade_from_disk_image() -> Result<()> {
    let image = std::env::var_os("OWL_TEST_DMG").context("缺少测试镜像路径")?;
    let version = env!("CARGO_PKG_VERSION");
    let root = tempfile::tempdir()?;
    let app = root.path().join("Owl.app");
    let exe = app.join("Contents/MacOS/owl");
    // 可选使用上一稳定版作为起点，同时验证旧包识别、替换及安全清理。
    let previous_version = if let Some(previous) = std::env::var_os("OWL_TEST_PREVIOUS_DMG") {
        copy_app(Path::new(&previous), &app)?;
        "1.0.6"
    } else {
        copy_app(Path::new(&image), &app)?;
        version
    };
    let ino = fs::metadata(&exe)?.ino();
    let staging = tempfile::Builder::new()
        .prefix(STAGE)
        .rand_bytes(16)
        .tempdir_in(root.path())?;
    let next = staging.path().join("Owl.app");
    copy_app(Path::new(&image), &next)?;
    inspect(&next, version)?;
    assert!(inspect(&next, "wrong-version").is_err());
    let stage = staging.path().to_owned();
    register_from(&staging, &app, previous_version, version)?;
    reclaim(&stage, &app)?;
    assert!(next.is_dir());
    assert!(matches!(replace(staging, &app, ino)?, Finish::Restart(p) if p == app));
    inspect(&app, version)?;
    assert_ne!(fs::metadata(&exe)?.ino(), ino);
    let unknown = stage.join("Owl.app/user-draft.eml");
    fs::write(&unknown, b"personal")?;
    assert!(reclaim(&stage, &app).is_err());
    assert_eq!(fs::read(&unknown)?, b"personal");
    fs::remove_file(unknown)?;
    reclaim(&stage, &app)?;
    assert!(!stage.exists());
    inspect(&app, version)?;
    let stale = tempfile::tempdir_in(root.path())?;
    fs::create_dir(stale.path().join("Owl.app"))?;
    assert!(replace(stale, &app, ino).is_err());
    inspect(&app, version)
}
