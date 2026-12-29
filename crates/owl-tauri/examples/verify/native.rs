//! 仅供离线验收程序操作本进程的原生确认框，不编入产品。@author Andersen
use super::*;
use serde_json::{Value, json};
/// 每个业务命令只派发一次。原生按钮使用宿主的真实回调，观察结果时不重放命令。
pub(super) fn request(
    a: &AppHandle,
    id: &str,
    op: &str,
    input: &Value,
    buttons: Option<(&'static str, &'static str)>,
    error: &str,
) -> Result<()> {
    let window = a.get_webview_window("main").context("验收主窗口已关闭")?;
    let token = json!(uuid::Uuid::new_v4());
    window.eval(format!(
        r#"
        window.__TAURI_INTERNALS__.invoke('command',{}).then(
            ()=>window.qaResult={{token:{token},error:""}},
            e=>window.qaResult={{token:{token},error:e?.code}}
        );"#,
        json!({"op":op,"input":input})
    ))?;
    if let Some((button, primary)) = buttons {
        expect(a, id, button, primary)?;
    }
    super::check(
        a,
        &format!("{id}-response"),
        &format!(
            "return window.qaResult?.token==={token} && window.qaResult.error==={}",
            json!(error)
        ),
    )
}

/// 只操作与当前测试步骤相符的按钮，绝不点选任意系统提示。
pub(super) fn check(app: &AppHandle, stage: &str, expected: &'static str) -> Result<()> {
    expect(app, stage, expected, "")
}

