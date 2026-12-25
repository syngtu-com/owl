//! 同一桌面会话共享配色。正文原稿、富文本和系统品牌图标不做反色。
//! @author Andersen
use crate::store::layout::Skin;
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use std::cell::Cell;

/// 界面语义色均为不透明的 24 位 sRGB，透明度只在绘制层叠加。
pub(crate) struct Palette {
    /// 是否使用深色组件基底。
    pub dark: bool,
    /// 标题和状态栏。
    pub bar: u32,
    /// 导航侧栏。
    pub side: u32,
    /// 列表与分组底色。
    pub list: u32,
    /// 阅读面。
    pub page: u32,
    /// 分栏和弱分隔线。
    pub edge: u32,
    /// 悬停背景。
    pub hover: u32,
    /// 输入框底色。
    pub field: u32,
    /// 按下状态。
    pub active: u32,
    /// 输入控件边界。
    pub outline: u32,
    /// 选区底色。
    pub selected: u32,
    /// 正文和标题。
    pub text: u32,
    /// 辅助文字。
    pub sub: u32,
    /// 次要信息。
    pub dim: u32,
    /// 操作和选区标记。
    pub accent: u32,
    /// 主操作按钮前景。
    pub on_accent: u32,
    /// 关闭的开关使用中性轨道，与开启的强调色分离。
    pub switch_off: u32,
    /// 主操作悬停色。
    pub primary_hover: u32,
    /// 主操作按下色。
    pub primary_active: u32,
    /// 星标与待确认提示。
    pub star: u32,
    /// 未读圆点和数量。
    pub unread: u32,
    /// 需复核的安全提示。
    pub warning: u32,
    /// 操作成功。
    pub success: u32,
    /// 操作失败。
    pub error: u32,
    /// 独立于主题强调色的信息提示。
    pub info: u32,
}

/// 经典深色保留原有的分栏明度和蓝色选区。
const NIGHT: Palette = Palette {
    dark: true,
    bar: 0x101114,
    side: 0x141619,
    list: 0x191b1f,
    page: 0x1d2025,
    edge: 0x30343b,
    hover: 0x252930,
    field: 0x24282e,
    active: 0x313740,
    outline: 0x535e6d,
    selected: 0x23364b,
    text: 0xf4f6f9,
    sub: 0xc8cdd6,
    dim: 0xaeb8c7,
    accent: 0x94c9ff,
    switch_off: 0x747c86,
    on_accent: 0x102237,
    primary_hover: 0xb0d7ff,
    primary_active: 0x79baff,
    star: 0xffcc4d,
    unread: 0x70bdff,
    warning: 0xffac80,
    success: 0x80d3ac,
    error: 0xff9385,
    info: 0x92c4fa,
};
/// 晨雾白使用中性阅读底色与蓝色标记。
const SNOW: Palette = Palette {
    dark: false,
    bar: 0xf5f7fa,
    side: 0xedf1f7,
    list: 0xfafbfd,
    page: 0xffffff,
    edge: 0xdce2ea,
    hover: 0xe9eff7,
    field: 0xffffff,
    active: 0xd9e4f2,
    outline: 0xaab7ca,
    selected: 0xdceaff,
    text: 0x192537,
    sub: 0x374963,
    dim: 0x4f5f73,
    accent: 0x1557ad,
    switch_off: 0x79828d,
    on_accent: 0xffffff,
    primary_hover: 0x124b98,
    primary_active: 0x103d79,
    star: 0x885900,
    unread: 0x1557ad,
    warning: 0x934008,
    success: 0x136442,
    error: 0xa32d35,
    info: 0x174f9b,
};
/// 松石绿使用暖白阅读面，安全提示沿用独立的橙、红色。
const PINE: Palette = Palette {
    dark: false,
    bar: 0xe9f0e9,
    side: 0xe1ece4,
    list: 0xf3f6f0,
    page: 0xfcfbf5,
    edge: 0xd0ddd3,
    hover: 0xdae9df,
    field: 0xfffffb,
    active: 0xcddfd5,
    outline: 0x92ada0,
    selected: 0xc6e4d6,
    text: 0x15362d,
    sub: 0x2d4d43,
    dim: 0x405d54,
    accent: 0x12543f,
    switch_off: 0x737f7a,
    on_accent: 0xffffff,
    primary_hover: 0x164b39,
    primary_active: 0x0f3c30,
    star: 0x805018,
    unread: 0x155441,
    warning: 0x873800,
    success: 0x145537,
    error: 0x982c34,
    info: 0x234e8a,
};

thread_local! {
    /// GPUI 视图均在应用主线程渲染。无 Context 的行、菜单等构造函数共用同一只读色板。
    static CURRENT: Cell<&'static Palette> = const { Cell::new(&NIGHT) };
}

/// 仅在渲染时取色，避免状态对象缓存旧主题的颜色。
pub(crate) fn palette() -> &'static Palette {
    CURRENT.get()
}

