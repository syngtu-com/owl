//! 桌面平台的窗口尺寸与启动提示，不持有应用业务数据。
//!
//! 原始代码版权归 Andersen，按 Apache-2.0 许可使用。Owl 修改部分版权归四川方寸星图科技有限公司。

use gpui_kit::{Bounds, Pixels, Size, point, px, size};

/// 在排除任务栏或 Dock 的工作区居中放置窗口，尺寸和最小限制均不超过工作区。
pub fn window_geometry(visible: Bounds<Pixels>) -> (Bounds<Pixels>, Size<Pixels>) {
    let width = (f32::from(visible.size.width) - 32.).clamp(1., 1380.);
    let height = (f32::from(visible.size.height) - 32.).clamp(1., 880.);
    let initial = size(px(width), px(height));
    let origin = visible.origin
        + point(
            (visible.size.width - initial.width) / 2.,
            (visible.size.height - initial.height) / 2.,
        );
    (
        Bounds::new(origin, initial),
        size(px(width.min(800.)), px(height.min(500.))),
    )
}

/// 显示启动阶段提示；Windows 正式版没有控制台，额外使用原生消息框。
pub fn startup_notice(message: &str, error: bool) {
    eprintln!("{message}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
        };
        let title: Vec<u16> = "Owl\0".encode_utf16().collect();
        let message: Vec<u16> = message
            .replace('\0', " ")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        // 消息框同步返回；两个以零结尾的 UTF-16 缓冲区在调用期间有效，启动时没有父窗口。
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK
                    | if error {
                        MB_ICONERROR
                    } else {
                        MB_ICONINFORMATION
                    },
            );
        }
    }
    #[cfg(not(windows))]
    let _ = error;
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
