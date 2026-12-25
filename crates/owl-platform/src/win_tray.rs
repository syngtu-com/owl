//! 在 GPUI 主线程复用主窗口接收通知区域事件，不创建第二个消息循环。
//! @author Andersen
use super::{TrayCommand, dialog_text};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::{Rc, Weak},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, POINT},
    System::{LibraryLoader::GetModuleHandleW, Threading::OpenMutexW},
    UI::{Shell::*, WindowsAndMessaging::*},
};

/// 托盘回调使用应用私有消息。
const TRAY_EVENT: u32 = WM_APP + 712;
thread_local! {
    /// 每个 UI 线程一个主窗口。菜单重入期间只保留强引用副本。
    static ACTIVE:RefCell<Weak<State>>=const{RefCell::new(Weak::new())};
}

/// 按 GPUI 窗口类和产品标题唤回已有实例，绝不删除或替换数据库锁。
pub fn activate_existing(name: &str) -> bool {
    let title = dialog_text(&format!("{name} · 邮件"));
    for _ in 0..15 {
        // SAFETY: 两个字符串在调用期间均有效。
        let hwnd = unsafe { FindWindowW(windows_sys::w!("Zed::Window"), title.as_ptr()) };
        if !hwnd.is_null() {
            restore(hwnd);
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// 只恢复最小化的窗口，保留最大化状态。
fn restore(hwnd: HWND) {
    // SAFETY: HWND 由系统提供，失效时系统拒绝操作。
    unsafe {
        ShowWindowAsync(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}

/// 菜单事件与窗口句柄只在所属线程使用。
struct State {
    /// 原生窗口句柄，不拥有窗口。
    hwnd: HWND,
    /// 产品名用于区分不同安装。
    name: String,
    /// 转发给 GPUI 主队列。
    dispatch: Box<dyn Fn(TrayCommand)>,
    /// Explorer 重启后重新添加图标。
    restart: u32,
    /// 任务栏按钮重建后重新设置角标。
    taskbar: u32,
    /// 只在系统成功注册图标后允许隐藏。
    active: Cell<bool>,
    /// 完整数值用于提示文字。
    unread: Cell<usize>,
}
/// 拥有子类回调及系统图标的生命周期。
pub struct Tray(Rc<State>);

impl Tray {
    /// 获取当前线程的 Win32 句柄，安装失败时保留原始关闭行为。
    pub fn new(
        w: &gpui_kit::Window,
        name: &str,
        dispatch: Box<dyn Fn(TrayCommand)>,
    ) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(w).ok()?.as_raw()
        else {
            return None;
        };
        let hwnd = handle.hwnd.get() as HWND;
        // SAFETY: 子类回调不接收裸 Rust 指针，窗口销毁时移除。
        unsafe {
            if SetWindowSubclass(hwnd, Some(window_proc), 1, 0) == 0 {
                return None;
            }
            let state = Rc::new(State {
                hwnd,
                name: name.to_owned(),
                dispatch,
                active: Cell::new(false),
                unread: Cell::new(0),
                restart: RegisterWindowMessageW(windows_sys::w!("TaskbarCreated")),
                taskbar: RegisterWindowMessageW(windows_sys::w!("TaskbarButtonCreated")),
            });
            ACTIVE.with(|slot| slot.replace(Rc::downgrade(&state)));
            state.refresh();
            Some(Self(state))
        }
    }
    /// 安装程序发起正常关闭时必须走草稿保存和退出路径。
    pub fn hide(&self) -> bool {
        // SAFETY: 仅查询当前会话安装互斥体。句柄不跨越本函数。
        unsafe {
            let installer = OpenMutexW(0x00100000, 0, windows_sys::w!("Local\\OwlDesktopSetup"));
            if !installer.is_null() {
                CloseHandle(installer);
                return false;
            }
            self.0.active.get() && ShowWindowAsync(self.0.hwnd, SW_HIDE) != 0
        }
    }
    /// 托盘左键和系统通知都可唤回主窗口。
    pub fn show(&self) {
        restore(self.0.hwnd)
    }
    /// 同时更新任务栏与通知区域。
    pub fn set_unread(&self, count: usize) {
        self.0.unread.set(count);
        self.0.refresh()
    }
}

impl State {
    /// 图标标识由窗口与编号共同构成。
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }
    /// 外壳复制图标后立即释放临时角标。Explorer 不可用时恢复隐藏窗口。
    fn refresh(&self) {
        use windows::Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Shell::{ITaskbarList3, TaskbarList},
        };
        let n = self.unread.get();
        let tip = dialog_text(&if n == 0 {
            self.name.clone()
        } else {
            format!("{} · {n} 封未读", self.name)
        });
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        data.uCallbackMessage = TRAY_EVENT;
        for (dst, src) in data.szTip.iter_mut().take(127).zip(&tip) {
            *dst = *src;
        }
        // SAFETY: 资源 1 来自 app.rc，借用共享图标，不销毁。GPUI 已在 UI 线程初始化 COM。
        unsafe {
            let badge = if n == 0 { null_mut() } else { number_icon(n) };
            data.hIcon = if badge.is_null() {
                LoadIconW(GetModuleHandleW(null()), 1usize as *const u16)
            } else {
                badge
            };
            if data.hIcon.is_null() {
                data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
            }
            let visible = (self.active.get() && Shell_NotifyIconW(NIM_MODIFY, &data) != 0)
                || Shell_NotifyIconW(NIM_ADD, &data) != 0;
            self.active.set(visible);
            if !visible && IsWindowVisible(self.hwnd) == 0 {
                restore(self.hwnd)
            }
            if let Ok(list) =
                CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                && list.HrInit().is_ok()
            {
                let _ = list.SetOverlayIcon(
                    windows::Win32::Foundation::HWND(self.hwnd),
                    windows::Win32::UI::WindowsAndMessaging::HICON(badge),
                    windows::core::PCWSTR(tip.as_ptr()),
                );
            }
            if !badge.is_null() {
                DestroyIcon(badge);
            }
        }
    }
    /// 右键菜单只返回命令编号，不在回调里执行网络或写盘。
    fn popup(&self) {
        // SAFETY: 菜单与所有文本都在调用期间有效，用后立即销毁。
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (i, label) in [
                format!("打开 {}", self.name),
                "同步邮件".into(),
                format!("退出 {}", self.name),
            ]
            .iter()
            .enumerate()
            {
                if i == 2 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                AppendMenuW(menu, MF_STRING, i + 1, dialog_text(label).as_ptr());
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            SetForegroundWindow(self.hwnd);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            (self.dispatch)(match choice {
                1 => TrayCommand::Show,
                2 => TrayCommand::Sync,
                3 => TrayCommand::Quit,
                _ => return,
            });
        }
    }
    /// 可重复清理，先撤销子类，再释放图标。
    fn remove(&self) {
        // SAFETY: 使用注册时相同的回调地址及编号。
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(window_proc), 1);
            if self.active.replace(false) {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
            }
        }
    }
}
impl Drop for Tray {
    /// 强引用释放前撤销注册。
    fn drop(&mut self) {
        self.0.remove();
    }
}

