//! 静态装配。按声明顺序加载，验证完成前不打开数据库或启动后台任务。
//! @author Andersen
use super::{Backend, Product};
use anyhow::{Context, Result, ensure};
pub use owl_app::capabilities::{AiPolicy, Local};
pub use owl_app::{
    ai::{RuleId, Source},
    automation::{EnterpriseProtection, RuleGuard},
    safety::Findings,
    store::modules::ModulePreferences,
};
use owl_app::{assistant::AssistantService, store::Store};
/// 注册的设置只生成文字，不允许注入前端代码。
pub struct SettingsPage {
    /// 侧栏显示名称。
    pub label: &'static str,
    /// 仅显式打开时提供隔离偏好与产品上下文。
    pub open: Box<PageFactory>,
}
/// 获取模块的静态描述。
pub type PageFactory = dyn Fn(&ModulePreferences, Product, &str) -> String;
/// 验证过的模块入口。
pub struct SettingsEntry {
    /// 稳定标识。
    pub id: &'static str,
    /// 设置页定义。
    pub page: SettingsPage,
    /// 模块偏好。
    pub preferences: ModulePreferences,
}
use std::{collections::HashSet, sync::Arc};

/// 宿主接受的模块接口版本，版本不符时拒绝启动。
pub const MODULE_API: u16 = 1;
/// 已启动模块的单次清理回调，按注册逆序执行。
pub type Shutdown = Box<dyn FnOnce()>;
/// 以模块独立偏好初始化，成功后交回对应的清理函数。
pub type Startup = Box<dyn FnOnce(ModulePreferences) -> Result<Shutdown>>;

/// 每个模块使用稳定 ID。依赖项应在该模块之前注册。
pub trait DesktopModule {
    /// 标识模块的偏好命名空间和依赖目标，跨版本保持稳定。
    const ID: &'static str;
    /// 声明模块适配的宿主接口版本。
    const API: u16 = MODULE_API;
    /// 启动前必须已注册的模块标识，默认无前置依赖。
    const REQUIRES: &'static [&'static str] = &[];
    /// 转交本模块提供的扩展项，注册阶段不触发业务操作。
    fn contributions(self) -> Contributions;
}

/// 一个静态模块可选的服务、设置与生命周期入口。
#[derive(Default)]
pub struct Contributions {
    /// 实际处理模型请求的适配器，测试时可注入离线实现。
    pub backend: Option<Arc<dyn Backend>>,
    /// 决定可用能力的上限，不授予额外邮箱访问权。
    pub policy: Option<Arc<dyn AiPolicy>>,
    /// 对规则来源施加额外限制，不替代用户授权。
    pub guard: Option<Arc<dyn RuleGuard>>,
    /// 可选的组织风险检查，只能追加限制。
    pub protection: Option<Arc<dyn EnterpriseProtection>>,
    /// 仅在用户进入相应设置页时创建的界面入口。
    pub settings: Option<SettingsPage>,
    /// 可选启动回调，失败时回滚此前启动的模块。
    pub start: Option<Startup>,
}

/// 注册阶段保存的模块声明，供启动前一次性校验。
struct Entry {
    /// 与偏好和依赖解析共用的稳定模块键。
    id: &'static str,
    /// 用于拒绝不兼容扩展的模块接口版本。
    api: u16,
    /// 必须排在本模块之前的依赖标识。
    requires: &'static [&'static str],
    /// 完成校验后移交给各宿主服务的扩展项。
    parts: Contributions,
}

/// 在打开数据文件之前完成模块装配与冲突检查。
pub struct DesktopBuilder {
    /// 当前实例绑定的数据与凭据身份。
    product: Product,
    /// 依照声明顺序保存的模块，退出时逆序释放。
    entries: Vec<Entry>,
}

impl DesktopBuilder {
    /// 绑定应用身份，暂不加载任何扩展。
    pub fn new(product: Product) -> Self {
        Self {
            product,
            entries: Vec::new(),
        }
    }

    /// 记录模块声明，依赖和重复项在构建时一并校验。
    #[must_use]
    pub fn register<M: DesktopModule>(mut self, module: M) -> Self {
        self.entries.push(Entry {
            id: M::ID,
            api: M::API,
            requires: M::REQUIRES,
            parts: module.contributions(),
        });
        self
    }

