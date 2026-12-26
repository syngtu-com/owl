//! 多字体段落按真实可用宽度布局。测量、绘制、链接和选区都引用同一段文字。
//! @author Andersen
use super::{
    wrap::{self, Unit},
    *,
};
use gpui_kit::base::{
    TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use std::{ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

/// 参与混排的同样式文字或图像。
#[derive(Clone)]
pub(super) struct Part {
    /// 显示与复制共用的原文。
    text: SharedString,
    /// 片段使用的字体属性。
    font: Font,
    /// 点击时交给宿主核对的目标。
    link: Option<Rc<Target>>,
    /// 行内图像及显示宽高。
    image: Option<(Arc<Image>, f32, f32)>,
}
impl Part {
    /// 创建占用明确尺寸的内联图标块。
    pub(super) fn icon(image: Arc<Image>, width: f32, height: f32) -> Self {
        Self {
            text: "".into(),
            font: Font::default(),
            link: None,
            image: Some((image, width, height)),
        }
    }
    /// 控件的标签或图片缺省标记只负责选区和排版，不重复注册点击。
    pub(super) fn label(text: SharedString, font: Font) -> Self {
        Self {
            text,
            font,
            image: None,
            link: None,
        }
    }
    /// 追加具有共同样式的显示内容。
    pub(super) fn append(parts: &mut Vec<Self>, r: &Run, value: &str) {
        segments(value, r.anchor, r.href.as_deref(), |label, target| {
            if label.is_empty() {
                return;
            }
            let mut font = r.font;
            if target.is_some() {
                font.underline |= r.anchor.is_none() || font.background.is_none();
                if r.anchor.is_none() || font.color == 0x2563c7 {
                    font.color = 0x1266d6;
                }
            }
            parts.push(Self {
                text: label.to_owned().into(),
                font,
                link: target.map(Rc::new),
                image: None,
            });
        });
    }
}
/// 判断段落是否需要逐片段测量。
pub(super) fn needs(runs: &[Run]) -> bool {
    runs.windows(2).any(|r| r[0].font != r[1].font)
        || runs.iter().any(|r| {
            r.href.is_some()
                || r.text.chars().any(wrap::punctuation)
                || r.text.len() > 80
                || (r.text.len() >= 18 && r.text.chars().any(wrap::chinese))
        })
}

/// 已确定几何位置的内容项。
struct BoxItem {
    /// 对应的原始片段。
    part: usize,
    /// 在容器内的像素边界。
    bounds: Bounds<Pixels>,
    /// 参与绘制的实际内容。
    value: SharedString,
}
/// 字形塑形和断行共用的输入缓存。
struct Shaping {
    /// 原始行内片段。
    parts: Vec<Part>,
    /// 可安全换行的最小单位。
    units: Vec<Unit>,
    /// 各片段的文字测量指标。
    metrics: Vec<(f32, f32)>,
    /// 默认正文尺寸。
    base: TextStyle,
    /// 当前段落的对齐方式。
    align: Align,
    /// 字距仅在明确要求时拆分连续文本的绘制盒。
    spaced: bool,
    /// 允许西文单词内部在字素边界折行。
    anywhere: bool,
}
/// 根据字体属性生成对应的文字排版参数。
fn run(base: &TextStyle, font: Font, len: usize) -> TextRun {
    let mut style = base.clone().highlight(document::highlight(font));
    if let Some(f) = font.family {
        style.font_family = family(f).into();
    }
    style.to_run(len)
}
/// 计算实际像素字号。
fn size_px(f: Font) -> Pixels {
    px(f32::from(f.size.clamp(10, 42)))
}
/// 用当前窗口的字形系统测量内容。
pub(super) fn measure(system: &WindowTextSystem, base: &TextStyle, r: &Run) -> f32 {
    let text = r.text.trim().replace(['\r', '\n'], " ");
    system
        .shape_line(
            text.clone().into(),
            size_px(r.font),
            &[run(base, r.font, text.len())],
            None,
        )
        .width
        .into()
}

impl Shaping {
    /// 初始化连续段落的塑形数据。
    fn new(parts: Vec<Part>, style: &LayoutStyle, w: &Window) -> Self {
        let mut units = Vec::new();
        let mut metrics = Vec::new();
        let base = TextStyle {
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            ..w.text_style()
        };
        // 字距需逐字素绘制。长文及复杂连写文字保留系统塑形。
        let tracking = style.effects().map_or(0, |e| e.tracking.min(12));
        let spaced = tracking > 0
            && parts.iter().map(|p| p.text.len()).sum::<usize>() <= 512
            && parts
                .iter()
                .all(|p| p.text.chars().all(|c| c.is_ascii() || wrap::chinese(c)));
        let anywhere = style.effects().is_some_and(|e| e.anywhere);
        for (part, p) in parts.iter().enumerate() {
            if let Some((_, width, height)) = &p.image {
                units.push(Unit {
                    part,
                    bytes: 0..0,
                    first: '\u{fffc}',
                    width: *width + 4.,
                    link: false,
                });
                metrics.push(((*height - 4.).max(0.), height.min(4.)));
                continue;
            }
            let size = size_px(p.font);
            let line = w.text_system().shape_line(
                p.text.clone(),
                size,
                &[run(&base, p.font, p.text.len())],
                None,
            );
            let ascent = f32::from(line.ascent);
            let descent = f32::from(line.descent);
            let extra = (prose::line_height(size.into(), style) - ascent - descent).max(0.) / 2.;
            metrics.push((ascent + extra, descent + extra));
            // 字形位置按一次遍历收集，避免每个字符从头扫描。组合字、连字、emoji 不从中间拆开。
            let mut glyphs = line.runs.iter().flat_map(|r| r.glyphs.iter()).peekable();
            let mut start = 0;
            let mut x = 0.;
            for (offset, g) in p.text.grapheme_indices(true) {
                let end = offset + g.len();
                while glyphs.peek().is_some_and(|glyph| glyph.index < end) {
                    glyphs.next();
                }
                let next = glyphs.peek().map_or(line.width, |g| g.position.x);
                if glyphs.peek().is_some_and(|glyph| glyph.index > end) {
                    continue;
                }
                let right = f32::from(next).max(x);
                units.push(Unit {
                    part,
                    bytes: start..end,
                    first: p.text[start..].chars().next().unwrap(),
                    width: right - x
                        + if spaced && end < p.text.len() {
                            f32::from(tracking)
                        } else {
                            0.
                        },
                    link: !anywhere && p.link.is_some(),
                });
                start = end;
                x = right;
            }
        }
        Self {
            parts,
            units,
            metrics,
            base,
            spaced,
            anywhere,
            align: style.align,
        }
    }
    /// 在实际可用宽度下计算片段位置。
    fn arrange(&self, width: f32, collect: bool) -> (Pixels, Vec<BoxItem>) {
        let mut boxes = Vec::new();
        let mut y = 0.;
        for row in wrap::balanced(
            &self.units,
            width,
            self.align == Align::Center,
            self.anywhere,
        ) {
            let units = &self.units[row];
            let mut above = 0f32;
            let mut below = 0f32;
            let mut used = 0.;
            for unit in units {
                let (a, b) = self.metrics[unit.part];
                above = above.max(a);
                below = below.max(b);
                used += unit.width;
            }
            if !collect {
                y += above + below;
                continue;
            }
            let mut x = (width - used).max(0.)
                * match self.align {
                    Align::Center => 0.5,
                    Align::Right => 1.,
                    _ => 0.,
                };
            for span in units.chunk_by(|a, b| !self.spaced && a.part == b.part) {
                let part = span[0].part;
                let (a, b) = self.metrics[part];
                let length = span.iter().map(|u| u.width).sum::<f32>();
                let Range { start, .. } = span[0].bytes;
                let end = span.last().unwrap().bytes.end;
                let value = self.parts[part].text[start..end].to_owned().into();
                boxes.push(BoxItem {
                    part,
                    bounds: Bounds::new(
                        point(px(x), px(y + above - a)),
                        size(px(length), px(a + b)),
                    ),
                    value,
                });
                x += length;
            }
            y += above + below;
        }
        (px(y), boxes)
    }
}

/// 支持跨行选择的混排段落元素。
struct ParagraphBox {
    /// 追踪段落交互的稳定元素标识。
    id: SharedString,
    /// 链接命中后的宿主回调。
    activate: Activate,
    /// 即将参加测量的内容片段。
    parts: Vec<Part>,
    /// 当前段落的布局约束。
    style: LayoutStyle,
}
/// 维护跨区域文字选择的注册状态。
struct Selection {
    /// 供框架读取选区的句柄。
    handle: TextSelectionHandle,
    /// 保持选区刷新订阅有效。
    _refresh: Subscription,
}
/// 预绘制后交给绘制阶段的数据。
struct Painted {
    /// 已排列的子元素。
    child: AnyElement,
    /// 接收指针事件的有效区域。
    hitbox: Hitbox,
    /// 可复制的文字和对应排版信息。
    runs: Vec<(SharedString, TextLayout)>,
}
impl Element for ParagraphBox {
    /// 布局请求到预绘制之间共用的测量结果。
    type RequestLayoutState = (Rc<Shaping>, TextSelectionHandle);
    /// 绘制前已确定的内容与命中区域。
    type PrepaintState = Painted;
    /// 向框架返回当前段落标识。
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone().into())
    }
    /// 提供元素调试时的声明位置。
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    /// 通过字形测量向父容器申请空间。
    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let handle = w.with_element_state(id.unwrap(), |old: Option<Selection>, w| {
            let state = old.unwrap_or_else(|| {
                let h = TextSelectionHandle::new(String::new(), cx);
                let refresh = h.refresh_window_on_change(w, cx);
                Selection {
                    handle: h,
                    _refresh: refresh,
                }
            });
            (state.handle.clone(), state)
        });
        let shape = Rc::new(Shaping::new(
            std::mem::take(&mut self.parts),
            &self.style,
            w,
        ));
        let mut style = gpui_kit::Style::default();
        style.size.width = relative(1.).into();
        style.flex_shrink = 0.;
        let calc = shape.clone();
        (
            w.request_measured_layout(style, move |known, space, _, _| {
                let width = known.width.unwrap_or_else(|| match space.width {
                    AvailableSpace::Definite(w) => w,
                    _ => px(640.),
                });
                size(width, calc.arrange(width.into(), false).0)
            }),
            (shape, handle),
        )
    }
    /// 根据最终边界准备子元素与选区。
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (shape, _): &mut Self::RequestLayoutState,
        w: &mut Window,
        cx: &mut App,
    ) -> Painted {
        let hitbox = w.insert_hitbox(bounds, HitboxBehavior::Normal);
        let mut runs = Vec::new();
        let mut surface = div()
            .relative()
            .w(bounds.size.width)
            .h(bounds.size.height)
            .cursor_text();
        for (i, item) in shape
            .arrange(bounds.size.width.into(), true)
            .1
            .into_iter()
            .enumerate()
        {
            let p = &shape.parts[item.part];
            let b = item.bounds;
            let el = div()
                .absolute()
                .left(b.left())
                .top(b.top())
                .h(b.size.height)
                .w(b.size.width);
            if let Some((image, _, _)) = &p.image {
                surface = surface.child(
                    el.px(px(2.)).child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                );
                continue;
            }
            let text = StyledText::new(item.value.clone()).with_runs(vec![run(
                &shape.base,
                p.font,
                item.value.len(),
            )]);
            runs.push((item.value, text.layout().clone()));
            let el = el
                .text_size(size_px(p.font))
                .line_height(b.size.height)
                .text_left()
                .whitespace_nowrap()
                .child(text);
            if let Some(target) = p.link.clone() {
                let activate = self.activate.clone();
                surface = surface.child(
                    el.id(("mail-link", i))
                        .role(Role::Link)
                        .aria_label(p.text.clone())
                        .tab_index(0)
                        .focus_visible(|s| s.bg(rgba(0x286fff25)))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0x286fff15)))
                        .on_click(move |e, w, cx| {
                            if !e.is_secondary() && !TextSelection::has_selection(w, cx) {
                                activate(&target, w, cx);
                            }
                        }),
                );
            } else {
                surface = surface.child(el);
            }
        }
        let mut child = surface.into_any_element();
        child.prepaint_as_root(
            bounds.origin,
            bounds.size.map(AvailableSpace::Definite),
            w,
            cx,
        );
        Painted {
            child,
            hitbox,
            runs,
        }
    }
    /// 绘制实际片段并登记链接响应。
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (_, handle): &mut Self::RequestLayoutState,
        state: &mut Painted,
        w: &mut Window,
        cx: &mut App,
    ) {
        state.child.paint(w, cx);
        let runs = state
            .runs
            .iter()
            .enumerate()
            .map(|(i, (s, l))| {
                TextSelectionRun::new(s.clone(), l.clone(), l.bounds())
                    .with_document_order(i as u64)
            })
            .collect::<Vec<_>>();
        let registration = TextSelectionRegistration::new(state.hitbox.clone(), bounds)
            .with_rendered_element(handle, w, cx)
            .with_text_bounds(runs.iter().map(|r| r.bounds()).collect())
            .in_paint_order();
        handle.register(registration, w, cx);
        let projection = handle.update_runs(&runs, cx);
        for (r, range) in runs.iter().zip(projection.ranges()) {
            let Some(range) = range else { continue };
            let layout = r.layout();
            if let (Some(a), Some(b)) = (
                layout.position_for_index(range.start),
                layout.position_for_index(range.end),
            ) {
                w.paint_quad(fill(
                    Bounds::from_corners(a, point(b.x, b.y + layout.line_height())),
                    rgba(0x448fff55),
                ));
            }
        }
    }
}

impl Reader {
    /// 为需要精确测量的段落选择原生元素。
    pub(super) fn measured(&mut self, parts: Vec<Part>, style: &LayoutStyle) -> Div {
        self.seq += 1;
        let id = SharedString::from(format!(
            "mail-inline-{:?}",
            (&self.key.0, &self.key.1, &self.key.2, self.seq)
        ));
        div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .child(ParagraphBox {
                id,
                activate: self.activate.clone(),
                parts,
                style: style.clone(),
            })
    }
}
