//! 桌面事件循环与后台会话分离。只允许本地应用窗口调用受控命令。
//! @author Andersen
mod alerts;
mod api;
mod compose;
mod controls;
mod conversations;
mod i18n;
mod jobs;
use i18n::{Status, SyncStatus};
#[cfg(target_os = "macos")]
mod menubar;
mod reader;
mod security;
mod services;
#[cfg(windows)]
mod webview_env;
mod windows;
use anyhow::{Context, Result, ensure};
use owl_app::{
    Application, Product, ai,
    model::{Account, Folder, Mail, Profiles},
    store::{self, layout::DesktopPreferences},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tauri::{
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;

/// 偏好尚不可用时使用内置双语提示，不将异常中的路径、凭据或服务响应交给系统。
pub fn startup_message(name: &str, error: &anyhow::Error) -> String {
    let render = |lang: i18n::Locale| {
        if error.is::<store::storage::InstanceBusy>() {
            lang.status_instance().to_owned()
        } else {
            lang.status_startup(name)
        }
    };
    let zh = render(i18n::Locale::DEFAULT);
    match i18n::Locale::parse("en") {
        Some(en) => format!("{zh}\n{}", render(en)),
        None => zh,
    }
}

/// 数据只保存在 Rust 侧。窗口销毁时保留后台任务，不持有任何 DOM 引用。
struct Session {
    /// WebView2 初始化会分派嵌套窗口消息，同一时刻只允许一次主窗创建或激活。
    showing: AtomicBool,
    /// 已同步给原生确认框的应用外观，不含邮箱或授权信息。
    dialog_skin: std::sync::Mutex<Option<store::layout::Appearance>>,
    /// 邮箱变更串行化，网络任务在锁外运行。
    data: Mutex<Application>,
    /// 主窗口可见时才保留阅读列表，后台服务直接使用持久化存储。
    foreground: AtomicBool,
    /// 最近一次主列表搜索范围的进程内标识，切换时提前停止旧扫描。
    list_query: AtomicU64,
    /// 安全中心切换筛选或离开时停止过期扫描。
    security_query: AtomicU64,
    /// 等待 UI 刷新的本地版本。
    revision: AtomicU64,
    /// 最近一批未查看的到期提醒版本。窗口销毁后只保留编号。
    due_batch: AtomicU64,
    /// 编辑期间禁止销毁页面。
    editing: AtomicBool,
    /// 设置窗口可见时延后自动维护。
    preferences: AtomicBool,
    /// 规则编辑状态不持久化，仅用于原生关闭保护。
    rules_dirty: AtomicBool,
    /// 手工处理与自动收件独立，停止只影响本次回填。
    backfill: AtomicBool,
    /// 手动报告只允许一批执行，跨窗口重建仍有效。
    reporting: AtomicBool,
    /// 仅在任务边界响应停止请求。
    stop_backfill: AtomicBool,
    /// 保存或发送期间禁止进程退出。
    busy: AtomicBool,
    /// 主窗口关闭时是否保留托盘。
    tray: AtomicBool,
    /// 首次导入判断在会话中维护，重建窗口不重复初始化，内容仅为邮箱标识。
    imported: std::sync::Mutex<std::collections::HashSet<String>>,
    /// 单一角标刷新任务接收设置更改，在后台也可即时清空旧数字。
    badge_changed: tokio::sync::Notify,
    /// 显式退出不受常驻偏好阻止。
    quit: AtomicBool,
    /// 同一次编辑中的连接测试与随后保存的连接共用计量编号，不缓存密钥。
    pending_meter: std::sync::Mutex<Option<(String, String)>>,
    /// 模型连接测试可独立取消，不复用聊天或翻译授权。
    checks: controls::Checks,
    /// 当前登录的取消令牌。
    login: std::sync::Mutex<Option<services::Login>>,
    /// 不落盘的收信和联动摘要，以稳定邮箱标识隔离。
    deliveries: std::sync::Mutex<std::collections::HashMap<String, jobs::Delivery>>,
    /// 手动操作提交后唤醒服务商联动，无需用户再次同步。
    writeback: tokio::sync::Notify,
    /// 批量操作合并为每个邮箱一次唤醒，操作本身仍在 SQLite 排队。
    writers: std::sync::Mutex<std::collections::HashSet<String>>,
    /// 已登录邮箱独立调度，托盘与主窗口共用。
    smart: jobs::smart::Control,
    /// 收信期间禁止重叠清理、安装和联动写回。
    syncing: AtomicBool,
    /// 仅取消本次同步，下一轮恢复使用新令牌。
    stop_sync: Arc<AtomicBool>,
    /// 主窗口、助手和原生菜单共享同一份已保存语言。
    language: i18n::Language,
    /// 无邮件正文的同步状态。
    status: std::sync::Mutex<Status>,
    /// 待升级版本号。
    update: std::sync::Mutex<Option<Result<String, i18n::Failure>>>,
    /// 正文图片的短期摘要，不缓存第二份图片。
    pixels: std::sync::Mutex<reader::Displayed>,
    /// 当前已保存的草稿会话，只有 Rust 能指定附件及所有者。
    draft: Mutex<Option<compose::Editing>>,
    /// 业务规则与授权变更互斥。
    policy: tokio::sync::RwLock<()>,
    /// 正在调用模型的会话与续译来源，仅在本进程有效。
    conversations: conversations::Active,
    /// 当前助手的短期授权，仅本进程有效。
    grants: conversations::Grants,
    /// 独立助手消息通道。
    windows: windows::Windows,
    /// 窗口布局的本地存储。
    layout_db: store::Store,
}
impl Session {
    /// 收到新的持久化结果，前端下次刷新读取。
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }
    /// 状态栏只提供用户可读的总结。
    fn status(&self, text: Status) {
        *self.status.lock().unwrap() = text;
        self.changed();
    }
    /// 仅回收本次关闭提示，保留期间产生的同步或发送错误。
    fn finish_editing(&self) {
        self.editing.store(false, Ordering::SeqCst);
        let mut status = self.status.lock().unwrap();
        if *status == Status::Draft {
            *status = Status::Empty;
            self.changed();
        }
    }
    /// 显示与阻止退出原因对应的提示。
    fn close_warning(&self) -> Status {
        if self.rules_dirty.load(Ordering::SeqCst) {
            Status::Rules
        } else {
            Status::Draft
        }
    }
    /// 检查是否正在编辑或提交邮件和规则。
    fn protected(&self) -> bool {
        self.rules_dirty.load(Ordering::SeqCst)
            || self.editing.load(Ordering::SeqCst)
            || self.busy.load(Ordering::SeqCst)
    }
}
/// 任何提前返回都会解除操作锁。
struct Guard<'a>(&'a AtomicBool);
impl<'a> Guard<'a> {
    /// 只允许一个调用，避免双击重复提交。
    fn claim(flag: &'a AtomicBool) -> Result<Self> {
        ensure!(!flag.swap(true, Ordering::SeqCst), "操作正在进行");
        Ok(Self(flag))
    }
}
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst)
    }
}
/// 只允许主文档访问包内页面。邮件放在无脚本、无来源权限的沙箱内。
fn trusted(url: &tauri::Url) -> bool {
    matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http", Some("tauri.localhost"))
    ) && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/" | "/index.html")
}
/// 离线验收按截止时间轮询。Tauri 先移除窗口登记，再回调 Destroyed 和异步释放缓存。
/// 任何会话锁繁忙都视为仍在收尾，不能让调用线程因等待锁而错过超时。
#[cfg(debug_assertions)]
pub fn verify_released(app: &AppHandle) -> bool {
    let s = app.state::<Session>();
    !s.foreground.load(Ordering::Acquire)
        && s.windows.idle()
        && s.pixels.try_lock().is_ok_and(|p| p.idle())
        && s.data.try_lock().is_ok_and(|d| {
            d.product.identifier == "com.owl.desktop.verification"
                && d.profiles.vault.is_empty()
                && d.mails.capacity() == 0
        })
}
/// 离线验收真实的升级和 OAuth 续授权确认步骤。不注册 IPC，也不下载或替换凭据。
#[cfg(debug_assertions)]
pub async fn verify_external_prompt(app: &AppHandle, upgrade: bool) -> Result<()> {
    ensure!(app.config().identifier == "com.owl.desktop.verification");
    windows::ORIGIN
        .scope("main".into(), async {
            if upgrade {
                jobs::confirm_upgrade(app, "2.0.0 QA").await
            } else {
                services::confirm_renewal(app, "work@example.com").await
            }
        })
        .await
}