/// 跟随系统时只在晨雾白和夜枭黑之间切换。手选配色不受系统事件影响。
pub(crate) fn resolve(skin: Skin, system: WindowAppearance) -> &'static Palette {
    match skin {
        Skin::Pine => &PINE,
        Skin::Snow => &SNOW,
        Skin::System if !ThemeMode::from(system).is_dark() => &SNOW,
        Skin::System | Skin::Night => &NIGHT,
    }
}

/// 兼容使用默认配色的桌面入口与离线视觉测试。
pub fn apply(cx: &mut App) {
    install(&NIGHT, cx);
}

/// 同步组件库的深浅模式、交互色和全部窗口，保留编辑状态与焦点。
pub(crate) fn install(p: &'static Palette, cx: &mut App) {
    CURRENT.set(p);
    Theme::change(
        if p.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        theme.font_size = px(14.);
        #[cfg(target_os = "macos")]
        {
            theme.font_family = "PingFang SC".into();
        }
        theme.radius = px(7.);
        theme.radius_lg = px(10.);
        theme.shadow = true;
        let t = &mut theme.colors;
        t.background = rgb(p.page).into();
        t.title_bar = rgb(p.bar).into();
        t.border = rgb(p.edge).into();
        t.foreground = rgb(p.text).into();
        t.primary = rgb(p.accent).into();
        t.primary_foreground = rgb(p.on_accent).into();
        t.primary_hover = rgb(p.primary_hover).into();
        t.primary_active = rgb(p.primary_active).into();
        t.popover = rgb(p.page).into();
        t.popover_foreground = t.foreground;
        t.overlay = rgba(if p.dark { 0x09090ba8 } else { 0x1020304d }).into();
        t.secondary = rgb(p.hover).into();
        t.secondary_hover = rgb(p.active).into();
        t.secondary_active = rgb(p.selected).into();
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
        t.button_danger_hover = rgb(0xaa333c).into();
        t.button_danger_active = rgb(0x99333b).into();
        t.button_danger_foreground = rgb(0xffffff).into();
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.muted_foreground = rgb(p.dim).into();
        t.muted = t.secondary;
        t.accent = rgb(p.selected).into();
        t.accent_foreground = t.foreground;
        t.input = rgb(p.outline).into();
        t.caret = t.foreground;
        t.ring = t.primary;
        t.selection = rgba((p.accent << 8) | 0x42).into();
        t.list = rgb(p.list).into();
        t.list_active = t.accent;
        t.list_hover = t.secondary;
        t.list_active_border = t.primary;
        t.link = t.primary;
        // Switch 在开启时取 primary，关闭时才取 switch。
        t.switch = rgb(p.switch_off).into();
        t.switch_thumb = t.primary_foreground;
    });
}

#[cfg(test)]
mod tests {
    use super::{NIGHT, PINE, SNOW, Skin, WindowAppearance, resolve};

    /// 按 WCAG 的线性化 sRGB 相对亮度计算不透明色对比度。
    fn contrast(a: u32, b: u32) -> f64 {
        let l = |c: u32| {
            let channel = |shift: u32| {
                let x = ((c >> shift) & 255) as f64 / 255.;
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0) + 0.05
        };
        l(a).max(l(b)) / l(a).min(l(b))
    }

    /// 关闭的轨道、滑块和背景在各套皮肤下均可分辨。
    #[test]
    fn off_switch_is_neutral_and_visible() {
        for p in [&NIGHT, &SNOW, &PINE] {
            let [_, r, g, b] = p.switch_off.to_be_bytes();
            assert!(r.max(g).max(b) - r.min(g).min(b) <= 24);
            assert_ne!(p.switch_off, p.accent);
            for bg in [p.page, p.list, p.hover, p.on_accent] {
                assert!(contrast(p.switch_off, bg) >= 3., "{bg:06x}");
            }
        }
    }

    /// 保护文字、状态、选区和各级主按钮的可读性。
    #[test]
    fn all_palettes_keep_text_legible() {
        for p in [&NIGHT, &SNOW, &PINE] {
            for fg in [
                p.text, p.sub, p.dim, p.accent, p.star, p.unread, p.warning, p.success, p.error,
                p.info,
            ] {
                for bg in [
                    p.bar, p.side, p.list, p.page, p.hover, p.field, p.active, p.selected,
                ] {
                    assert!(contrast(fg, bg) >= 4.5, "{fg:06x} / {bg:06x}");
                }
            }
            for bg in [p.accent, p.primary_hover, p.primary_active] {
                assert!(contrast(p.on_accent, bg) >= 4.5);
            }
        }
    }

    /// 固定配色不随系统变化，系统模式涵盖透明窗口。
    #[test]
    fn explicit_and_system_skins() {
        use WindowAppearance::*;
        for system in [Dark, VibrantDark, Light, VibrantLight] {
            assert_eq!(
                resolve(Skin::System, system).dark,
                matches!(system, Dark | VibrantDark)
            );
            for (skin, expected) in [
                (Skin::Snow, &SNOW),
                (Skin::Pine, &PINE),
                (Skin::Night, &NIGHT),
            ] {
                assert_eq!(resolve(skin, system).page, expected.page);
            }
        }
    }
}
