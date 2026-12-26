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
            "mail/outlook.svg" | "mail/m365.svg" => {
                include_bytes!("../../../assets/mail/outlook.svg")
            }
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

/// 仅在组合入口将平台能力注入界面。
struct NativeTray(desktop::Tray);
impl ui::DesktopTray for NativeTray {
    /// 仅在系统状态项可用时隐藏。
    fn hide(&self) -> bool {
        self.0.hide()
    }
    /// 恢复主窗口。
    fn show(&self) {
        self.0.show()
    }
    /// Windows 托盘宿主独立于可重建的主窗口。
    #[cfg(windows)]
    fn attach(&self, window: &Window) {
        self.0.attach(window);
    }
    /// 数字为零时清空角标。
    fn set_unread(&self, count: usize) {
        self.0.set_unread(count)
    }
}

/// 会话由应用持有，窗口关闭不会中断同步、自动化、通知或凭据会话。
struct Session(Entity<ui::Owl>);
impl Global for Session {}

/// 每次重建都按当前显示器范围约束上次保存的尺寸。
fn main_options(layout: &owl_app::store::layout::MainLayout, cx: &App) -> WindowOptions {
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
    WindowOptions {
        display_id: display.map(|d| d.id()),
        window_bounds: Some(bounds),
        window_min_size: Some(min),
        ..component::TitleBar::window_options()
    }
}

/// 重建渲染根和窗口，不重复打开数据库、注册模块或启动调度器。
fn reopen(
    session: Entity<ui::Owl>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<ui::Owl>)>> {
    let options = main_options(session.read(cx).main_layout(), cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        session.update(cx, |owl, cx| owl.attach_main(window, cx));
        session
    })
}

/// 恢复会话并激活模块，初始化失败时向启动入口返回错误。
fn launch(desktop: Desktop) -> Result<()> {
    let product = desktop.product;
    #[cfg(windows)]
    let Some(instance) = desktop::Instance::claim(product.identifier, product.data_env)? else {
        return Ok(());
    };
    let opened = owl_app::Application::open_product(
        product,
        desktop.backend.clone(),
        desktop.policy.clone(),
    );
    #[cfg(windows)]
    if opened
        .as_ref()
        .is_err_and(|error| error.is::<owl_app::store::storage::InstanceBusy>())
    {
        if !desktop::activate_existing(product.name) {
            desktop::startup_notice(
                "Owl 正在启动或退出。请稍候再试，或从托盘打开已有窗口。",
                false,
            );
        }
        return Ok(());
    }
    let mut app = opened?;
    let (pages, running) = desktop.activate(&app.db, &mut app.assistant)?;
    let application = gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    #[cfg(target_os = "macos")]
    application.on_reopen(|cx| {
        if let Some(session) = cx.try_global::<Session>() {
            session.0.read(cx).request_show();
        }
    });
    application.run(move |cx| {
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
        let log = app.db.clone();
        let task = gpui_kit::open_window(main_options(&layout, cx), cx, move |window, cx| {
            window.set_window_title(&format!("{} · 邮件", product.name));
            cx.new(|cx| {
                let mut owl = ui::Owl::new(app, pages, layout, window, cx);
                owl.connect_desktop(window, cx, reopen, |window, send| {
                    desktop::Tray::new(
                        window,
                        product.name,
                        #[cfg(windows)]
                        instance,
                        Box::new(move |cmd| {
                            send(match cmd {
                                desktop::TrayCommand::Show => ui::DesktopAction::Show,
                                desktop::TrayCommand::Sync => ui::DesktopAction::Sync,
                                desktop::TrayCommand::Quit => ui::DesktopAction::Quit,
                            })
                        }),
                    )
                    .map(|tray| Box::new(NativeTray(tray)) as Box<dyn ui::DesktopTray>)
                });
                owl
            })
        });
        cx.spawn(async move |cx| {
            let result = task.await;
            cx.update(|cx| {
                let session = match result {
                    Ok((_, session)) => session,
                    Err(e) => {
                        log.note(owl_app::store::diagnostics::Event::Window);
                        let _ = log.flush();
                        desktop::startup_notice(&format!("无法打开窗口：{e}"), true);
                        cx.quit();
                        return;
                    }
                };
                cx.set_global(Session(session));
                log.note(owl_app::store::diagnostics::Event::Started);
                cx.on_window_closed(|cx, _| {
                    if cx.windows().is_empty() && !cx.global::<Session>().0.read(cx).in_background()
                    {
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
