//! 深灰色分栏和白色操作层级。避免将选中、焦点或未读状态仅编码为色相。
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
pub const BAR: u32 = 0x1b1b1d;
pub const SIDE: u32 = 0x202022;
pub const LIST: u32 = 0x242426;
pub const PAGE: u32 = 0x29292b;
pub const EDGE: u32 = 0x3c3c3f;
pub const HOVER: u32 = 0x333336;
pub const ACTIVE: u32 = 0x414144;
pub const TEXT: u32 = 0xf6f6f7;
pub const SUB: u32 = 0xcacacd;
pub const DIM: u32 = 0xa4a4a9;
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_size = px(14.);
        #[cfg(target_os = "macos")]
        {
            theme.font_family = "PingFang SC".into();
        }
        theme.radius = px(6.);
        let t = &mut theme.colors;
        t.background = rgb(PAGE).into();
        t.title_bar = rgb(BAR).into();
        t.border = rgb(EDGE).into();
        t.foreground = rgb(TEXT).into();
        t.primary = rgb(TEXT).into();
        t.primary_foreground = rgb(BAR).into();
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = rgb(0xdddddd).into();
        t.button_primary_active = rgb(SUB).into();
        t.muted_foreground = rgb(DIM).into();
        t.muted = rgb(HOVER).into();
        t.accent = rgb(ACTIVE).into();
        t.accent_foreground = t.foreground;
        t.input = rgb(0x49494c).into();
        t.caret = t.foreground;
        t.ring = rgb(DIM).into();
        t.selection = rgba(0xffffff40).into();
    });
}
