//! Reviewed bilingual terms. Only fixed names with explicit aliases may be
//! edited locally. Technical nouns are guidance only (inflection matters).
//! @author Andersen
use super::{Language, structure};

/// 一组跨语言的规范用词。
struct Term {
    /// 推荐中文写法。
    zh: &'static str,
    /// 推荐英文写法。
    en: &'static str,
    /// 可识别的中文别称。
    zh_aliases: &'static [&'static str],
    /// 可识别的英文别称。
    en_aliases: &'static [&'static str],
}
/// 生成目标语言的用词提示。
const fn hint(zh: &'static str, en: &'static str) -> Term {
    Term {
        zh,
        en,
        zh_aliases: &[],
        en_aliases: &[],
    }
}
/// 内置产品与业务词表。
const TERMS: &[Term] = &[
    Term {
        zh_aliases: &["证书产品控制台"],
        en_aliases: &[
            "Certificate Product Console",
            "Certificate Products Console",
        ],
        ..hint("证书控制台", "Certificate Console")
    },
    Term {
        zh_aliases: &["邮件助理", "邮箱助手"],
        en_aliases: &["Email Assistant", "E-mail Assistant", "Mailbox Assistant"],
        ..hint("邮件助手", "Mail Assistant")
    },
    Term {
        zh_aliases: &["智能收件规则"],
        en_aliases: &["Smart Incoming Mail Rules", "Smart Inbox Rules"],
        ..hint("智能收信规则", "Smart Mail Rules")
    },
    Term {
        zh_aliases: &["邮件按主题合并", "按主题合并邮件", "按主题合并"],
        en_aliases: &[
            "Group Emails by Subject",
            "Group by Email Subject",
            "Group Mail by Subject",
            "Group Messages by Subject",
        ],
        ..hint("按主题聚合", "Group by Subject")
    },
    Term {
        zh_aliases: &["在独立窗口打开"],
        en_aliases: &["Open in Separate Window", "Open in a Separate Window"],
        ..hint("独立窗口打开", "Open in New Window")
    },
    Term {
        zh_aliases: &["分享邮件至会话"],
        en_aliases: &["Share Mail to Chat", "Share Emails to Chat"],
        ..hint("分享邮件到会话", "Share Email to Chat")
    },
    hint("进入控制台", "Open the console"),
    hint("Web服务器", "web server"),
    hint("ICP备案", "ICP filing"),
    hint("证书签发", "certificate issuance"),
    hint("数字证书管理服务", "Digital Certificate Management Service"),
    hint("证书链", "certificate chain"),
    hint("证书续费", "certificate renewal"),
    hint("域名验证", "domain validation"),
    hint("单点登录", "single sign-on"),
    hint("多因素认证", "multi-factor authentication"),
    hint("访问令牌", "access token"),
    hint("刷新令牌", "refresh token"),
    hint("负载均衡", "load balancing"),
    hint("对象存储", "object storage"),
    hint("共享邮箱", "shared mailbox"),
    hint("邮件转发", "email forwarding"),
    hint("自动回复", "automatic reply"),
    hint("信息安全", "information security"),
    hint("服务等级协议", "service level agreement"),
    hint("到期续费", "renewal upon expiry"),
    hint("付款期限", "payment terms"),
    hint("增值税", "value-added tax"),
    hint("对账单", "account statement"),
    hint("账单周期", "billing cycle"),
];

/// 按单词边界定位英文片段。
fn english_spans<'a>(
    lower: &'a str,
    needle: &'a str,
) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
    lower.match_indices(needle).filter_map(move |(start, _)| {
        let end = start + needle.len();
        let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
        (!lower[..start].ends_with(word) && !lower[end..].starts_with(word)).then_some(start..end)
    })
}
impl Term {
    // Only return static dictionary entries, never source text.
    fn pair(&self, lower: &str, target: Language) -> Option<(&'static str, &'static str)> {
        match target {
            Language::English => self
                .zh_aliases
                .iter()
                .copied()
                .chain([self.zh])
                .find(|s| lower.contains(s))
                .map(|zh| (zh, self.en)),
            Language::Chinese => self
                .en_aliases
                .iter()
                .copied()
                .chain([self.en])
                .find(|s| {
                    english_spans(lower, &s.to_ascii_lowercase())
                        .next()
                        .is_some()
                })
                .map(|en| (en, self.zh)),
            _ => None,
        }
    }
}

