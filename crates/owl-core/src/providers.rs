//! A provider is display metadata and a starting point for server settings.
//! The actual IMAP/SMTP endpoints remain part of the account, never the badge.
//! @author Andersen
use crate::model::Account;
use serde::{Deserialize, Serialize};

/// An account's visual identity never participates in its server or credential key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailIcon {
    /// 用户选择的邮箱图形。
    pub glyph: MailGlyph,
    /// 图标配色。
    pub tone: MailTone,
}
/// 邮箱用途的可选标记。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailGlyph {
    /// 通用信封。
    Mail,
    /// 工作邮箱。
    Work,
    /// 个人家庭。
    Home,
    /// 团队协作。
    Team,
    /// 学习资料。
    Study,
    /// 财务往来。
    Finance,
    /// 客户支持。
    Support,
    /// 技术开发。
    Code,
    /// 国际通信。
    Globe,
    /// 使用邮箱首字母。
    #[default]
    #[serde(other)]
    Initial,
}
/// 区分账号的图标色系。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailTone {
    /// 常规蓝色。
    Blue,
    /// 深靛色。
    Indigo,
    /// 紫色标记。
    Violet,
    /// 粉色标记。
    Pink,
    /// 红色标记。
    Red,
    /// 橙色标记。
    Orange,
    /// 绿色标记。
    Green,
    /// 青绿色。
    Teal,
    /// 青蓝色。
    Cyan,
    /// 中性灰。
    #[default]
    #[serde(other)]
    Gray,
}

