//! 主窗口和独立助手共用逻辑坐标与窗口恢复规则。@author Andersen
use super::*;
use tauri::ipc::Channel;

/// 仅连接两个本地窗口，不把助手状态写到磁盘或浏览器存储。
#[derive(Default)]
pub(super) struct Windows {
    /// 本次进程内的单调编号，不复用已关闭的请求。
    sequence: AtomicU64,
    /// 主窗与独立助手分别合并缩放事件，窗口销毁后取消待处理的校正。
    display_revision: [AtomicU64; 2],
    /// 从托盘重开时仅保留最后一条菜单意图，不保存任何业务数据。
    #[cfg(target_os = "macos")]
    menu: std::sync::Mutex<Option<String>>,
    /// 主页面关闭时一并清空。
    main: std::sync::Mutex<Option<Binding>>,
    /// 助手页面加载完成后登记。
    child: std::sync::Mutex<Option<Binding>>,
}
/// 将确认请求和通道放在同一把锁下，关窗后无法再往旧通道登记请求。
struct Binding {
    /// 窗口标签可复用，连接编号只属于本次页面。
    generation: u64,
    /// 来自前端的消息接收器。
    channel: Channel<Value>,
    /// 未答复时随页面释放，调用者按取消处理。
    pending: Option<Pending>,
}
/// 只有应用页面能注册通道，安全沙箱内的邮件没有宿主权限。
#[tauri::command]
pub(super) fn listen_window(
    window: tauri::WebviewWindow,
    channel: Channel<Value>,
    state: tauri::State<'_, Session>,
) -> Result<(), String> {
    if !window.url().is_ok_and(|u| trusted(&u)) {
        return Err("无权访问".into());
    }
    let w = &state.windows;
    w.bind(window.label(), channel, || {
        window.get_webview_window(window.label()).is_some()
    })
    .map_err(|_| "窗口已关闭")?;
    #[cfg(target_os = "macos")]
    if window.label() == "main"
        && let Some(action) = w.menu.lock().unwrap().take()
    {
        w.main(json!({"kind":"menu","value":action}))
            .map_err(|_| "主窗口已关闭")?;
    }
    if window.label() == "assistant" {
        w.main(json!({"kind":"ready"}))
            .map_err(|_| "主窗口已关闭")?;
    }
    Ok(())
}
tokio::task_local! { pub(super) static ORIGIN: String; }
/// 仅在 Rust 内部流转，窗口通道被替换或释放后自动取消。
struct Pending {
    id: u64,
    reply: tokio::sync::oneshot::Sender<Option<usize>>,
}
impl Windows {
    /// 只允许主窗口和独立助手登记。
    fn binding(&self, label: &str) -> Result<&std::sync::Mutex<Option<Binding>>> {
        match label {
            "main" => Ok(&self.main),
            "assistant" => Ok(&self.child),
            _ => anyhow::bail!("无权访问"),
        }
    }
    /// 独立助手不能在主窗口关闭后重新注册通道。
    fn bind(
        &self,
        label: &str,
        channel: Channel<Value>,
        live: impl FnOnce() -> bool,
    ) -> Result<()> {
        let owner = (label == "assistant").then(|| self.main.lock().unwrap());
        ensure!(owner.as_ref().is_none_or(|o| o.is_some()), "主窗口已关闭");
        let mut slot = self.binding(label)?.lock().unwrap();
        // 检查宿主登记表和写入通道不能被销毁事件分隔，否则迟到的 IPC 会复活旧通道。
        ensure!(live(), "窗口已关闭");
        let old = slot.replace(Binding {
            generation: self.sequence.fetch_add(1, Ordering::Relaxed),
            channel,
            pending: None,
        });
        drop(slot);
        drop(owner);
        drop(old);
        Ok(())
    }
    /// 先撤销通道和待确认请求，再释放持有的 WebView。
    fn disconnect(&self, label: &str) {
        if label == "main" {
            let mut main = self.main.lock().unwrap();
            let old = (main.take(), self.child.lock().unwrap().take());
            drop(main);
            drop(old);
        } else if label == "assistant" {
            let old = self.child.lock().unwrap().take();
            drop(old);
        }
    }
    /// 跨异步读取和窗口创建时检查发起操作的页面仍在。
    fn owner(&self) -> Option<u64> {
        self.main.lock().unwrap().as_ref().map(|b| b.generation)
    }
    /// 发送前登记确认，关闭或换页会取消未完成的确认。
    fn register(&self, label: &str, request: Pending) -> Result<()> {
        let mut binding = self.binding(label)?.lock().unwrap();
        let page = binding.as_mut().context("窗口已关闭")?;
        ensure!(page.pending.is_none(), "请先完成当前确认");
        page.pending = Some(request);
        Ok(())
    }
    /// 确认框有独立的焦点和按键，菜单不能跳过确认直接导航。
    #[cfg(target_os = "macos")]
    pub(super) fn prompting(&self) -> bool {
        [&self.main, &self.child].iter().any(|slot| {
            slot.lock()
                .unwrap()
                .as_ref()
                .is_some_and(|page| page.pending.is_some())
        })
    }
    /// 重建窗口期间等待主页面接入，不把菜单意图传给助手。
    #[cfg(target_os = "macos")]
    pub(super) fn menu_action(&self, action: &str) {
        let mut pending = self.menu.lock().unwrap();
        if self.main(json!({"kind":"menu","value":action})).is_err() {
            *pending = Some(action.to_owned());
        }
    }