/// 为命中词条提供译法约束。
pub(super) fn guidance(source: &str, target: Language, existing: &str) -> String {
    let lower = source.to_ascii_lowercase();
    let pairs = TERMS
        .iter()
        .filter_map(|term| term.pair(&lower, target))
        .map(|(from, to)| format!("{from}→{to}"))
        .filter(|pair| !existing.contains(pair))
        .take(6)
        .collect::<Vec<_>>();
    let mut text = "保留否定、条件、期限、单位和版本号，不补写事实。".to_owned();
    if target == Language::English && source.contains("筛选") && source.contains("需要处理") {
        text.push_str(
            "筛选需要处理的邮件表示找出需处理的邮件，用 identify 或 pick out，不能译为排除。",
        );
    }
    if !pairs.is_empty() {
        text.push_str(&format!("统一用词（按语境变形）{}。", pairs.join("、")));
    }
    text
}

/// 按规范写法统一译文术语。
pub(super) fn normalize(source: &str, value: &str, target: &str) -> String {
    let Some(lang @ (Language::Chinese | Language::English)) = Language::parse(target) else {
        return value.into();
    };
    if !structure::safe(value)
        || value.contains("::")
        || value.contains(['/', '\\', '`'])
        || source.contains('`')
    {
        return value.into();
    }
    if lang == Language::English && !value.contains(['{', '}']) {
        match source.trim() {
            "点击进入控制台" | "进入控制台" => return "Open the console".into(),
            "点击查看详情" => return "View details".into(),
            _ => (),
        }
    }
    let mut text = value.to_owned();
    let lower_source = source.to_ascii_lowercase();
    for term in TERMS
        .iter()
        .filter(|term| !term.en_aliases.is_empty() || !term.zh_aliases.is_empty())
    {
        if term.pair(&lower_source, lang).is_none() {
            continue;
        }
        if lang == Language::English {
            for name in term.en_aliases.iter().copied().chain([term.en]) {
                let lower = text.to_ascii_lowercase();
                let mut start = 0;
                let mut result = String::new();
                for span in english_spans(&lower, &name.to_ascii_lowercase()) {
                    result.push_str(&text[start..span.start]);
                    result.push_str(term.en);
                    start = span.end;
                }
                if start != 0 {
                    result.push_str(&text[start..]);
                    text = result;
                }
            }
        } else {
            for alias in term.zh_aliases {
                text = text.replace(alias, term.zh);
            }
        }
    }
    if lang == Language::English {
        if source.contains("筛选需要处理的")
            && !source.contains("不需要")
            && !source.contains("不要")
            && !source.contains("排除")
            && !source.contains("过滤掉")
        {
            // Only disambiguate this positive action, without touching negative or unrelated filters.
            for noun in [
                "important messages",
                "important emails",
                "messages",
                "emails",
            ] {
                let phrase = format!("filter out {noun} that need attention");
                text = text.replace(&phrase, &format!("identify {noun} that need attention"));
            }
        }
        if lower_source.contains("web服务器") || lower_source.contains("web 服务器") {
            text = text.replace(" Web server", " web server");
        }
        if source.contains("下载") && source.contains("APP") {
            text = text.replace(" APP ", " app ").replace(" APP.", " app.");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 保持动作方向和功能名大小写。
    #[test]
    fn preserve_action_direction_and_feature_case() {
        let input = "You can filter out important messages that need attention.";
        assert_eq!(
            normalize("筛选需要处理的重要消息", input, "en"),
            "You can identify important messages that need attention."
        );
        assert_eq!(normalize("过滤掉这类提示", input, "en"), input);
        assert_eq!(
            normalize("邮件按主题合并", "Group emails by subject", "en"),
            "Group by Subject"
        );
        assert_eq!(
            normalize("邮箱助手", "Mailbox Assistant", "en"),
            "Mail Assistant"
        );
    }
    /// 专名替换不越过链接与标识符边界。
    #[test]
    fn fixed_names_respect_scope_links_and_identifiers() {
        for value in [
            "https://example.invalid/Email Assistant",
            "Test_Email Assistant",
            "Email Assistant-ID",
            "Email Assistants",
            "`Email Assistant`",
            "foo@example.invalid Email Assistant",
            "<b>Email Assistant</b>",
        ] {
            assert_eq!(normalize("邮件助手", value, "en"), value);
        }
        assert_eq!(
            normalize(
                "邮件助手",
                "Open email assistant {LINK1} before 08:30 UTC.",
                "en"
            ),
            "Open Mail Assistant {LINK1} before 08:30 UTC."
        );
        assert_eq!(
            normalize("其他服务", "Email Assistant", "en"),
            "Email Assistant"
        );
        assert_eq!(
            normalize("邮件助手", "Email Assistant", "fr"),
            "Email Assistant"
        );
        assert_eq!(
            normalize("Mail Assistant-ID", "邮件助理", "zh-Hans"),
            "邮件助理"
        );
        assert!(!guidance("access token-1", Language::Chinese, "").contains('→'));
        assert!(!guidance("邮件助手", Language::French, "").contains('→'));
    }
}
