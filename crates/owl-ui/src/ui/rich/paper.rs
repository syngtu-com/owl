//! 在同一组塑形结果上绘制文字、命中选区和定位输入法候选窗。
//! 表格与图片由相邻的原生元素绘制，两者共用文档偏移。
use super::*;
use crate::ui::view::content_preview::reading::family;
use std::cell::RefCell;

#[derive(Default)]
pub(in crate::ui) struct Geometry(RefCell<Vec<Fragment>>);
#[derive(Clone)]
pub(in crate::ui) struct Fragment {
    bounds: Bounds<Pixels>,
    line: ShapedLine,
    range: Range<usize>,
    object: bool,
}
impl Fragment {
    fn x(&self, pos: usize) -> Pixels {
        if pos <= self.range.start {
            self.bounds.left()
        } else if pos >= self.range.end {
            self.bounds.right()
        } else {
            self.bounds.left() + self.line.x_for_index(pos - self.range.start)
        }
    }
    fn pos(&self, p: Point<Pixels>) -> usize {
        if self.object {
            return if p.x > self.bounds.center().x {
                self.range.end
            } else {
                self.range.start
            };
        }
        let i = self.line.closest_index_for_x(p.x - self.bounds.left());
        (self.range.start + i).min(self.range.end)
    }
}
impl Geometry {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    pub fn hit(&self, p: Point<Pixels>) -> Option<usize> {
        self.0
            .borrow()
            .iter()
            .min_by(|a, b| {
                let score = |f: &Fragment| {
                    let b = f.bounds;
                    let y = (p.y - b.bottom()).max(b.top() - p.y).max(px(0.));
                    let x = (p.x - b.right()).max(b.left() - p.x).max(px(0.));
                    f32::from(y) * 10000. + f32::from(x)
                };
                score(a).total_cmp(&score(b))
            })
            .map(|f| f.pos(p))
    }
    pub fn link(&self, p: Point<Pixels>) -> Option<usize> {
        self.0
            .borrow()
            .iter()
            .find(|f| f.object && f.bounds.contains(&p))
            .map(|f| f.range.start)
    }
    pub fn caret(&self, pos: usize) -> Option<Bounds<Pixels>> {
        self.0
            .borrow()
            .iter()
            .rev()
            .find(|f| f.range.contains(&pos) || pos == f.range.end)
            .map(|f| {
                Bounds::new(
                    point(f.x(pos), f.bounds.top()),
                    size(px(1.), f.bounds.size.height),
                )
            })
    }
}

