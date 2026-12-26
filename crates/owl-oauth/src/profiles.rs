//! Microsoft 应用模板和管理策略。仅接受公开应用标识，不接受网址或客户端密钥。
//! @author Andersen
use super::*;

/// 指定目录仅允许非空 GUID，不能由表单插入 URL 片段。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tenant {
    /// 兼容旧授权，允许个人及工作账户。
    #[default]
    Common,
    /// 仅个人微软账户。
    Personal,
    /// 仅工作或学校账户。
    Organizations,
    /// 仅指定的组织目录。
    Directory(Uuid),
}

impl Tenant {
    /// 新登录按邮箱预设选择目录，与是否预填应用编号无关。组织策略优先。
    pub fn for_preset(preset: MailProvider, managed: Option<MicrosoftApp>) -> Self {
        match preset.id {
            "outlook" => managed.map_or(Self::Personal, |app| app.tenant),
            "m365" => managed.map_or(Self::Organizations, |app| app.tenant),
            _ => Self::Common,
        }
    }
    /// 用于可信端点的路径段。
    pub(super) fn segment(self) -> Result<String> {
        Ok(match self {
            Self::Common => "common".into(),
            Self::Personal => "consumers".into(),
            Self::Organizations => "organizations".into(),
            Self::Directory(id) => {
                ensure!(!id.is_nil(), "请填写有效的租户 ID");
                id.to_string()
            }
        })
    }
    /// 供界面显示的授权范围。
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "个人和组织",
            Self::Personal => "仅个人",
            Self::Organizations => "仅组织",
            Self::Directory(_) => "指定租户",
        }
    }
    /// 解析管理员提供的目录编号，空值不能降级到公共端点。
    pub fn directory(input: &str) -> Result<Self> {
        let id =
            Uuid::parse_str(input.trim()).context("租户 ID 应为 Microsoft Entra 目录的 GUID")?;
        ensure!(!id.is_nil(), "租户 ID 不能全为零");
        Ok(Self::Directory(id))
    }
}

/// 可跨邮箱复用的公开配置。授权和刷新凭据始终按邮箱单独存储。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MicrosoftApp {
    /// 注册的桌面应用编号。
    pub id: Uuid,
    /// 此应用使用的登录目录。
    pub tenant: Tenant,
}

impl MicrosoftApp {
    /// 在打开浏览器或请求设备代码前检查公开标识。
    pub fn parse(input: &str, tenant: Tenant) -> Result<Self> {
        let id = Uuid::parse_str(input.trim())
            .context("客户端 ID 应为 Microsoft Entra 应用程序的 GUID")?;
        ensure!(!id.is_nil(), "客户端 ID 不能全为零");
        tenant.segment()?;
        Ok(Self { id, tenant })
    }
}

/// 本机应用清单。只保存用户显式选择的公开模板。
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(try_from = "Vec<MicrosoftApp>")]
pub struct Applications(Vec<MicrosoftApp>);

impl TryFrom<Vec<MicrosoftApp>> for Applications {
    type Error = anyhow::Error;
    /// 恢复历史配置时同样检查容量、重复身份和无效目录，损坏数据不覆盖。
    fn try_from(items: Vec<MicrosoftApp>) -> Result<Self> {
        let mut apps = Self::default();
        for app in items {
            apps.remember(app)?;
        }
        Ok(apps)
    }
}
impl Applications {
    /// 获取已保存的应用，禁止通过此接口修改内部顺序。
    pub fn entries(&self) -> &[MicrosoftApp] {
        &self.0
    }
    /// 按完整应用和目录组合去重，限制模板数。
    pub fn remember(&mut self, app: MicrosoftApp) -> Result<()> {
        ensure!(!app.id.is_nil(), "客户端 ID 无效");
        app.tenant.segment()?;
        ensure!(!self.0.contains(&app), "已保存相同应用和登录范围");
        ensure!(self.0.len() < 12, "最多保存 12 套应用配置");
        self.0.push(app);
        Ok(())
    }
    /// 删除模板不会清除任何邮箱的授权或触发网络请求。
    pub fn forget(&mut self, app: MicrosoftApp) {
        self.0.retain(|p| *p != app);
    }
}

/// 由组织部署环境声明的 Microsoft OAuth 约束，不从邮件或用户偏好载入。
#[derive(Clone, Copy, Default)]
pub struct Policy {
    /// 锁定登录应用与组织目录，空值表示未托管。
    pub managed: Option<MicrosoftApp>,
    /// 组织可禁用设备代码入口。
    pub block_device: bool,
}

impl Policy {
    /// 每次启动登录、检查旧应用或恢复授权均使用同一策略。
    pub fn current() -> Result<Self> {
        let read = |name| std::env::var_os(name).map(|s| s.to_string_lossy().into_owned());
        Self::parse(
            read("OWL_MICROSOFT_TENANT_ID").as_deref(),
            &Provider::Microsoft.client_id(),
            read("OWL_MICROSOFT_DISABLE_DEVICE_CODE").as_deref(),
        )
    }
    /// 存在无效的策略值时拒绝微软登录，禁止回落到其他租户。
    fn parse(directory: Option<&str>, id: &str, device: Option<&str>) -> Result<Self> {
        let managed = directory
            .map(|s| MicrosoftApp::parse(id, Tenant::directory(s)?))
            .transpose()
            .context("组织授权设置无效，请联系管理员核对租户与客户端 ID")?;
        let block_device = match device {
            None | Some("0") => false,
            Some("1") => true,
            _ => bail!("组织设备代码策略应为 0 或 1"),
        };
        Ok(Self {
            managed,
            block_device,
        })
    }
    /// 缓存、刷新与新授权均不能绕开组织指定的应用和租户。
    pub(super) fn check(&self, app: MicrosoftApp, device: bool) -> Result<()> {
        ensure!(
            self.managed.is_none_or(|allowed| allowed == app),
            "组织要求使用指定的 Microsoft 应用和租户，请展开应用配置重新授权"
        );
        ensure!(
            !device || !self.block_device,
            "组织已禁用设备代码，请使用浏览器登录"
        );
        Ok(())
    }
}
/// 部署配置无效时拒绝登录，托管模式不接受其他租户、应用和禁用的流程。
#[test]
fn managed_directory_and_device_policy() -> Result<()> {
    let tenant = Uuid::new_v4().to_string();
    let id = Uuid::new_v4().to_string();
    for invalid in ["", "common", "../other"] {
        assert!(Policy::parse(Some(invalid), &id, None).is_err());
    }
    assert!(Policy::parse(Some(&tenant), "", None).is_err());
    assert!(Policy::parse(None, &id, Some("unknown")).is_err());
    let p = Policy::parse(Some(&tenant), &id, Some("1"))?;
    let app = MicrosoftApp::parse(&id, Tenant::directory(&tenant)?)?;
    p.check(app, false)?;
    assert!(p.check(app, true).is_err());
    assert!(
        p.check(
            MicrosoftApp {
                tenant: Tenant::Common,
                ..app
            },
            false
        )
        .is_err()
    );
    assert!(
        p.check(
            MicrosoftApp {
                id: Uuid::new_v4(),
                ..app
            },
            false
        )
        .is_err()
    );
    Ok(())
}