/// 离线验收专用。同步前后均不得持有阅读缓存或任何窗口通道。
#[cfg(debug_assertions)]
pub fn verify_idle(app: &AppHandle) -> Result<()> {
    let s = app.state::<Session>();
    for stage in 0..2 {
        ensure!(
            app.webview_windows().is_empty(),
            "窗口未释放，阶段 {stage}，草稿 {}，规则 {}，写入 {}",
            s.editing.load(Ordering::SeqCst),
            s.rules_dirty.load(Ordering::SeqCst),
            s.busy.load(Ordering::SeqCst)
        );
        ensure!(s.windows.idle(), "窗口已关闭，通道尚未释放，阶段 {stage}");
        ensure!(
            s.pixels.lock().unwrap().idle(),
            "仍持有阅读视图快照，阶段 {stage}"
        );
        {
            let d = s.data.blocking_lock();
            ensure!(
                d.product.identifier == "com.owl.desktop.verification"
                    && d.profiles.vault.is_empty()
            );
            ensure!(
                !s.foreground.load(Ordering::Acquire) && d.mails.capacity() == 0,
                "仍持有邮件缓存"
            );
        }
        if stage == 0 {
            tauri::async_runtime::block_on(jobs::sync(app, false));
        }
    }
    Ok(())
}
/// 用户要求恢复窗口时重建 WebView，禁止重复创建窗口。
pub fn show(app: &AppHandle) -> Result<()> {
    let Some(state) = app.try_state::<Session>() else {
        return Ok(());
    };
    // 在查询窗口之前合并嵌套唤醒，避免再次获取正在构建中的窗口锁。
    if state.showing.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let result = present_main_window(app);
    state.showing.store(false, Ordering::Release);
    result
}

