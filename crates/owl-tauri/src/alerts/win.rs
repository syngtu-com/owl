//! 使用系统模态循环和可访问的标准控件，仅在宿主内绘制语义色与焦点。@author Andersen
use super::Palette;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{
            Accessibility::*,
            Controls::{
                DRAWITEMSTRUCT, EM_GETLINECOUNT, EM_SETMARGINS, ODS_FOCUS, ODS_HOTLIGHT,
                ODS_SELECTED, ShowScrollBar,
            },
            HiDpi::*,
            Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const ACTION: i32 = 101;
const OTHER: i32 = 102;
const BODY: i32 = 103;
const HEADING: i32 = 104;
const LOGO: i32 = 105;
// STATIC 控件样式，避免仅为两个常量额外启用 SystemServices。
const SS_NOPREFIX: u32 = 0x80;
const SS_OWNERDRAW: u32 = 0x0d;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
/// 使用与托盘一致的内置 Owl 标志。Win32 图标解码要求资源按 DWORD 对齐。
fn owl_icon(size: i32) -> HICON {
    const PNG: &[u8] = include_bytes!("../../../../assets/owl.png");
    #[repr(align(4))]
    struct Aligned([u8; PNG.len()]);
    static RESOURCE: Aligned = Aligned(*include_bytes!("../../../../assets/owl.png"));
    // SAFETY: 仅解码随程序编译的固定资源，图标在模态窗口销毁后释放。
    unsafe {
        CreateIconFromResourceEx(
            RESOURCE.0.as_ptr(),
            PNG.len() as u32,
            1,
            0x30000,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
}

/// 取 Windows 当前消息字体，保留高 DPI 与系统文字放大设置。
fn font(dpi: i32, heading: bool) -> HFONT {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: 系统填入完整结构，仅复制字体描述，调用方负责销毁返回的字体。
    unsafe {
        if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
            dpi as u32,
        ) == 0
        {
            return null_mut();
        }
        let mut f = metrics.lfMessageFont;
        let base = f.lfHeight.abs().max((14 * dpi + 48) / 96);
        f.lfHeight = -base;
        if heading {
            f.lfHeight -= (4 * dpi + 48) / 96;
            f.lfWeight = 600;
        }
        CreateFontIndirectW(&f)
    }
}

struct Dialog {
    title: Vec<u16>,
    text: Vec<u16>,
    actions: Vec<(i32, Vec<u16>)>,
    palette: Palette,
    danger: bool,
    bg: HBRUSH,
    font: HFONT,
    heading: HFONT,
    logo: HICON,
    high: bool,
    dpi: i32,
}
impl Drop for Dialog {
    fn drop(&mut self) {
        // SAFETY: 模态窗口和子控件已销毁，没有控件继续使用这些绘图资源。
        unsafe {
            DeleteObject(self.bg);
            DeleteObject(self.font);
            DeleteObject(self.heading);
            if !self.logo.is_null() {
                DestroyIcon(self.logo);
            }
        }
    }
}
impl Dialog {
    fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    /// 首选按钮在末尾，Tab 从取消开始。长文本使用只读、可复制的滚动区。
    unsafe fn setup(&self, h: HWND) -> bool {
        // SAFETY: WM_INITDIALOG 内创建的子控件由系统随父窗口销毁。
        unsafe {
            let owner = GetWindow(h, GW_OWNER);
            let mut r = RECT::default();
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetWindowRect(owner, &mut r) == 0
                || GetMonitorInfoW(
                    MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                ) == 0
            {
                return false;
            }
            let work = monitor.rcWork;
            let px = |n| self.px(n);
            let width = px(if self.actions.len() == 3 { 492 } else { 448 })
                .min(work.right - work.left - px(36));
            let pad = px(24);
            let inner = width - 2 * pad;
            if inner < px(170) {
                return false;
            }
            let icon_size = if inner >= px(272) { px(40) } else { 0 };
            let indent = if icon_size > 0 { icon_size + px(16) } else { 0 };
            let column = inner - indent;
            SetWindowTextW(h, w!("Owl"));
            if !self.logo.is_null() {
                SendMessageW(h, WM_SETICON, ICON_SMALL as usize, self.logo as _);
            }
            if !self.high {
                for (attr, value) in [
                    (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(self.palette.dark)),
                    (DWMWA_CAPTION_COLOR, rgb(self.palette.page)),
                    (DWMWA_TEXT_COLOR, rgb(self.palette.text)),
                    (DWMWA_BORDER_COLOR, rgb(self.palette.outline)),
                ] {
                    DwmSetWindowAttribute(h, attr as u32, (&value as *const u32).cast(), 4);
                }
            }
            let dc = GetDC(h);
            if dc.is_null() {
                return false;
            }
            let old = SelectObject(dc, self.font);
            let measure = |s: &[u16], flags: u32| {
                let mut box_ = RECT {
                    right: column,
                    ..Default::default()
                };
                DrawTextW(
                    dc,
                    s.as_ptr(),
                    -1,
                    &mut box_,
                    DT_CALCRECT | DT_NOPREFIX | flags,
                );
                box_
            };
            let sizes: Vec<_> = self
                .actions
                .iter()
                .map(|(_, label)| (measure(label, DT_SINGLELINE).right + px(32)).max(px(86)))
                .collect();
            let gap = px(8);
            let row = sizes.iter().sum::<i32>() + gap * (sizes.len() as i32 - 1);
            let stack = row > inner;
            let line = measure(&wide("邮件 Owl"), DT_SINGLELINE).bottom;
            let bh = px(34).max(line + px(12));
            let buttons = if stack {
                (bh + gap) * sizes.len() as i32 - gap
            } else {
                bh
            };
            SelectObject(dc, self.heading);
            let title_height = measure(&self.title, DT_WORDBREAK).bottom + px(2);
            SelectObject(dc, old);
            ReleaseDC(h, dc);
            let body_top = px(20) + title_height + px(8);
            let limit = px(292).min(work.bottom - work.top - buttons - body_top - px(108));
            if line <= 0 || limit < line + px(4) {
                return false;
            }
            // 用原生编辑控件的实际换行数计算高度，长网址与混排不能靠单词宽度估算。
            let text = CreateWindowExW(
                0,
                w!("EDIT"),
                self.text.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
                pad + indent,
                body_top,
                column,
                limit,
                h,
                BODY as _,
                null_mut(),
                null(),
            );
            if text.is_null() {
                return false;
            }
            SendMessageW(text, WM_SETFONT, self.font as _, 0);
            SendMessageW(
                text,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as _,
                0,
            );
            ShowScrollBar(text, SB_VERT, 0);
            let lines = SendMessageW(text, EM_GETLINECOUNT, 0, 0) as i32;
            let ideal = lines.max(1).saturating_mul(line).saturating_add(px(6));
            let body = ideal.min(limit);
            if MoveWindow(text, pad + indent, body_top, column, body, 0) == 0 {
                return false;
            }
            if ideal > limit {
                ShowScrollBar(text, SB_VERT, 1);
            }
            let y = (body_top + body).max(px(20) + icon_size) + px(20);
            let mut rect = RECT {
                right: width,
                bottom: y + buttons + px(20),
                ..Default::default()
            };
            if AdjustWindowRectExForDpi(&mut rect, STYLE, 0, 0, self.dpi as u32) == 0 {
                return false;
            }
            let (w, hgt) = (rect.right - rect.left, rect.bottom - rect.top);
            if w > work.right - work.left || hgt > work.bottom - work.top {
                return false;
            }
            let left = ((r.left + r.right - w) / 2).clamp(work.left, work.right - w);
            let top = ((r.top + r.bottom - hgt) / 2).clamp(work.top, work.bottom - hgt);
            if SetWindowPos(
                h,
                null_mut(),
                left,
                top,
                w,
                hgt,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) == 0
            {
                return false;
            }
            if icon_size > 0 {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    w!("Owl"),
                    WS_CHILD | WS_VISIBLE | SS_OWNERDRAW,
                    pad,
                    px(20),
                    icon_size,
                    icon_size,
                    h,
                    LOGO as _,
                    null_mut(),
                    null(),
                );
            }
            let heading = CreateWindowExW(
                0,
                w!("STATIC"),
                self.title.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_NOPREFIX,
                pad + indent,
                px(20),
                column,
                title_height,
                h,
                HEADING as _,
                null_mut(),
                null(),
            );
            if heading.is_null() {
                return false;
            }
            SendMessageW(heading, WM_SETFONT, self.heading as _, 0);
            let mut x = width - pad - row;
            for (i, ((id, label), size)) in self.actions.iter().zip(sizes).enumerate() {
                let (bx, by, bw) = if stack {
                    (pad, y + i as i32 * (bh + gap), inner)
                } else {
                    (x, y, size)
                };
                let b = CreateWindowExW(
                    0,
                    w!("BUTTON"),
                    label.as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                    bx,
                    by,
                    bw,
                    bh,
                    h,
                    *id as _,
                    null_mut(),
                    null(),
                );
                if b.is_null() {
                    return false;
                }
                SendMessageW(b, WM_SETFONT, self.font as _, 0);
                x += size + gap;
            }
            SetFocus(GetDlgItem(h, IDCANCEL));
            true
        }
    }
    unsafe fn draw(&self, item: &DRAWITEMSTRUCT) {
        // SAFETY: 系统为当前绘制消息提供有效 DC，返回前恢复原字体、颜色和画刷。
        unsafe {
            if item.CtlID == LOGO as u32 {
                let icon = if self.logo.is_null() {
                    LoadIconW(
                        null_mut(),
                        if self.danger {
                            IDI_WARNING
                        } else {
                            IDI_INFORMATION
                        },
                    )
                } else {
                    self.logo
                };
                let rect = item.rcItem;
                FillRect(item.hDC, &rect, self.bg);
                DrawIconEx(
                    item.hDC,
                    rect.left,
                    rect.top,
                    icon,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                return;
            }
            let Some((id, label)) = self.actions.iter().find(|(id, _)| *id == item.CtlID as i32)
            else {
                return;
            };
            let dc = item.hDC;
            let state = SaveDC(dc);
            if state == 0 {
                return;
            }
            let mut rect = item.rcItem;
            let down = item.itemState & ODS_SELECTED != 0;
            let hot = item.itemState & ODS_HOTLIGHT != 0;
            let focused = item.itemState & ODS_FOCUS != 0;
            let p = self.palette;
            let (bg, fg) = if self.high {
                if down || *id == ACTION {
                    (
                        GetSysColor(COLOR_HIGHLIGHT),
                        GetSysColor(COLOR_HIGHLIGHTTEXT),
                    )
                } else {
                    (GetSysColor(COLOR_BTNFACE), GetSysColor(COLOR_BTNTEXT))
                }
            } else if *id == ACTION && !self.danger {
                (
                    rgb(if down {
                        p.primary_active
                    } else if hot {
                        p.primary_hover
                    } else {
                        p.accent
                    }),
                    rgb(p.on_accent),
                )
            } else {
                (
                    rgb(if down {
                        p.active
                    } else if hot {
                        p.hover
                    } else {
                        p.field
                    }),
                    rgb(if self.danger && *id == ACTION {
                        p.error
                    } else {
                        p.text
                    }),
                )
            };
            FillRect(dc, &rect, self.bg);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(NULL_PEN));
            let mut face = rect;
            let scale = GetDpiForWindow(item.hwndItem).max(96) as i32;
            let px = |n| (n * scale + 48) / 96;
            let fill = |r: &RECT, color: u32| {
                SetDCBrushColor(dc, color);
                RoundRect(dc, r.left, r.top, r.right, r.bottom, px(16), px(16));
            };
            if focused || *id != ACTION || self.danger {
                let border = if self.high {
                    GetSysColor(COLOR_WINDOWTEXT)
                } else if focused {
                    rgb(p.accent)
                } else {
                    rgb(p.outline)
                };
                fill(&face, border);
                let stroke = if focused { px(2) } else { px(1) };
                InflateRect(&mut face, -stroke, -stroke);
            }
            fill(&face, bg);
            let current = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
            SelectObject(
                dc,
                if current == 0 {
                    self.font
                } else {
                    current as HFONT
                },
            );
            SetTextColor(dc, fg);
            SetBkMode(dc, TRANSPARENT as _);
            DrawTextW(
                dc,
                label.as_ptr(),
                -1,
                &mut rect,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
            );
            if focused && (self.high || *id == ACTION) {
                InflateRect(&mut rect, -px(4), -px(4));
                DrawFocusRect(dc, &rect);
            }
            RestoreDC(dc, state);
        }
    }
}

/// 仅接受当前窗口真实按钮的通知。关闭、Esc 和未知命令均不会产生授权。
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: 仅在同步 DialogBoxIndirectParamW 期间借用 Dialog，销毁时移除指针。
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp);
            if !(&*(lp as *const Dialog)).setup(h) {
                EndDialog(h, 0);
            }
            return 0;
        }
        let Some(d) = (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog).as_ref() else {
            return 0;
        };
        match msg {
            WM_NCDESTROY => {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                0
            }
            WM_CLOSE => {
                EndDialog(h, 0);
                1
            }
            WM_COMMAND => {
                let mut id = (wp & 0xffff) as i32;
                if id == IDCANCEL {
                    EndDialog(h, 0);
                    return 1;
                }
                if id == IDOK && lp == 0 {
                    let focus = GetFocus();
                    if focus == GetDlgItem(h, IDCANCEL) {
                        EndDialog(h, 0);
                        return 1;
                    }
                    id = GetDlgCtrlID(focus);
                    if focus.is_null() || focus != GetDlgItem(h, id) {
                        return 1;
                    }
                } else if lp == 0
                    || wp >> 16 != BN_CLICKED as usize
                    || lp != GetDlgItem(h, id) as isize
                {
                    return 0;
                }
                if matches!(id, ACTION | OTHER) && d.actions.iter().any(|a| a.0 == id) {
                    EndDialog(h, id as isize);
                }
                1
            }
            WM_CTLCOLORDLG => d.bg as isize,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                SetBkColor(
                    dc,
                    if d.high {
                        GetSysColor(COLOR_WINDOW)
                    } else {
                        rgb(d.palette.page)
                    },
                );
                SetTextColor(
                    dc,
                    if d.high {
                        GetSysColor(COLOR_WINDOWTEXT)
                    } else {
                        if lp as HWND == GetDlgItem(h, BODY) {
                            rgb(d.palette.sub)
                        } else {
                            rgb(d.palette.text)
                        }
                    },
                );
                d.bg as isize
            }
            WM_DRAWITEM if lp != 0 => {
                d.draw(&*(lp as *const DRAWITEMSTRUCT));
                1
            }
            _ => 0,
        }
    }
}

