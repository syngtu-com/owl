//! 两代客户端共享的色板。与系统窗口类型、CSS 及邮件原文隔离。
//! @author Andersen
mod custom;
pub use custom::contrast;

/// 界面语义色均为不透明的 24 位 sRGB，透明度只在绘制层叠加。
#[derive(Clone, Copy)]
pub struct Palette {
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
pub const NIGHT: Palette = Palette {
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
pub const SNOW: Palette = Palette {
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
pub const VIOLET: Palette = Palette {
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
pub const OCEAN: Palette = Palette {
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
pub const AMBER: Palette = Palette {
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