/// 由 show 串行调用。创建失败也须允许下一次从托盘重试。
fn present_main_window(app: &AppHandle) -> Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    #[cfg(debug_assertions)]
    let trace = {
        let started = std::time::Instant::now();
        move |stage: &str| {
            eprintln!(
                "Owl show stage={stage} elapsed_ms={}",
                started.elapsed().as_millis()
            )
        }
    };
    #[cfg(debug_assertions)]
    trace("layout");
    let layout = app
        .state::<Session>()
        .layout_db
        .main_layout()
        .blocking_recv()??;
    #[cfg(debug_assertions)]
    trace("display");
    let make = || {
        let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title(Product::CURRENT.name)
            .inner_size(1380., 880.)
            .min_inner_size(800., 500.)
            .maximized(layout.maximized);
        let w = if let Some(([x, y, width, height], [mw, mh])) =
            windows::restore(app, layout.bounds, layout.display.as_deref(), false)
        {
            w.min_inner_size(mw, mh)
                .inner_size(width, height)
                .position(x, y)
        } else {
            w.center()
        };
        // Windows 仅保留一个应用标题栏。托盘恢复也必须经过相同构造路径。
        #[cfg(windows)]
        let w = w.decorations(false).shadow(true);
        // macOS 使用原生红黄绿按钮，只有标题栏空白处允许开始拖动。
        #[cfg(target_os = "macos")]
        let w = w
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
        w.on_navigation(|u| trusted(u) || u.as_str() == "about:srcdoc")
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            // 与 v1 原生窗口一致，macOS 激活主窗或独立助手时保留首击。
            .accept_first_mouse(cfg!(target_os = "macos"))
            .disable_drag_drop_handler()
            .browser_accelerator_keys(false)
            .general_autofill_enabled(false)
            .zoom_hotkeys_enabled(false)
    };
    let initial = make();
    #[cfg(debug_assertions)]
    trace("webview");
    #[cfg(windows)]
    let w = webview_env::build(app, initial, make)?;
    #[cfg(not(windows))]
    let w = initial.build()?;
    #[cfg(debug_assertions)]
    trace("geometry");
    if let Err(e) = windows::fit_visible(&w, false) {
        eprintln!("无法调整主窗口 {e}");
    }
    #[cfg(debug_assertions)]
    trace("focus");
    w.set_focus()?;
    app.state::<Session>().badge_changed.notify_one();
    Ok(())
}
/// 在主线程显示托盘操作或唤醒正在编辑的窗口。
fn request(app: &AppHandle, action: &str) {
    let Some(state) = app.try_state::<Session>() else {
        return;
    };
    match action {
        "sync" => {
            let a = app.clone();
            tauri::async_runtime::spawn(async move {
                jobs::sync(&a, true).await;
            });
        }
        "quit" if !state.protected() => {
            state.quit.store(true, Ordering::SeqCst);
            app.exit(0)
        }
        _ => {
            if action == "quit" {
                state.status(state.close_warning())
            }
            let _ = show(app);
        }
    }
}
/// 原生托盘即使所有 WebView 释放后也能打开主窗口。
fn tray(app: &AppHandle) -> Result<()> {
    let name = Product::CURRENT.name;
    let locale = app.state::<Session>().language.snapshot().locale;
    let open = MenuItem::with_id(app, "open", locale.tray_open(name), true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", locale.sync_action(), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", locale.menu_quit(name), true, None::<&str>)?;
    let separator = tauri::menu::PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sync, &separator, &quit])?;
    #[cfg(target_os = "macos")]
    let icon = {
        let mask = owl_platform::owl_mask()?;
        let (width, height) = mask.dimensions();
        tauri::image::Image::new_owned(mask.into_raw(), width, height)
    };
    #[cfg(not(target_os = "macos"))]
    let icon = tauri::image::Image::from_bytes(include_bytes!("../../../assets/owl.png"))?;
    TrayIconBuilder::with_id("owl")
        .icon_templated(icon)
        .tooltip(name)
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|a, e| {
            if matches!(e.id().as_ref(), "quit" | "open" | "sync") {
                request(a, e.id().as_ref())
            }
        })
        .on_tray_icon_event(|icon, event| {
            if !cfg!(target_os = "macos")
                && matches!(
                    event,
                    tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    }
                )
            {
                request(icon.app_handle(), "open")
            }
        })
        .build(app)?;
    app.manage(i18n::TrayLabels { open, sync, quit });
    Ok(())
}
/// 单实例插件优先申请进程身份。宿主持有模块句柄至应用退出。
pub fn run<T: 'static>(
    product: Product,
    open: impl FnOnce() -> Result<(Application, T)>,
) -> Result<()> {
    launch(product, open, |_| {})
}
/// 启动时由编译期绑定的原生宿主执行自检，页面不能注册代码。
pub fn launch<T: 'static>(
    product: Product,
    open: impl FnOnce() -> Result<(Application, T)>,
    ready: impl FnOnce(AppHandle) + 'static,
) -> Result<()> {
    let mut ready = Some(ready);
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = product.identifier.into();
    context.config_mut().product_name = Some(product.name.into());
    let shell = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|a, _, _| {
            // Windows 在 WM_COPYDATA 内同步回调，首次显示期间不再向同一线程派发。
            if a.try_state::<Session>()
                .is_none_or(|s| s.showing.load(Ordering::Acquire))
            {
                return;
            }
            let handle = a.clone();
            let _ = a.run_on_main_thread(move || request(&handle, "open"));
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            api::command,
            windows::listen_window
        ])
        .build(context)?;
    // 保留 Tauri 的同产品互斥和前台激活权转交。旧版便携程序不认识插件，
    // 再按 v1.0.6 的产品和初始目录认领事件，跨版本重复启动不得触及数据库。
    #[cfg(windows)]
    let Some(instance) = owl_platform::Instance::claim(product.identifier, product.data_env)?
    else {
        return Ok(());
    };
    let opened = open();
    #[cfg(windows)]
    if let Err(e) = &opened
        && e.is::<store::storage::InstanceBusy>()
    {
        // 目录别名或迁移目标也可能命中同一把锁。不得删除锁、猜测其他窗口或打开空库。
        owl_platform::startup_notice(&startup_message(product.name, e), false);
        return Ok(());
    }
    let (data, modules) = opened?;
    let prefs = data.db.desktop_preferences().blocking_recv()??;
    data.db.note(store::diagnostics::Event::Started);
    let db = data.db.clone();
    // 离线开发账号仅创建轻量信封，不在启动时解析或写入样本。
    #[cfg(debug_assertions)]
    let samples = jobs::skipped_samples(&data)?;
    shell.manage(Session {
        showing: AtomicBool::new(false),
        dialog_skin: Default::default(),
        data: Mutex::new(data),
        foreground: true.into(),
        windows: Default::default(),
        layout_db: db.clone(),
        list_query: AtomicU64::new(0),
        security_query: AtomicU64::new(0),
        revision: AtomicU64::new(1),
        due_batch: AtomicU64::new(0),
        editing: false.into(),
        preferences: false.into(),
        rules_dirty: false.into(),
        backfill: false.into(),
        reporting: false.into(),
        stop_backfill: false.into(),
        busy: false.into(),
        tray: prefs.close_to_tray.into(),
        imported: Default::default(),
        badge_changed: Default::default(),
        quit: false.into(),
        pending_meter: Default::default(),
        checks: Default::default(),
        pixels: Default::default(),
        login: Default::default(),
        #[cfg(debug_assertions)]
        deliveries: std::sync::Mutex::new(samples),
        #[cfg(not(debug_assertions))]
        deliveries: Default::default(),
        writeback: Default::default(),
        writers: Default::default(),
        smart: tauri::async_runtime::block_on(jobs::smart::Control::load(&db)),
        syncing: false.into(),
        stop_sync: Default::default(),
        language: tauri::async_runtime::block_on(i18n::Language::load(&db)),
        status: Default::default(),
        update: Default::default(),
        draft: Default::default(),
        policy: tokio::sync::RwLock::with_max_readers((), 4),
        conversations: Default::default(),
        grants: Default::default(),
    });
    // 旧版发来的事件只有“显示”语义。回调不保留 WebView，托盘模式下走原有重建流程。
    #[cfg(windows)]
    let _legacy_wake = {
        let app = shell.handle().clone();
        instance.listen(move || {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || request(&handle, "open"));
        })?
    };
    #[cfg(target_os = "macos")]
    let _tap_monitor = owl_platform::TapMonitor::install();
    let mut modules = Some(modules);
    #[cfg(windows)]
    let mut setup_window = None;
    shell.run(move |a, event| {
        let s = a.state::<Session>();
        match event {
            RunEvent::Ready => {
                #[cfg(windows)]
                if product.identifier == Product::OFFICIAL.identifier {
                    let handle = a.clone();
                    setup_window = owl_platform::SetupWindow::new(move || request(&handle, "quit"));
                }
                #[cfg(target_os = "macos")]
                if let Err(e) = menubar::install(a) {
                    eprintln!("无法建立应用菜单 {e}");
                }
                if tray(a).is_err() {
                    s.tray.store(false, Ordering::SeqCst);
                    s.status(Status::Tray)
                }
                if let Err(e) = show(a) {
                    eprintln!("无法打开主窗口 {e}");
                    s.quit.store(true, Ordering::SeqCst);
                    a.exit(1);
                    return;
                }
                jobs::start(a.clone());
                if let Some(callback) = ready.take() {
                    callback(a.clone());
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => request(a, "open"),
            // 原生焦点事件即时唤醒，不依赖后台 WebView 定时器是否被限速。
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::Focused(focused),
                ..
            } if label == "main" => {
                s.smart.activity(focused, false, focused);
            }
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::ScaleFactorChanged { .. },
                ..
            } if label == "main" || label == "assistant" => windows::scale_changed(a, label),
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::CloseRequested { api, .. },
                ..
            } => {
                #[cfg(debug_assertions)]
                windows::trace_close(&label, "requested");
                if label == "assistant" || !s.protected() {
                    if windows::remember(a, &db, &label).is_err() {
                        eprintln!("无法获取窗口位置");
                    }
                    #[cfg(debug_assertions)]
                    windows::trace_close(&label, "geometry-done");
                }
                if label == "assistant" {
                    return;
                }
                let protected = s.protected();
                #[cfg(debug_assertions)]
                eprintln!(
                    "Owl close-request {label} protected={protected} draft={} rules={} busy={}",
                    s.editing.load(Ordering::SeqCst),
                    s.rules_dirty.load(Ordering::SeqCst),
                    s.busy.load(Ordering::SeqCst)
                );
                if protected {
                    api.prevent_close();
                    s.status(s.close_warning());
                } else if !s.tray.load(Ordering::SeqCst) {
                    s.quit.store(true, Ordering::SeqCst);
                }
            }
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::Destroyed,
                ..
            } => {
                #[cfg(debug_assertions)]
                windows::trace_close(&label, "destroyed");
                s.grants.revoke();
                if label == "main" {
                    #[cfg(windows)]
                    webview_env::expire_after_close(a);
                    services::cancel_login(&s);
                    s.foreground.store(false, Ordering::Release);
                    s.list_query.store(0, Ordering::Release);
                    s.security_query.fetch_add(1, Ordering::AcqRel);
                    s.smart.activity(false, false, false);
                    *s.pixels.lock().unwrap() = Default::default();
                    // 不阻塞窗口消息循环。再次打开时在同一把锁内按最新邮箱范围还原。
                    let handle = a.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = handle.state::<Session>();
                        let mut d = state.data.lock().await;
                        if !state.foreground.load(Ordering::Acquire) {
                            d.mails = Vec::new();
                            let db = d.db.clone();
                            drop(d);
                            let _ = db.release_pages().await;
                            #[cfg(debug_assertions)]
                            windows::trace_close("main", "cache-released");
                        }
                    });
                    s.preferences.store(false, Ordering::Release);
                    s.rules_dirty.store(false, Ordering::SeqCst);
                }
                s.windows.release(a, &label);
                #[cfg(debug_assertions)]
                eprintln!("Owl destroyed {label} idle={}", s.windows.idle());
            }
            RunEvent::ExitRequested { api, code, .. } => {
                if s.protected()
                    || (code.is_none()
                        && s.tray.load(Ordering::SeqCst)
                        && !s.quit.load(Ordering::SeqCst)
                        && a.webview_windows().is_empty())
                {
                    api.prevent_exit();
                    if s.protected() {
                        s.status(s.close_warning());
                    }
                } else if code.is_some() {
                    // 托盘退出与升级重启不经过逐窗关闭。此时窗口仍可查询，直接调用独立存储线程，
                    // 不等待可能正在发起退出的业务任务，也不获取会话数据锁。
                    for label in ["main", "assistant"] {
                        let _ = windows::remember(a, &db, label);
                    }
                }
            }
            RunEvent::Exit => {
                s.quit.store(true, Ordering::Release);
                s.stop_sync.store(true, Ordering::Release);
                s.smart.cancel();
                #[cfg(windows)]
                drop(setup_window.take());
                #[cfg(target_os = "macos")]
                owl_platform::dock_unread(0);
                services::cancel_login(&s);
                let _ = db.flush();
                owl_app::session_locked(true);
                drop(modules.take());
            }
            _ => {}
        }
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 远程页面、邮件子帧和非默认端口不能取得宿主权限。
    #[test]
    fn origin_boundary() {
        for u in [
            "https://tauri.localhost",
            "http://tauri.localhost.evil",
            "tauri://localhost:8000",
            "about:srcdoc",
            "file:///tmp/index.html",
        ] {
            assert!(!trusted(&u.parse().unwrap()))
        }
        for u in ["tauri://localhost/index.html", "http://tauri.localhost/"] {
            assert!(trusted(&u.parse().unwrap()))
        }
    }
}
