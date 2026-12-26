//! 从取色器原值生成不透明界面色。预览和正式应用共用此逻辑，不改变用户保存的色值。
//! @author Andersen
use super::{NIGHT, Palette, SNOW};
use crate::store::layout::CustomColors;

/// 按 WCAG 线性化 sRGB 相对亮度，加上对比度公式中的常量。
fn light(color: u32) -> f64 {
    let channel = |shift: u32| {
        let x = ((color >> shift) & 255) as f64 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0) + 0.05
}

/// 两个不透明表面之间的相对对比度。
pub(super) fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// 以 0 到 255 的权重叠加第二种颜色，保持端点和整数舍入稳定。
fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let channel = |shift: u32| {
        let x = (a >> shift) & 255;
        let y = (b >> shift) & 255;
        (x * (255 - amount) + y * amount + 127) / 255
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

/// 使用内置深浅主题中同一位置的颜色作为透明部分的底色。
fn flatten(rgba: u32, base: u32) -> u32 {
    mix(base, rgba >> 8, rgba & 255)
}

/// 在指定的明暗方向寻找改动最小的合格色，极端反差输入也不能越过前景一侧。
fn adjust(color: u32, toward: u32, against: u32, ratio: f64) -> u32 {
    let valid =
        |c| (light(c) > light(against)) == (toward == 0xffffff) && contrast(c, against) >= ratio;
    if valid(color) {
        return color;
    }
    let (mut lo, mut hi) = (0, 255);
    while hi - lo > 1 {
        let mid = (hi + lo) / 2;
        if valid(mix(color, toward, mid)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(color, toward, hi)
}

impl Palette {
    /// 首次自定义从当前三栏和强调色起步，保留四个完整不透明色值。
    pub(crate) fn editable(self) -> CustomColors {
        let opaque = |rgb: u32| (rgb << 8) | 255;
        CustomColors {
            accent: opaque(self.accent),
            side: opaque(self.side),
            list: opaque(self.list),
            page: opaque(self.page),
        }
    }

    /// 阅读区决定深浅，三栏共用一套文字和语义色，按最不利的背景保证可读性。
    pub(crate) fn custom(colors: CustomColors) -> Self {
        let dark = light(colors.page >> 8) < 0.23;
        let (base, ink, paper) = if dark {
            (NIGHT, 0xffffff, 0)
        } else {
            (SNOW, 0, 0xffffff)
        };
        let background = |c| adjust(c, paper, ink, if dark { 9.6 } else { 12. });
        // 为悬停、选区和关闭开关留出亮度空间。
        let surface = |c| adjust(c, paper, ink, if dark { 13. } else { 15. });
        let page = surface(flatten(colors.page, base.page));
        let list = surface(flatten(colors.list, base.list));
        let side = surface(flatten(colors.side, base.side));
        let bar = mix(side, paper, 40);
        let hover = background(mix(list, ink, 14));
        let field = background(mix(page, ink, 9));
        let active = background(mix(list, ink, 25));
        let raw = flatten(colors.accent, base.accent);
        // 强调色即使与列表同色，也必须在选中行留下可见的底色变化。
        let tint = adjust(raw, ink, list, 4.5);
        let selected = background(mix(list, tint, 43));
        let worst = [bar, side, list, page, hover, field, active, selected]
            .into_iter()
            .min_by(|&a, &b| contrast(a, ink).total_cmp(&contrast(b, ink)))
            .unwrap();
        let readable = |color| adjust(color, ink, worst, 4.5);
        let accent = readable(raw);
        Self {
            dark,
            bar,
            side,
            list,
            page,
            hover,
            field,
            active,
            selected,
            accent,
            edge: mix(page, ink, 33),
            outline: mix(page, ink, 90),
            text: readable(base.text),
            sub: readable(base.sub),
            dim: readable(base.dim),
            on_accent: paper,
            primary_hover: mix(accent, ink, 32),
            primary_active: mix(accent, ink, 59),
            unread: accent,
            // 中性灰按同一最差背景独立求值，灰色强调色也能与关闭轨道区分。
            switch_off: adjust(paper, ink, worst, 3.),
            star: readable(base.star),
            warning: readable(base.warning),
            success: readable(base.success),
            error: readable(base.error),
            info: readable(base.info),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 交叉覆盖同色、反相、透明和高饱和输入，色彩调整不得降低正文或安全提示的可读性。
    #[test]
    fn extreme_palettes_keep_contrast() {
        let samples = [
            0, 0xff, 0xffffffff, 0x777777ff, 0x0088ffff, 0xff0066ff, 0x00ff00ff, 0x0044cc66,
        ];
        for page in samples {
            for accent in samples {
                for side in samples {
                    let p = Palette::custom(CustomColors {
                        accent,
                        page,
                        side,
                        list: page,
                    });
                    for bg in [
                        p.bar, p.side, p.list, p.page, p.hover, p.field, p.active, p.selected,
                    ] {
                        for fg in [
                            p.text, p.sub, p.dim, p.accent, p.star, p.unread, p.warning, p.success,
                            p.error, p.info,
                        ] {
                            assert!(contrast(fg, bg) >= 4.5, "{fg:06x} / {bg:06x}");
                        }
                        assert!(contrast(p.switch_off, bg) >= 3.);
                    }
                    assert!(contrast(p.switch_off, p.on_accent) >= 3.);
                    assert_ne!(p.switch_off, p.accent);
                    for bg in [p.accent, p.primary_hover, p.primary_active] {
                        assert!(contrast(p.on_accent, bg) >= 4.5);
                    }
                }
            }
        }
    }

    /// 合格的原始颜色不应被替换成预设色，透明叠加两端与底色和输入精确一致。
    #[test]
    fn preserve_opaque_colors_and_blend_transparency() {
        let colors = CustomColors {
            accent: 0xffbbddff,
            side: 0x1a1422ff,
            list: 0x211927ff,
            page: 0x251d29ff,
        };
        assert_eq!(Palette::custom(colors).editable(), colors);
        assert_eq!(flatten(0x12345600, 0xabcdef), 0xabcdef);
        assert_eq!(flatten(0x123456ff, 0xabcdef), 0x123456);
        assert_eq!(flatten(0xffffff80, 0), 0x808080);
    }
}