    /// 主窗口和独立助手各允许一个原生确认。编号不跨窗口或页面复用。
    pub(super) fn begin(
        &self,
        label: &str,
    ) -> Result<(u64, tokio::sync::oneshot::Receiver<Option<usize>>)> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (reply, rx) = tokio::sync::oneshot::channel();
        self.register(label, Pending { id, reply })?;
        Ok((id, rx))
    }
    pub(super) fn current(&self, label: &str, id: u64) -> bool {
        self.binding(label).is_ok_and(|slot| {
            slot.lock()
                .unwrap()
                .as_ref()
                .and_then(|p| p.pending.as_ref())
                .is_some_and(|p| p.id == id)
        })
    }
    /// 只由原生回调调用。迟到、重复和跨窗口的结果不得消费新请求。
    pub(super) fn finish(&self, label: &str, id: u64, choice: Option<usize>) {
        let Ok(slot) = self.binding(label) else {
            return;
        };
        let mut binding = slot.lock().unwrap();
        if let Some(page) = binding.as_mut()
            && page.pending.as_ref().is_some_and(|p| p.id == id)
            && let Some(entry) = page.pending.take()
        {
            drop(binding);
            let _ = entry.reply.send(choice);
        }
    }
    /// 主页面只接受状态或显示请求，不能借此发送邮件或执行任意业务命令。
    fn main(&self, p: Value) -> Result<()> {
        let channel = self
            .main
            .lock()
            .unwrap()
            .as_ref()
            .context("主窗口已关闭")?
            .channel
            .clone();
        channel.send(p)?;
        Ok(())
    }
    /// 在离线集成测试中核对两个通道和未决授权均已释放。
    #[cfg(any(test, debug_assertions))]
    pub(super) fn idle(&self) -> bool {
        [&self.main, &self.child]
            .iter()
            .all(|slot| slot.try_lock().is_ok_and(|binding| binding.is_none()))
    }
    /// 销毁时释放通道，避免持有已经隐藏的 WebView。
    pub(super) fn release(&self, app: &AppHandle, label: &str) {
        self.display_revision[usize::from(label == "assistant")].fetch_add(1, Ordering::Relaxed);
        self.disconnect(label);
        if label == "main" {
            #[cfg(target_os = "macos")]
            self.menu.lock().unwrap().take();
            if let Some(w) = app.get_webview_window("assistant") {
                // 联动销毁不会再触发助手的 CloseRequested，先保存独立窗口坐标。
                let _ = remember(app, &app.state::<Session>().layout_db, "assistant");
                let _ = w.destroy();
            }
        }
        if label == "assistant" {
            let _ = self.main(json!({"kind":"closed"}));
        }
    }
}
/// 沿用旧版启动和还原规则。助手初次打开靠右，历史边界优先，拔屏后限制在工作区内。
fn frame(area: [f64; 4], saved: Option<[f64; 4]>, small: bool) -> ([f64; 4], [f64; 2]) {
    let [l, t, width, height] = area;
    let (default, min) = if small {
        (
            [l + width - 524., t + 24., 500., 720.],
            [width.min(400.), height.min(480.)],
        )
    } else {
        owl_platform::initial_frame(area)
    };
    let [x, y, w, h] = saved.unwrap_or(default);
    let w = w.clamp(min[0], width);
    let h = h.clamp(min[1], height);
    (
        [
            x.clamp(l, (l + width - w).max(l)),
            y.clamp(t, (t + height - h).max(t)),
            w,
            h,
        ],
        min,
    )
}

