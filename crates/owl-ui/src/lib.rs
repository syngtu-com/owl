//! GPUI 窗口、视图及交互适配。服务从应用入口注入。
pub mod layout;
pub mod theme;
mod ui;
use gpui_kit::{AnyView, App, Window};
use owl_app::store::modules::ModulePreferences;
use owl_app::{ai, mail as protocol, model, store, todo};
#[cfg(test)]
use owl_core::sample;
pub use ui::{Owl, menus};

/// 仅在用户进入页面时创建独立 GPUI 视图。未注册页面的产品不增加导航项。
pub type PageFactory = dyn Fn(ModulePreferences, &mut Window, &mut App) -> AnyView;
pub struct SettingsPage {
    pub label: &'static str,
    pub open: Box<PageFactory>,
}
pub struct SettingsEntry {
    pub id: &'static str,
    pub page: SettingsPage,
    pub preferences: ModulePreferences,
}

#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use ui::visual_bilingual;
#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use ui::visual_mail;
