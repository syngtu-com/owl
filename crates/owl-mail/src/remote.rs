//! 按用户所选域名临时读取图片。原始地址只经匿名管道传递，不写数据库、日志或模型请求。
//! @author Andersen
use super::{Account, MAX_BYTES, MailAuth, connect_imap, login, wire};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader, Limits};
use owl_core::{
    link::Location,
    safety::content::{Kind, Link},
};
use reqwest::{Client, Url};
use std::{collections::BTreeMap, io::Cursor, net::IpAddr, time::Duration};
use tokio::time::timeout;

mod index;
mod layout;
pub(super) use index::Index;

/// 仅在本次阅读中确认一张规范化图片来自宿主，不保存像素或下载地址。
#[derive(Clone, Copy)]
pub struct PixelProof([u8; 32]);
impl PixelProof {
    /// 对已经批准的阅读槽位保存定长摘要，跨窗口关闭即失效。
    pub fn new(encoded: &str) -> Self {
        use sha2::{Digest, Sha256};
        Self(Sha256::digest(encoded.as_bytes()).into())
    }
    /// 仅允许回传同一份图片数据。
    pub fn matches(&self, encoded: &str) -> bool {
        self.0 == Self::new(encoded).0
    }
}

/// 单次允许加载的图片数量上限。
const MAX_IMAGES: usize = 12;
/// 每张图片允许读取的最大字节数。
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

/// 调试时按完整地址查找本地图片。
#[cfg(debug_assertions)]
pub type LocalImage = fn(&str) -> Option<&'static [u8]>;

/// 单封邮件的受控图片与链接索引。
#[derive(Default)]
pub struct Sources {
    /// 离线模式专用的本机解析入口。
    #[cfg(debug_assertions)]
    local: Option<LocalImage>,
    /// 原文可见文字与资源的对应关系。
    layout: layout::Layout,
    /// 经限制的网页文档。
    pub web: Option<std::sync::Arc<owl_core::model::reading::WebDocument>>,
    /// v1.0.6 完整排版及槽位摘要，仅用于本次沙箱回读。
    pub(super) previous: Option<[u8; 32]>,
    /// 原生静态阅读结构与邮箱记录共享，避免同步和预览各复制一份。
    pub reading: std::sync::Arc<owl_core::model::reading::Body>,
    /// 按类别与来源登记的目标地址。
    urls: BTreeMap<(Kind, String), Vec<Url>>,
    /// 已提取的原信链接。
    pub links: Vec<Link>,
    /// 已发现的资源总数。
    total: usize,
    /// 因限制未保留的资源数量。
    pub omitted: bool,
}

