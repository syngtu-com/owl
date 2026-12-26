//! 将单色基础图形转换为原生色块。无 XML 解析器、路径解释器或外部资源。
//! @author Andersen
use super::style::{attr, color};
use html5ever::tokenizer::Tag;
use owl_core::model::reading::{Block, Node, Style, Width};

/// 图形的整数视口，单位为像素。
pub(super) struct Icon {
    /// 视口宽度。
    width: u8,
    /// 视口高度。
    height: u8,
    /// 只接受恰好一个图元。
    pub shape: Option<Shape>,
}

/// 经边界校验的圆或圆角矩形。
pub(super) struct Shape {
    /// 绘制宽度，像素。
    pub width: u8,
    /// 绘制高度，像素。
    pub height: u8,
    /// 不透明 RGB 颜色。
    pub color: u32,
    /// 圆角半径，像素。
    pub radius: u8,
}

/// 未知属性、命名空间引用、事件或样式都不参与绘制。
fn allowed(t: &Tag, names: &[&str]) -> bool {
    t.attrs
        .iter()
        .all(|a| names.contains(&a.name.local.as_ref()))
}
impl Icon {
    /// 仅接受明确尺寸、无缩放的图标。
    pub fn new(t: &Tag) -> Option<Self> {
        if !allowed(
            t,
            &["width", "height", "viewbox", "xmlns", "aria-hidden", "role"],
        ) {
            return None;
        }
        let width = attr(t, "width")?.parse().ok()?;
        let height = attr(t, "height")?.parse().ok()?;
        if !(2..=64).contains(&width)
            || !(2..=64).contains(&height)
            || attr(t, "viewbox").is_some_and(|v| v != format!("0 0 {width} {height}"))
        {
            return None;
        }
        Some(Self {
            width,
            height,
            shape: None,
        })
    }

    /// 图元必须与视口完全一致，拒绝变换、动画、复用及远程填充。
    pub fn parse(&self, t: &Tag) -> Option<Shape> {
        let n = |key| attr(t, key)?.parse::<u8>().ok();
        let width = self.width;
        let height = self.height;
        let radius = match t.name.as_ref() {
            "circle"
                if allowed(t, &["cx", "cy", "r", "fill"])
                    && width == height
                    && n("r")?.checked_mul(2)? == width
                    && n("cx")? == width / 2
                    && n("cy")? == width / 2 =>
            {
                width / 2
            }
            "rect"
                if allowed(t, &["width", "height", "rx", "fill"])
                    && n("width")? == width
                    && n("height")? == height =>
            {
                attr(t, "rx")
                    .unwrap_or("0")
                    .parse::<u8>()
                    .ok()?
                    .min(width.min(height) / 2)
            }
            _ => return None,
        };
        Some(Shape {
            width,
            height,
            radius,
            color: color(attr(t, "fill").unwrap_or("black"))?,
        })
    }
}

impl Shape {
    /// 用和普通模板相同的原生布局节点表示，不新增每个节点的常驻开销。
    pub fn node(&self) -> Node {
        let mut style = Style {
            width: Some(Width::Px(self.width.into())),
            background: Some(self.color),
            radius: self.radius,
            ..Default::default()
        };
        style.layout_mut().min_height = self.height.into();
        Node::Group(Block::Section, style, vec![])
    }
}
