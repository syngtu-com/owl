//! 离线分析所用的结构特征。只解析字符串，不解析 DNS、不发起请求。
//! @author Andersen
pub mod content;
use crate::model::Mail;
use percent_encoding::percent_decode_str;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeSet, sync::LazyLock};
use url::Url;

/// 安全中心可单独说明的风险类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// 链接文字与目标不符。
    Mismatch,
    /// 疑似伪装的地址。
    Disguised,
    /// 非安全登录入口。
    InsecureLogin,
    /// 可能直接下载文件。
    Download,
    /// 包含主动执行内容。
    Active,
    /// 附件类型存在风险。
    Attachment,
    /// 检查范围不完整。
    Incomplete,
    /// 组织规则附加限制。
    Organization,
    /// 命中发件人阻止名单。
    DeniedSender,
    /// 涉嫌钓鱼引导。
    Phishing,
    /// 涉嫌冒用身份。
    Impersonation,
    /// 涉及付款风险。
    Payment,
    /// 图片文字提示风险。
    ImageText,
    /// 二维码含外部目标。
    QrLink,
}
impl Risk {
    /// 生成可见风险说明。
    pub fn label(self) -> &'static str {
        match self {
            Self::Mismatch => "链接文字与目标域名不符",
            Self::Disguised => "链接包含身份伪装或异常地址",
            Self::InsecureLogin => "登录或密码链接未使用 HTTPS",
            Self::Download => "链接指向可执行文件或脚本",
            Self::Active => "包含脚本、表单或危险协议",
            Self::Attachment => "含可执行文件或脚本附件",
            Self::Incomplete => "内容超限或解析失败，未能完整检测",
            Self::Organization => "组织策略要求复核",
            Self::DeniedSender => "发件地址或域名命中黑名单",
            Self::Phishing => "AI 提示疑似钓鱼或索取凭据",
            Self::Impersonation => "AI 提示疑似冒充他人身份",
            Self::Payment => "AI 提示疑似异常转账或变更收款账户",
            Self::ImageText => "图片包含可疑登录或付款要求",
            Self::QrLink => "二维码包含需要核实的外链或付款请求",
        }
    }
}

/// 单封邮件的检查结果。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Findings {
    /// 已命中的风险类别。
    pub risks: BTreeSet<Risk>,
    /// 是否包含远程图片。
    pub remote_images: bool,
    /// 可按来源复核的内容清单。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<content::Item>,
    /// 旧缓存只有本机检测，升级时沿用结果。
    #[serde(default = "legacy_local")]
    pub local: bool,
    /// 图片检查状态。
    #[serde(default)]
    pub images: bool,
    /// 二维码检查状态。
    #[serde(default)]
    pub qr: bool,
    /// 模型返回的风险评分。
    #[serde(default)]
    pub ai_score: Option<u8>,
    /// 发件人是否命中信任规则。
    #[serde(default)]
    pub trusted: bool,
    /// 用户是否明确解除限制。
    #[serde(default)]
    pub released: bool,
    /// 仅收起本封邮件的复核提醒，不解除拦截，也不修改邮件的已读状态。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledged_at: Option<i64>,
    /// 该邮件的本地处置记录。
    #[serde(default)]
    pub history: Vec<SecurityEvent>,
}
/// 兼容缺少本机检查标志的旧记录。
fn legacy_local() -> bool {
    true
}

/// 安全处理所处环节。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// 本机静态检查。
    Local,
    /// 图片内容检查。
    Images,
    /// 模型辅助判断。
    Model,
    /// 手动放行。
    Release,
    /// 恢复限制。
    Reinstate,
}
impl Stage {
    /// 提供处理环节的显示名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "本机检测",
            Self::Images => "图片检测",
            Self::Model => "AI 增强",
            Self::Release => "已恢复误报",
            Self::Reinstate => "已重新拦截",
        }
    }
}
/// 可供追溯的单次安全事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityEvent {
    /// 事件发生时间戳。
    pub at: i64,
    /// 触发记录的检查环节。
    pub stage: Stage,
    /// 是否阻止继续处理。
    pub stopped: bool,
}

