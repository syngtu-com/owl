//! 多字体段落按真实可用宽度布局。测量、绘制、链接和选区都引用同一段文字。
use super::{
    wrap::{self, Unit},
    *,
};
use gpui_kit::base::{
    TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use std::{ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone)]
pub(super) struct Part {
    text: SharedString,
    font: Font,
    link: Option<Rc<Target>>,
    image: Option<(Arc<Image>, f32, f32)>,
}
impl Part {
    pub(super) fn icon(image: Arc<Image>, width: f32, height: f32) -> Self {
        Self {
            text: "".into(),
            font: Font::default(),
            link: None,
            image: Some((image, width, height)),
        }
    }
    pub(super) fn append(parts: &mut Vec<Self>, r: &Run, value: &str) {
        segments(value, r.anchor, r.href.as_deref(), |label, target| {
            if label.is_empty() {
                return;
            }
            let mut font = r.font;
            if target.is_some() {
                font.underline = true;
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
pub(super) fn needs(runs: &[Run]) -> bool {
    runs.windows(2).any(|r| r[0].font != r[1].font)
        || runs.iter().any(|r| {
            r.href.is_some()
                || r.text.chars().any(wrap::punctuation)
                || r.text.len() > 80
                || (r.text.len() >= 18 && r.text.chars().any(wrap::chinese))
        })
}

struct BoxItem {
    part: usize,
    bounds: Bounds<Pixels>,
    value: SharedString,
}
struct Shaping {
    parts: Vec<Part>,
    units: Vec<Unit>,
    metrics: Vec<(f32, f32)>,
    base: TextStyle,
    align: Align,
}
fn run(base: &TextStyle, font: Font, len: usize) -> TextRun {
    let mut style = base.clone().highlight(document::highlight(font));
    if let Some(f) = font.family {
        style.font_family = family(f).into();
    }
    style.to_run(len)
}
fn size_px(f: Font) -> Pixels {
    px(f32::from(f.size.clamp(10, 42)))
}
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
    fn new(parts: Vec<Part>, style: &LayoutStyle, w: &Window) -> Self {
        let mut units = Vec::new();
        let mut metrics = Vec::new();
        let base = TextStyle {
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            ..w.text_style()
        };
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
                    width: right - x,
                    link: p.link.is_some(),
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
            align: style.align,
        }
    }
    fn arrange(&self, width: f32, collect: bool) -> (Pixels, Vec<BoxItem>) {
        let mut boxes = Vec::new();
        let mut y = 0.;
        for row in wrap::balanced(&self.units, width, self.align == Align::Center) {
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
            for span in units.chunk_by(|a, b| a.part == b.part) {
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

struct ParagraphBox {
    id: SharedString,
    activate: Activate,
    parts: Vec<Part>,
    style: LayoutStyle,
}
struct Selection {
    handle: TextSelectionHandle,
    _refresh: Subscription,
}
struct Painted {
    child: AnyElement,
    hitbox: Hitbox,
    runs: Vec<(SharedString, TextLayout)>,
}
impl Element for ParagraphBox {
    type RequestLayoutState = (Rc<Shaping>, TextSelectionHandle);
    type PrepaintState = Painted;
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone().into())
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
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
