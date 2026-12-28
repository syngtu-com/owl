//! 主窗短时间内重新打开时只复用 WebView2 的创建环境。@author Andersen
use super::*;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;

type Builder<'a> = WebviewWindowBuilder<'a, tauri::Wry, AppHandle>;

thread_local! {
    // COM 引用只能由创建它的主线程操作。绝不保留控制器、WebView 或窗口。
    static ENV: Cell<Option<ICoreWebView2Environment>> = const { Cell::new(None) };
    static EXPIRES: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// 原环境失效时由同一份配置再创建一次，保留导航限制、窗口位置和数据目录。
pub(super) fn build<'a>(
    app: &AppHandle,
    initial: Builder<'a>,
    fresh: impl FnOnce() -> Builder<'a>,
) -> Result<tauri::WebviewWindow> {
    let env = ENV.take();
    let expired = EXPIRES
        .take()
        .is_some_and(|deadline| Instant::now() >= deadline);
    // build 期间可能嵌套执行窗口消息，调用前已取走环境，未持有任何借用。
    let window = if let Some(env) = env.filter(|_| !expired) {
        #[cfg(debug_assertions)]
        eprintln!("Owl WebView2 environment=reused");
        match initial.with_environment(env).build() {
            Ok(window) => window,
            Err(error) => {
                if app.state::<Session>().quit.load(Ordering::Acquire)
                    || app.get_webview_window("main").is_some()
                {
                    return Err(error.into());
                }
                #[cfg(debug_assertions)]
                eprintln!("Owl WebView2 environment=retry");
                fresh().build().context("无法重新创建 WebView2 主窗口")?
            }
        }
    } else {
        initial.build()?
    };
    // 缓存失败不影响已创建的窗口，也不影响下次冷启动。
    let _ = window.with_webview(|view| ENV.set(Some(view.environment())));
    Ok(window)
}

/// 关窗后仅短暂保留环境，旧定时器不得释放下一次打开或关闭时的环境。
pub(super) fn expire_after_close(app: &AppHandle) {
    let ttl = Duration::from_secs(30);
    let deadline = Instant::now() + ttl;
    EXPIRES.set(Some(deadline));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(ttl).await;
        let _ = app.run_on_main_thread(move || {
            if EXPIRES.get() == Some(deadline) {
                EXPIRES.set(None);
                ENV.set(None);
                #[cfg(debug_assertions)]
                eprintln!("Owl WebView2 environment=released");
            }
        });
    });
}
