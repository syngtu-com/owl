//! Owl 应用层。统一初始化状态、运行时和服务，业务代码不依赖窗口或具体模型 SDK。
//! @author Andersen
pub mod accounts;
pub mod capabilities;
pub mod credentials;
pub use owl_oauth as oauth;
pub mod assistant;
pub use owl_tools as tools;
pub use owl_updater as updates;
pub use owl_workflow as automation;
pub mod mail;
pub mod palette;
pub mod simulation;
pub mod sync;
pub mod typeset;
pub use owl_ai as ai;
pub use owl_core::{link, model, network, safety};
use owl_mail as protocol;
use owl_security as vault;
pub use owl_skills as skills;
pub use owl_storage as store;
pub use owl_tasks as todo;

use anyhow::{Context, Result};
use assistant::AssistantService;
use model::{Mail, Profiles};
use std::{path::Path, sync::Arc};
use store::{
    Store,
    diagnostics::{self, Event as LogEvent},
};
use tokio::runtime::Runtime;

/// 由桌面入口编译时提供，避免从用户配置切换应用身份或凭据域。
#[derive(Clone, Copy)]
pub struct Product {
    /// 桌面窗口与关于页显示的产品名。
    pub name: &'static str,
    /// 随程序编译的工作区版本，用于与归档核对。
    pub version: &'static str,
    /// 系统凭据域和应用标识，升级必须沿用原值。
    pub identifier: &'static str,
    /// 覆盖初始目录的环境变量名，独立于用户迁移后的路径。
    pub data_env: &'static str,
    /// 未设置覆盖变量时使用的本机数据子目录。
    pub data_directory: &'static str,
    /// 关于页的许可标签与两种可选条款的简称。
    pub license: (&'static str, &'static str),
    /// 权利人声明，随应用身份一起展示。
    pub copyright: &'static str,
    /// 关于页中许可说明的标题和访问地址。
    pub terms: (&'static str, &'static str),
}

impl Product {
    /// 保持正式用户的数据库位置及系统凭据域。
    pub const OFFICIAL: Self = Self {
        name: "Owl",
        version: env!("CARGO_PKG_VERSION"),
        identifier: "com.owl.desktop",
        data_env: "OWL_DATA_DIR",
        data_directory: "Owl",
        license: (
            "许可（二选一）",
            "PolyForm Noncommercial / Internal Use 1.0.0",
        ),
        copyright: "© 2026 四川方寸星图科技有限公司",
        terms: (
            "使用许可",
            "https://github.com/syngtu-com/owl/blob/main/LICENSE",
        ),
    };

    /// 开发调试使用独立凭据与数据，避免读写正式邮箱。
    pub const DEVELOPMENT: Self = Self {
        name: "Owl 开发版",
        identifier: "com.owl.desktop.development",
        data_env: "OWL_DEVELOPMENT_DATA_DIR",
        data_directory: "Owl Development",
        ..Self::OFFICIAL
    };

    /// 调试构建只访问开发数据，发行构建沿用正式邮箱及系统凭据域。
    pub const CURRENT: Self = if cfg!(debug_assertions) {
        Self::DEVELOPMENT
    } else {
        Self::OFFICIAL
    };
}

/// 主窗口和后台任务共享的应用会话。
pub struct Application {
    /// 当前实例绑定的数据与凭据身份。
    pub product: Product,
    /// 已解析迁移位置并完成初始化的本地存储。
    pub db: Store,
    /// 启动时恢复的邮箱列表及当前选择范围。
    pub profiles: Profiles,
    /// 桌面端仅缓存最近打开的正文，离线兼容入口可装入完整样本。
    pub mails: Vec<Mail>,
    /// 驱动邮箱同步和模型请求的共享异步运行时。
    pub runtime: Arc<Runtime>,
    /// 已接入当前存储的模型派发与计量服务。
    pub assistant: AssistantService,
}

impl Application {
    /// 默认入口与桌面启动器按同一编译模式选择数据目录。
    pub fn open(
        backend: Arc<dyn ai::Backend>,
        policy: Arc<dyn crate::capabilities::AiPolicy>,
    ) -> Result<Self> {
        Self::open_product(Product::CURRENT, backend, policy)
    }

    /// 按产品配置定位存储，凭据库留到首次实际使用时解锁。
    pub fn open_product(
        product: Product,
        backend: Arc<dyn ai::Backend>,
        policy: Arc<dyn crate::capabilities::AiPolicy>,
    ) -> Result<Self> {
        let home = match std::env::var_os(product.data_env) {
            Some(path) => path.into(),
            None => dirs::data_local_dir()
                .context("无法获取用户数据目录")?
                .join(product.data_directory),
        };
        vault::initialize(product.identifier)?;
        let previous = std::panic::take_hook();
        let root = home.clone();
        std::panic::set_hook(Box::new(move |info| {
            // Never record the panic payload, backtrace or file paths.
            diagnostics::emergency(&root, LogEvent::Panic, None);
            previous(info);
        }));
        let mut app = Self::initialize(
            Store::open_paged(&home)?,
            AssistantService::new(backend, policy),
        )?;
        vault::configure(product.identifier, &home)?;
        app.product = product;
        Ok(app)
    }

    /// 从指定初始目录恢复状态并绑定计量与诊断存储。
    pub fn open_at(home: &Path, assistant: AssistantService) -> Result<Self> {
        Self::initialize(Store::open_managed(home)?, assistant)
    }
    /// 共用服务绑定，保留旧版离线样本和升级验收的完整读取入口。
    fn initialize(
        (db, profiles, mails): (Store, Profiles, Vec<Mail>),
        assistant: AssistantService,
    ) -> Result<Self> {
        let mut assistant = assistant;
        assistant.meter = Some(Arc::new(db.clone()));
        assistant.diagnostics = Some(db.clone());
        Ok(Self {
            product: Product::CURRENT,
            db,
            profiles,
            mails,
            assistant,
            runtime: Arc::new(Runtime::new()?),
        })
    }
}

pub use owl_security::{
    Phase as VaultPhase, available as credentials_available, retry_ai, retry_mail,
    status as vault_status,
};
/// 锁屏时暂停凭据访问并清空访问令牌，解锁后恢复凭据服务。
pub fn session_locked(locked: bool) {
    if locked {
        vault::suspend();
        oauth::clear_access();
    } else {
        vault::resume();
    }
}