/// 独立于生产词表的预期按钮名。英文用相同操作、参数与落库断言。
fn caption(label: &'static str) -> &'static str {
    if !std::env::args().any(|v| v == "--english") {
        return label;
    }
    match label {
        "下载并安装" => "Download and install",
        "仅本次允许" => "Allow once",
        "仅本次加载" => "Load once",
        "保存并应用" => "Save and apply",
        "保存设置" => "Save settings",
        "全部清空" => "Delete all chats",
        "删除分析结果" => "Delete analysis",
        "删除对话" => "Delete chat",
        "删除待办" => "Delete task",
        "加入黑名单" => "Block sender",
        "取消" => "Cancel",
        "启用联动" => "Enable actions",
        "已核对，结束写回" => "End after review",
        "开始处理" => "Start processing",
        "打开链接" => "Open link",
        "拒绝" => "Deny",
        "放弃更改" => "Discard changes",
        "整理空间" => "Compact database",
        "暂停规则" => "Pause rule",
        "更新授权" => "Update access",
        "查询配置" => "Look up settings",
        "标记已知晓" => "Acknowledge alerts",
        "模拟发送" => "Simulate send",
        "永久清空" => "Delete all local mail",
        "永久清除" => "Clear permanently",
        "添加待办" => "Add task",
        "清理缓存" => "Clear cache",
        "清除凭据" => "Clear credentials",
        "清除图片" => "Clear images",
        "确认保存" => "Save changes",
        "确认处理" => "Process mail",
        "确认清理" => "Clear records",
        "移除密钥" => "Remove key",
        "移除模板" => "Remove template",
        "移除签名" => "Remove signature",
        "移除邮箱" => "Remove account",
        "立即维护" => "Run maintenance",
        "解除限制" => "Lift restriction",
        "迁移与清理" => "Migrate and clean up",
        "迁移凭据" => "Migrate credential",
        "迁移数据" => "Move data",
        "重新拦截" => "Block again",
        "阻止访问" => "Block access",
        _ => label,
    }
}

/// 同时核对动作名称，避免误把别的确认框的「取消」计入覆盖。
pub(super) fn expect(
    app: &AppHandle,
    stage: &str,
    expected: &'static str,
    primary: &'static str,
) -> Result<()> {
    let (expected, primary) = (caption(expected), caption(primary));
    for _ in 0..100 {
        if respond(app, expected, primary, stage == "prompt-close")? {
            wait_for_parent(app, stage)?;
            println!("PASS {stage} native");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(95));
    }
    anyhow::bail!("未找到验收窗口的原生确认 {stage}")
}

/// 只观察父窗和网页，不激活应用、不重放按键。失败时只记录窗口状态与响应者类型。
fn wait_for_parent(app: &AppHandle, stage: &str) -> Result<()> {
    let parent = app.get_webview_window("main").context("验收主窗口已关闭")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        #[cfg(target_os = "macos")]
        let (ready, state) = {
            use objc2::{MainThreadMarker, runtime::AnyClass};
            use objc2_app_kit::{NSApplication, NSWindow};
            use objc2_foundation::NSObjectProtocol;
            let (tx, rx) = mpsc::channel();
            let w = parent.clone();
            app.run_on_main_thread(move || {
                let (Ok(ptr), Some(mtm)) = (w.ns_window(), MainThreadMarker::new()) else {
                    return;
                };
                // SAFETY: 在主线程同步读取本进程 WebView 的窗口，不跨线程传递指针。
                let window = unsafe { &*ptr.cast::<NSWindow>() };
                let active = NSApplication::sharedApplication(mtm).isActive();
                let sheet = window.attachedSheet().is_some();
                let key = window.isKeyWindow();
                let responder = window.firstResponder();
                let web = responder.as_ref().is_some_and(|r| {
                    AnyClass::get(c"WKWebView").is_some_and(|class| r.isKindOfClass(class))
                });
                let class = responder.as_ref().map(|r| r.class().name());
                let _ = tx.send((
                    active && !sheet && key && web,
                    format!("active={active} sheet={sheet} key={key} responder={class:?}"),
                ));
            })?;
            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .with_context(|| format!("{stage} 读取原生父窗状态超时"))?
        };
        #[cfg(windows)]
        let (ready, state) = (parent.is_enabled()?, "父窗口仍被禁用");
        if ready {
            #[cfg(target_os = "macos")]
            {
                println!("METRIC {stage} {state}");
                super::check_until(
                    app,
                    &format!("{stage}-focus-restored"),
                    "return document.hasFocus()",
                    Some(deadline),
                )?;
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
        // 不以剩余 0 毫秒重新投递任务，保留最后一次窗口诊断。
        ensure!(
            Instant::now() < deadline,
            "{stage} 原生确认退出后父窗未恢复 {state}"
        );
    }
}

#[cfg(target_os = "macos")]
fn respond(
    app: &AppHandle,
    expected: &'static str,
    primary: &'static str,
    close: bool,
) -> Result<bool> {
    use objc2_app_kit::{NSButton, NSTextField, NSView, NSWindow};
    fn scan(
        view: &NSView,
        buttons: &mut Vec<objc2::rc::Retained<NSButton>>,
        fields: &mut Vec<String>,
    ) {
        if let Some(b) = view.downcast_ref::<NSButton>() {
            use objc2::Message;
            buttons.push(b.retain());
        }
        if let Some(field) = view.downcast_ref::<NSTextField>() {
            fields.push(field.stringValue().to_string());
        }
        for child in view.subviews().iter() {
            scan(&child, buttons, fields)
        }
    }
    let (tx, rx) = mpsc::channel();
    let w = app.get_webview_window("main").context("验收主窗口已关闭")?;
    app.run_on_main_thread(move || {
        let Ok(ptr) = w.ns_window() else { return };
        // SAFETY: 仅在主线程访问本次验收进程自己的 AppKit 视图。
        let parent = unsafe { &*ptr.cast::<NSWindow>() };
        let mut ok = false;
        if let Some(sheet) = parent.attachedSheet()
            && sheet.isVisible()
            && let Some(content) = sheet.contentView()
        {
            let mut buttons = vec![];
            let mut fields = vec![];
            scan(&content, &mut buttons, &mut fields);
            // 外部请求或破坏性操作不得成为按回车自动执行的默认动作。
            if buttons.iter().any(|b| {
                !matches!(
                    b.title().to_string().as_str(),
                    "取消" | "Cancel" | "拒绝" | "Deny"
                ) && matches!(b.keyEquivalent().to_string().as_str(), "\r" | "\n")
            }) {
                let _ = tx.send(false);
                return;
            }
            if buttons.iter().any(|b| {
                matches!(
                    b.title().to_string().as_str(),
                    "取消" | "Cancel" | "拒绝" | "Deny"
                ) && b.keyEquivalent().to_string() == "\u{1b}"
            }) && (primary.is_empty()
                || buttons
                    .iter()
                    .any(|b| b.title().to_string() == primary && b.isEnabled()))
                && (expected != "Process mail" || fields.iter().any(|s| s.contains("Messages: 1.")))
                && (expected != "确认处理" || fields.iter().any(|s| s.contains("1 封")))
                && let Some(b) = buttons
                    .iter()
                    .find(|b| b.title().to_string() == expected && b.isEnabled())
            {
                if close {
                    parent.endSheet_returnCode(&sheet, 0)
                } else {
                    // SAFETY: 仅触发离线模拟业务对应的原生控件，无外部凭据或网络。
                    unsafe { b.performClick(None) };
                }
                ok = true;
            }
        }
        let _ = tx.send(ok);
    })?;
    Ok(rx.recv_timeout(Duration::from_secs(3))?)
}

#[cfg(windows)]
fn respond(
    _: &AppHandle,
    expected: &'static str,
    primary: &'static str,
    close: bool,
) -> Result<bool> {
    use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows 同步回调。只查当前模拟程序的模态对话框。
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != std::process::id() || IsWindowVisible(h) == 0 {
                return 1;
            }
            let state = &mut *(data as *mut (&str, bool, bool, &str));
            let mut buf = [0u16; 64];
            let n = GetClassNameW(h, buf.as_mut_ptr(), 64);
            if String::from_utf16_lossy(&buf[..n as usize]) != "#32770"
                || GetDlgItem(h, 103).is_null()
                || GetDlgItem(h, 104).is_null()
                || GetDlgItem(h, 105).is_null()
                // 验证宿主实际装载了品牌图标，禁止退回系统文件夹。
                || SendMessageW(h, WM_GETICON, ICON_SMALL as usize, 0) == 0
            {
                return 1;
            }
            if !state.3.is_empty() {
                let n = GetDlgItemTextW(h, 101, buf.as_mut_ptr(), 64);
                if String::from_utf16_lossy(&buf[..n as usize]) != state.3 {
                    return 1;
                }
            }
            let id = match state.0 {
                "拒绝" | "取消" | "Cancel" | "Deny" => IDCANCEL,
                "本会话允许 15 分钟" | "Allow for 15 min" => 102,
                _ => 101,
            };
            let b = GetDlgItem(h, id);
            if b.is_null() {
                return 1;
            }
            let n = GetWindowTextW(b, buf.as_mut_ptr(), 64);
            if String::from_utf16_lossy(&buf[..n as usize]) != state.0 {
                return 1;
            }
            if state.0 == "确认处理" {
                let mut body = [0u16; 512];
                let n = GetDlgItemTextW(h, 103, body.as_mut_ptr(), 512);
                if !String::from_utf16_lossy(&body[..n as usize]).contains("1 封") {
                    return 1;
                }
            }
            state.1 = if state.2 {
                PostMessageW(h, WM_CLOSE, 0, 0) != 0
            } else {
                PostMessageW(b, BM_CLICK, 0, 0) != 0
            };
            0
        }
    }
    let mut state = (expected, false, close, primary);
    // SAFETY: 参数只在同步枚举期间使用。
    unsafe {
        EnumWindows(
            Some(visit),
            (&mut state as *mut (&str, bool, bool, &str)) as isize,
        );
    }
    Ok(state.1)
}

/// 使用无副作用的放弃设置请求，核对各主题下均可从原生面板取消。
pub(super) fn theme(a: &AppHandle, skin: &str) -> Result<()> {
    super::check(
        a,
        "open-theme-confirm",
        r#"window.qaCancel=false;window.__TAURI_INTERNALS__.invoke('command',{op:'discardRules',input:{}}).catch(e=>window.qaCancel=e?.code==='action.cancelled');return true"#,
    )?;
    check(a, &format!("native-theme-{skin}"), "取消")?;
    super::check(
        a,
        "theme-confirm-cancelled",
        "return window.qaCancel===true",
    )
}