    /// 验证标识、依赖顺序、接口版本和单例服务的唯一性。
    pub fn build(mut self) -> Result<Desktop> {
        let mut ids = HashSet::new();
        let mut labels = HashSet::new();
        let mut backend = None;
        let mut policy = None;
        let mut protection = None;
        for entry in &mut self.entries {
            let id = entry.id;
            ensure!(ModulePreferences::valid_id(id), "无效模块标识 {id}");
            ensure!(entry.api == MODULE_API, "模块 {id} 接口版本不兼容");
            for &required in entry.requires {
                ensure!(ids.contains(required), "模块 {id} 缺少前置模块 {required}");
            }
            ensure!(ids.insert(id), "重复模块 {id}");
            let parts = &mut entry.parts;
            if let Some(b) = parts.backend.take() {
                ensure!(backend.replace(b).is_none(), "重复注册模型后端 {id}");
            }
            if let Some(p) = parts.policy.take() {
                ensure!(policy.replace(p).is_none(), "重复注册能力策略 {id}");
            }
            if let Some(p) = parts.protection.take() {
                ensure!(protection.replace(p).is_none(), "重复注册组织防护 {id}");
            }
            if let Some(page) = &parts.settings {
                ensure!(
                    !page.label.trim().is_empty() && labels.insert(page.label.trim()),
                    "设置项名称无效或重复 {id}"
                );
            }
        }
        Ok(Desktop {
            product: self.product,
            backend: backend.context("缺少模型后端")?,
            policy: policy.context("缺少能力策略")?,
            protection,
            entries: self.entries,
        })
    }

    /// 校验配置后启动桌面，失败时显示系统提示。
    pub fn run(self) {
        let product = self.product;
        if let Err(e) = self.build().and_then(super::launch) {
            owl_platform::startup_notice(&owl_tauri::startup_message(product.name, &e), true);
        }
    }
}

/// 已通过静态校验、等待绑定本地存储的桌面环境。
pub struct Desktop {
    /// 当前实例绑定的数据与凭据身份。
    pub(super) product: Product,
    /// 实际处理模型请求的适配器，测试时可注入离线实现。
    pub(super) backend: Arc<dyn Backend>,
    /// 决定可用能力的上限，不授予额外邮箱访问权。
    pub(super) policy: Arc<dyn AiPolicy>,
    /// 可选的组织风险检查，只能追加限制。
    protection: Option<Arc<dyn EnterpriseProtection>>,
    /// 依照声明顺序保存的模块，退出时逆序释放。
    entries: Vec<Entry>,
}

impl Desktop {
    /// 按实际激活顺序枚举模块，供启动诊断与兼容测试使用。
    pub fn module_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|e| e.id)
    }

    /// 绑定模块偏好和规则限制器，返回懒加载页面与生命周期句柄。
    pub(super) fn activate(
        self,
        db: &Store,
        assistant: &mut AssistantService,
    ) -> Result<(Vec<SettingsEntry>, Running)> {
        let mut pages = vec![];
        let mut running = Running(vec![]);
        if let Some(p) = self.protection {
            assistant.set_protection(p);
        }
        for entry in self.entries {
            let id = entry.id;
            let parts = entry.parts;
            if let Some(guard) = parts.guard {
                assistant.add_guard(guard);
            }
            let preferences = ModulePreferences::new(db, id)?;
            if let Some(start) = parts.start {
                running.0.push(
                    start(preferences.clone()).with_context(|| format!("模块 {id} 启动失败"))?,
                );
            }
            if let Some(page) = parts.settings {
                pages.push(SettingsEntry {
                    id,
                    page,
                    preferences,
                });
            }
        }
        Ok((pages, running))
    }
}

/// 退出、窗口打开失败和后续模块初始化失败都走同一条逆序释放路径。
pub(super) struct Running(Vec<Shutdown>);
impl Drop for Running {
    /// 对已经成功启动的模块逐一执行逆序清理。
    fn drop(&mut self) {
        while let Some(stop) = self.0.pop() {
            stop();
        }
    }
}

/// 兼容原来的两个注入参数，同时允许独立替换后端或产品策略。
pub struct Model(pub Arc<dyn Backend>);
impl DesktopModule for Model {
    /// 标识模块的偏好命名空间和依赖目标，跨版本保持稳定。
    const ID: &'static str = "owl.model";
    /// 转交本模块提供的扩展项，注册阶段不触发业务操作。
    fn contributions(self) -> Contributions {
        Contributions {
            backend: Some(self.0),
            ..Default::default()
        }
    }
}

/// 保留原模块 ID，避免影响依赖次序和现有偏好键。
pub struct Capabilities(pub Arc<dyn AiPolicy>);
impl DesktopModule for Capabilities {
    /// 标识模块的偏好命名空间和依赖目标，跨版本保持稳定。
    const ID: &'static str = "owl.entitlements";
    /// 转交本模块提供的扩展项，注册阶段不触发业务操作。
    fn contributions(self) -> Contributions {
        Contributions {
            policy: Some(self.0),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