/// 优先匹配保存的屏幕名。旧版 UUID 无对应名称时按坐标查找，再回退到主窗口或主屏幕。
pub(super) fn restore(
    app: &AppHandle,
    bounds: Option<[f32; 4]>,
    display: Option<&str>,
    small: bool,
) -> Option<([f64; 4], [f64; 2])> {
    let saved = bounds
        .filter(|b| b.iter().all(|n| n.is_finite()) && b[2] > 0. && b[3] > 0.)
        .map(|b| b.map(f64::from));
    let area = |m: &tauri::Monitor| {
        let k = m.scale_factor();
        let r = m.work_area();
        [
            r.position.x as f64 / k,
            r.position.y as f64 / k,
            r.size.width as f64 / k,
            r.size.height as f64 / k,
        ]
    };
    let monitors = app.available_monitors().unwrap_or_default();
    let screen = display
        .and_then(|name| {
            monitors
                .iter()
                .find(|m| m.name().is_some_and(|n| n == name))
                .map(area)
        })
        .or_else(|| {
            saved.and_then(|[x, y, _, _]| {
                monitors
                    .iter()
                    .map(area)
                    .find(|[l, t, a, b]| x >= *l && y >= *t && x < l + a && y < t + b)
            })
        })
        .or_else(|| {
            if small {
                app.get_webview_window("main")?
                    .current_monitor()
                    .ok()
                    .flatten()
                    .as_ref()
                    .map(area)
            } else {
                None
            }
        })
        .or_else(|| app.primary_monitor().ok().flatten().as_ref().map(area))?;
    if !screen.iter().all(|n| n.is_finite()) || screen[2] < 1. || screen[3] < 1. {
        return None;
    }
    Some(frame(screen, saved, small))
}
/// 在物理像素中扣除真实外框。Win32 的阴影调整区及 macOS 助手的原生标题栏不在 inner_size 内。
fn fit_axis(origin: i32, span: u32, pos: i32, outer: u32, inner: u32, min: u32) -> (i32, u32, u32) {
    let border = outer.saturating_sub(inner);
    let available = span.saturating_sub(border).max(1);
    let minimum = min.min(available).max(1);
    let size = inner.clamp(minimum, available);
    let last = origin.saturating_add_unsigned(available - size);
    (pos.clamp(origin, last), size, minimum)
}

