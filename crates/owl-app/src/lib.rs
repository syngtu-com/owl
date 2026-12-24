//! Owl 应用层。统一初始化状态、运行时和服务，业务代码不依赖窗口或具体模型 SDK。
pub mod accounts;
pub mod credentials;
pub use owl_oauth as oauth;
pub mod assistant;
pub use owl_tools as tools;
pub use owl_workflow as automation;
pub mod mail;
pub mod sync;
pub use owl_ai as ai;
pub use owl_core::{link, model, safety};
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
    pub name: &'static str,
    pub version: &'static str,
    pub identifier: &'static str,
    pub data_env: &'static str,
    pub data_directory: &'static str,
    pub license: (&'static str, &'static str),
    pub copyright: &'static str,
    pub terms: (&'static str, &'static str),
}

impl Product {
    pub const OFFICIAL: Self = Self {
        name: "Owl",
        version: env!("CARGO_PKG_VERSION"),
        identifier: "com.owl.desktop",
        data_env: "OWL_DATA_DIR",
        data_directory: "Owl",
        license: ("公开许可", "PolyForm Noncommercial 1.0.0"),
        copyright: "© 2026 四川方寸星图科技有限公司 · 商业使用须另获授权",
        terms: (
            "公开许可条款",
            "https://polyformproject.org/licenses/noncommercial/1.0.0",
        ),
    };
}

pub struct Application {
    pub product: Product,
    pub db: Store,
    pub profiles: Profiles,
    pub mails: Vec<Mail>,
    pub runtime: Arc<Runtime>,
    pub assistant: AssistantService,
}

impl Application {
    pub fn open(
        backend: Arc<dyn ai::Backend>,
        policy: Arc<dyn owl_license::AiPolicy>,
    ) -> Result<Self> {
        Self::open_product(Product::OFFICIAL, backend, policy)
    }

    pub fn open_product(
        product: Product,
        backend: Arc<dyn ai::Backend>,
        policy: Arc<dyn owl_license::AiPolicy>,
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
        let mut app = Self::open_at(&home, AssistantService::new(backend, policy))?;
        vault::configure(product.identifier, &home)?;
        if app
            .profiles
            .enabled()
            .any(|(_, a)| !mail::simulated(a) && app.profiles.vault.contains_key(&a.key()))
        {
            vault::prewarm();
        }
        app.product = product;
        Ok(app)
    }

    pub fn open_at(home: &Path, assistant: AssistantService) -> Result<Self> {
        let (db, profiles, mails) = Store::open_managed(home)?;
        let mut assistant = assistant;
        assistant.meter = Some(Arc::new(db.clone()));
        assistant.diagnostics = Some(db.clone());
        Ok(Self {
            product: Product::OFFICIAL,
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
pub fn session_locked(locked: bool) {
    if locked {
        vault::suspend();
        oauth::clear_access();
    } else {
        vault::resume();
    }
}
