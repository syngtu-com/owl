//! 深灰色分栏和白色操作层级。避免将选中、焦点或未读状态仅编码为色相。
//! @author Andersen
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
/// 当前选中行的背景色。
pub const SELECTED: u32 = 0x23364b;
/// 交互重点的强调色。
pub const ACCENT: u32 = 0x94c9ff;
/// 已加星邮件的图标色。
pub const STAR: u32 = 0xffcc4d;
/// 未读邮件的标识色。
pub const UNREAD: u32 = 0x61b5ff;
/// 标题与工具栏底色。
pub const BAR: u32 = 0x101114;
/// 侧栏背景。
pub const SIDE: u32 = 0x141619;
/// 邮件列表底色。
pub const LIST: u32 = 0x191b1f;
/// 主内容区域底色。
pub const PAGE: u32 = 0x1d2025;
/// 面板边界与分隔线颜色。
pub const EDGE: u32 = 0x30343b;
/// 鼠标悬停反馈色。
pub const HOVER: u32 = 0x252930;
/// 可编辑区域背景。
pub const FIELD: u32 = 0x24282e;
/// 激活控件的填充色。
pub const ACTIVE: u32 = 0x313740;
/// 主要正文颜色。
pub const TEXT: u32 = 0xf4f6f9;
/// 辅助信息颜色。
pub const SUB: u32 = 0xc8cdd6;
/// 次要说明文字颜色。
pub const DIM: u32 = 0x9fa8b7;
/// 将应用配色应用到桌面组件。
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_size = px(14.);
        #[cfg(target_os = "macos")]
        {
            theme.font_family = "PingFang SC".into();
        }
        theme.radius = px(6.);
        theme.radius_lg = px(9.);
        theme.shadow = true;
        let t = &mut theme.colors;
        t.background = rgb(PAGE).into();
        t.title_bar = rgb(BAR).into();
        t.border = rgb(EDGE).into();
        t.foreground = rgb(TEXT).into();
        t.primary = rgb(TEXT).into();
        t.primary_foreground = rgb(BAR).into();
        t.popover = rgb(0x20242a).into();
        t.popover_foreground = t.foreground;
        t.overlay = rgba(0x09090ba8).into();
        t.secondary = rgb(HOVER).into();
        t.secondary_hover = rgb(ACTIVE).into();
        t.secondary_active = rgb(0x424953).into();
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
        t.input = rgb(0x414751).into();
        t.caret = t.foreground;
        t.ring = rgba(0x82bfff85).into();
        t.selection = rgba(0x69adff55).into();
    });
}