#[derive(Clone)]
struct Piece {
    value: String,
    font: Font,
    range: Range<usize>,
    object: bool,
}
#[derive(Clone)]
pub(in crate::ui) struct TextBlock {
    owner: Entity<Owl>,
    pieces: Vec<Piece>,
    source: bool,
    align: Align,
    start: usize,
    end: usize,
}
impl TextBlock {
    pub fn new(owner: Entity<Owl>, doc: &Document, range: Range<usize>, align: Align) -> Self {
        let mut pieces = vec![];
        let mut add = |r: Range<usize>| {
            for (range, mut font) in doc.styles(r) {
                if doc.markdown {
                    font.family = Some(model::reading::Family::Mono);
                    let s = &doc.text[range.clone()];
                    if s.starts_with('#') {
                        font.color = 0x215ba3;
                        font.bold = true;
                    } else if s.starts_with("> ") || s.starts_with("```") {
                        font.color = 0x167263;
                    }
                }
                pieces.push(Piece {
                    value: doc.text[range.clone()].into(),
                    font,
                    range,
                    object: false,
                });
            }
        };
        let mut start = range.start;
        let mut links = vec![];
        for (&pos, n) in doc.objects.range(range.clone()) {
            if let Node::Line(runs) = n
                && let Some(run) = runs.first()
            {
                add(start..pos);
                start = pos + OBJECT.len_utf8();
                links.push(Piece {
                    value: run.text.replace(['\r', '\n'], " "),
                    font: run.font,
                    range: pos..start,
                    object: true,
                });
            }
        }
        add(start..range.end);
        pieces.extend(links);
        pieces.sort_by_key(|p| p.range.start);
        if pieces.is_empty() {
            let placeholder = doc.text.is_empty();
            pieces.push(Piece {
                value: if placeholder {
                    if doc.markdown {
                        "输入 Markdown，例如  ## 标题  或  **加粗**".into()
                    } else {
                        "撰写邮件…".into()
                    }
                } else {
                    String::new()
                },
                font: Font {
                    color: 0x9096a1,
                    ..doc.typing
                },
                range: range.clone(),
                object: false,
            });
        }
        Self {
            owner,
            pieces,
            source: doc.markdown,
            align,
            start: range.start,
            end: range.end,
        }
    }
    fn arrange(
        &self,
        origin: Point<Pixels>,
        width: Pixels,
        w: &mut Window,
    ) -> (Pixels, Vec<Fragment>) {
        let width = width.max(px(40.));
        let mut lines: Vec<Fragment> = vec![];
        let mut row = 0;
        let mut x = px(0.);
        let mut y = px(0.);
        let mut h = px(22.);
        let finish = |items: &mut [Fragment], x: Pixels, y: Pixels, h: Pixels| {
            let indent = match self.align {
                Align::Left => px(0.),
                Align::Center => (width - x) * 0.5,
                Align::Right => width - x,
            };
            for f in items {
                f.bounds.origin += origin + point(indent.max(px(0.)), y);
                f.bounds.size.height = h;
            }
        };
        for part in &self.pieces {
            let mut font = w.text_style().font();
            let f = part.font;
            if let Some(name) = f.family {
                font.family = family(name).into();
            }
            font.weight = if f.bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            };
            font.style = if f.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            };
            let run = TextRun {
                len: part.value.len(),
                font,
                color: rgb(f.color).into(),
                background_color: f.background.map(|c| rgb(c).into()),
                underline: f.underline.then(|| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: f.strike.then(|| StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
            };
            let mut rest = w.text_system().shape_line(
                part.value.clone().into(),
                px(f.size as f32),
                &[run],
                None,
            );
            let mut offset = part.range.start;
            loop {
                let mut end = rest.text.len();
                if rest.width > width - x {
                    end = rest.index_for_x(width - x).unwrap_or(end);
                    if end == 0 && x > px(0.) {
                        finish(&mut lines[row..], x, y, h);
                        row = lines.len();
                        y += h;
                        x = px(0.);
                        h = px(22.);
                        continue;
                    }
                    if end == 0 {
                        end = rest.text.chars().next().map_or(0, char::len_utf8);
                    }
                    if let Some(space) = rest.text[..end].rfind(' ')
                        && space > end / 2
                    {
                        end = space + 1;
                    }
                }
                let (line, tail) = if end == rest.text.len() {
                    (rest, None)
                } else {
                    let (left, right) = rest.split_at(end);
                    (left, Some(right))
                };
                let range = if part.object {
                    part.range.clone()
                } else {
                    offset..(offset + end).min(part.range.end)
                };
                let bounds = Bounds::new(point(x, px(0.)), size(line.width, px(0.)));
                x += line.width;
                h = h.max(px(if self.source {
                    25.
                } else {
                    typeset::leading(f.size) as f32
                }));
                lines.push(Fragment {
                    bounds,
                    line,
                    range,
                    object: part.object,
                });
                let Some(tail) = tail else {
                    break;
                };
                finish(&mut lines[row..], x, y, h);
                row = lines.len();
                y += h;
                x = px(0.);
                h = px(22.);
                rest = tail;
                offset += end;
            }
        }
        finish(&mut lines[row..], x, y, h);
        (y + h, lines)
    }
}
impl IntoElement for TextBlock {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for TextBlock {
    type RequestLayoutState = ();
    type PrepaintState = Vec<Fragment>;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui_kit::Style::default();
        style.size.width = relative(1.).into();
        style.flex_shrink = 0.;
        let copy = self.clone();
        (
            w.request_measured_layout(style, move |known, space, w, _| {
                let width = known.width.unwrap_or_else(|| match space.width {
                    AvailableSpace::Definite(n) => n,
                    _ => px(640.),
                });
                let (height, _) = copy.arrange(point(px(0.), px(0.)), width, w);
                size(width, height)
            }),
            (),
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> Vec<Fragment> {
        let (_, items) = self.arrange(bounds.origin, bounds.size.width, w);
        if let Some(e) = &self.owner.read(cx).editor {
            let r = &e.rich;
            r.layout.0.borrow_mut().extend(items.iter().cloned());
            // 仅键盘编辑或插入对象时滚到光标，手动滚动不回弹。
            if (self.start..=self.end).contains(&r.doc.cursor)
                && r.follow.replace(false)
                && let Some(caret) = r.layout.caret(r.doc.cursor)
            {
                let scroll = r.scroll.clone();
                let owner = self.owner.downgrade();
                w.on_next_frame(move |_, cx| {
                    let viewport = scroll.bounds();
                    let delta = (viewport.top() + px(10.) - caret.top()).max(px(0.))
                        + (viewport.bottom() - px(14.) - caret.bottom()).min(px(0.));
                    if delta != px(0.) {
                        let offset = scroll.offset();
                        let y = (offset.y + delta)
                            .max(-scroll.max_offset().y.abs())
                            .min(px(0.));
                        scroll.set_offset(point(offset.x, y));
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    }
                });
            }
        }
        items
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        items: &mut Vec<Fragment>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let Some(e) = &self.owner.read(cx).editor else {
            return;
        };
        let selected = e.rich.doc.selection();
        let marked = e.rich.marked.clone();
        let cursor = e.rich.doc.cursor;
        let caret = (selected.is_empty()
            && e.rich.focus.is_focused(w)
            && (self.start..=self.end).contains(&cursor))
        .then(|| e.rich.layout.caret(cursor))
        .flatten();
        for f in items {
            let b = f.bounds;
            let h = b.size.height;
            let left = f.x(selected.start);
            let right = f.x(selected.end);
            if right > left {
                w.paint_quad(fill(
                    Bounds::new(point(left, b.top()), size(right - left, h)),
                    rgb(0xc6ddff),
                ));
            }
            if let Some(r) = &marked
                && f.x(r.end) > f.x(r.start)
            {
                w.paint_quad(fill(
                    Bounds::new(
                        point(f.x(r.start), b.bottom() - px(1.)),
                        size(f.x(r.end) - f.x(r.start), px(1.)),
                    ),
                    rgb(0x287ae5),
                ));
            }
            let _ = f.line.paint(b.origin, h, TextAlign::Left, None, w, cx);
        }
        if let Some(caret) = caret {
            w.paint_quad(fill(caret, rgb(0x1762bf)));
        }
    }
}
