//! Exact, reviewed translations only. Never carry model output, identifiers,
//! URLs or arbitrary text between messages, senders or accounts.
//! @author Andersen
use super::{Language, structure};

// Navigation labels are ambiguous in prose. Require the verified link role.
const LABELS: &[(&str, &str)] = &[
    ("产品", "Products"),
    ("解决方案", "Solutions"),
    ("文档与社区", "Docs & Community"),
    ("文档中心", "Documentation"),
    ("帮助中心", "Help Center"),
    ("免费试用", "Free Trial"),
    ("定价", "Pricing"),
    ("云市场", "Cloud Marketplace"),
    ("关于我们", "About Us"),
    ("联系我们", "Contact Us"),
    ("了解更多", "Learn More"),
    ("查看详情", "View Details"),
    ("隐私政策", "Privacy Policy"),
    ("服务条款", "Terms of Service"),
    ("取消订阅", "Unsubscribe"),
    ("管理订阅", "Manage Subscriptions"),
    ("设置订阅", "Subscription Settings"),
];
/// 可复用的固定通知模板。
const NOTICES: &[(&str, &str)] = &[
    (
        "本邮件为系统邮件，请勿回复。",
        "This is an automated email. Please do not reply.",
    ),
    (
        "此邮件由系统自动发送，请勿直接回复。",
        "This message was sent automatically. Please do not reply directly.",
    ),
    (
        "请勿直接回复此邮件。",
        "Please do not reply directly to this email.",
    ),
];

/// 按语言和原文匹配本地译法。
pub(super) fn lookup(source: &str, key: &[u8; 32], target: Language) -> Option<String> {
    let link = *key == structure::block_key(source, true);
    let table = if link { LABELS } else { NOTICES };
    let text = if link {
        source.strip_suffix(['。', '.']).unwrap_or(source)
    } else {
        source
    };
    let value = table.iter().find_map(|&(zh, en)| match target {
        Language::English if text == zh => Some(en),
        Language::Chinese if text.eq_ignore_ascii_case(en) => Some(zh),
        _ => None,
    })?;
    let mut translated = value.to_owned();
    if source != text {
        translated.push(if target == Language::English {
            '.'
        } else {
            '。'
        });
    }
    Some(translated)
}
