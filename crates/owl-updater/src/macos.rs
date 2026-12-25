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
        .prefix(".owl-update-")
        .tempdir_in(parent)
    else {
        return Ok(Prepared(Kind::Manual(package, image)));
    };
    let ino = fs::metadata(&exe)?.ino();
    let dest = staging.path().join("Owl.app");
    copy_app(&image, &dest)?;
    inspect(&dest, &package.version())?;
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
    Ok(Finish::Restart(app.to_owned()))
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
    fs::create_dir_all(exe.parent().unwrap())?;
    fs::write(&exe, b"previous")?;
    let ino = fs::metadata(&exe)?.ino();
    let staging = tempfile::tempdir_in(root.path())?;
    let next = staging.path().join("Owl.app");
    copy_app(Path::new(&image), &next)?;
    inspect(&next, version)?;
    assert!(inspect(&next, "wrong-version").is_err());
    assert_eq!(fs::read(&exe)?, b"previous");
    assert!(matches!(replace(staging, &app, ino)?, Finish::Restart(p) if p == app));
    inspect(&app, version)?;
    assert_ne!(fs::metadata(&exe)?.ino(), ino);
    let stale = tempfile::tempdir_in(root.path())?;
    fs::create_dir(stale.path().join("Owl.app"))?;
    assert!(replace(stale, &app, ino).is_err());
    inspect(&app, version)
}
