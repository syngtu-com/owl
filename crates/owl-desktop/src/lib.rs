//! 宿主完成模块装配。单实例检查早于数据目录和凭据域的初始化。
//! @author Andersen
pub use owl_app::mail::sandbox;
#[cfg(debug_assertions)]
pub use owl_app::mail::{OfflineMail, register_offline};
pub use owl_app::{Product, ai::Backend};
mod modules;
use anyhow::Result;
pub use modules::*;

/// 后台会话与模块句柄由事件循环持有，关闭阅读窗口不会卸载模块。
fn launch(desktop: Desktop) -> Result<()> {
    owl_tauri::run(desktop.product, move || {
        let mut app = owl_app::Application::open_product(
            desktop.product,
            desktop.backend.clone(),
            desktop.policy.clone(),
        )?;
        let (pages, running) = desktop.activate(&app.db, &mut app.assistant)?;
        #[cfg(target_os = "macos")]
        owl_platform::observe_screen_lock(owl_app::session_locked);
        Ok((app, (pages, running)))
    })
}