/// 发件人级别的处理偏好。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SenderRule {
    /// 阻止匹配发件人。
    Block,
    /// 信任匹配发件人。
    Trust,
}
/// 按规范化地址索引的规则集。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SenderRules(pub std::collections::BTreeMap<String, SenderRule>);
impl SenderRules {
    /// 校验并统一发件人匹配键。
    pub fn normalize(value: &str) -> anyhow::Result<String> {
        let text = value.trim().to_ascii_lowercase();
        let (user, domain) = text.split_once('@').unwrap_or(("", &text));
        anyhow::ensure!(
            domain.len() <= 253
                && domain.contains('.')
                && domain.split('.').all(|p| !p.is_empty()
                    && p.len() <= 63
                    && !p.starts_with('-')
                    && !p.ends_with('-')
                    && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')),
            "请填写完整邮箱地址或域名，例如 example.com"
        );
        anyhow::ensure!(
            user.len() <= 64
                && !user.starts_with('.')
                && !user.ends_with('.')
                && !user.contains("..")
                && user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_{}~|".contains(&b)),
            "发件人地址格式无效"
        );
        Ok(format!("{user}@{domain}"))
    }
    /// 按来信地址查询精确规则。
    pub fn lookup(&self, from: &str) -> Option<SenderRule> {
        let from = from.trim().to_ascii_lowercase();
        let (user, domain) = from.split_once('@')?;
        if user.is_empty() || domain.contains('@') {
            return None;
        }
        let exact = self.0.get(&from);
        let group = self.0.get(&format!("@{domain}"));
        if [exact, group].contains(&Some(&SenderRule::Block)) {
            Some(SenderRule::Block)
        } else {
            exact.or(group).copied()
        }
    }
}
/// 单封邮件允许的人工复核动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskReview {
    /// 标记提醒已阅，不解除拦截。
    Acknowledge,
    /// 恢复提醒为待复核。
    Reopen,
    /// 解除当前限制。
    Release,
    /// 重新启用限制。
    Reinstate,
}

impl Findings {
    /// 判断是否仍需展示待复核提示。
    pub fn needs_review(&self) -> bool {
        self.blocked() && self.acknowledged_at.is_none()
    }

    /// 应用用户选择并记录复核状态。
    pub fn review(&mut self, action: RiskReview) -> anyhow::Result<()> {
        match action {
            RiskReview::Acknowledge if self.needs_review() => {
                self.acknowledged_at = Some(chrono::Utc::now().timestamp());
            }
            RiskReview::Reopen if self.blocked() && self.acknowledged_at.is_some() => {
                self.acknowledged_at = None;
            }
            RiskReview::Release if self.blocked() => {
                self.released = true;
                self.record(Stage::Release);
            }
            RiskReview::Reinstate if self.released && !self.risks.is_empty() => {
                self.released = false;
                self.record(Stage::Reinstate);
            }
            _ => anyhow::bail!("风险状态已变化，请重新核对"),
        }
        Ok(())
    }

    /// 判断当前风险是否要求阻断后续流程。
    pub fn blocked(&self) -> bool {
        !self.released && !self.risks.is_empty()
    }
    /// 追加检查环节和拦截结果。
    pub fn record(&mut self, stage: Stage) {
        // 新检测或拦截状态变化后，之前的知晓标记不再适用。
        self.acknowledged_at = None;
        if self.history.len() >= 64 {
            self.history.remove(0);
        }
        self.history.push(SecurityEvent {
            at: chrono::Utc::now().timestamp(),
            stage,
            stopped: self.blocked(),
        });
    }
    /// 汇总需要用户关注的原因。
    pub fn reason(&self) -> String {
        self.risks
            .iter()
            .map(|r| r.label())
            .collect::<Vec<_>>()
            .join("、")
    }

