//! Owl 正式发行渠道。只访问固定仓库，不接触账号、邮件、凭据或用户提供的 URL。
//! @author Andersen
use anyhow::{Context, Result, ensure};
use reqwest::{Client, Url, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
    time::Duration,
};
mod cache;
#[cfg(any(windows, test))]
mod inventory;
mod stable;
pub use cache::{CacheUsage, cache_usage, clean_cache};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

/// 供用户手动检查来源及下载历史版本。
pub const RELEASES: &str = "https://github.com/syngtu-com/owl/releases";
/// 不发送身份令牌，最新稳定版由本仓库的发布作业指定。
const API: &str = "https://api.github.com/repos/syngtu-com/owl/releases/latest";
/// 限制下载总大小，单位字节。
const MAX_SIZE: u64 = 192 * 1024 * 1024;

/// 仅匹配当前支持的原生架构。
fn suffix() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("macos-arm64.dmg"),
        ("windows", "x86_64") => Ok("windows-x64-setup.exe"),
        _ => anyhow::bail!("当前平台不支持自动升级"),
    }
}

/// GitHub 元数据只用作版本和摘要来源，不跟随任意附件地址。
#[derive(Deserialize)]
struct Release {
    /// 正式版本标签。
    tag_name: String,
    /// 排除未公开草稿。
    draft: bool,
    /// 不自动升级到预发行版。
    prerelease: bool,
    /// 官方仓库上传的文件列表。
    assets: Vec<Asset>,
}

/// 同一发布页的附件记录。
#[derive(Deserialize)]
struct Asset {
    /// 严格按大小写匹配。
    name: String,
    /// 未上传完成的文件不可用。
    state: String,
    /// 服务端记录的字节数。
    size: u64,
    /// GitHub 计算的摘要，缺失时拒绝下载。
    digest: Option<String>,
}

/// 经过筛选的更新，字段不可由界面任意指定。
#[derive(Clone, Debug)]
pub struct Update {
    /// 规范化的语义版本。
    version: Version,
    /// 安装器的确切文件名。
    name: String,
    /// 预期字节数。
    size: u64,
    /// 预期 SHA-256 十六进制文本。
    hash: String,
}

/// 只返回一个已上传的同名文件。
fn asset<'a>(assets: &'a [Asset], name: &str, limit: u64) -> Result<&'a Asset> {
    let mut files = assets.iter().filter(|a| a.name == name);
    let file = files.next().context("缺少安装包或摘要")?;
    ensure!(
        files.next().is_none() && file.state == "uploaded" && (1..=limit).contains(&file.size),
        "发行附件异常"
    );
    Ok(file)
}

/// 将 v 前缀去掉后按数字比较，禁止回退、预发行和混淆标签。
fn select(data: &[u8], current: &str, suffix: &str) -> Result<Option<Update>> {
    let release: Release = serde_json::from_slice(data)?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = Version::parse(release.tag_name.strip_prefix('v').context("缺少版本前缀")?)?;
    if !version.pre.is_empty()
        || !version.build.is_empty()
        || version.cmp_precedence(&Version::parse(current)?).is_le()
    {
        return Ok(None);
    }
    let name = format!("Owl-v{version}-{suffix}");
    let file = asset(&release.assets, &name, MAX_SIZE)?;
    asset(&release.assets, &format!("{name}.sha256"), 512)?;
    let hash = file
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("缺少官方摘要")?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效摘要"
    );
    Ok(Some(Update {
        version,
        name,
        size: file.size,
        hash: hash.to_owned(),
    }))
}

/// 下载重定向仅允许 GitHub 的 HTTPS 发行资源域名。
fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}

/// 不复用邮箱请求头，检查和下载分别设定超时秒数。
fn client(seconds: u64) -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .user_agent("Owl-Desktop-Updater")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(seconds))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() < 4 && trusted(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?)
}

