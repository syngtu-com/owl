//! API 限流时仍从同一 GitHub 官方仓库获取稳定版，禁止第三方镜像和任意附件地址。
//! @author Andersen
use super::*;
use reqwest::{StatusCode, header::LOCATION};

/// 网页入口不可用，与附件校验错误分开提示。
#[derive(Debug)]
pub(super) struct Unavailable;
impl std::fmt::Display for Unavailable {
    /// 不暴露网络细节。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("无法访问官方稳定版页面")
    }
}
impl std::error::Error for Unavailable {}

/// 只信任官方 latest 的重定向标签，不从页面正文或用户文本中猜测版本。
fn version(location: &str) -> Result<Version> {
    let raw = location
        .strip_prefix(&format!("{RELEASES}/tag/v"))
        .context("非官方版本地址")?;
    let v = Version::parse(raw)?;
    ensure!(
        v.pre.is_empty() && v.build.is_empty() && v.to_string() == raw,
        "非稳定版"
    );
    Ok(v)
}

/// 在同一附件行绑定精确路径与 GitHub 计算的摘要，页面结构异常时拒绝自动更新。
fn digest(page: &str, version: &Version, name: &str) -> Result<String> {
    let path = format!(r#"href="/syngtu-com/owl/releases/download/v{version}/{name}""#);
    let mut rows = page
        .split("<li ")
        .skip(1)
        .filter_map(|s| s.split_once("</li>").map(|v| v.0))
        .filter(|r| r.contains(&path));
    let row = rows.next().context("缺少附件")?;
    ensure!(
        rows.next().is_none() && row.matches(&path).count() == 1,
        "重复附件"
    );
    let mut hashes = row.split(">sha256:").skip(1);
    let hash = hashes
        .next()
        .and_then(|v| v.split_once('<'))
        .context("缺少附件摘要")?
        .0;
    ensure!(
        hashes.next().is_none() && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效摘要"
    );
    Ok(hash.to_owned())
}

/// 只读取版本、附件列表和长度，不提前下载安装包。后续沿用独立摘要和文件复核。
pub(super) async fn web(current: &str, target: &str) -> Result<Option<Update>> {
    let entry = Client::builder()
        .user_agent("Owl-Desktop-Updater")
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?
        .get(format!("{RELEASES}/latest"))
        .send()
        .await?;
    ensure!(entry.status().is_redirection(), Unavailable);
    let v = version(
        entry
            .headers()
            .get(LOCATION)
            .context("缺少稳定版标签")?
            .to_str()?,
    )?;
    if v.cmp_precedence(&Version::parse(current)?).is_le() {
        return Ok(None);
    }
    let name = format!("Owl-v{v}-{target}");
    let mut body = Vec::new();
    let client = client(20)?;
    fetch(
        &client,
        &format!("{RELEASES}/expanded_assets/v{v}"),
        1024 * 1024,
        &mut body,
        |_| {},
    )
    .await
    .context(Unavailable)?;
    let page = std::str::from_utf8(&body)?;
    let hash = digest(page, &v, &name)?;
    digest(page, &v, &format!("{name}.sha256"))?;
    let head = client
        .head(format!("{RELEASES}/download/v{v}/{name}"))
        .send()
        .await?;
    ensure!(head.status() == StatusCode::OK, Unavailable);
    let size = head
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .context("缺少安装包长度")?
        .to_str()?
        .parse::<u64>()?;
    ensure!((1..=MAX_SIZE).contains(&size), "安装包大小异常");
    Ok(Some(Update {
        version: v,
        name,
        size,
        hash,
    }))
}

/// 不接受预览版、跨域跳转、重复条目或从相邻附件借用的摘要。
#[test]
fn strict_web_metadata() {
    let v = version(&format!("{RELEASES}/tag/v1.0.2")).unwrap();
    for suffix in ["1.0.2-rc.1", "1.0.2+dev", "1.0.2/extra", "1.0.2?x"] {
        assert!(version(&format!("{RELEASES}/tag/v{suffix}")).is_err());
    }
    assert!(version("https://example.org/releases/tag/v1.0.2").is_err());
    let row = r#"<li class="Box-row"><a href="/syngtu-com/owl/releases/download/v1.0.2/test"></a>"#;
    let valid = format!("{row}<span>sha256:{}</span></li>", "a".repeat(64));
    assert!(digest(&valid, &v, "test").is_ok());
    assert!(digest(&valid.repeat(2), &v, "test").is_err());
    assert!(
        digest(
            &format!("{row}</li>{}", valid.replace("/test", "/other")),
            &v,
            "test"
        )
        .is_err()
    );
}

/// 手动联网验收历史客户端可发现的两个平台安装包，不下载或运行它们。
#[test]
#[ignore = "需要访问 GitHub 正式发行仓库"]
fn live_stable_assets() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    for suffix in ["macos-arm64.dmg", "windows-x64-setup.exe"] {
        let offer = rt.block_on(web("1.0.1", suffix)).unwrap().unwrap();
        println!("{} {} {}", offer.version, offer.name, offer.size);
        assert!(offer.size > 0);
    }
}
