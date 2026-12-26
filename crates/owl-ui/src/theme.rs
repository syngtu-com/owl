//! 同一桌面会话共享配色。正文原稿、富文本和系统品牌图标不做反色。
//! @author Andersen
mod custom;
use crate::store::layout::{Appearance, Skin};
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use std::cell::Cell;

/// 界面语义色均为不透明的 24 位 sRGB，透明度只在绘制层叠加。
#[derive(Clone, Copy)]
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
/// 墨黑背景搭配低饱和紫灰阅读面，仅选区和主操作使用亮紫。
const VIOLET: Palette = Palette {
    bar: 0x100e16,
    side: 0x16131f,
    list: 0x1c1926,
    page: 0x211e2c,
    edge: 0x383345,
    hover: 0x2d283b,
    field: 0x292535,
    active: 0x39304b,
    outline: 0x655a7c,
    selected: 0x402f60,
    text: 0xf6f3ff,
    sub: 0xd8d1e8,
    dim: 0xbdb4cf,
    accent: 0xc8acff,
    on_accent: 0x241438,
    primary_hover: 0xdac7ff,
    primary_active: 0xb699fb,
    unread: 0xc5a3ff,
    ..NIGHT
};
/// 深蓝分栏使用冰蓝色标出未读和主要操作。
const OCEAN: Palette = Palette {
    bar: 0x091521,
    side: 0x0e1d2d,
    list: 0x132436,
    page: 0x182c40,
    edge: 0x2d4156,
    hover: 0x1e354a,
    field: 0x1c3044,
    active: 0x233e55,
    outline: 0x4c6984,
    selected: 0x1a435f,
    text: 0xf1f7ff,
    sub: 0xc6d9ed,
    dim: 0xacc3d9,
    accent: 0x87d9ff,
    on_accent: 0x082338,
    primary_hover: 0xade5ff,
    primary_active: 0x66c9fa,
    unread: 0x7fd8ff,
    switch_off: 0x7e8791,
    ..NIGHT
};
/// 浅色暖纸配胡桃棕，减少长信阅读时的大面积冷白。
const AMBER: Palette = Palette {
    bar: 0xf6f1e9,
    side: 0xf1e8dc,
    list: 0xfbf7f1,
    page: 0xfffdf8,
    edge: 0xe5dacf,
    hover: 0xf3e9dc,
    field: 0xfffefb,
    active: 0xeaddce,
    outline: 0xbba792,
    selected: 0xf2dfc7,
    text: 0x352b26,
    sub: 0x5b473a,
    dim: 0x695643,
    accent: 0x8f4319,
    on_accent: 0xffffff,
    primary_hover: 0x783916,
    primary_active: 0x632c10,
    unread: 0x93431b,
    ..SNOW
};

thread_local! {
    /// GPUI 视图均在应用主线程渲染。无 Context 的行、菜单等构造函数共用同一只读色板。
    static CURRENT: Cell<Palette> = const { Cell::new(NIGHT) };
}

/// 仅在渲染时取色，避免状态对象缓存旧主题的颜色。
#[inline]
pub(crate) fn palette() -> Palette {
    CURRENT.get()
}

/// 跟随系统时只在晨雾白和夜枭黑之间切换。手选配色不受系统事件影响。
pub(crate) fn resolve(appearance: Appearance, system: WindowAppearance) -> Palette {
    match appearance.skin {
        Skin::Custom => appearance.custom.map_or(NIGHT, Palette::custom),
        Skin::Violet => VIOLET,
        Skin::Ocean => OCEAN,
        Skin::Amber => AMBER,
        Skin::Snow => SNOW,
        Skin::System if !ThemeMode::from(system).is_dark() => SNOW,
        Skin::System | Skin::Night => NIGHT,
    }
}

/// 兼容使用默认配色的桌面入口与离线视觉测试。
pub fn apply(cx: &mut App) {
    install(NIGHT, cx);
}

/// 离屏回归按真实皮肤切换组件配色，邮件画布应始终维持原信颜色。
#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub fn visual_mail_skin(index: usize, cx: &mut App) {
    install([NIGHT, SNOW, VIOLET][index], cx);
}

/// 离屏助手测试必须与真实界面使用同一份前景及背景色。
#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub fn visual_document_colors() -> owl_render::Colors {
    document_colors()
}

/// 同步组件库的深浅模式、交互色和全部窗口，保留编辑状态与焦点。
pub(crate) fn install(p: Palette, cx: &mut App) {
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

/// 将当前皮肤转换为文档渲染所需的值，不绑定窗口或皮肤生命周期。
pub(crate) fn document_colors() -> owl_render::Colors {
    let p = palette();
    owl_render::Colors {
        dark: p.dark,
        text: p.text,
        sub: p.sub,
        edge: p.edge,
        active: p.active,
        bar: p.bar,
        hover: p.hover,
        page: p.page,
    }
}

#[cfg(test)]
mod tests {
    use super::{AMBER, Appearance, NIGHT, OCEAN, SNOW, Skin, VIOLET, WindowAppearance, resolve};

    use super::custom::contrast;

    /// 关闭的轨道、滑块和背景在各套皮肤下均可分辨。
    #[test]
    fn off_switch_is_neutral_and_visible() {
        for p in [&NIGHT, &SNOW, &VIOLET, &OCEAN, &AMBER] {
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
        for p in [&NIGHT, &SNOW, &VIOLET, &OCEAN, &AMBER] {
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
                resolve(
                    Appearance {
                        skin: Skin::System,
                        ..Default::default()
                    },
                    system
                )
                .dark,
                matches!(system, Dark | VibrantDark)
            );
            for (skin, expected) in [
                (Skin::Snow, &SNOW),
                (Skin::Violet, &VIOLET),
                (Skin::Ocean, &OCEAN),
                (Skin::Amber, &AMBER),
                (Skin::Night, &NIGHT),
            ] {
                assert_eq!(
                    resolve(
                        Appearance {
                            skin,
                            ..Default::default()
                        },
                        system
                    )
                    .page,
                    expected.page
                );
            }
        }
    }
}
