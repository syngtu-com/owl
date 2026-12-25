//! GPUI 窗口、视图及交互适配。服务从应用入口注入。
//! @author Andersen
pub mod layout;
pub mod theme;
mod ui;
use gpui_kit::{AnyView, App, Window};
use owl_app::store::modules::ModulePreferences;
use owl_app::{ai, mail as protocol, model, store, todo};
#[cfg(test)]
use owl_core::sample;
pub use ui::{
    Owl,
    desktop::{DesktopAction, DesktopTray},
    menus,
};

/// 仅在用户进入页面时创建独立 GPUI 视图。未注册页面的产品不增加导航项。
pub type PageFactory = dyn Fn(ModulePreferences, &mut Window, &mut App) -> AnyView;
/// 受信任模块提供的设置页声明。
pub struct SettingsPage {
    /// 设置导航栏显示的名称。
    pub label: &'static str,
    /// 用户打开时才创建页面。
    pub open: Box<PageFactory>,
}
/// 带有模块身份的已注册设置入口。
pub struct SettingsEntry {
    /// 注册时校验过的模块标识。
    pub id: &'static str,
    /// 负责构造页面的声明。
    pub page: SettingsPage,
    /// 仅供本模块使用的偏好存储。
    pub preferences: ModulePreferences,
}

#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use ui::visual_bilingual;
#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use ui::visual_mail;