/// # Safety
/// owner 必须是当前 UI 线程中的发起窗口，不能来自页面输入。
pub(super) unsafe fn present(
    owner: HWND,
    title: &str,
    text: &str,
    labels: &[&str],
    palette: Palette,
    danger: bool,
) -> Option<usize> {
    if !(2..=3).contains(&labels.len()) {
        return None;
    }
    // SAFETY: 模板用 DWORD 对齐，菜单、类名和初始标题均为空，控件在初始化时创建。
    unsafe {
        if IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 {
            return None;
        }
        let dpi = GetDpiForWindow(owner).max(96) as i32;
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let high = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON != 0;
        let mut actions = vec![(IDCANCEL, wide(labels.last()?))];
        if labels.len() == 3 {
            actions.push((OTHER, wide(labels[1])))
        }
        actions.push((ACTION, wide(labels[0])));
        let dialog = Dialog {
            title: wide(title.strip_prefix("Owl · ").unwrap_or(title)),
            text: wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")),
            actions,
            palette,
            danger,
            dpi,
            high,
            bg: CreateSolidBrush(if high {
                GetSysColor(COLOR_WINDOW)
            } else {
                rgb(palette.page)
            }),
            font: font(dpi, false),
            heading: font(dpi, true),
            logo: owl_icon((40 * dpi + 48) / 96),
        };
        if dialog.font.is_null() || dialog.heading.is_null() || dialog.bg.is_null() {
            return None;
        }
        let template = [STYLE, 0, 0, 0, 0, 0];
        match DialogBoxIndirectParamW(
            null_mut(),
            template.as_ptr().cast(),
            owner,
            Some(proc),
            (&dialog as *const Dialog) as isize,
        ) as i32
        {
            ACTION => Some(0),
            OTHER if labels.len() == 3 => Some(1),
            _ => None,
        }
    }
}
