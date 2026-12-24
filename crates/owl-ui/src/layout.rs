//! 主窗口和助手窗口统一使用屏幕逻辑坐标，避免在断开显示器后恢复到屏幕外。
//! @author Andersen
use gpui_kit::{App, Bounds, Pixels, PlatformDisplay, Size, Window, point, px, size};
use std::rc::Rc;

/// 定位可用于恢复窗口的显示器。
pub fn display(cx: &App, saved: Option<&str>) -> Option<Rc<dyn PlatformDisplay>> {
    let id = saved?;
    cx.displays()
        .into_iter()
        .find(|d| d.uuid().is_ok_and(|uuid| uuid.to_string() == id))
}

/// 捕获主窗口位置、大小和最大化状态。
pub(crate) fn snapshot(w: &Window, cx: &App) -> (Option<String>, [f32; 4]) {
    let b = w.window_bounds().get_bounds();
    let display = w
        .display(cx)
        .and_then(|d| d.uuid().ok())
        .map(|id| id.to_string());
    (
        display,
        [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from),
    )
}

/// 将历史边界限制在当前屏幕范围。
pub fn restore(
    screen: Bounds<Pixels>,
    initial: Bounds<Pixels>,
    min: Size<Pixels>,
    saved: Option<[f32; 4]>,
) -> Bounds<Pixels> {
    let Some([x, y, w, h]) =
        saved.filter(|rect| rect.iter().all(|n| n.is_finite()) && rect[2] > 0. && rect[3] > 0.)
    else {
        return initial;
    };
    let [left, top, width, height] = [
        screen.origin.x,
        screen.origin.y,
        screen.size.width,
        screen.size.height,
    ]
    .map(f32::from);
    let w = w.clamp(f32::from(min.width).min(width), width);
    let h = h.clamp(f32::from(min.height).min(height), height);
    let origin = point(
        px(left + (x - left).clamp(0., width - w)),
        px(top + (y - top).clamp(0., height - h)),
    );
    Bounds::new(origin, size(px(w), px(h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证优先恢复旧位置，失效时适配当前屏幕。
    #[test]
    fn main_window_uses_saved_position_or_fits_current_screen() {
        let screen = Bounds::new(point(px(-1920.), px(25.)), size(px(1920.), px(1000.)));
        let initial = Bounds::new(point(px(-1650.), px(85.)), size(px(1380.), px(880.)));
        let min = size(px(800.), px(500.));
        let fit = |r| restore(screen, initial, min, r);
        assert_eq!(fit(None), initial);
        assert_eq!(fit(Some([0., 0., 0., 900.])), initial);
        assert_eq!(
            fit(Some([-1850., 50., 1700., 920.])),
            Bounds::new(point(px(-1850.), px(50.)), size(px(1700.), px(920.)))
        );
        assert_eq!(fit(Some([2000., 300., 2500., 1400.])), screen);
        assert_eq!(
            fit(Some([0., -200., 400., 300.])),
            Bounds::new(point(px(-800.), px(25.)), min)
        );
    }
}
