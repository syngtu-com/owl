//! 菜单栏和程序坞只接收总数，不接收邮箱信息。
//! @author Andersen
use super::TrayCommand;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSString};

define_class!(
    // SAFETY: 只有主线程创建菜单和接收点击，目标由 Tray 强引用。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn(TrayCommand)>]
    struct OwlMenuTarget;
    impl OwlMenuTarget {
        /// 只处理下方注册的三个菜单项。
        #[unsafe(method(owlChoose:))]
        fn choose(&self, item:&NSMenuItem) {
            (self.ivars())(match item.tag() {
                1 => TrayCommand::Sync,
                2 => TrayCommand::Quit,
                _ => TrayCommand::Show,
            });
        }
    }
);

/// 主窗口独占的状态项。
pub struct Tray {
    /// 退出时从系统状态栏移除。
    item: Retained<NSStatusItem>,
    /// 菜单项的 target 是弱引用。
    target: Retained<OwlMenuTarget>,
}

impl Tray {
    /// 主线程安装，系统未提供按钮时禁用隐藏窗口。
    pub fn new(
        _: &gpui_kit::Window,
        name: &str,
        dispatch: Box<dyn Fn(TrayCommand)>,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(-1.);
        let Some(button) = item.button(mtm) else {
            bar.removeStatusItem(&item);
            return None;
        };
        let target = OwlMenuTarget::alloc(mtm).set_ivars(dispatch);
        // SAFETY: 初始化已写入回调的 NSObject 子类。
        let target: Retained<OwlMenuTarget> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        for (index, title) in [
            format!("打开 {name}"),
            "同步邮件".into(),
            format!("退出 {name}"),
        ]
        .iter()
        .enumerate()
        {
            if index == 2 {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            // SAFETY: 选择器与目标方法的单个 NSMenuItem 参数一致。
            let action = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(title),
                    Some(sel!(owlChoose:)),
                    &NSString::from_str(""),
                )
            };
            action.setTag(index as isize);
            unsafe {
                action.setTarget(Some(&target));
            }
            menu.addItem(&action);
        }
        item.setMenu(Some(&menu));
        if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("envelope.fill"),
            Some(&NSString::from_str(name)),
        ) {
            button.setImage(Some(&image));
            button.setImagePosition(NSCellImagePosition::ImageLeft);
        } else {
            button.setTitle(&NSString::from_str(name));
        }
        Some(Self { item, target })
    }
    /// 保持后台同步，Dock 和菜单栏均可唤回。
    pub fn hide(&self) -> bool {
        NSApplication::sharedApplication(self.target.mtm()).hide(None);
        true
    }
    /// 恢复所有隐藏的应用窗口。
    pub fn show(&self) {
        NSApplication::sharedApplication(self.target.mtm()).unhide(None);
    }
    /// 零条清除数字。系统按用户的角标授权决定 Dock 显示。
    pub fn set_unread(&self, count: usize) {
        let mtm = self.target.mtm();
        let badge = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(mtm)
            .dockTile()
            .setBadgeLabel(badge.as_deref());
        if let Some(button) = self.item.button(mtm) {
            if button.image().is_some() {
                button.setTitle(&NSString::from_str(&match count {
                    0 => String::new(),
                    1000.. => " 999+".into(),
                    n => format!(" {n}"),
                }));
            }
            button.setToolTip(Some(&NSString::from_str(&format!("Owl · {count} 封未读"))));
        }
    }
}
impl Drop for Tray {
    /// 销毁菜单前断开弱引用并清除数字。
    fn drop(&mut self) {
        self.set_unread(0);
        self.item.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
