//! 当前用户安装模式，便携副本只启动交互式安装向导。
//! @author Andersen
use super::*;
use std::{path::Path, process::Command};

/// 仅对标准安装目录自动升级，禁止用便携版本静默替换另一份客户端。
pub(super) fn launch(package: Package, path: &Path) -> Result<Finish> {
    let base = std::env::var_os("LOCALAPPDATA").context("缺少本地应用目录")?;
    let root = PathBuf::from(base).join("Programs").join("Owl");
    let mut installer = Command::new(path);
    installer
        .current_dir(package.dir.path())
        .arg("/NORESTART")
        .arg("/NOCLOSEAPPLICATIONS");
    if root.join("unins000.exe").is_file()
        && root.join("Owl.exe").canonicalize().ok()
            == Some(std::env::current_exe()?.canonicalize()?)
    {
        installer.arg("/SILENT").arg("/OWLUPDATE=1");
    }
    installer
        .arg(format!("/OWLPID={}", std::process::id()))
        .spawn()?;
    // 退出后安装器仍需读取自身，使用系统临时目录留存到安装器结束。
    let _ = package.dir.keep();
    Ok(Finish::Quit)
}
