//! 桌面 OAuth 服务商注册表和端点约束。
//! @author Andersen
use super::*;
/// 支持桌面授权的邮箱服务商。
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Provider {
    /// 谷歌邮箱授权。
    Google,
    /// 微软邮箱授权。
    Microsoft,
}
impl Provider {
    /// 从已选邮箱预设确定授权服务。
    pub fn from_preset(p: MailProvider) -> Option<Self> {
        REGISTRY
            .iter()
            .find(|item| item.presets.contains(&p.id))
            .map(|item| item.provider)
    }
    /// 只允许随程序发布的端点，不从用户输入或发现结果拼接域名。
    fn registration(self) -> &'static Registration {
        REGISTRY
            .iter()
            .find(|item| item.provider == self)
            .expect("内置服务商未注册")
    }
    /// 还原授权对应的服务器预设。
    pub fn preset(self) -> MailProvider {
        MailProvider::by_id(self.registration().presets[0]).unwrap()
    }
    /// 选择本次授权使用的应用编号。
    pub fn client_id(self) -> String {
        match self {
            Self::Google => setting("OWL_GOOGLE_CLIENT_ID", option_env!("OWL_GOOGLE_CLIENT_ID")),
            Self::Microsoft => setting(
                "OWL_MICROSOFT_CLIENT_ID",
                option_env!("OWL_MICROSOFT_CLIENT_ID"),
            ),
        }
    }
    /// 只有预设的桌面应用参数齐备时才显示直接登录。
    pub fn configured(self) -> bool {
        let id = self.client_id();
        match self {
            Self::Microsoft => {
                MicrosoftApp::parse(&id, Tenant::Common).is_ok() && Policy::current().is_ok()
            }
            Self::Google => {
                !id.is_empty()
                    && !setting(
                        "OWL_GOOGLE_CLIENT_SECRET",
                        option_env!("OWL_GOOGLE_CLIENT_SECRET"),
                    )
                    .is_empty()
            }
        }
    }
    /// 验证账号和授权服务方是否一致。
    pub(super) fn check(self, a: &Account) -> Result<()> {
        ensure!(
            !a.email.trim().is_empty() && !a.email.chars().any(char::is_control),
            "请确认邮箱地址"
        );
        self.check_hosts(a)
    }
    /// 发起浏览器登录时可暂缺地址，服务器必须是同一服务商的完整预设。
    pub(super) fn check_hosts(self, a: &Account) -> Result<()> {
        ensure!(
            owl_core::model::PROVIDERS
                .iter()
                .any(|p| Self::from_preset(*p) == Some(self)
                    && a.imap == p.imap
                    && a.smtp == p.smtp)
                && !a.email.chars().any(char::is_control),
            "OAuth 登录仅允许使用服务商预设地址"
        );
        Ok(())
    }
}
/// 内置服务商的可信参数。微软仅替换经过类型约束的租户路径段。
struct Registration {
    /// 授权服务商。
    provider: Provider,
    /// 允许收发令牌的预设，第一项为默认值。
    presets: &'static [&'static str],
    /// 浏览器入口。
    authorize: &'static str,
    /// 授权码交换、设备轮询及刷新入口。
    token: &'static str,
    /// 可选的设备代码入口，仅对明确支持的服务开放。
    device: Option<&'static str>,
    /// 最小收发权限。
    scope: &'static str,
}
/// 只读注册表。新增服务商必须通过源码和端点审查。
const REGISTRY: &[Registration] = &[
    Registration {
        provider: Provider::Google,
        presets: &["gmail"],
        authorize: "https://accounts.google.com/o/oauth2/v2/auth",
        token: "https://oauth2.googleapis.com/token",
        device: None,
        scope: "https://mail.google.com/",
    },
    Registration {
        provider: Provider::Microsoft,
        presets: &["outlook", "m365"],
        authorize: "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize",
        token: "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token",
        device: Some("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/devicecode"),
        scope: "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send",
    },
];

impl Client {
    /// 浏览器、设备代码和续期共享目录及身份检查。
    pub(super) fn check(&self, device: bool) -> Result<()> {
        match self.provider {
            Provider::Google => ensure!(
                !device
                    && self.tenant == Tenant::Common
                    && self.id.ends_with(".apps.googleusercontent.com")
                    && !self.id.contains(char::is_whitespace),
                "请使用 Google 桌面应用的客户端 ID"
            ),
            Provider::Microsoft => {
                ensure!(self.secret.is_empty(), "Microsoft 公共客户端不允许使用密钥");
                Policy::current()?.check(MicrosoftApp::parse(&self.id, self.tenant)?, device)?;
            }
        }
        Ok(())
    }
    /// 授权端点和换取令牌的端点必须来自同一租户。
    pub(super) fn endpoints(&self) -> Result<(String, String)> {
        let info = self.provider.registration();
        let tenant = self.tenant.segment()?;
        Ok((
            info.authorize.replace("{tenant}", &tenant),
            info.token.replace("{tenant}", &tenant),
        ))
    }
    /// 设备代码起始入口也只由受信任的注册表和目录决定。
    pub(super) fn device_endpoint(&self) -> Result<String> {
        let url = self
            .provider
            .registration()
            .device
            .context("此服务商不支持设备代码登录")?;
        Ok(url.replace("{tenant}", &self.tenant.segment()?))
    }
    /// 无地址登录按需请求用户资料，仅作为地址建议。
    pub(super) fn scopes(&self, a: &Account) -> String {
        let scope = self.provider.registration().scope;
        if self.provider == Provider::Microsoft && a.email.is_empty() {
            format!("openid email profile {scope}")
        } else {
            scope.to_owned()
        }
    }
}
/// 解析运行环境和编译期的桌面配置。
pub(super) fn setting(name: &str, baked: Option<&str>) -> String {
    std::env::var(name)
        .ok()
        .or_else(|| baked.map(str::to_owned))
        .unwrap_or_default()
        .trim()
        .to_owned()
}
