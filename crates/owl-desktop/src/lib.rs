//! 统一桌面入口注入数据身份、模型后端与能力策略。
//! @author Andersen
use gpui_kit::{component, *};
#[cfg(debug_assertions)]
pub use owl_app::mail::{OfflineMail, register_offline};
pub use owl_app::{Product, ai::Backend};
mod icons;
mod modules;
pub use gpui_kit as gpui;
pub use modules::*;
use owl_platform as desktop;
use owl_ui::{self as ui, theme};
use std::sync::Arc;

/// 提供随程序嵌入的图标和邮箱服务标记。
struct Assets;
impl AssetSource for Assets {
    /// 按资源键读取内置图标，未命中时交由框架处理。
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let data: &'static [u8] = match path {
            "owl.png" => include_bytes!("../../../assets/owl.png"),
            "mail/126.svg" => include_bytes!("../../../assets/mail/126.svg"),
            "mail/163.svg" => include_bytes!("../../../assets/mail/163.svg"),
            "mail/aliyun.svg" => include_bytes!("../../../assets/mail/aliyun.svg"),
            "mail/custom.svg" => include_bytes!("../../../assets/mail/custom.svg"),
            "mail/feishu.svg" => include_bytes!("../../../assets/mail/feishu.svg"),
            "mail/gmail.svg" => include_bytes!("../../../assets/mail/gmail.svg"),
            "mail/icloud.svg" => include_bytes!("../../../assets/mail/icloud.svg"),
            "mail/outlook.svg" => include_bytes!("../../../assets/mail/outlook.svg"),
            "mail/qq.svg" => include_bytes!("../../../assets/mail/qq.svg"),
            "mail/tencent.svg" => include_bytes!("../../../assets/mail/tencent.svg"),
            "mail/yahoo.svg" => include_bytes!("../../../assets/mail/yahoo.svg"),
            "mail/yeah.svg" => include_bytes!("../../../assets/mail/yeah.svg"),
            _ => return icons::load(path),
        };
        Ok(Some(std::borrow::Cow::Borrowed(data)))
    }
    /// 向界面框架提供指定资源路径下的可见条目。
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(icons::list(path))
    }
}
/// 兼容原桌面入口，按固定顺序注入后端和策略。
pub fn run(product: Product, backend: Arc<dyn Backend>, policy: Arc<dyn AiPolicy>) {
    DesktopBuilder::new(product)
        .register(Model(backend))
        .register(Capabilities(policy))
        .run();
}

/// 恢复会话并激活模块，初始化失败时向启动入口返回错误。
fn launch(desktop: Desktop) -> Result<()> {
    let product = desktop.product;
    let mut app = owl_app::Application::open_product(
        product,
        desktop.backend.clone(),
        desktop.policy.clone(),
    )?;
    let (pages, running) = desktop.activate(&app.db, &mut app.assistant)?;
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        let mut active = Some(running);
        #[cfg(target_os = "macos")]
        desktop::observe_screen_lock(owl_app::session_locked);
        cx.on_app_quit(move |_| {
            owl_app::session_locked(true);
            drop(active.take());
            async {}
        })
        .detach();
        #[cfg(windows)]
        cx.set_app_identity(product.identifier, product.name);
        gpui_kit::init(cx);
        component::set_locale("zh-CN");
        theme::apply(cx);
        ui::menus(product.name, cx);
        let layout = app
            .db
            .main_layout()
            .blocking_recv()
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let display =
            ui::layout::display(cx, layout.display.as_deref()).or_else(|| cx.primary_display());
        let visible = display
            .as_ref()
            .map(|d| d.visible_bounds())
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.))));
        let (initial, min) = desktop::window_geometry(visible);
        let bounds = ui::layout::restore(visible, initial, min, layout.bounds);
        let bounds = if layout.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        let log = app.db.clone();
        let task = gpui_kit::open_window(
            WindowOptions {
                display_id: display.map(|d| d.id()),
                window_bounds: Some(bounds),
                window_min_size: Some(min),
                ..component::TitleBar::window_options()
            },
            cx,
            move |window, cx| {
                window.set_window_title(&format!("{} · 邮件", product.name));
                cx.new(|cx| ui::Owl::new(app, pages, layout, window, cx))
            },
        );
        cx.spawn(async move |cx| {
            let result = task.await;
            cx.update(|cx| {
                if let Err(e) = result {
                    log.note(owl_app::store::diagnostics::Event::Window);
                    let _ = log.flush();
                    desktop::startup_notice(&format!("无法打开窗口：{e}"), true);
                    cx.quit();
                    return;
                }
                log.note(owl_app::store::diagnostics::Event::Started);
                cx.on_window_closed(|cx, _| {
                    if cx.windows().is_empty() {
                        cx.quit()
                    }
                })
                .detach();
                cx.activate(true);
            })
        })
        .detach();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AssetSource, Assets};
    /// 核验不同邮箱服务的标记可独立从内置资源读取。
    #[test]
    fn mail_badges_are_bundled_and_unique() {
        let mut ids = std::collections::HashSet::new();
        for p in owl_app::model::PROVIDERS {
            assert!(ids.insert(p.id));
            let bytes = Assets.load(&format!("mail/{}.svg", p.id)).unwrap().unwrap();
            assert!(bytes.starts_with(b"<svg"));
        }
    }
}
