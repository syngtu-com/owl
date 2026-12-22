//! 深灰色分栏和白色操作层级。避免将选中、焦点或未读状态仅编码为色相。
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
pub const STAR: u32 = 0xffcc4d;
pub const UNREAD: u32 = 0x61b5ff;
pub const BAR: u32 = 0x1b1b1d;
pub const SIDE: u32 = 0x202022;
pub const LIST: u32 = 0x242426;
pub const PAGE: u32 = 0x29292b;
pub const EDGE: u32 = 0x404044;
pub const HOVER: u32 = 0x333336;
pub const FIELD: u32 = 0x323235;
pub const ACTIVE: u32 = 0x414144;
pub const TEXT: u32 = 0xf6f6f7;
pub const SUB: u32 = 0xd2d2d8;
pub const DIM: u32 = 0xb1b1b9;
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_size = px(14.);
        #[cfg(target_os = "macos")]
        {
            theme.font_family = "PingFang SC".into();
        }
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        theme.shadow = true;
        let t = &mut theme.colors;
        t.background = rgb(PAGE).into();
        t.title_bar = rgb(BAR).into();
        t.border = rgb(EDGE).into();
        t.foreground = rgb(TEXT).into();
        t.primary = rgb(TEXT).into();
        t.primary_foreground = rgb(BAR).into();
        t.popover = rgb(0x242427).into();
        t.popover_foreground = t.foreground;
        t.overlay = rgba(0x09090ba8).into();
        t.secondary = rgb(HOVER).into();
        t.secondary_hover = rgb(ACTIVE).into();
        t.secondary_active = rgb(0x4d4d52).into();
        t.secondary_foreground = t.foreground;
        t.button = t.secondary;
        t.button_foreground = t.foreground;
        t.button_hover = t.secondary_hover;
        t.button_active = t.secondary_active;
        t.button_secondary = t.secondary;
        t.button_secondary_foreground = t.foreground;
        t.button_secondary_hover = t.secondary_hover;
        t.button_secondary_active = t.secondary_active;
        t.button_danger = rgb(0xb43f44).into();
        t.button_danger_hover = rgb(0xc6494e).into();
        t.button_danger_active = rgb(0x99333b).into();
        t.button_danger_foreground = rgb(0xffffff).into();
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = rgb(0xdddddd).into();
        t.button_primary_active = rgb(SUB).into();
        t.muted_foreground = rgb(DIM).into();
        t.muted = rgb(HOVER).into();
        t.accent = rgb(ACTIVE).into();
        t.accent_foreground = t.foreground;
        t.input = rgb(0x515157).into();
        t.caret = t.foreground;
        t.ring = rgba(0xf1f1f54a).into();
        t.selection = rgba(0xffffff40).into();
    });
}
