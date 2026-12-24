//! 仅调试构建支持离线投递。数据目录由构建者指定，绝不从邮件或用户偏好加载代码。
//! @author Andersen
use std::{collections::HashMap, fs, path::Path, sync::OnceLock};

/// 公开构建可用的最小原信，只引用本地提供的图片。
const SAMPLE: &[u8] = b"From: demo@example.invalid\r\nMessage-ID: <sample@example.invalid>\r\nContent-Type: text/html\r\n\r\n<img src=\"https://sample.example.invalid/owl.png\">";
/// 原信按邮箱键、本地邮件编号和邮件头标识联合索引。
type MailKey = (String, String, String);

/// 启动时读取的离线样本，只供调试进程使用。
#[derive(Default)]
struct Samples {
    /// 原信的完整字节，供邮件解析器验证原始排版。
    messages: HashMap<MailKey, Vec<u8>>,
    /// 按完整地址查找的图片内容，查询参数也参与匹配。
    images: HashMap<String, Vec<u8>>,
}
/// 一次初始化后保持只读，供后台投递和界面线程共用。
static DATA: OnceLock<Samples> = OnceLock::new();

/// 地址和两个服务器必须同时命中，避免拦截真实邮箱。
fn matches_account(email: &str, imap: &str, smtp: &str) -> bool {
    matches!(email, "work@example.com" | "life@example.com")
        && imap == "imap.example.invalid"
        && smtp == "smtp.example.invalid"
}

/// 限制样本文件名和后缀，重复映射或目录外引用会中止加载。
fn load(folder: &Path) -> Samples {
    let mut samples = Samples::default();
    let manifest = fs::read_to_string(folder.join("samples.tsv")).expect("无法读取开发样本清单");
    for line in manifest.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let read = |name: &str, ext: &str| {
            assert!(
                name.ends_with(ext)
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            );
            let file = folder.join(name);
            assert!(file.is_file() && !file.is_symlink());
            fs::read(file).expect("开发样本读取失败")
        };
        match fields.as_slice() {
            ["mail", owner, id, mid, file] => {
                let key = (owner.to_string(), id.to_string(), mid.to_string());
                assert!(samples.messages.insert(key, read(file, ".eml")).is_none());
            }
            ["image", url, file] => {
                assert!(
                    samples
                        .images
                        .insert(url.to_string(), read(file, ".png"))
                        .is_none()
                );
            }
            _ => panic!("开发样本格式无效"),
        }
    }
    samples
}

/// 只有三项标识都相符才返回原信，未命中时不访问服务器。
fn raw(owner: &str, id: &str, mid: &str) -> Option<&'static [u8]> {
    if (owner, id, mid)
        == (
            "work@example.com|imap.example.invalid",
            "sample",
            "sample@example.invalid",
        )
    {
        return Some(SAMPLE);
    }
    DATA.get()?
        .messages
        .get(&(owner.into(), id.into(), mid.into()))
        .map(Vec::as_slice)
}

/// 仅提供随附图标或清单中精确匹配的离线资源。
fn asset(url: &str) -> Option<&'static [u8]> {
    if url == "https://sample.example.invalid/owl.png" {
        return Some(include_bytes!("../assets/owl.png"));
    }
    DATA.get()?.images.get(url).map(Vec::as_slice)
}

/// 将调试专用的匹配和读取函数交给桌面宿主。
pub fn register() {
    if let Some(folder) = option_env!("OWL_DEVELOPMENT_SAMPLES") {
        DATA.get_or_init(|| load(Path::new(folder)));
    }
    owl_desktop::register_offline(owl_desktop::OfflineMail {
        matches: matches_account,
        original: raw,
        image: asset,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 任一服务器或邮箱地址发生变化都应退出模拟路径。
    #[test]
    fn simulation_requires_exact_addresses_and_both_hosts() {
        let (imap, smtp) = ("imap.example.invalid", "smtp.example.invalid");
        for address in ["work@example.com", "life@example.com"] {
            assert!(matches_account(address, imap, smtp));
            assert!(!matches_account(address, "imap.example.org", smtp));
            assert!(!matches_account(address, imap, "smtp.example.org"));
        }
        assert!(!matches_account("other@example.com", imap, smtp));
    }
    /// 验证内置样例独立可用，并逐条核对外部清单的查找边界。
    #[test]
    fn samples_are_exact_and_optional() {
        register();
        let owner = "work@example.com|imap.example.invalid";
        assert!(raw(owner, "sample", "sample@example.invalid").is_some());
        assert!(raw(owner, "sample", "wrong").is_none());
        assert!(
            raw(
                "life@example.com|imap.example.invalid",
                "sample",
                "sample@example.invalid"
            )
            .is_none()
        );
        assert!(asset("https://sample.example.invalid/owl.png?bad").is_none());
        assert!(asset("https://sample.example.invalid/owl.png").is_some());
        if let Some(samples) = DATA.get() {
            assert!(!samples.messages.is_empty() && !samples.images.is_empty());
            for ((owner, id, mid), bytes) in &samples.messages {
                assert_eq!(raw(owner, id, mid), Some(bytes.as_slice()));
                assert!(raw(owner, id, "").is_none());
            }
            for (url, bytes) in &samples.images {
                assert_eq!(asset(url), Some(bytes.as_slice()));
                assert!(asset(&format!("{url}?extra")).is_none());
            }
        }
    }
}