/// 不截获原有标题栏、关闭、拖动与系统退出事件。
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    let state = ACTIVE.with(|slot| slot.borrow().upgrade());
    if let Some(state) = state.filter(|s| s.hwnd == hwnd) {
        if msg == TRAY_EVENT {
            match lp as u32 {
                WM_LBUTTONUP => (state.dispatch)(TrayCommand::Show),
                WM_RBUTTONUP => state.popup(),
                _ => (),
            }
            return 0;
        }
        if msg == WM_NCDESTROY {
            state.remove()
        } else if msg != 0 && (msg == state.restart || msg == state.taskbar) {
            if msg == state.restart {
                state.active.set(false);
            }
            state.refresh();
        }
    }
    // SAFETY: 其余消息按原参数交还 GPUI。
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// 生成 32 像素的 BGRA 红底数字。超过两位时用 99+，完整数值保留在提示中。
fn number_icon(count: usize) -> HICON {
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
            let mut color = [54, 55, 223, 255];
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
            let offset = ((31 - y) * 32 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
    // SAFETY: AND 为 32 行单色位，XOR 为 32 行 32 位像素，系统复制后返回独立句柄。
    unsafe {
        CreateIcon(
            null_mut(),
            32,
            32,
            1,
            32,
            [0u8; 128].as_ptr(),
            pixels.as_ptr(),
        )
    }
}