    /// 返回目标主机供 HTML 锚文本比对，调用方不会持久化地址。
    pub fn link(&mut self, value: &str) -> Option<String> {
        let s = value.trim();
        if s.len() > 8192 {
            self.risks.insert(Risk::Incomplete);
            return None;
        }
        let url = parse(s)?;
        if matches!(
            url.scheme(),
            "javascript" | "vbscript" | "data" | "file" | "ms-msdt" | "shell" | "mshta"
        ) {
            self.risks.insert(Risk::Active);
            return None;
        }
        if !matches!(url.scheme(), "http" | "https" | "ftp") {
            return None;
        }
        let host = url.host_str()?;
        if !url.username().is_empty()
            || url.password().is_some()
            || matches!(url.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)))
            || s.chars().any(|c| matches!(c,'\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        {
            self.risks.insert(Risk::Disguised);
        }
        let path = percent_decode_str(url.path()).decode_utf8_lossy();
        if url.scheme() == "http"
            && path.split(['/', '.', '-', '_']).any(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "login" | "signin" | "password" | "credentials"
                )
            })
        {
            self.risks.insert(Risk::InsecureLogin);
        }
        if executable(&path)
            || url.query_pairs().any(|(key, v)| {
                let is_file = matches!(
                    key.to_ascii_lowercase().as_str(),
                    "file" | "filename" | "download" | "attachment" | "name"
                );
                executable(&v)
                    && (is_file || v.contains('/') || !v.to_ascii_lowercase().ends_with(".com"))
            })
        {
            self.risks.insert(Risk::Download);
        }
        Some(host.trim_end_matches('.').to_owned())
    }
    /// 比较可见文字与实际链接目标。
    pub fn anchor(&mut self, target: &str, label: &str) {
        let value = label.trim();
        let shown = if value.contains("://") {
            parse(value)
        } else if value.contains('.')
            && !value.contains([' ', '@'])
            && value.is_ascii()
            && value
                .split('/')
                .next()
                .is_some_and(|v| v.chars().any(|c| c.is_ascii_alphabetic()))
        {
            Url::parse(&format!("https://{value}")).ok()
        } else {
            None
        };
        if let Some(domain) = shown.as_ref().and_then(Url::host_str)
            && domain.trim_end_matches('.').trim_start_matches("www.")
                != target.trim_start_matches("www.")
            && (value.contains("://")
                || !matches!(
                    domain.rsplit('.').next(),
                    Some("pdf" | "zip" | "docx" | "jpg" | "png" | "xlsx")
                ))
        {
            self.risks.insert(Risk::Mismatch);
        }
    }
    /// 扫描纯文字中的可疑地址。
    pub fn text(&mut self, text: &str) {
        for (n, m) in LINKS.find_iter(text).enumerate() {
            if n >= 1024 {
                self.risks.insert(Risk::Incomplete);
                break;
            }
            self.link(
                m.as_str()
                    .trim_end_matches(['.', ',', ';', ':', '!', ')', ']', '}']),
            );
        }
    }
}
/// 解析安全检查支持的网址。
fn parse(s: &str) -> Option<Url> {
    if s.starts_with("//") {
        Url::parse(&format!("https:{s}")).ok()
    } else if s.get(..4).is_some_and(|v| v.eq_ignore_ascii_case("www.")) {
        Url::parse(&format!("https://{s}")).ok()
    } else {
        Url::parse(s).ok()
    }
}
/// 判断路径是否指向可执行内容。
pub fn executable(path: &str) -> bool {
    let name = path.trim_end_matches([' ', '.', '/', '\\']);
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "com"
            | "scr"
            | "msi"
            | "msp"
            | "bat"
            | "cmd"
            | "ps1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "hta"
            | "lnk"
            | "url"
            | "jar"
            | "dll"
            | "reg"
            | "sh"
            | "command"
            | "app"
            | "dmg"
            | "pkg"
            | "apk"
            | "iso"
            | "img"
    )
}

/// 定位正文中的候选链接。
static LINKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:https?://|ftp://|www\.|//|javascript:|vbscript:|data:text/|(?-u:\b)(?:file|shell):|ms-msdt:|mshta:)[^\s<>"'，。；！？、（）【】“”]+"#).unwrap()
});

impl Mail {
    /// 检查原信是否会请求外部图片。
    pub fn has_remote_images(&self) -> bool {
        self.security.as_ref().is_some_and(|s| s.remote_images)
            || self.html_signals.as_ref().is_some_and(|s| s.remote_images)
    }

    /// 判断是否应进入待复核列表。
    pub fn needs_security_review(&self) -> bool {
        self.security.as_ref().is_some_and(Findings::needs_review)
    }
    /// 计算当前邮件的内容限制。
    pub fn restricted(&self) -> bool {
        self.security.as_ref().is_some_and(Findings::blocked)
    }
    /// 按安全状态过滤供展示的文字。
    pub fn filtered<'a>(&self, text: &'a str) -> Cow<'a, str> {
        self.filtered_with(text, "〔已屏蔽外链〕")
    }
    /// 仅替换检测到的外链。标记按纯文本处理，不展开正则捕获组。
    pub fn filtered_with<'a>(&self, text: &'a str, marker: &str) -> Cow<'a, str> {
        if self.restricted() {
            LINKS.replace_all(text, regex::NoExpand(marker))
        } else {
            Cow::Borrowed(text)
        }
    }
    /// 为多语言列表保留已脱敏的文本片段，不包含原链接。
    pub fn blocked_parts<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        (self.restricted() && LINKS.is_match(text)).then(|| LINKS.split(text).collect())
    }
    /// 准备允许阅读的正文。
    pub fn display_body(&self) -> Cow<'_, str> {
        self.filtered(&self.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 检测伪装目的地和编码后的下载路径。
    #[test]
    fn detects_disguised_destinations_and_decoded_downloads() {
        let mut f = Findings::default();
        f.anchor("other.example", "trusted.com");
        f.text("点击 https://trusted.example@other.example/login 或 https://example.org/get?file=invoice%2eSCR。");
        assert_eq!(
            f.risks,
            BTreeSet::from([Risk::Mismatch, Risk::Disguised, Risk::Download])
        );
        assert!(executable("offer.pdf.CmD"));
        assert!(!executable("offer.pdf"));
    }
    /// 普通链接与未扫描邮件保持原显示方式。
    #[test]
    fn ordinary_web_links_and_unscanned_messages_are_unchanged() {
        let mut f = Findings::default();
        f.text(
            "profile:abc https://example.com/report.pdf?ref=example.com 或 https://example.com/faq",
        );
        assert!(!f.blocked());
        let m = Mail {
            body: "https://download.example/installer.exe".into(),
            ..Default::default()
        };
        assert_eq!(m.display_body(), m.body);
    }
}
