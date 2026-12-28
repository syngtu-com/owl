//! 在 Windows 后台保留旧安装程序识别的无界面退出端点。@author Andersen
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

thread_local! {
    /// 回调和窗口均限定到桌面事件循环线程，不能跨线程销毁窗口。
    static QUIT: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}
/// 该窗口不包含 WebView。仅在正式宿主中创建，存活到退出事件。
pub struct SetupWindow(HWND);

impl SetupWindow {
    /// 兼容旧安装向导。接收正常退出请求，不读取消息参数，不执行外部命令。
    pub fn new(quit: impl Fn() + 'static) -> Option<Self> {
        if QUIT.with_borrow(Option::is_some) {
            return None;
        }
        // SAFETY: STATIC 是系统窗口类，参数均为静态字符串或空指针。窗口和子类由本线程拥有。
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Owl · 托盘"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            if SetWindowSubclass(hwnd, Some(dispatch), 1, 0) == 0 {
                DestroyWindow(hwnd);
                return None;
            }
            QUIT.set(Some(Rc::new(quit)));
            Some(Self(hwnd))
        }
    }
}
/// 请求转交宿主已有的退出和草稿保护逻辑，阻止默认过程直接销毁端点。
unsafe extern "system" fn dispatch(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    if msg == WM_CLOSE {
        if let Some(quit) = QUIT.with_borrow(Clone::clone) {
            quit();
        }
        return 0;
    }
    // SAFETY: 未处理的消息及原始参数交还宿主线程的系统窗口过程。
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
impl Drop for SetupWindow {
    /// 在事件循环退出前移除回调，释放对应用的引用。
    fn drop(&mut self) {
        QUIT.set(None);
        // SAFETY: 非 Send 的句柄只由创建它的线程释放。
        unsafe {
            RemoveWindowSubclass(self.0, Some(dispatch), 1);
            DestroyWindow(self.0);
        }
    }
}