/// 首次创建或系统缩放变化时校正一次。普通移动与调整大小不触发，允许跨屏摆放和系统贴靠。
pub(super) fn fit_visible(w: &tauri::WebviewWindow, scale_changed: bool) -> Result<()> {
    if w.is_minimized()? || w.is_fullscreen()? || w.is_maximized()? {
        return Ok(());
    }
    let Some(m) = w.current_monitor()? else {
        return Ok(());
    };
    let r = m.work_area();
    if r.size.width == 0 || r.size.height == 0 {
        return Ok(());
    }
    let k = m.scale_factor();
    let size = r.size.to_logical::<f64>(k);
    let (_, min) = frame(
        [0., 0., size.width, size.height],
        None,
        w.label() == "assistant",
    );
    let pos = w.outer_position()?;
    let outer = w.outer_size()?;
    let inner = w.inner_size()?;
    let min = tauri::LogicalSize::new(min[0], min[1]).to_physical::<u32>(k);
    let (x, width, mw) = fit_axis(
        r.position.x,
        r.size.width,
        pos.x,
        outer.width,
        inner.width,
        min.width,
    );
    let (y, height, mh) = fit_axis(
        r.position.y,
        r.size.height,
        pos.y,
        outer.height,
        inner.height,
        min.height,
    );
    if scale_changed || mw != min.width || mh != min.height {
        w.set_min_size(Some(tauri::PhysicalSize::new(mw, mh)))?;
    }
    if inner.width != width || inner.height != height {
        w.set_size(tauri::PhysicalSize::new(width, height))?;
    }
    if x != pos.x || y != pos.y {
        w.set_position(tauri::PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

/// 等系统应用建议尺寸后再读取真实边界，不在 WM_DPICHANGED 回调中竞争。仅保存应用句柄。
pub(super) fn scale_changed(app: &AppHandle, label: String) {
    let index = usize::from(label == "assistant");
    let revision = app.state::<Session>().windows.display_revision[index]
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(180)).await;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if handle.state::<Session>().windows.display_revision[index].load(Ordering::Relaxed)
                == revision
                && let Some(window) = handle.get_webview_window(&label)
                && let Err(e) = fit_visible(&window, true)
            {
                eprintln!("无法适应当前屏幕 {e}");
            }
        });
    });
}

/// 使用进程内单调时钟区分关闭分发、布局入队、宿主销毁与读取缓存回收，不记录业务数据。
#[cfg(debug_assertions)]
pub(super) fn trace_close(label: &str, stage: &str) {
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    eprintln!(
        "Owl close window={label} stage={stage} t_ms={}",
        START.elapsed().as_millis()
    );
}

/// 关窗回调仅采集逻辑坐标，直接入队保证早于下一次托盘恢复读取。
/// 不在窗口线程等待 SQLite。即使丢弃应答，任务也会执行，退出时由 flush 排空队列。
pub(super) fn remember(app: &AppHandle, db: &store::Store, label: &str) -> Result<()> {
    let Some(w) = app.get_webview_window(label) else {
        return Ok(());
    };
    if w.is_minimized()? || w.is_fullscreen()? {
        return Ok(());
    }
    let maximized = w.is_maximized()?;
    if maximized {
        if label == "main" {
            // 最大化时不覆盖之前的正常坐标。
            drop(db.update_main_layout(|v| v.maximized = true));
        }
        return Ok(());
    }
    let k = w.scale_factor()?;
    let p = w.outer_position()?.to_logical::<f32>(k);
    let size = w.inner_size()?.to_logical::<f32>(k);
    let bounds = Some([p.x, p.y, size.width, size.height]);
    let display = w.current_monitor()?.and_then(|m| m.name().cloned());
    if label == "main" {
        drop(db.update_main_layout(move |v| {
            v.maximized = false;
            v.bounds = bounds;
            v.display = display;
        }));
    } else if label == "assistant" {
        drop(db.update_assistant_layout(move |v| {
            v.bounds = bounds;
            v.display = display;
        }));
    }
    Ok(())
}
/// 独立助手只在显式打开时创建，复用已有会话和业务授权。
pub(super) async fn action(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    let w = &s.windows;
    ensure!(p["kind"] != "prompt", "请求无效");
    match op {
        "toAssistant" => {
            let channel = w.child.lock().unwrap().as_ref().map(|b| b.channel.clone());
            if let Some(c) = channel {
                c.send(p.clone())?;
            }
        }
        "fromAssistant" => {
            w.main(p.clone())?;
        }
        "hideAssistant" => {
            if let Some(child) = app.get_webview_window("assistant") {
                child.close()?;
            }
        }
        "openAssistant" => {
            let owner = w.owner().context("主窗口已关闭")?;
            if let Some(child) = app.get_webview_window("assistant") {
                child.unminimize()?;
                child.show()?;
                child.set_focus()?;
            } else {
                let db = s.data.lock().await.db.clone();
                let layout = db.assistant_layout().await??;
                let mut builder = WebviewWindowBuilder::new(
                    app,
                    "assistant",
                    WebviewUrl::App("index.html".into()),
                )
                .title(format!("{} · AI 助手", Product::CURRENT.name))
                .inner_size(500., 720.)
                .min_inner_size(400., 480.)
                // 与 v1 原生窗口一致，macOS 激活主窗或独立助手时保留首击。
                .accept_first_mouse(cfg!(target_os = "macos"))
                .disable_drag_drop_handler()
                .browser_accelerator_keys(false)
                .general_autofill_enabled(false)
                .zoom_hotkeys_enabled(false)
                .on_navigation(trusted)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
                #[cfg(windows)]
                {
                    builder = builder.decorations(false).shadow(true);
                }
                if let Some(([x, y, width, height], [mw, mh])) =
                    restore(app, layout.bounds, layout.display.as_deref(), true)
                {
                    builder = builder
                        .min_inner_size(mw, mh)
                        .position(x, y)
                        .inner_size(width, height)
                }
                ensure!(w.owner() == Some(owner), "主窗口已关闭");
                let child = builder.build()?;
                // 系统创建窗口也会排队，期间主窗口可能已关闭甚至重新打开。
                if w.owner() != Some(owner) {
                    child.destroy()?;
                    anyhow::bail!("主窗口已关闭");
                }
                if let Err(e) = fit_visible(&child, false) {
                    eprintln!("无法调整助手窗口 {e}");
                }
            }
        }
        _ => anyhow::bail!("无法操作助手窗口"),
    }
    Ok(Value::Null)
}

