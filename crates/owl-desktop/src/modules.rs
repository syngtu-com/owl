//! 静态装配。按声明顺序加载，验证完成前不打开数据库或启动后台任务。
use super::{Backend, Product};
use anyhow::{Context, Result, ensure};
pub use owl_app::{
    ai::{RuleId, Source},
    automation::{EnterpriseProtection, RuleGuard},
    safety::Findings,
    store::modules::ModulePreferences,
};
use owl_app::{assistant::AssistantService, store::Store};
pub use owl_license::AiPolicy;
pub use owl_ui::SettingsPage;
use std::{collections::HashSet, sync::Arc};

pub const MODULE_API: u16 = 1;
pub type Shutdown = Box<dyn FnOnce()>;
pub type Startup = Box<dyn FnOnce(ModulePreferences) -> Result<Shutdown>>;

/// 每个模块使用稳定 ID。依赖项应在该模块之前注册。
pub trait DesktopModule {
    const ID: &'static str;
    const API: u16 = MODULE_API;
    const REQUIRES: &'static [&'static str] = &[];
    fn contributions(self) -> Contributions;
}

#[derive(Default)]
pub struct Contributions {
    pub backend: Option<Arc<dyn Backend>>,
    pub policy: Option<Arc<dyn AiPolicy>>,
    pub guard: Option<Arc<dyn RuleGuard>>,
    pub protection: Option<Arc<dyn EnterpriseProtection>>,
    pub settings: Option<SettingsPage>,
    pub start: Option<Startup>,
}

struct Entry {
    id: &'static str,
    api: u16,
    requires: &'static [&'static str],
    parts: Contributions,
}

pub struct DesktopBuilder {
    product: Product,
    entries: Vec<Entry>,
}

impl DesktopBuilder {
    pub fn new(product: Product) -> Self {
        Self {
            product,
            entries: Vec::new(),
        }
    }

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
                ensure!(policy.replace(p).is_none(), "重复注册权益策略 {id}");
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
            policy: policy.context("缺少权益策略")?,
            protection,
            entries: self.entries,
        })
    }

    pub fn run(self) {
        let product = self.product;
        if let Err(e) = self.build().and_then(super::launch) {
            owl_platform::startup_notice(&format!("无法启动 {}：{e:#}", product.name), true);
        }
    }
}

pub struct Desktop {
    pub(super) product: Product,
    pub(super) backend: Arc<dyn Backend>,
    pub(super) policy: Arc<dyn AiPolicy>,
    protection: Option<Arc<dyn EnterpriseProtection>>,
    entries: Vec<Entry>,
}

impl Desktop {
    pub fn module_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|e| e.id)
    }

    pub(super) fn activate(
        self,
        db: &Store,
        assistant: &mut AssistantService,
    ) -> Result<(Vec<owl_ui::SettingsEntry>, Running)> {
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
                pages.push(owl_ui::SettingsEntry {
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
    fn drop(&mut self) {
        while let Some(stop) = self.0.pop() {
            stop();
        }
    }
}

/// 兼容原来的两个注入参数，同时允许独立替换后端或产品策略。
pub struct Model(pub Arc<dyn Backend>);
impl DesktopModule for Model {
    const ID: &'static str = "owl.model";
    fn contributions(self) -> Contributions {
        Contributions {
            backend: Some(self.0),
            ..Default::default()
        }
    }
}

pub struct Entitlements(pub Arc<dyn AiPolicy>);
impl DesktopModule for Entitlements {
    const ID: &'static str = "owl.entitlements";
    fn contributions(self) -> Contributions {
        Contributions {
            policy: Some(self.0),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
