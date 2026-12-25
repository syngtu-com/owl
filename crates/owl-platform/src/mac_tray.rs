//! 菜单栏和程序坞只接收总数，不接收邮箱信息。
//! @author Andersen
use super::TrayCommand;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
};
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSSize, NSString};

/// 将现有黑底白色 Owl 标志转成透明模板，保留抗锯齿边缘，由菜单栏决定前景色。
fn owl_mask() -> image::ImageResult<image::RgbaImage> {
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

/// 仅安装菜单栏项时生成一次模板，更新未读数时沿用同一图像。
fn owl_image(name: &str) -> Option<Retained<NSImage>> {
    let mut png = std::io::Cursor::new(Vec::new());
    owl_mask()
        .ok()?
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png.get_ref()))?;
    image.setSize(NSSize::new(20., 20.));
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str(name)));
    Some(image)
}

/// 避免错误地将整块黑底显示为实心方块，或因资源变化使图标完全不可见。
#[test]
fn tray_logo_has_a_transparent_background_and_visible_mark() {
    let mark = owl_mask().unwrap();
    assert_eq!(mark.get_pixel(0, 0)[3], 0);
    let ink = mark.pixels().filter(|p| p[3] > 127).count();
    let area = mark.pixels().len();
    assert!((area / 8..area * 2 / 3).contains(&ink));
    let image = owl_image("Owl").unwrap();
    assert!(image.isTemplate());
    assert_eq!(image.size(), NSSize::new(20., 20.));
}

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

/// 由应用会话持有，主窗口销毁后仍可接收命令。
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
        if let Some(image) = owl_image(name) {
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