/// 系统拖动接管前按轴补偿合并的鼠标位移，越界时停在屏幕边缘，跨屏窗口不回跳。单位为物理像素。
#[cfg(any(windows, test))]
fn drag_axis(start: i32, delta: i32, origin: i32, screen: u32, window: u32) -> i32 {
    let end = origin
        .saturating_add_unsigned(screen)
        .saturating_sub_unsigned(window);
    start
        .saturating_add(delta)
        .clamp(origin.min(start), end.max(start))
}

/// Windows 只接受当前窗口的系统动作，不向前端开放任意窗口管理权限。
#[cfg(windows)]
pub(super) fn caption(window: &tauri::WebviewWindow, input: &Value) -> Result<Value> {
    match input["action"].as_str().unwrap_or_default() {
        "drag" => {
            // 系统移动循环以当前鼠标位置为原点。先补上阈值和事件合并造成的差值。
            // 最大化还原、跨屏和靠边贴靠交给系统，不接受屏幕外定位。
            if !window.is_maximized()?
                && !window.is_fullscreen()?
                && let Some(m) = window.current_monitor()?
            {
                let delta = |key: &str| input[key].as_i64().unwrap_or(0).clamp(-256, 256) as i32;
                let area = m.work_area();
                let mut pos = window.outer_position()?;
                let size = window.outer_size()?;
                pos.x = drag_axis(
                    pos.x,
                    delta("dx"),
                    area.position.x,
                    area.size.width,
                    size.width,
                );
                pos.y = drag_axis(
                    pos.y,
                    delta("dy"),
                    area.position.y,
                    area.size.height,
                    size.height,
                );
                window.set_position(pos)?;
            }
            window.start_dragging()?;
        }
        "minimize" => window.minimize()?,
        "toggle" if window.is_maximized()? => window.unmaximize()?,
        "toggle" => window.maximize()?,
        "state" => return Ok(json!(window.is_maximized()?)),
        "close" => {
            #[cfg(debug_assertions)]
            trace_close(window.label(), "caption");
            window.close()?;
        }
        _ => anyhow::bail!("无效窗口操作"),
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod prompt_tests {
    use super::*;
    /// 实际边框随 DPI 改变。检查负坐标副屏、恰好贴边、过小工作区和重复校正。
    #[test]
    fn fit_physical_bounds() {
        assert_eq!(
            fit_axis(-1920, 1920, -1840, 2100, 2076, 1200),
            (-1920, 1896, 1200)
        );
        assert_eq!(fit_axis(0, 960, 200, 820, 800, 800), (140, 800, 800));
        assert_eq!(fit_axis(0, 960, 140, 820, 800, 800), (140, 800, 800));
        assert_eq!(fit_axis(40, 480, 52, 510, 480, 480), (40, 450, 450));
        assert_eq!(fit_axis(0, 1920, 24, 650, 630, 800), (24, 800, 800));
    }
    /// 小屏仅剩 16 像素边距时也能拖动，负坐标副屏与跨屏状态不强行跳回。
    #[test]
    fn drag_at_edges() {
        assert_eq!(drag_axis(16, 27, 0, 1280, 1248), 32);
        assert_eq!(drag_axis(-1264, -30, -1280, 1280, 1248), -1280);
        assert_eq!(drag_axis(-100, 5, 0, 1280, 1024), -95);
    }
    /// 首开、拔屏还原和过小的工作区均不能遮住标题栏。
    #[test]
    fn visible_frames() {
        assert_eq!(
            frame([0., 0., 1920., 1080.], None, false),
            ([270., 100., 1380., 880.], [800., 500.])
        );
        assert_eq!(
            frame([-1280., 24., 1280., 680.], None, false),
            ([-1264., 40., 1248., 648.], [800., 500.])
        );
        assert_eq!(
            frame([-1920., 24., 1920., 1080.], None, true),
            ([-524., 48., 500., 720.], [400., 480.])
        );
        assert_eq!(
            frame([0., 0., 370., 420.], Some([-1800., 20., 600., 720.]), true),
            ([0., 0., 370., 420.], [370., 420.])
        );
    }
    /// 主窗和助手同时等待确认时，撤销主窗必须唤醒两个等待者且禁止迟到的登记。
    #[test]
    fn closing_owner_cancels_both_and_invalidates_queued_opens() {
        let windows = Windows::default();
        let channel = || Channel::new(|_| Ok(()));
        windows.bind("main", channel(), || true).unwrap();
        windows.bind("assistant", channel(), || true).unwrap();
        let owner = windows.owner().unwrap();
        let (reply, mut main) = tokio::sync::oneshot::channel();
        windows.register("main", Pending { id: 7, reply }).unwrap();
        let (reply, mut child) = tokio::sync::oneshot::channel();
        windows
            .register("assistant", Pending { id: 8, reply })
            .unwrap();
        windows.disconnect("main");
        assert!(windows.idle());
        for rx in [&mut main, &mut child] {
            assert_eq!(
                rx.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Closed)
            );
        }
        let (reply, _) = tokio::sync::oneshot::channel();
        assert!(windows.register("main", Pending { id: 9, reply }).is_err());
        assert!(windows.bind("assistant", channel(), || true).is_err());
        assert!(windows.bind("main", channel(), || false).is_err());
        assert!(windows.idle());
        windows.bind("main", channel(), || true).unwrap();
        assert_ne!(windows.owner().unwrap(), owner);
        windows.finish("main", 7, Some(0));
        assert!(!windows.current("main", 7));
    }
    /// 独立助手、过期编号与重复答复都不能代替当前窗口授权。
    #[test]
    fn answer_is_bound_to_the_live_request() {
        let w = Windows::default();
        w.bind("main", Channel::new(|_| Ok(())), || true).unwrap();
        let (id, mut rx) = w.begin("main").unwrap();
        assert!(w.begin("main").is_err());
        w.finish("assistant", id, Some(0));
        w.finish("main", id + 1, Some(0));
        assert!(w.current("main", id));
        w.finish("main", id, None);
        assert_eq!(rx.try_recv().unwrap(), None);
        let (next, mut rx) = w.begin("main").unwrap();
        w.finish("main", id, Some(0));
        assert!(w.current("main", next));
        w.finish("main", next, Some(1));
        assert_eq!(rx.try_recv().unwrap(), Some(1));
    }
}
