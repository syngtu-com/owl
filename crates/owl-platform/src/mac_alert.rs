//! 由 AppKit 展示业务确认。样式来自宿主，WebView 不能代替用户点击。@author Andersen
use block2::RcBlock;
use objc2::{
    AnyThread, MainThreadMarker,
    rc::{Retained, Weak},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAppearance,
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSImage,
    NSWindow,
};
use objc2_foundation::{
    NSData, NSNotification, NSNotificationCenter, NSObjectProtocol, NSSize, NSString,
};
use std::{cell::Cell, ptr::NonNull, rc::Rc};

/// 固定使用随应用编译的 Owl 标志。开发包、独立进程和未注册的应用不依赖 Finder 的图标缓存。
fn brand_icon() -> Option<Retained<NSImage>> {
    let bytes = include_bytes!("../../../assets/owl.png");
    let icon = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    // 96 像素资源按 2 倍屏幕密度标注，交给 AppKit 布局，不使用菜单栏的单色模板。
    icon.setSize(NSSize::new(48., 48.));
    icon.setAccessibilityDescription(Some(&NSString::from_str("Owl")));
    Some(icon)
}

/// 一次确认使用的原生外观。系统模式按父窗外观解析。
#[derive(Clone, Copy)]
pub struct Colors {
    /// 与内容面一致的深浅模式。
    pub dark: bool,
    /// 24 位 sRGB 主操作色。
    pub accent: u32,
    /// 24 位 sRGB 内容面底色。
    pub page: u32,
    /// 删除、清空等危险操作使用独立语义。
    pub danger: bool,
}

/// 将不透明语义色转换为 AppKit 的 sRGB 分量。
fn color(rgb: u32) -> objc2::rc::Retained<NSColor> {
    let component = |shift: u32| f64::from((rgb >> shift) & 255) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(component(16), component(8), component(0), 1.)
}

/// AppKit 可能在确认单仍附着时交付按钮结果。等原父窗解除模态再让业务继续，
/// 无需等待应用重新激活。父窗关闭则丢弃授权，所有路径均不改变窗口或响应者。
fn after_sheet(
    parent: &NSWindow,
    choice: Option<usize>,
    finish: impl FnOnce(Option<usize>) + 'static,
) {
    use objc2_app_kit::{NSWindowDidEndSheetNotification, NSWindowWillCloseNotification};
    if parent.attachedSheet().is_none() {
        return finish(choice);
    }
    // 同一主线程上同步检查并订阅，期间不让出事件循环。通知仅匹配发起窗口。
    let center = NSNotificationCenter::defaultCenter();
    let pending = Rc::new(Cell::new(Some(finish)));
    // 两个通知共用一次回执。任一通知到达便先释放两项注册，避免另一项重复结算。
    let observers = Rc::new(Cell::new(Vec::<
        Retained<ProtocolObject<dyn NSObjectProtocol>>,
    >::new()));
    // SAFETY: 只读取 AppKit 的静态通知名。
    let events = unsafe {
        [
            (NSWindowDidEndSheetNotification, choice),
            (NSWindowWillCloseNotification, None),
        ]
    };
    for (name, result) in events {
        let pending = pending.clone();
        let tokens = observers.clone();
        let handler = RcBlock::new(move |_: NonNull<NSNotification>| {
            if let Some(done) = pending.take() {
                let center = NSNotificationCenter::defaultCenter();
                for token in tokens.take() {
                    // SAFETY: 只移除本次确认注册的令牌，回调重入时已清空。
                    unsafe { center.removeObserver((*token).as_ref()) };
                }
                done(result);
            }
        });
        // SAFETY: AppKit 只在主线程发送这两个窗口通知。同步回调并在该线程移除，
        // 不持有父窗，也不把主线程状态交给后台队列。
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(parent),
                None,
                &handler,
            )
        };
        let mut all = observers.take();
        all.push(token);
        observers.set(all);
    }
}

/// 展示原生确认单。前一或两个按钮为明确授权，最后一个按钮及其他返回值一律取消。
///
/// # Safety
/// parent 必须是当前主线程上仍然存活的 AppKit NSWindow。禁止从 IPC 接收此指针。
pub unsafe fn present(
    parent: *mut std::ffi::c_void,
    colors: Colors,
    title: &str,
    message: &str,
    labels: &[&str],
    finish: impl FnOnce(Option<usize>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return finish(None);
    };
    // SAFETY: 调用者在主线程读取并持有窗口，指针不跨出当前调用。
    let Some(parent) = (unsafe { parent.cast::<NSWindow>().as_ref() }) else {
        return finish(None);
    };
    if parent.attachedSheet().is_some() || !(2..=3).contains(&labels.len()) {
        return finish(None);
    }
    let alert = NSAlert::new(mtm);
    if let Some(icon) = brand_icon() {
        // SAFETY: 在主线程传入有效的非空图像，AppKit 持有该图像直到确认单销毁。
        unsafe { alert.setIcon(Some(&icon)) };
    }
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    let cancel = labels.len() - 1;
    for (i, label) in labels.iter().enumerate() {
        let button = alert.addButtonWithTitle(&NSString::from_str(label));
        // 回车不应在外部请求或付费授权上自动放行，Esc 始终撤销。
        button.setKeyEquivalent(&NSString::from_str(if i == cancel { "\u{1b}" } else { "" }));
        if i == 0 {
            if colors.danger {
                button.setHasDestructiveAction(true);
            }
            button.setBezelColor(Some(&color(colors.accent)));
        } else if i == cancel {
            alert.window().setInitialFirstResponder(Some(&button));
        }
    }
    {
        let p = colors;
        // SAFETY: 只读取 AppKit 提供的不可变外观常量。
        let name = unsafe {
            if p.dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let window = alert.window();
        window.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        window.setBackgroundColor(Some(&color(p.page)));
    }
    // 让系统按文案和辅助功能计算按钮宽度，再移除默认动作，防止回车误授权。
    alert.layout();
    alert.window().setDefaultButtonCell(None);
    let callback = Cell::new(Some(finish));
    let owner = Weak::new(parent);
    let handler = RcBlock::new(move |response: isize| {
        if let Some(done) = callback.take() {
            let Some(window) = owner.load() else {
                return done(None);
            };
            let choice = if response == NSAlertFirstButtonReturn {
                Some(0)
            } else if cancel == 2 && response == NSAlertSecondButtonReturn {
                Some(1)
            } else {
                None
            };
            after_sheet(&window, choice, done);
        }
    });
    alert.beginSheetModalForWindow_completionHandler(parent, Some(&handler));
}

/// 无应用包的测试宿主也应获得全彩、带辅助说明的高清图标。
#[test]
fn sheet_uses_embedded_owl_artwork() {
    let icon = brand_icon().expect("无法解码 Owl 标志");
    assert!(!icon.isTemplate());
    assert_eq!(icon.size(), NSSize::new(48., 48.));
    assert_eq!(icon.accessibilityDescription().unwrap().to_string(), "Owl");
}