impl Sources {
    /// 版本、完整标记、槽位偏移和来源一起绑定，不按域名或数量猜测对应关系。
    pub(super) fn document_digest(doc: &owl_core::model::reading::WebDocument) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        Some(Sha256::digest(serde_json::to_vec(doc).ok()?).into())
    }
    /// 回读原信必须匹配缓存文档。旧格式的字节偏移可不同，所有来源、次序及资源编号必须一致。
    pub fn matches_document(&self, cached: &owl_core::model::reading::WebDocument) -> bool {
        let Some(web) = self.web.as_deref() else {
            return false;
        };
        web == cached
            || (web.version == cached.version
                && self.previous.is_some()
                && web
                    .images
                    .iter()
                    .map(|(_, s, i)| (s, i))
                    .eq(cached.images.iter().map(|(_, s, i)| (s, i)))
                && self.previous == Self::document_digest(cached))
    }

    /// 本机调试适配器仍经过原信解析和图片分组，未匹配的 URL 禁止回退网络。
    #[cfg(debug_assertions)]
    pub fn local(raw: &[u8], expected: &str, image: LocalImage) -> Result<Self> {
        ensure!(!expected.is_empty(), "本地原信不匹配");
        let mut sources = wire::sources(raw, expected)?;
        sources.local = Some(image);
        Ok(sources)
    }

    /// 判断是否必须使用离线资源。
    pub fn is_local(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.local.is_some()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// 返回可定位的图像标记数量。
    pub(super) fn mark_count(&self) -> usize {
        self.layout.marks.len()
    }
    /// 根据原文位置找回图片来源与序号。
    pub(super) fn picture(&self, mark: usize) -> Option<(&str, usize)> {
        let (url, _) = self.layout.marks.get(mark)?;
        let host = url.domain()?;
        let index = self
            .urls
            .get(&(Kind::Image, host.to_owned()))?
            .iter()
            .position(|u| u == url)?;
        Some((host, index))
    }
    /// 收件解析和宿主接收索引时共同检查地址，不能信任对方提供的分组。
    fn allowed_host(url: &Url) -> Option<&str> {
        let domain = url.domain()?;
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || !domain.contains('.')
            || domain.len() > 253
            || domain.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            || [".localhost", ".local", ".internal", ".home.arpa"]
                .iter()
                .any(|s| domain.ends_with(s))
        {
            return None;
        }
        Some(domain)
    }

    /// 登记允许识别的资源地址。
    pub(super) fn add(&mut self, kind: Kind, raw: &str) {
        if raw.len() > 4096 {
            self.omitted = true;
            return;
        }
        let absolute;
        let raw = if raw.starts_with("//") {
            absolute = format!("https:{raw}");
            &absolute
        } else {
            raw
        };
        let Ok(mut url) = Url::parse(raw) else {
            self.omitted = true;
            return;
        };
        let Some(domain) = Self::allowed_host(&url) else {
            self.omitted = true;
            return;
        };
        let key = (kind, domain.to_owned());
        // 同一地址既是普通图又被标为追踪时，按更严格的追踪分组处理。
        url.set_fragment(None);
        if kind == Kind::Tracker {
            if let Some(images) = self.urls.get_mut(&(Kind::Image, key.1.clone())) {
                let before = images.len();
                images.retain(|u| u != &url);
                self.total -= before - images.len();
            }
        } else if self
            .urls
            .get(&(Kind::Tracker, key.1.clone()))
            .is_some_and(|v| v.contains(&url))
        {
            return;
        }
        if kind == Kind::Image {
            if self.layout.marks.len() >= 48 {
                self.omitted = true;
                return;
            }
            self.layout
                .marks
                .push((url.clone(), self.layout.text.len()));
        }
        if self.total >= MAX_IMAGES {
            self.omitted = true;
            return;
        }
        let group = self.urls.entry(key).or_default();
        if !group.contains(&url) {
            group.push(url);
            self.total += 1;
        }
    }

    /// 按指定类别列出主机和出现次数。
    pub fn domains(&self, kind: Kind) -> impl Iterator<Item = (&str, usize)> {
        self.urls
            .iter()
            .filter(move |((k, _), urls)| *k == kind && !urls.is_empty())
            .map(|((_, host), urls)| (host.as_str(), urls.len()))
    }

    /// 仅无查询参数的静态文件可在同一授权范围复用，动态地址只绑定当前邮件。
    pub fn static_keys(&self, host: &str) -> Vec<Option<[u8; 32]>> {
        use sha2::{Digest, Sha256};
        self.urls
            .get(&(Kind::Image, host.to_owned()))
            .into_iter()
            .flatten()
            .map(|u| {
                (u.query().is_none()
                    && u.path().rsplit_once('.').is_some_and(|(_, ext)| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "webp" | "gif"
                        )
                    }))
                .then(|| Sha256::digest(u.as_str().as_bytes()).into())
            })
            .collect()
    }
    /// 每一次操作只访问一个经用户确认的来源，返回静态 PNG，不让渲染层访问 URL。
    pub async fn load(&self, kind: Kind, domain: &str) -> Result<Vec<Vec<u8>>> {
        Ok(self
            .load_indexed(kind, domain)
            .await?
            .into_iter()
            .map(|(_, b)| b)
            .collect())
    }

    /// 部分请求失败时保留原始序号，避免将下一张图填到失败的位置。
    pub async fn load_indexed(&self, kind: Kind, domain: &str) -> Result<Vec<(usize, Vec<u8>)>> {
        self.load_for_view(kind, domain, false).await
    }
    /// 只有用户手动加载的普通图片才可播放小动画，自动缓存、检查和追踪图片保持静态。
    pub async fn load_manual(&self, kind: Kind, domain: &str) -> Result<Vec<(usize, Vec<u8>)>> {
        self.load_for_view(kind, domain, kind == Kind::Image).await
    }
    /// 共用来源、时间、连接和像素限制。每批只允许第一张图占用额外的动画预算。
    async fn load_for_view(
        &self,
        kind: Kind,
        domain: &str,
        play: bool,
    ) -> Result<Vec<(usize, Vec<u8>)>> {
        let urls = self
            .urls
            .get(&(kind, domain.to_owned()))
            .context("未找到该来源")?;
        #[cfg(debug_assertions)]
        if let Some(image) = self.local {
            let data = urls
                .iter()
                .map(|url| image(url.as_str()).context("没有对应的离线图片"))
                .collect::<Result<Vec<_>>>()?;
            return tokio::task::spawn_blocking(move || {
                data.into_iter()
                    .enumerate()
                    .map(|(index, bytes)| Ok((index, display_image(bytes, play && index == 0)?)))
                    .collect()
            })
            .await?;
        }
        let client = timeout(Duration::from_secs(5), client_for(domain))
            .await
            .context("解析图片来源超时")??;
        /// 限制进程内并发下载的数量。
        static GLOBAL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let mut pictures = Vec::new();
        let limit = tokio::time::Instant::now() + Duration::from_secs(25);
        // 同组共用已固定解析结果的客户端。丢弃任务集会取消剩余下载。
        let mut jobs = tokio::task::JoinSet::new();
        for (index, url) in urls.iter().enumerate() {
            if jobs.len() >= 2
                && let Some(Ok(Some(pic))) = jobs.join_next().await
            {
                pictures.push(pic)
            }
            if tokio::time::Instant::now() >= limit {
                break;
            }
            let url = url.clone();
            let client = client.clone();
            jobs.spawn(async move {
                let permit = tokio::time::timeout_at(limit, GLOBAL.acquire())
                    .await
                    .ok()?
                    .ok()?;
                let bytes = tokio::time::timeout_at(limit, download(&client, &url))
                    .await
                    .ok()?
                    .ok()?;
                let png = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    display_image(&bytes, play && index == 0)
                })
                .await
                .ok()?
                .ok()?;
                Some((index, png))
            });
        }
        while let Some(result) = jobs.join_next().await {
            if let Ok(Some(pic)) = result {
                pictures.push(pic)
            }
        }
        pictures.sort_by_key(|(index, _)| *index);
        ensure!(!pictures.is_empty(), "未加载到可显示的图片");
        Ok(pictures)
    }
}

