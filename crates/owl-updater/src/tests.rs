//! 不接入网络或运行下载文件，独立验证两种平台的发行约定。
//! @author Andersen
use super::*;
use serde_json::{Value, json};

/// 标准测试输入 abc 的 SHA-256。
const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
/// 测试元数据中故意提供无关 URL，不得用作下载目标。
fn release(suffix: &str) -> Value {
    let name = format!("Owl-v1.10.0-{suffix}");
    json!({"tag_name":"v1.10.0","draft":false,"prerelease":false,"assets":[
        {"name":name,"size":3,"digest":format!("sha256:{HASH}"),"state":"uploaded","browser_download_url":"https://example.invalid/"},
        {"name":format!("{name}.sha256"),"size":108,"state":"uploaded"}]})
}

/// 避免字符串比较导致 1.10 落后于 1.9。
#[test]
fn stable_only_and_exact_platform() {
    for suffix in ["macos-arm64.dmg", "windows-x64-setup.exe"] {
        let mut value = release(suffix);
        let parse =
            |v: &Value, current: &str| select(&serde_json::to_vec(v).unwrap(), current, suffix);
        let offer = parse(&value, "1.9.0").unwrap().unwrap();
        assert_eq!(offer.version(), "1.10.0");
        assert!(parse(&value, "1.10.0").unwrap().is_none());
        assert!(parse(&value, "2.0.0").unwrap().is_none());
        for field in ["draft", "prerelease"] {
            value[field] = json!(true);
            assert!(parse(&value, "1.0.0").unwrap().is_none());
            value[field] = json!(false);
        }
        value["tag_name"] = json!("v1.10.0-rc.1");
        assert!(parse(&value, "1.0.0").unwrap().is_none());
        value["tag_name"] = json!("v1.10.0/other");
        assert!(parse(&value, "1.0.0").is_err());
    }
}

/// 缺失、超限、重复及未上传完成的附件均不可升级。
#[test]
fn reject_incomplete_assets() {
    let suf = "macos-arm64.dmg";
    let invalid =
        |v: Value| assert!(select(&serde_json::to_vec(&v).unwrap(), "1.0.0", suf).is_err());
    invalid(release("windows-x64-setup.exe"));
    for (k, v) in [
        ("size", json!(MAX_SIZE + 1)),
        ("size", json!(0)),
        ("digest", Value::Null),
        ("state", json!("new")),
    ] {
        let mut data = release(suf);
        data["assets"][0][k] = v;
        invalid(data);
    }
    let mut data = release(suf);
    let first = data["assets"][0].clone();
    data["assets"].as_array_mut().unwrap().push(first);
    invalid(data);
    let mut data = release(suf);
    data["assets"].as_array_mut().unwrap().pop();
    invalid(data);
}

/// 非 GitHub 域、非标准端口和降级跳转必须中止。
#[test]
fn redirects_are_restricted() {
    for url in [
        "https://github.com.example.invalid/",
        "http://github.com/",
        "https://github.com:8443/",
        "https://example.invalid@github.com/",
    ] {
        assert!(!trusted(&Url::parse(url).unwrap()));
    }
    assert!(trusted(
        &Url::parse("https://release-assets.githubusercontent.com/blob").unwrap()
    ));
}

/// 检查独立文件、内容篡改、截断与临时目录回收。
#[test]
fn digest_and_download_are_bound() -> Result<()> {
    let suf = suffix()?;
    let update = select(&serde_json::to_vec(&release(suf))?, "1.0.0", suf)?.unwrap();
    update.verify_sum(format!("{HASH}  {}\n", update.name).as_bytes())?;
    assert!(
        update
            .verify_sum(format!("{HASH}  other.exe\n").as_bytes())
            .is_err()
    );
    let root = tempfile::tempdir()?;
    let (dir, mut file) = cache::Download::create(root.path(), &update)?;
    file.write_all(b"abc")?;
    drop(file);
    dir.finish(&update)?;
    let package = Package { dir, update };
    let path = package.dir.path().join(&package.update.name);
    std::fs::write(&path, b"abc")?;
    assert_eq!(package.verify()?, path);
    for invalid in ["abd", "ab", "abcd"] {
        std::fs::write(&path, invalid)?;
        assert!(package.verify().is_err());
    }
    std::fs::write(&path, b"abc")?;
    drop(package);
    assert!(!path.exists());
    Ok(())
}
