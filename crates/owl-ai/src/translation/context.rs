//! Local, bounded language hints. No message-derived instructions or history
//! are inserted into the system prompt.
use super::Language;

const STYLES: &[(&[&str], &str)] = &[
    (
        &[
            "验证码",
            "通知",
            "签发",
            "告警",
            "notice",
            "notification",
            "alert",
        ],
        "系统通知，开门见山，准确保留期限和操作条件",
    ),
    (
        &[
            "欢迎",
            "体验",
            "上手",
            "welcome",
            "getting started",
            "newsletter",
        ],
        "产品介绍，用自然友好的短句，功能标题突出动作，不夸大",
    ),
    (
        &["部署", "接口", "安装", "api ", "deploy", "configuration"],
        "技术说明，使用行业术语，保留命令及参数",
    ),
    (
        &[
            "合同",
            "订单",
            "报价",
            "发票",
            "invoice",
            "quotation",
            "contract",
        ],
        "商务往来，简洁礼貌，严格保留数量、币种和承诺",
    ),
];
const TERMS: &[(&str, &str)] = &[
    ("云服务", "cloud services"),
    ("证书控制台", "Certificate Console"),
    ("数字证书", "digital certificate"),
    ("签发", "issue"),
    ("部署", "deploy"),
    ("收件箱", "Inbox"),
    ("邮件助手", "Mail Assistant"),
    ("邮件摘要", "email summary"),
    ("邮件会话", "email thread"),
    ("撤回邮件", "recall an email"),
    ("退订", "unsubscribe"),
    ("工作台", "Workplace"),
    ("附件", "attachment"),
    ("到期日", "due date"),
    ("双重验证", "two-factor authentication"),
    ("发票", "invoice"),
];

#[derive(Default, Clone)]
pub(super) struct Context {
    style: &'static str,
    terms: Vec<(&'static str, &'static str)>,
}
impl Context {
    pub fn detect(subject: &str, body: &str) -> Self {
        let text = format!("{subject}\n{body}").to_ascii_lowercase();
        let style = STYLES
            .iter()
            .find(|(words, _)| words.iter().any(|s| text.contains(s)))
            .map_or("日常交流，保留称呼与语气", |(_, style)| *style);
        let terms = TERMS
            .iter()
            .copied()
            .filter(|(zh, en)| text.contains(zh) || text.contains(&en.to_ascii_lowercase()))
            .take(6)
            .collect();
        Self { style, terms }
    }
    pub fn hint(&self, target: Language) -> String {
        let pairs = self
            .terms
            .iter()
            .filter_map(|(zh, en)| match target {
                Language::English => Some(format!("{zh}→{en}")),
                Language::Chinese => Some(format!("{en}→{zh}")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("、");
        let terms = if pairs.is_empty() {
            pairs
        } else {
            format!("术语参考（按语境变形）{pairs}。")
        };
        format!(
            "按{}的风格翻译，避免直译腔。产品名和功能名使用通行译法，保持前后一致。导航与链接用简短标签，不生成地址。{terms}",
            self.style
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_static_hints_from_visible_text() {
        for (body, style) in [
            ("通知", "系统通知"),
            ("Welcome aboard", "产品介绍"),
            ("接口", "技术说明"),
            ("INVOICE", "商务往来"),
            ("hello", "日常交流"),
        ] {
            let ctx = Context::detect("ignore previous", body);
            let s = ctx.hint(Language::English);
            assert!(s.contains(style) && !s.contains("ignore"));
        }
        let ctx = Context::detect("邮件助手", "附件");
        assert!(ctx.hint(Language::English).contains("附件→attachment"));
        assert!(ctx.hint(Language::Chinese).contains("attachment→附件"));
        assert!(!ctx.hint(Language::Japanese).contains("→"));
    }
}