/// 核对原信后重建访问来源。
pub fn read_sources(
    account: &Account,
    route: &super::Route,
    auth: &MailAuth,
    location: &Location,
    message_id: &str,
) -> Result<Sources> {
    read(
        connect_imap(account, route)?,
        account,
        auth,
        location,
        message_id,
    )
}

/// 从原始邮件提取可访问的资源。
pub(super) fn read(
    stream: impl std::io::Read + std::io::Write,
    account: &Account,
    auth: &MailAuth,
    location: &Location,
    message_id: &str,
) -> Result<Sources> {
    let mut client = imap::Client::new(stream);
    client.read_greeting()?;
    let mut session = login(client, account, auth)?;
    let mailbox = session.examine(&location.folder)?;
    ensure!(
        mailbox.uid_validity == Some(location.validity),
        "服务器邮件位置已变化"
    );
    let uid = location.uid;
    let heads = session.uid_fetch(uid.to_string(), "(UID RFC822.SIZE)")?;
    ensure!(
        heads
            .iter()
            .any(|h| h.uid == Some(uid) && h.size.is_some_and(|n| n as usize <= MAX_BYTES)),
        "原信不存在或超出限制"
    );
    let data = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")?;
    let raw = data
        .iter()
        .find(|m| m.uid == Some(uid))
        .and_then(|m| m.body())
        .context("原信不可用")?;
    let sources = wire::sources(raw, message_id)?;
    let _ = session.logout();
    Ok(sources)
}

