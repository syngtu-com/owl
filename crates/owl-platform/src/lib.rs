//! 桌面平台的窗口尺寸与启动提示，不持有应用业务数据。
//! @author Andersen

use gpui_kit::{Bounds, Pixels, Size, point, px, size};

/// 每边预留 16 个逻辑像素，在主屏或扩展屏的可见区域内居中。
pub fn window_geometry(visible: Bounds<Pixels>) -> (Bounds<Pixels>, Size<Pixels>) {
    /// 在可用范围内计算单轴尺寸和居中位置。
    fn axis(
        start: Pixels,
        available: Pixels,
        preferred: f32,
        minimum: f32,
    ) -> (Pixels, Pixels, Pixels) {
        let extent = px((f32::from(available) - 32.0).clamp(1.0, preferred));
        (
            start + (available - extent) / 2.0,
            extent,
            extent.min(px(minimum)),
        )
    }
    let (x, width, min_width) = axis(visible.origin.x, visible.size.width, 1380.0, 800.0);
    let (y, height, min_height) = axis(visible.origin.y, visible.size.height, 880.0, 500.0);
    let frame = Bounds::new(point(x, y), size(width, height));
    (frame, size(min_width, min_height))
}

/// Windows 桌面发行包可能没有控制台，同时向用户显示启动信息。
pub fn startup_notice(message: &str, error: bool) {
    eprintln!("{message}");
    #[cfg(windows)]
    show_dialog(message, error);
    #[cfg(not(windows))]
    let _ = error;
}

/// 清理系统对话框不接受的字符。
#[cfg(any(windows, test))]
fn dialog_text(message: &str) -> Vec<u16> {
    message
        .encode_utf16()
        .map(|unit| if unit == 0 { u16::from(b' ') } else { unit })
        .chain([0])
        .collect()
}

/// 在窗口尚未建立时显示系统提示。
#[cfg(windows)]
fn show_dialog(message: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
    };
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    let body = dialog_text(message);
    let caption = dialog_text("Owl");
    // SAFETY: 两个 UTF-16 缓冲区均以零结尾，且存活到同步调用返回。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            caption.as_ptr(),
            MB_OK | icon,
        );
    }
}

/// Observe for the desktop application's lifetime. The callback only invalidates
/// local state. Unlock never initiates a keychain read or grants permission.
#[cfg(target_os = "macos")]
pub fn observe_screen_lock(changed: fn(bool)) {
    use objc2_foundation::{
        NSDistributedNotificationCenter, NSNotification, NSOperationQueue, NSString,
    };
    let center = NSDistributedNotificationCenter::defaultCenter();
    for (name, locked) in [
        ("com.apple.screenIsLocked", true),
        ("com.apple.screenIsUnlocked", false),
    ] {
        let block =
            block2::RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| changed(locked));
        // SAFETY: the block only captures a function pointer and bool, and
        // never dereferences the notification. The center retains the observer.
        let _observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(&NSString::from_str(name)),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &block,
            )
        };
    }
}

/// 验证小屏与非零屏幕原点，不启动 GUI。
#[cfg(test)]
mod tests {
    use super::*;

    /// 保留多语言字符并替换内嵌空字符。
    #[test]
    fn startup_dialog_preserves_unicode_and_replaces_embedded_nul() {
        let text = dialog_text("启动\0🦉");
        assert_eq!(text.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&text[..text.len() - 1]).unwrap(),
            "启动 🦉"
        );
        assert_eq!(dialog_text(""), [0]);
    }

    /// 小屏幕按可用空间限制最小窗口。
    #[test]
    fn window_centers_each_axis_and_caps_the_minimum() {
        for (w, h, x, y, width, height, mw, mh) in [
            (1920., 1080., 270., 100., 1380., 880., 800., 500.),
            (640., 480., 16., 16., 608., 448., 608., 448.),
            (32., 900., 15.5, 16., 1., 868., 1., 500.),
        ] {
            let screen = Bounds::new(point(px(-900.), px(24.)), size(px(w), px(h)));
            let (frame, minimum) = window_geometry(screen);
            assert_eq!(frame.origin, point(px(x - 900.), px(y + 24.)));
            assert_eq!(frame.size, size(px(width), px(height)));
            assert_eq!(minimum, size(px(mw), px(mh)));
        }
    }

    /// 初始窗口和最小尺寸均位于工作区内，保留任务栏之外的屏幕原点。
    #[test]
    fn window_fits_small_and_offset_work_areas() {
        for (width, height) in [(1920., 1040.), (1280., 680.), (960., 500.), (640., 400.)] {
            let work = Bounds::new(point(px(-1280.), px(40.)), size(px(width), px(height)));
            let (bounds, minimum) = window_geometry(work);
            assert!(bounds.origin.x >= work.origin.x && bounds.origin.y >= work.origin.y);
            assert!(bounds.right() <= work.right() && bounds.bottom() <= work.bottom());
            assert!(minimum.width <= bounds.size.width && minimum.height <= bounds.size.height);
        }
    }
}

/// 原生菜单只传递意图，由主窗口排队处理，避免系统回调重入。
#[derive(Clone, Copy)]
pub enum TrayCommand {
    /// 恢复主窗口。
    Show,
    /// 同步已启用的邮箱。
    Sync,
    /// 走常规保存和退出流程。
    Quit,
}

#[cfg(target_os = "macos")]
mod mac_tray;
#[cfg(target_os = "macos")]
pub use mac_tray::Tray;
#[cfg(windows)]
mod win_tray;
#[cfg(windows)]
pub use win_tray::{Instance, Tray, activate_existing};