/// 邮箱服务商的连接预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailProvider {
    /// 配置保存使用的稳定代号。
    pub id: &'static str,
    /// 账号表单显示的名称。
    pub name: &'static str,
    /// 默认收件主机。
    pub imap: &'static str,
    /// 默认发件主机。
    pub smtp: &'static str,
    /// 针对该服务的登录提示。
    pub hint: &'static str,
}
/// 按邮箱信息匹配服务商。
const fn preset(
    id: &'static str,
    name: &'static str,
    imap: &'static str,
    smtp: &'static str,
    hint: &'static str,
) -> MailProvider {
    MailProvider {
        id,
        name,
        imap,
        smtp,
        hint,
    }
}
/// 网易系列预设标识。
const NETEASE: &str = "在网页版邮箱的「设置 → POP3/SMTP/IMAP」开启 IMAP 服务，并生成客户端授权码。";
/// 手动输入服务器的预设。
pub const CUSTOM: MailProvider = preset(
    "custom",
    "其他邮箱",
    "",
    "",
    "请向服务商确认 IMAP 和 SMTP 服务器地址、端口及登录方式。",
);
/// 微软邮箱预设标识。
pub const OUTLOOK: MailProvider = preset(
    "outlook",
    "Outlook.com",
    "outlook.office365.com:993",
    "smtp-mail.outlook.com:587",
    "Outlook.com、Hotmail、MSN 和 Live 可使用 Microsoft 登录。请确认已开启 IMAP 访问。",
);
/// 账号添加界面的服务商列表。
pub const PROVIDERS: [MailProvider; 13] = [
    preset(
        "qq",
        "QQ 邮箱",
        "imap.qq.com:993",
        "smtp.qq.com:465",
        "在 QQ 邮箱设置中开启 IMAP/SMTP 服务，填写客户端授权码。也适用于 Foxmail 邮箱地址。",
    ),
    preset(
        "163",
        "网易 163",
        "imap.163.com:993",
        "smtp.163.com:465",
        NETEASE,
    ),
    preset(
        "126",
        "网易 126",
        "imap.126.com:993",
        "smtp.126.com:465",
        NETEASE,
    ),
    preset(
        "yeah",
        "网易 Yeah",
        "imap.yeah.net:993",
        "smtp.yeah.net:465",
        NETEASE,
    ),
    preset(
        "gmail",
        "Gmail",
        "imap.gmail.com:993",
        "smtp.gmail.com:465",
        "使用 Google 授权登录，也可使用 Google 账号生成的应用专用密码。",
    ),
    OUTLOOK,
    preset(
        "m365",
        "Microsoft 365",
        "outlook.office365.com:993",
        "smtp.office365.com:587",
        "请使用组织账户登录，管理员需允许 IMAP 和 SMTP AUTH。",
    ),
    preset(
        "icloud",
        "iCloud 邮箱",
        "imap.mail.me.com:993",
        "smtp.mail.me.com:587",
        "请使用完整的 iCloud 邮箱地址和在 Apple 账户中生成的 App 专用密码。",
    ),
    preset(
        "yahoo",
        "Yahoo 邮箱",
        "imap.mail.yahoo.com:993",
        "smtp.mail.yahoo.com:465",
        "请使用完整邮箱地址和 Yahoo 账户中的应用专用密码。",
    ),
    preset(
        "tencent",
        "腾讯企业邮",
        "imap.exmail.qq.com:993",
        "smtp.exmail.qq.com:465",
        "请确认企业已允许第三方客户端登录，填写完整企业邮箱地址和客户端专用密码。",
    ),
    preset(
        "aliyun",
        "阿里企业邮",
        "imap.qiye.aliyun.com:993",
        "smtp.qiye.aliyun.com:465",
        "请填写完整企业邮箱地址。若企业使用专属服务器，可在下方修改收发地址。",
    ),
    preset(
        "feishu",
        "飞书邮箱",
        "imap.feishu.cn:993",
        "smtp.feishu.cn:465",
        "请在飞书邮箱设置的「第三方邮箱客户端登录」中生成专用密码，并核对服务器地址。",
    ),
    CUSTOM,
];
impl MailProvider {
    /// 仅匹配完整的公开邮箱域名，企业域名需另行发现。
    pub fn suggest(email: &str) -> Option<Self> {
        let (name, domain) = email.trim().split_once('@')?;
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return None;
        }
        let domain = domain.to_ascii_lowercase();
        PROVIDERS
            .into_iter()
            .find(|p| p.domains().contains(&domain.as_str()))
    }
    /// 与添加邮箱页面共用本机识别表，企业域名只在用户确认后查询。
    pub fn domains(&self) -> &'static [&'static str] {
        match self.id {
            "qq" => &["qq.com", "foxmail.com"],
            "163" => &["163.com"],
            "126" => &["126.com"],
            "yeah" => &["yeah.net"],
            "gmail" => &["gmail.com", "googlemail.com"],
            "outlook" => &[
                "hotmail.com",
                "live.com",
                "outlook.com",
                "outlook.cn",
                "msn.com",
            ],
            "icloud" => &["icloud.com", "me.com", "mac.com"],
            "yahoo" => &["yahoo.com", "ymail.com"],
            _ => &[],
        }
    }
    /// 只在用户主动点击后打开固定的服务商入口，不向网页传入邮箱或口令。
    pub fn help_url(self) -> Option<&'static str> {
        Some(match self.id {
            "qq" => "https://mail.qq.com/",
            "163" => "https://mail.163.com/",
            "126" => "https://mail.126.com/",
            "yeah" => "https://www.yeah.net/",
            "gmail" => "https://myaccount.google.com/apppasswords",
            "icloud" => "https://account.apple.com/",
            "yahoo" => "https://login.yahoo.com/account/security",
            "tencent" => "https://exmail.qq.com/",
            "aliyun" => "https://qiye.aliyun.com/",
            "feishu" => "https://mail.feishu.cn/",
            _ => return None,
        })
    }

    /// 根据保存的代号恢复预设。
    pub fn by_id(id: &str) -> Option<Self> {
        PROVIDERS.iter().copied().find(|p| p.id == id)
    }
    /// Older accounts have no explicit selection. Match both servers, never just an email suffix.
    pub fn detect(account: &Account) -> Self {
        /// 提取供预设匹配的主机部分。
        fn host(s: &str) -> &str {
            s.split_once(':').map_or(s, |(h, _)| h).trim()
        }
        let (imap, smtp) = (host(&account.imap), host(&account.smtp));
        PROVIDERS
            .iter()
            .copied()
            .find(|p| {
                p != &CUSTOM
                    && host(p.imap).eq_ignore_ascii_case(imap)
                    && host(p.smtp).eq_ignore_ascii_case(smtp)
            })
            .unwrap_or(CUSTOM)
    }
}

/// 接受大小写和常用别名，拒绝仿冒域名和子域名。
#[test]
fn address_presets_are_exact() {
    for (address, id) in [
        ("a@FOXMAIL.COM", "qq"),
        ("a@me.com", "icloud"),
        ("a@live.com", "outlook"),
        ("a@MSN.COM", "outlook"),
        ("a@Hotmail.com", "outlook"),
        ("a@outlook.com", "outlook"),
        ("a@yeah.net", "yeah"),
        ("a@Googlemail.com", "gmail"),
    ] {
        assert_eq!(MailProvider::suggest(address).unwrap().id, id);
    }
    for invalid in [
        "a@corp.gmail.com",
        "a@gmail.com.invalid",
        "a@@qq.com",
        "@163.com",
    ] {
        assert_eq!(MailProvider::suggest(invalid), None);
    }
}