/// 流式限制实际收到的字节数，不依赖 Content-Length。
async fn fetch(
    client: &Client,
    url: &str,
    limit: u64,
    mut sink: impl Write,
    progress: impl Fn(u64),
) -> Result<u64> {
    let mut res = client.get(url).send().await?;
    ensure!(
        res.status() == reqwest::StatusCode::OK && res.content_length().is_none_or(|n| n <= limit),
        "请求失败或文件过大"
    );
    let mut n = 0;
    while let Some(chunk) = res.chunk().await? {
        n += chunk.len() as u64;
        ensure!(n <= limit, "超过下载限制");
        sink.write_all(&chunk)?;
        progress(n);
    }
    Ok(n)
}

/// 查询稳定版。网络失败与没有更高版本分别返回。
pub async fn check() -> Result<Option<Update>> {
    let target = suffix()?;
    let mut data = Vec::new();
    let current = env!("CARGO_PKG_VERSION");
    match fetch(&client(15)?, API, 1024 * 1024, &mut data, |_| {}).await {
        Ok(_) => {
            select(&data, current, target).context("稳定版的安装包或校验信息不完整，请查看发布页")
        }
        Err(_) => stable::web(current, target).await,
    }
}

impl Update {
    /// 用于展示版本号。
    pub fn version(&self) -> String {
        self.version.to_string()
    }
    /// 安装包大小，单位字节。
    pub fn size(&self) -> u64 {
        self.size
    }
    /// 只接受同版本同文件的单行校验清单。
    fn verify_sum(&self, data: &[u8]) -> Result<()> {
        let expected = format!("{}  {}", self.hash, self.name);
        let text = std::str::from_utf8(data)?;
        ensure!(
            text.strip_suffix('\n').unwrap_or(text) == expected,
            "独立校验文件不匹配"
        );
        Ok(())
    }
    /// 在系统临时目录内逐块写入，失败或取消即回收。
    pub async fn download(self, progress: impl Fn(u64)) -> Result<Package> {
        let url = format!("{RELEASES}/download/v{}/{}", self.version, self.name);
        let mut sum = Vec::new();
        fetch(
            &client(20)?,
            &format!("{url}.sha256"),
            512,
            &mut sum,
            |_| {},
        )
        .await?;
        self.verify_sum(&sum)?;
        let (dir, file) = cache::Download::start(&self)?;
        let n = fetch(&client(600)?, &url, self.size, file, progress).await?;
        ensure!(n == self.size, "下载不完整");
        dir.finish(&self)?;
        Ok(Package { dir, update: self })
    }
}

/// 持有已下载的临时文件，退出或放弃安装时自动清理。
pub struct Package {
    /// 私有临时目录。
    dir: cache::Download,
    /// 下载时固定的摘要和版本。
    update: Update,
}

/// 下载完成、安装前和回收历史安装器时复用有界的完整性检查。
fn verify_file(file: File, expected: u64, hash: &str) -> Result<()> {
    let mut file = file.take(expected + 1);
    let mut digest = Sha256::new();
    let mut buf = [0; 32768];
    let mut size = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        size += n as u64;
    }
    let mut actual = String::new();
    for byte in digest.finalize() {
        use std::fmt::Write;
        write!(&mut actual, "{byte:02x}")?;
    }
    ensure!(size == expected && actual == hash, "安装包校验失败");
    Ok(())
}

impl Package {
    /// 即将安装的版本。
    pub fn version(&self) -> String {
        self.update.version()
    }
    /// 完整性检查失败时不得启动安装器。
    fn verify(&self) -> Result<PathBuf> {
        let path = self.dir.path().join(&self.update.name);
        ensure!(path.symlink_metadata()?.is_file(), "安装包不是普通文件");
        verify_file(File::open(&path)?, self.update.size, &self.update.hash)?;
        Ok(path)
    }
    /// 仅在用户确认后调用，安装前在后台重新核验文件。
    pub fn prepare(self) -> Result<Prepared> {
        ensure!(!cfg!(debug_assertions), "开发版禁止替换客户端");
        let path = self.verify()?;
        #[cfg(target_os = "macos")]
        return macos::stage(self, path);
        #[cfg(windows)]
        return Ok(Prepared(Kind::Setup(self, path)));
        #[cfg(not(any(target_os = "macos", windows)))]
        anyhow::bail!("不支持的平台")
    }
}

