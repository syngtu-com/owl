//! Windows 安装版只回收旧清单列出且内容仍与发行时相同的顶层 MSVC 运行库。
//! @author Andersen
use super::*;
use cache::{identity, plain};
use std::{collections::BTreeMap, fs, path::Path};

/// 由安装程序携带，不允许记录任意删除操作。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    /// 只认正式版。
    product: String,
    /// 生成清单时的版本。
    version: String,
    /// 规范小写 DLL 文件名到摘要的映射。
    files: BTreeMap<String, String>,
}

/// 强制使用 ASCII 单文件名，拒绝盘符、父路径、替代数据流及未知 DLL。
fn runtime(name: &str) -> bool {
    let Some(base) = name.strip_suffix(".dll") else {
        return false;
    };
    ["msvcp", "vcruntime", "concrt", "vccorlib", "vcomp"]
        .iter()
        .any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|v| {
                v.len() <= 48
                    && v.as_bytes().first().is_some_and(u8::is_ascii_digit)
                    && v.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
        })
}

/// 必须具备完整的基础运行库，条目异常则整份放弃。
fn read(path: &Path, version: &Version) -> Result<Inventory> {
    ensure!(plain(path, false)?.len() <= 16384, "清单过大");
    let file = File::open(path)?;
    identity(&file)?;
    let inv: Inventory = serde_json::from_reader(file.take(16385))?;
    ensure!(
        inv.product == "com.owl.desktop"
            && inv.version == version.to_string()
            && ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"]
                .iter()
                .all(|k| inv.files.contains_key(*k))
            && inv.files.iter().all(|(k, v)| runtime(k)
                && v.len() == 64
                && v.bytes().all(|b| b.is_ascii_hexdigit())),
        "无效运行库清单"
    );
    Ok(inv)
}

/// 删除前重新验证文件身份和内容。对改动过、不可读或使用中的文件保留旧记录。
fn retire(dir: &Path, manifest: &Path, version: &Version, current: &Inventory) -> Result<()> {
    let old = read(manifest, version)?;
    for (name, hash) in old.files {
        if current.files.contains_key(&name) {
            continue;
        }
        let path = dir.join(name);
        if path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            continue;
        }
        let size = plain(&path, false)?.len();
        ensure!((1..=MAX_SIZE).contains(&size), "运行库长度异常");
        let file = File::open(&path)?;
        let id = identity(&file)?;
        verify_file(file, size, &hash)?;
        plain(&path, false)?;
        ensure!(identity(&File::open(&path)?)? == id, "运行库已改变");
        fs::remove_file(path)?;
    }
    read(manifest, version)?;
    fs::remove_file(manifest)?;
    Ok(())
}

/// 不枚举便携版目录，不处理当前版本及高版本清单。
fn sweep(dir: &Path, version: &Version) -> Result<()> {
    plain(dir, true)?;
    let current = read(&dir.join(format!("owl-runtime-v{version}.json")), version)?;
    for item in fs::read_dir(dir)? {
        let entry = item?;
        let file = entry.file_name();
        let Some(tag) = file
            .to_str()
            .and_then(|n| n.strip_prefix("owl-runtime-v")?.strip_suffix(".json"))
        else {
            continue;
        };
        if let Ok(old) = Version::parse(tag)
            && old.pre.is_empty()
            && old.build.is_empty()
            && old < *version
        {
            let _ = retire(dir, &entry.path(), &old, &current);
        }
    }
    Ok(())
}

/// 仅当可执行文件位于默认安装位置且具备卸载程序时才能执行。
#[cfg(windows)]
pub(super) fn maintain() -> Result<()> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("缺少安装位置")?);
    let programs = base.join("Programs");
    plain(&programs, true)?;
    let dir = programs.join("Owl");
    plain(&dir, true)?;
    plain(&dir.join("unins000.exe"), false)?;
    plain(&dir.join("Owl.exe"), false)?;
    ensure!(
        dir.join("Owl.exe").canonicalize()? == std::env::current_exe()?.canonicalize()?,
        "非标准安装位置"
    );
    sweep(&dir, &Version::parse(env!("CARGO_PKG_VERSION"))?)
}

/// 旧包中相同内容的废弃运行库可清理。被修改、新版需要、未登记及路径异常的文件必须保留。
#[test]
fn only_retire_verified_obsolete_runtime() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let mut files = BTreeMap::from([
        ("msvcp140.dll", hash),
        ("vcruntime140.dll", hash),
        ("vcruntime140_1.dll", hash),
    ]);
    let manifest = |version, files: &BTreeMap<&str, &str>| -> Result<()> {
        let data = serde_json::json!({"product":"com.owl.desktop","version":version,"files":files});
        fs::write(
            dir.join(format!("owl-runtime-v{version}.json")),
            serde_json::to_vec(&data)?,
        )?;
        Ok(())
    };
    manifest("2.0.0", &files)?;
    files.insert("msvcp140_1.dll", hash);
    manifest("1.0.0", &files)?;
    files.insert("vcomp140.dll", hash);
    files.insert("../mail.sqlite", hash);
    manifest("1.1.0", &files)?;
    for name in ["msvcp140.dll", "vcomp140.dll", "unknown.dll", "mail.sqlite"] {
        fs::write(dir.join(name), b"abc")?;
    }
    let stale = dir.join("msvcp140_1.dll");
    fs::write(&stale, b"bad")?;
    sweep(dir, &Version::parse("2.0.0")?)?;
    assert_eq!(fs::read(&stale)?, b"bad");
    fs::write(&stale, b"abc")?;
    sweep(dir, &Version::parse("2.0.0")?)?;
    assert!(!stale.exists() && !dir.join("owl-runtime-v1.0.0.json").exists());
    for name in ["msvcp140.dll", "vcomp140.dll", "unknown.dll", "mail.sqlite"] {
        assert_eq!(fs::read(dir.join(name))?, b"abc");
    }
    Ok(())
}
