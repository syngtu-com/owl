//! 在同一组塑形结果上绘制文字、命中选区和定位输入法候选窗。
//! 表格与图片由相邻的原生元素绘制，两者共用文档偏移。
//! @author Andersen
use super::*;
use crate::ui::document::family;
use std::cell::RefCell;

/// 正文命中测试使用的排版坐标。
#[derive(Default)]
pub(in crate::ui) struct Geometry(RefCell<Vec<Fragment>>);
/// 由一段文字或内嵌对象构成的可绘制单元。
#[derive(Clone)]
pub(in crate::ui) struct Fragment {
    /// 片段实际占用的像素区域。
    bounds: Bounds<Pixels>,
    /// 已完成字形布局的文字行。
    line: ShapedLine,
    /// 原文对应的字节范围。
    range: Range<usize>,
    /// 可选的对象定位信息。
    object: bool,
}
impl Fragment {
    /// 计算指定插入点的横坐标。
    fn x(&self, pos: usize) -> Pixels {
        if pos <= self.range.start {
            self.bounds.left()
        } else if pos >= self.range.end {
            self.bounds.right()
        } else {
            self.bounds.left() + self.line.x_for_index(pos - self.range.start)
        }
    }
    /// 按水平位置反查文字偏移。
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
    /// 重新排版前清除旧坐标。
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    /// 由指针位置定位文档字节位置。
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
    /// 查询当前位置对应的链接。
    pub fn link(&self, p: Point<Pixels>) -> Option<usize> {
        self.0
            .borrow()
            .iter()
            .find(|f| f.object && f.bounds.contains(&p))
            .map(|f| f.range.start)
    }
    /// 为插入点生成光标边界。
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

/// 待参与行内排版的内容片段。
#[derive(Clone)]
struct Piece {
    /// 实际显示的文字内容。
    value: String,
    /// 片段使用的字体和样式。
    font: Font,
    /// 所属文档的字节范围。
    range: Range<usize>,
    /// 关联的非文字节点。
    object: bool,
}
/// 支持选择和输入的自定义正文元素。
#[derive(Clone)]
pub(in crate::ui) struct TextBlock {
    /// 处理编辑事件的主窗口实体。
    owner: Entity<Owl>,
    /// 同一块内待测量的文字和对象。
    pieces: Vec<Piece>,
    /// 对应的原始文字。
    source: bool,
    /// 段落的水平对齐方式。
    align: Align,
    /// 文档中的起始位置。
    start: usize,
    /// 文档中的结束位置。
    end: usize,
}
impl TextBlock {
    /// 根据编辑文档建立待绘制段落。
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
    /// 按容器宽度安排换行和对象位置。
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
        let base = TextStyle {
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            background_color: None,
            underline: None,
            strikethrough: None,
            ..w.text_style()
        };
        for part in &self.pieces {
            let f = part.font;
            let mut style = base.clone().highlight(document::highlight(f));
            if let Some(name) = f.family {
                style.font_family = family(name).into();
            }
            let run = style.to_run(part.value.len());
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
impl Element for TextBlock {
    /// 布局请求阶段无需跨帧保留额外状态。
    type RequestLayoutState = ();
    /// 预绘制后供实际绘制使用的片段。
    type PrepaintState = Vec<Fragment>;
    /// 返回框架追踪元素的可选标识。
    fn id(&self) -> Option<ElementId> {
        None
    }
    /// 提供调试布局时的源码位置。
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    /// 向框架声明正文所需的空间。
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
    /// 生成绘制片段和命中坐标。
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
    /// 绘制文字、选区与插入点。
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