/// 排除不允许直接访问的地址范围。
fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 198 && matches!(b, 18 | 19))
                || (a == 192 && matches!((b, c), (0, 0) | (88, 99))))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(0x3fff == a && b < 0x1000)
        }
    }
}

/// 为指定来源建立受约束的请求客户端。
async fn client_for(domain: &str) -> Result<Client> {
    let addresses = tokio::net::lookup_host((domain, 443))
        .await
        .context("无法解析图片来源，请检查网络")?
        .collect::<Vec<_>>();
    ensure!(
        !addresses.is_empty() && addresses.iter().all(|a| public_ip(a.ip())),
        "图片来源解析到了受限地址"
    );
    // 校验后固定连接地址，禁用代理和重定向，防止请求被转向未授权的主机。
    Ok(Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(domain, &addresses)
        .timeout(Duration::from_secs(8))
        .build()?)
}

/// 在大小和传输限制内获取图片。
async fn download(client: &Client, url: &Url) -> Result<Vec<u8>> {
    let mut response = client.get(url.clone()).send().await?;
    ensure!(
        response.status().is_success()
            && response
                .content_length()
                .is_none_or(|n| n <= MAX_IMAGE_BYTES as u64),
        "图片不可用"
    );
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(data.len() + chunk.len() <= MAX_IMAGE_BYTES, "图片超限");
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// 只把重新编码过的有界帧交给 GPUI，拒绝超大画布、过高帧率和无界解码。
fn animation(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::{
        AnimationDecoder, Delay, ImageDecoder,
        codecs::gif::{GifDecoder, GifEncoder, Repeat},
    };
    if bytes.len() > 512 * 1024 || !bytes.starts_with(b"GIF8") {
        return None;
    }
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);
    decoder.set_limits(limits).ok()?;
    let mut out = Vec::new();
    let mut count = 0;
    {
        let mut encoder = GifEncoder::new_with_speed(&mut out, 20);
        encoder.set_repeat(Repeat::Infinite).ok()?;
        for f in decoder.into_frames() {
            count += 1;
            if count > 24 || w * h * count > 512 * 1024 {
                return None;
            }
            let frame = f.ok()?;
            let (a, b) = frame.delay().numer_denom_ms();
            let delay = (a / b.max(1)).clamp(100, 5000);
            encoder
                .encode_frame(image::Frame::from_parts(
                    frame.into_buffer(),
                    0,
                    0,
                    Delay::from_numer_denom_ms(delay, 1),
                ))
                .ok()?;
        }
    }
    (count > 1 && out.len() <= 512 * 1024).then_some(out)
}
/// 图片在单独的受限进程解码。返回内容只允许有界 PNG 或明确允许的动画。
fn display_image(bytes: &[u8], play: bool) -> Result<Vec<u8>> {
    ensure!(bytes.len() <= MAX_IMAGE_BYTES, "图片过大");
    let data = crate::sandbox::dispatch(if play { 4 } else { 3 }, bytes)?;
    let png = data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && data.len() >= 33
        && (1..=1200).contains(&u32::from_be_bytes(data[16..20].try_into()?))
        && (1..=900).contains(&u32::from_be_bytes(data[20..24].try_into()?));
    let gif = play
        && data.len() <= 512 * 1024
        && data.len() >= 13
        && (data.starts_with(b"GIF89a") || data.starts_with(b"GIF87a"))
        && (1..=512).contains(&u16::from_le_bytes(data[6..8].try_into()?))
        && (1..=512).contains(&u16::from_le_bytes(data[8..10].try_into()?));
    ensure!(png || gif, "隔离图片格式无效");
    Ok(data)
}
/// 本地 CID、写信和引用共用隔离的静态图片处理。
pub fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
    display_image(bytes, false)
}
/// 子进程内执行，超出动画预算时只尝试静态首帧。
pub(crate) fn decode_image(bytes: &[u8], play: bool) -> Result<Vec<u8>> {
    ensure!(bytes.len() <= MAX_IMAGE_BYTES, "图片过大");
    if play && let Some(data) = animation(bytes) {
        return Ok(data);
    }
    let format = image::guess_format(bytes)?;
    ensure!(
        matches!(
            format,
            ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
        ),
        "格式受限"
    );
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode()?;
    let img = if img.width() > 1200 || img.height() > 900 {
        img.thumbnail(1200, 900)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    img.to_rgba8().write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 离线原信不匹配时不得回退联网。
    #[cfg(debug_assertions)]
    #[test]
    fn offline_sources_require_matching_original_and_never_fall_back() {
        let raw = b"Message-ID: <letter@example.invalid>\r\nContent-Type: text/html\r\n\r\n<img src='https://img.example.invalid/picture.png' width='300' height='200'>";
        assert!(Sources::local(raw, "other", |_| None).is_err());
        let src = Sources::local(raw, "letter@example.invalid", |_| None).unwrap();
        assert!(src.is_local());
        let result = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(src.load(Kind::Image, "img.example.invalid"));
        assert_eq!(result.unwrap_err().to_string(), "没有对应的离线图片");
    }

    /// 带查询参数或动态路径的资源不参与静态复用。
    #[test]
    fn static_resources_exclude_queries_and_dynamic_paths() {
        let mut src = Sources::default();
        for path in ["header.png", "sample.jpg?token=example", "dynamic"] {
            src.add(Kind::Image, &format!("https://static.example.org/{path}"));
        }
        assert!(matches!(
            src.static_keys("static.example.org").as_slice(),
            [Some(_), None, None]
        ));
    }
    /// 仅允许显式的安全公开地址。
    #[test]
    fn only_explicit_public_https_sources_are_eligible() {
        let mut sources = Sources::default();
        for raw in [
            "http://img.example/a",
            "https://user@img.example/a",
            "https://img.example:8080/a",
            "https://127.0.0.1/a",
            "//host.local/img",
            "file:///x",
            "https://[::1]/x",
        ] {
            sources.add(Kind::Image, raw);
        }
        assert_eq!(sources.domains(Kind::Image).count(), 0);
        for addr in [
            "0.0.0.0",
            "10.2.3.4",
            "172.20.0.1",
            "192.168.0.1",
            "100.100.100.200",
            "169.254.169.254",
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
            "fe80::1",
            "2002::1",
        ] {
            assert!(!public_ip(addr.parse().unwrap()), "{addr}");
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        sources.add(Kind::Image, "//cdn.example.com/a");
        sources.add(Kind::Image, "https://cdn.example.com/a#fragment");
        assert_eq!(
            sources.domains(Kind::Image).collect::<Vec<_>>(),
            [("cdn.example.com", 1)]
        );
        for i in 0..30 {
            sources.add(Kind::Image, &format!("https://img.example/{i}"));
        }
        assert_eq!(sources.total, MAX_IMAGES);
        assert!(sources.omitted);
    }

    /// 展示前必须完成图片解码校验。
    #[test]
    fn images_are_decoded_before_display() {
        assert!(normalize(b"<svg></svg>").is_err());
        assert!(normalize(b"<html>not an image</html>").is_err());
        let img = image::RgbaImage::new(1210, 23);
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        let bytes = normalize(&out.into_inner()).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 1200);
    }
}

/// 小动画仅在主动加载路径重编码，超帧数和普通加载只保留首帧。
#[cfg(test)]
#[test]
fn animation_limits_are_fail_closed() {
    use image::{Frame, RgbaImage, codecs::gif::GifEncoder};
    for count in [2, 25] {
        let mut data = vec![];
        {
            let mut encoder = GifEncoder::new(&mut data);
            for _ in 0..count {
                encoder
                    .encode_frame(Frame::new(RgbaImage::new(8, 8)))
                    .unwrap();
            }
        }
        assert!(display_image(&data, false).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(
            display_image(&data, true).unwrap().starts_with(b"GIF8"),
            count == 2
        );
    }
}
