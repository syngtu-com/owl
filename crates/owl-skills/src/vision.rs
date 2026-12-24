//! 图片文字及二维码仅在本机内存中存在。无识别引擎时不把图片发给模型。
//! @author Andersen
use owl_core::{
    model::File,
    safety::{Findings, Risk},
};

/// 当前构建是否提供本机图像识别。
pub const AVAILABLE: bool = cfg!(target_os = "macos");
/// 按附件扩展名筛选可送入本机识别器的图片。
pub fn supported(file: &File) -> bool {
    file.name.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "heic"
        )
    })
}

/// 调用本机框架识别图片中的文字和二维码。
#[cfg(target_os = "macos")]
fn recognize(bytes: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    unsafe extern "C" {
        /// 同步读取 size 字节，最多写入 cap 字节的 JSON，失败时返回零。
        fn owl_vision(data: *const u8, size: usize, out: *mut u8, cap: usize) -> usize;
    }
    let mut out = vec![0u8; 65536];
    // SAFETY: 本机接口在调用期间复制输入，写入长度不超过输出缓冲区容量。
    let len = unsafe { owl_vision(bytes.as_ptr(), bytes.len(), out.as_mut_ptr(), out.len()) };
    serde_json::from_slice(out.get(..len)?).ok()
}
/// 不支持的平台返回空识别结果。
#[cfg(not(target_os = "macos"))]
fn recognize(_: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    None
}

/// 用户在本机明确要求查看二维码时重新解析，不持久化原文。
pub fn preview_codes(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() > 5 * 1024 * 1024 {
        return None;
    }
    recognize(bytes).map(|(codes, _)| {
        codes
            .into_iter()
            .take(12)
            .filter(|s| s.len() <= 4096)
            .collect()
    })
}

/// 对单张资源提取风险线索。
pub fn inspect(bytes: &[u8]) -> Findings {
    let mut f = Findings::default();
    if let Some((codes, text)) = recognize(bytes) {
        analyze(&mut f, &codes, &text.join("\n"));
    } else {
        f.risks.insert(Risk::Incomplete);
    }
    f
}
/// 汇总图片检测信号且不保留原始识别文字。
fn analyze(f: &mut Findings, codes: &[String], text: &str) {
    f.qr = !codes.is_empty();
    for code in codes {
        let value = code.trim().to_ascii_lowercase();
        f.text(&value);
        if f.link(&value).is_some()
            || value.contains("://")
            || value.starts_with("bitcoin:")
            || value.starts_with("upi:")
        {
            f.risks.insert(Risk::QrLink);
        }
    }
    f.text(text);
    let words = text
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<String>();
    if [
        "提供验证码",
        "输入银行卡密码",
        "立即转账",
        "更换收款账户",
        "扫码支付",
        "扫码登录",
        "verifyyourpassword",
        "wirefunds",
        "sendyourpassword",
    ]
    .iter()
    .any(|s| words.contains(s))
    {
        f.risks.insert(Risk::ImageText);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 仅保存本地风险分类而不记录图片原文。
    #[test]
    fn local_image_evidence_is_classified_without_keeping_text() {
        let mut f = Findings::default();
        analyze(
            &mut f,
            &["https://example.invalid/bill.exe".into()],
            "请 立即转账",
        );
        assert!(
            f.qr && f.risks.contains(&Risk::Download)
                && f.risks.contains(&Risk::QrLink)
                && f.risks.contains(&Risk::ImageText)
        );
        assert!(!serde_json::to_string(&f).unwrap().contains("example"));
        assert!(inspect(b"invalid").risks.contains(&Risk::Incomplete));
    }
}
