//! Owl 原生窗口入口，应用数据目录与单实例锁按应用身份隔离。
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod desktop;
mod model;
mod protocol;
mod sample;
mod store;
mod theme;
mod ui;
mod vault;

use anyhow::Context as _;
use gpui_kit::{component, *};
use std::sync::Arc;

struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if path == "owl.png" {
            return Ok(Some(std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/owl.png"
            ))));
        }
        gpui_kit::assets::AllAssets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}
fn main() {
    if let Err(e) = launch() {
        desktop::startup_notice(&format!("无法启动 Owl：{e:#}"), true)
    }
}
fn launch() -> Result<()> {
    let home = std::env::var_os("OWL_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or(
            dirs::data_local_dir()
                .context("无法获取用户数据目录")?
                .join("Owl"),
        );
    let state = store::Store::open_managed(&home)?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        component::set_locale("zh-CN");
        theme::apply(cx);
        ui::menus(cx);
        let visible = cx
            .primary_display()
            .map(|d| d.visible_bounds())
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.))));
        let (bounds, min) = desktop::window_geometry(visible);
        if let Err(e) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(min),
                ..component::TitleBar::window_options()
            },
            cx,
            move |window, cx| {
                window.set_window_title("Owl · 邮件");
                cx.new(|cx| ui::Owl::new(state, runtime, window, cx))
            },
        ) {
            desktop::startup_notice(&format!("无法打开窗口：{e}"), true);
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}
