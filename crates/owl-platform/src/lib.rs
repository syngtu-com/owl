//! 桌面平台的窗口尺寸与启动提示，不持有应用业务数据。
//! @author Andersen

mod conditions;
pub use conditions::{Conditions, conditions};
#[cfg(target_os = "macos")]
mod mac_taps;
#[cfg(target_os = "macos")]
pub use mac_taps::TapMonitor;

#[cfg(feature = "legacy")]
use gpui_kit::{Bounds, Pixels, Size, point, px, size};

/// 新旧宿主共享主窗口初始边界及最小尺寸。单位为逻辑像素，预留每边 16 像素。
pub fn initial_frame([x, y, w, h]: [f64; 4]) -> ([f64; 4], [f64; 2]) {
    let width = (w - 32.).clamp(1., 1380.);
    let height = (h - 32.).clamp(1., 880.);
    (
        [x + (w - width) / 2., y + (h - height) / 2., width, height],
        [width.min(800.), height.min(500.)],
    )
}

/// 将共享的逻辑像素边界转换为原生组件坐标。
#[cfg(feature = "legacy")]
pub fn window_geometry(visible: Bounds<Pixels>) -> (Bounds<Pixels>, Size<Pixels>) {
    let (frame, min) = initial_frame(
        [
            visible.origin.x,
            visible.origin.y,
            visible.size.width,
            visible.size.height,
        ]
        .map(|n| f64::from(f32::from(n))),
    );
    let [x, y, width, height] = frame.map(|n| px(n as f32));
    let [mw, mh] = min.map(|n| px(n as f32));
    (Bounds::new(point(x, y), size(width, height)), size(mw, mh))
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
#[cfg(any(windows, all(test, feature = "legacy")))]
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
#[cfg(feature = "legacy")]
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
pub mod mac_alert;

#[cfg(target_os = "macos")]
#[cfg(feature = "legacy")]
mod mac_tray;
#[cfg(target_os = "macos")]
#[cfg(feature = "legacy")]
pub use mac_tray::Tray;
#[cfg(windows)]
mod win_instance;
#[cfg(windows)]
pub use win_instance::{Instance, Wake};
#[cfg(windows)]
mod setup_window;
#[cfg(windows)]
pub use setup_window::SetupWindow;
#[cfg(windows)]
#[cfg(feature = "legacy")]
mod win_tray;
#[cfg(windows)]
#[cfg(feature = "legacy")]
pub use win_tray::{Tray, activate_existing};

/// 将现有黑底白色 Owl 标志转成透明模板，保留抗锯齿边缘，由菜单栏决定前景色。
#[cfg(target_os = "macos")]
pub fn owl_mask() -> image::ImageResult<image::RgbaImage> {
    let mut mark = image::load_from_memory_with_format(
        include_bytes!("../../../assets/owl.png"),
        image::ImageFormat::Png,
    )?
    .into_rgba8();
    for pixel in mark.pixels_mut() {
        let [white, _, _, alpha] = pixel.0;
        *pixel = image::Rgba([
            0,
            0,
            0,
            ((u16::from(white) * u16::from(alpha) + 127) / 255) as u8,
        ]);
    }
    Ok(mark)
}

/// 主界面销毁后仍在主线程更新 Dock 数字，不依赖 WebView 生命周期。
#[cfg(target_os = "macos")]
pub fn dock_unread(count: usize) {
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{MainThreadMarker, NSString};
    if let Some(mtm) = MainThreadMarker::new() {
        let badge = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(mtm)
            .dockTile()
            .setBadgeLabel(badge.as_deref());
    }
}

/// 生成共享的 32×32 RGBA 任务栏角标。零表示移除，超过两位时显示 99+。
#[cfg(any(windows, test))]
pub fn unread_badge(count: usize) -> [u8; 4096] {
    if count == 0 {
        return [0; 4096];
    }
    /// 五行三列位图，最后一项是加号。
    const DIGITS: [u16; 11] = [
        0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717,
        0o02720,
    ];
    let mut pixels = [0u8; 4096];
    let text = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let scale = if text.len() == 3 { 2 } else { 3 };
    let left = (32 - (4 * text.len() - 1) * scale) / 2;
    let top = (32 - 5 * scale) / 2;
    for y in 0..32usize {
        for x in 0..32usize {
            if x.abs_diff(16).pow(2) + y.abs_diff(16).pow(2) > 240 {
                continue;
            }
            let mut color = [223, 55, 54, 255];
            if x >= left && y >= top {
                let col = (x - left) / scale;
                let row = (y - top) / scale;
                if row < 5
                    && col % 4 < 3
                    && let Some(c) = text.as_bytes().get(col / 4)
                {
                    let digit = if *c == b'+' {
                        10
                    } else {
                        usize::from(*c - b'0')
                    };
                    if DIGITS[digit] & (1 << (14 - row * 3 - col % 4)) != 0 {
                        color = [255; 4];
                    }
                }
            }
            let offset = (y * 32 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
    pixels
}

/// 角标保留透明边缘、红色背景和白色数字。
#[test]
fn badge_bounds() {
    assert_eq!(unread_badge(0), [0; 4096]);
    let image = unread_badge(1);
    assert!(image.as_chunks::<4>().0.contains(&[223, 55, 54, 255]));
    assert!(image.as_chunks::<4>().0.contains(&[255; 4]));
    assert_eq!(&image[..4], &[0; 4]);
    assert_ne!(image, unread_badge(99));
    assert_eq!(unread_badge(100), unread_badge(usize::MAX));
}
