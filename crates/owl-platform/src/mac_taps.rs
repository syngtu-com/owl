//! 避免 WKWebView 在异步处理触控板按下时先收到松开（WebKit 219670）。
//! @author Andersen

use block2::RcBlock;
use objc2::Message;
use objc2::{
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventSubtype, NSEventType, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSTimer};
use std::{
    cell::RefCell,
    ptr::NonNull,
    time::{Duration, Instant},
};

// 给异步输入上下文留一帧。仅延后快速轻点的原始 up，不合成 click，也不阻塞主线程。
const MIN_INTERVAL: Duration = Duration::from_millis(20);

// 一次符合条件的主键按下，不持有窗口。
struct Press {
    // AppKit 窗口编号。
    window: isize,
    // 实际分发时间，避免事件在队列中积压导致误判。
    start: Instant,
    // 窗口内逻辑点坐标。
    point: (f64, f64),
}

impl Press {
    // 计算同一窗口和位置内，还需要让出主线程的时长。
    fn remaining(&self, window: isize, point: (f64, f64), now: Instant) -> Option<Duration> {
        if self.window != window || self.point != point {
            return None;
        }
        let wait = MIN_INTERVAL.saturating_sub(now.duration_since(self.start));
        (!wait.is_zero()).then_some(wait)
    }
}

// 主线程最多保留一组按放事件。
#[derive(Default)]
struct Taps {
    // 拖动或新按下使上一轮配对失效。
    pressed: Option<Press>,
    // 仅保留原始松开事件和一次性定时器。
    pending: Option<(Retained<NSEvent>, Retained<NSTimer>)>,
}

thread_local! {
    static TAPS: RefCell<Taps> = RefCell::default();
}

// 先取走待发事件再回调 AppKit，防止重入或定时器重复投递。
fn deliver(mtm: MainThreadMarker) {
    let pending = TAPS.with_borrow_mut(|state| state.pending.take());
    if let Some((event, timer)) = pending {
        timer.invalidate();
        if let Some(window) = event.window(mtm)
            && window.isVisible()
            && window.isKeyWindow()
        {
            window.sendEvent(&event);
        }
    }
}

// 排除窗口装饰、系统面板和原生控件。Tauri 重建窗口时不缓存任何视图。
fn in_webview(window: &NSWindow, event: &NSEvent) -> bool {
    let (Some(class), Some(root)) = (AnyClass::get(c"WKWebView"), window.contentView()) else {
        return false;
    };
    let mut hit = root.hitTest(event.locationInWindow());
    while let Some(view) = hit {
        if view.isKindOfClass(class) {
            return true;
        }
        // SAFETY: 在主线程同步遍历当前窗口的视图树。
        hit = unsafe { view.superview() };
    }
    false
}

// 返回 true 表示已经托管松开事件，通知 AppKit 跳过本次直接分发。
fn defer_up(event: &NSEvent, mtm: MainThreadMarker) -> bool {
    let kind = event.r#type();
    // 先交付上一轮松开，避免快速连点时跨轮配对。
    if kind != NSEventType::LeftMouseUp {
        deliver(mtm);
    }
    let previous = TAPS.with_borrow_mut(|s| s.pressed.take());
    if !matches!(kind, NSEventType::LeftMouseDown | NSEventType::LeftMouseUp)
        || event.subtype() != NSEventSubtype::Touch
        || event
            .modifierFlags()
            .contains(NSEventModifierFlags::Control)
    {
        return false;
    }
    let Some(window) = event.window(mtm).filter(|w| w.isKeyWindow()) else {
        return false;
    };
    let location = event.locationInWindow();
    let point = (location.x, location.y);
    let now = Instant::now();
    if kind == NSEventType::LeftMouseDown {
        if in_webview(&window, event) {
            TAPS.with_borrow_mut(|s| {
                s.pressed = Some(Press {
                    window: window.windowNumber(),
                    start: now,
                    point,
                })
            });
        }
        return false;
    }
    let Some(wait) = previous.and_then(|p| p.remaining(window.windowNumber(), point, now)) else {
        return false;
    };
    let block = RcBlock::new(|_: NonNull<NSTimer>| {
        if let Some(mtm) = MainThreadMarker::new() {
            deliver(mtm);
        }
    });
    // SAFETY: 无捕获的单次定时器只在主线程的 run loop 注册。
    let timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(wait.as_secs_f64(), false, &block)
    };
    TAPS.with_borrow_mut(|s| s.pending = Some((event.retain(), timer)));
    true
}

/// 仅在 Owl 自身的事件队列内监听，不注册全局输入钩子。
pub struct TapMonitor(Retained<AnyObject>);

impl TapMonitor {
    // 必须在主线程安装。若系统拒绝，保持 AppKit 默认分发。
    pub fn install() -> Option<Self> {
        MainThreadMarker::new()?;
        let handler = RcBlock::new(|ptr: NonNull<NSEvent>| {
            // SAFETY: AppKit 在回调期间保证传入事件有效。
            if let Some(mtm) = MainThreadMarker::new()
                && defer_up(unsafe { ptr.as_ref() }, mtm)
            {
                std::ptr::null_mut()
            } else {
                ptr.as_ptr()
            }
        });
        let mask = NSEventMask::LeftMouseDown
            | NSEventMask::LeftMouseUp
            | NSEventMask::LeftMouseDragged
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown;
        // SAFETY: 只返回原始指针或 nil，监听器与宿主同寿命。
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }.map(Self)
    }
}

impl Drop for TapMonitor {
    fn drop(&mut self) {
        // SAFETY: 传入 install 注册的唯一令牌，且仅移除一次。
        unsafe { NSEvent::removeMonitor(&self.0) };
        let state = TAPS.take();
        if let Some((_, timer)) = state.pending {
            timer.invalidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 复现实体轻点按放仅隔 1 毫秒的情况，慢速点击无需等待。
    #[test]
    fn only_short_taps_wait_for_the_input_context() {
        let start = Instant::now();
        let press = Press {
            window: 7,
            point: (10., 12.),
            start,
        };
        assert_eq!(
            press.remaining(7, press.point, start + Duration::from_millis(1)),
            Some(Duration::from_millis(19))
        );
        assert_eq!(press.remaining(7, press.point, start + MIN_INTERVAL), None);
        assert_eq!(
            press.remaining(7, press.point, start + Duration::from_millis(120)),
            None
        );
    }

    // 拖出、跨窗口松开均保留原始时序。
    #[test]
    fn never_pair_different_windows_or_locations() {
        let start = Instant::now();
        let press = Press {
            window: 7,
            point: (10., 12.),
            start,
        };
        assert_eq!(press.remaining(8, press.point, start), None);
        assert_eq!(press.remaining(7, (10.5, 12.), start), None);
    }
}
