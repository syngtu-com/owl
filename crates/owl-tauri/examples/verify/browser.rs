//! Windows 验收独立测量浏览器进程创建时间，不访问用户目录。@author Andersen
use anyhow::{Context, Result, ensure};
use std::{
    cell::Cell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::mpsc,
    time::{Duration, SystemTime},
};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::{FILETIME, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    },
};

thread_local! {
    /// 验收线程仅保留上轮进程的查询与等待句柄，不持有 WebView 或控制器。
    static PREVIOUS: Cell<Option<OwnedHandle>> = const { Cell::new(None) };
}

/// 将句柄交给主线程，以实际调用 show 前的状态为准。
pub(super) fn take_previous() -> Option<OwnedHandle> {
    PREVIOUS.take()
}

/// Windows 系统时钟与进程创建时间使用同一时间基准，原有超时仍使用单调时钟。
pub(super) struct Timing {
    /// 恢复前零等待检查的结果。无查询权限时标为未知。
    exited: &'static str,
    /// 调用 show 前的系统时间。
    start: SystemTime,
    /// show 返回时的系统时间。
    end: SystemTime,
}

/// 主线程只查询句柄状态并取时，不等待上轮进程退出。
pub(super) fn measure(
    previous: Option<OwnedHandle>,
    show: impl FnOnce() -> Result<()>,
) -> (Result<()>, Timing) {
    let exited = match previous.as_ref() {
        // SAFETY: 查询期间句柄由 previous 持有，零超时不会挂起线程。
        Some(handle) => match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => "true",
            WAIT_TIMEOUT => "false",
            _ => "unknown",
        },
        None => "unknown",
    };
    let start = SystemTime::now();
    let result = show();
    let end = SystemTime::now();
    (result, Timing { exited, start, end })
}

/// 只在首屏就绪后向 WebView2 查询浏览器编号，其余系统调用均在验收线程完成。
fn process(app: &AppHandle) -> Result<(u32, OwnedHandle)> {
    let (tx, rx) = mpsc::channel();
    let window = app.get_webview_window("main").context("主窗口未登记")?;
    window.with_webview(move |view| {
        let mut pid = 0;
        // SAFETY: 在创建控制器的线程调用 COM，输出指针在同步方法返回前有效。
        let result = unsafe {
            view.controller()
                .CoreWebView2()
                .and_then(|core| core.BrowserProcessId(&mut pid))
        };
        let _ = tx.send(result.map(|_| pid));
    })?;
    let pid = rx.recv_timeout(Duration::from_secs(1))??;
    ensure!(pid != 0, "浏览器进程编号无效");
    // SAFETY: 只申请查询和等待权限，禁止继承，非空句柄仅交给 OwnedHandle 关闭一次。
    let handle = unsafe {
        let raw = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        OwnedHandle::from_raw_handle(raw)
    };
    Ok((pid, handle))
}

/// 将 Windows 自 1601 年起的 100 纳秒时间戳转换为系统时间，异常值不参与分段。
fn created(handle: &OwnedHandle) -> Option<SystemTime> {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: 查询期间句柄有效，四个输出各自占用一个 FILETIME。
    if unsafe { GetProcessTimes(handle.as_raw_handle(), creation, exit, kernel, user) } == 0 {
        return None;
    }
    let ticks = (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);
    let micros = (ticks / 10).checked_sub(11_644_473_600_000_000)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_micros(micros))
}

/// 输出从恢复到进程创建、从创建到原生窗口完成的毫秒数。诊断失败不改变验收结果。
pub(super) fn observe(app: &AppHandle, label: &str, timing: Option<Timing>) {
    let (pid, handle) = match process(app) {
        Ok(process) => process,
        Err(error) => {
            eprintln!("METRIC browser={label} unavailable={error}");
            return;
        }
    };
    if let Some(timing) = timing {
        let exited = timing.exited;
        let details = match created(&handle) {
            Some(t) if t < timing.start => "process_predates_show=true".to_owned(),
            Some(t) if t <= timing.end => {
                let before = t
                    .duration_since(timing.start)
                    .unwrap_or_default()
                    .as_millis();
                let after = timing.end.duration_since(t).unwrap_or_default().as_millis();
                format!("before_process_ms={before} after_process_ms={after}")
            }
            _ => "process_time=unknown".to_owned(),
        };
        println!("METRIC browser={label} pid={pid} previous_exited={exited} {details}");
    }
    PREVIOUS.set(Some(handle));
}
