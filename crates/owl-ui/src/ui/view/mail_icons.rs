//! 统一渲染邮箱标识。只有「其他邮箱」可以替换图案和颜色。
//! @author Andersen
use super::*;
use model::{MailGlyph as Glyph, MailIcon, MailTone as Tone};
/// 自定义邮箱可用的图形集合。
const GLYPHS: [(Glyph, &str); 10] = [
    (Glyph::Initial, "首字母"),
    (Glyph::Mail, "信封"),
    (Glyph::Work, "工作"),
    (Glyph::Home, "家庭"),
    (Glyph::Team, "团队"),
    (Glyph::Study, "学习"),
    (Glyph::Finance, "财务"),
    (Glyph::Support, "客服"),
    (Glyph::Code, "开发"),
    (Glyph::Globe, "国际"),
];
/// 自定义标记的配色选项。
const TONES: [(Tone, &str); 10] = [
    (Tone::Gray, "石墨灰"),
    (Tone::Blue, "蓝色"),
    (Tone::Indigo, "靛蓝"),
    (Tone::Violet, "紫色"),
    (Tone::Pink, "玫红"),
    (Tone::Red, "红色"),
    (Tone::Orange, "橙色"),
    (Tone::Green, "绿色"),
    (Tone::Teal, "青绿"),
    (Tone::Cyan, "湖蓝"),
];
/// 将图标色系换算为具体颜色。
fn color(t: Tone) -> u32 {
    match t {
        Tone::Gray => 0x60636b,
        Tone::Blue => 0x3476d9,
        Tone::Indigo => 0x5862d7,
        Tone::Violet => 0x9452c8,
        Tone::Pink => 0xc34580,
        Tone::Red => 0xd44f4c,
        Tone::Orange => 0xd37228,
        Tone::Green => 0x348852,
        Tone::Teal => 0x148678,
        Tone::Cyan => 0x2087a8,
    }
}
/// 按账号用途匹配界面符号。
fn glyph(g: Glyph, address: &str, size: f32, ink: u32) -> Div {
    let cell = h_flex().justify_center().size(px(size)).flex_shrink_0();
    let symbol = match g {
        Glyph::Initial => {
            let letter = address
                .trim()
                .chars()
                .next()
                .unwrap_or('A')
                .to_uppercase()
                .to_string();
            return cell.child(text(letter, size * 0.92, ink).font_weight(FontWeight::SEMIBOLD));
        }
        Glyph::Mail => G::Mail,
        Glyph::Work => G::BriefcaseBusiness,
        Glyph::Home => G::House,
        Glyph::Team => G::Users,
        Glyph::Study => G::GraduationCap,
        Glyph::Finance => G::Wallet,
        Glyph::Support => G::Headset,
        Glyph::Code => G::CodeXml,
        Glyph::Globe => G::Globe,
    };
    cell.child(icon(symbol, size).text_color(rgb(ink)))
}
/// 邮箱头像的显示来源。
#[derive(Clone, Copy)]
pub(super) enum Badge {
    /// 服务商提供的品牌图标。
    Brand(model::MailProvider),
    /// 用户指定的图形和颜色。
    Custom(MailIcon),
}
impl Badge {
    /// 根据标记类型绘制邮箱头像。
    pub(super) fn render(self, address: &str, size: f32) -> Div {
        let style = match self {
            Self::Custom(style) => style,
            Self::Brand(p) => return provider_badge(p, size),
        };
        if style == MailIcon::default() && size > 15. {
            return avatar(
                if address.trim().is_empty() {
                    "A"
                } else {
                    address.trim()
                },
                size,
            );
        }
        h_flex()
            .justify_center()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px(if style.glyph == Glyph::Initial {
                size * 0.5
            } else {
                size * 0.24
            }))
            .bg(rgb(color(style.tone)))
            .child(glyph(
                style.glyph,
                address,
                if size < 20. { size * 0.75 } else { size * 0.60 },
                0xffffff,
            ))
    }
}
impl Owl {
    /// 选择当前账号应使用的头像。
    pub(super) fn badge(&self, a: &Account) -> Badge {
        let p = self.profiles.provider(a);
        if p == model::CUSTOM {
            Badge::Custom(self.profiles.custom_icon(a))
        } else {
            Badge::Brand(p)
        }
    }
    /// 提供自定义图形与颜色的选择区域。
    pub(super) fn icon_picker(&self, f: &Login, cx: &Context<Self>) -> Div {
        let address = f.email.read(cx).value();
        let style = f.custom_icon;
        let choice =
            |id: &'static str, i: usize, label: &'static str, value: MailIcon, active: bool| {
                Button::new((id, i))
                    .ghost()
                    .size(px(32.))
                    .p_0()
                    .rounded(px(8.))
                    .disabled(self.busy)
                    .accessibility_label(label)
                    .tooltip(label)
                    .when(active, |b| {
                        b.bg(rgb(palette().active))
                            .border_1()
                            .border_color(rgb(palette().sub))
                    })
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::SetMailIcon(value), w, cx)),
                    )
            };
        let mut icons = h_flex().flex_wrap().gap(px(2.));
        for (i, (g, label)) in GLYPHS.into_iter().enumerate() {
            let active = style.glyph == g;
            icons = icons.child(
                choice(
                    "custom-symbol",
                    i,
                    label,
                    MailIcon { glyph: g, ..style },
                    active,
                )
                .child(glyph(
                    g,
                    &address,
                    17.,
                    if active {
                        palette().text
                    } else {
                        palette().sub
                    },
                )),
            );
        }
        let mut tones = h_flex().flex_wrap().gap(px(2.));
        for (i, (t, label)) in TONES.into_iter().enumerate() {
            let active = style.tone == t;
            tones = tones.child(
                choice(
                    "custom-tone",
                    i,
                    label,
                    MailIcon { tone: t, ..style },
                    active,
                )
                .child(
                    h_flex()
                        .justify_center()
                        .size(px(21.))
                        .rounded_full()
                        .bg(rgb(color(t)))
                        .when(active, |c| {
                            c.child(icon(G::Check, 14.).text_color(rgb(0xffffff)))
                        }),
                ),
            );
        }
        form_row(
            "邮箱图标",
            FORM_LABEL,
            h_flex()
                .gap_4()
                .child(Badge::Custom(style).render(&address, 46.))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(icons)
                        .child(tones),
                )
                .when(style != MailIcon::default(), |r| {
                    r.child(
                        self.tool(
                            "reset-custom-icon",
                            G::RotateCcw,
                            "恢复默认图标",
                            A::SetMailIcon(MailIcon::default()),
                            cx,
                        )
                        .tooltip("恢复默认图标"),
                    )
                }),
        )
    }
}