/// 后台准备结束后，由界面检查可退出状态再提交替换。
pub struct Prepared(Kind);

/// 仅允许通过校验后的内部构造路径产生安装动作。
enum Kind {
    /// 同卷暂存的应用、目标路径及当前文件标识。
    #[cfg(target_os = "macos")]
    Bundle(tempfile::TempDir, PathBuf, u64),
    /// 无写入权限时打开已验证镜像供手动安装。
    #[cfg(target_os = "macos")]
    Manual(Package, PathBuf),
    /// 交由当前用户的 Windows 安装程序处理占用和回滚。
    #[cfg(windows)]
    Setup(Package, PathBuf),
}

/// 交由界面按平台完成最后一步。
pub enum Finish {
    /// 由 GPUI 等待当前进程退出并从原路径重启。
    Restart(PathBuf),
    /// Windows 安装程序已接管重启。
    Quit,
    /// 镜像已打开，保留文件直到应用退出。
    Manual(Package),
}

impl Prepared {
    /// 手动安装仅打开系统镜像，不需要中止同步或关闭窗口。
    pub fn requires_exit(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            !matches!(self.0, Kind::Manual(..))
        }
        #[cfg(not(target_os = "macos"))]
        {
            true
        }
    }

    /// 仅由主窗口在用户批准并保存工作后调用。
    pub fn install(self) -> Result<Finish> {
        match self.0 {
            #[cfg(target_os = "macos")]
            Kind::Bundle(stage, bundle, ino) => macos::replace(stage, &bundle, ino),
            #[cfg(target_os = "macos")]
            Kind::Manual(package, path) => {
                ensure!(
                    std::process::Command::new("/usr/bin/open")
                        .arg(path)
                        .status()?
                        .success(),
                    "无法打开镜像"
                );
                Ok(Finish::Manual(package))
            }
            #[cfg(windows)]
            Kind::Setup(package, path) => windows::launch(package, &path),
        }
    }
}

/// 仅由正式版成功启动后调用，与联网检查及邮箱维护策略无关。
pub fn maintain_installation() {
    if !cfg!(debug_assertions) {
        let _ = clean_cache();
        #[cfg(windows)]
        let _ = inventory::maintain();
        #[cfg(target_os = "macos")]
        let _ = macos::maintain();
    }
}

/// 检查失败时只返回固定类别，避免暴露 URL、代理信息或服务器响应。
#[derive(Debug, Clone, Copy)]
pub enum CheckFailure {
    /// 请求超时。
    Timeout,
    /// 连接失败。
    Connect,
    /// 其他网络请求错误。
    Request,
    /// 发行渠道暂时不可用。
    Unavailable,
    /// 发行版本或文件信息异常。
    Invalid,
}

/// 新旧宿主共用同一分类，不参与更新来源或校验判断。
pub fn check_failure(error: &anyhow::Error) -> CheckFailure {
    if let Some(e) = error.downcast_ref::<reqwest::Error>() {
        if e.is_timeout() {
            return CheckFailure::Timeout;
        }
        if e.is_connect() {
            return CheckFailure::Connect;
        }
        return CheckFailure::Request;
    }
    if error.is::<stable::Unavailable>() {
        return CheckFailure::Unavailable;
    }
    CheckFailure::Invalid
}

/// 旧版宿主保留原有检查提示。
pub fn check_message(error: &anyhow::Error) -> &'static str {
    match check_failure(error) {
        CheckFailure::Timeout => "连接 GitHub 超时，请检查网络或系统代理后重试",
        CheckFailure::Connect => "无法连接 GitHub，请检查网络、系统代理或 VPN",
        CheckFailure::Request => "GitHub 请求失败，请稍后重试或查看发布页",
        CheckFailure::Unavailable => "GitHub 稳定版服务暂不可用，请稍后重试或查看发布页",
        CheckFailure::Invalid => "稳定版的版本号、安装包或校验信息异常，请查看发布页",
    }
}
