//! HTML 阅读只消费受限的排版树。控件和图片授权始终由 Owl 绘制。
//! @author Andersen
use super::*;
mod flow;
pub(super) mod kit;
mod prose;
mod table;
mod translation;
use document::family;
use flow::Flow;
use model::reading::{Align, Block, Body, Node, Run, Style as LayoutStyle, Width};
use model::reading::{ImageSource, Placement};

/// 把受限的布局属性应用到阅读容器。
fn apply_layout(
    nodes: &mut [Node],
    style: &LayoutStyle,
    layout: &crate::ai::TranslatedLayout,
    zoom: i8,
) {
    if flow::inline_links(nodes).is_some() {
        return;
    }
    for node in nodes {
        match node {
            Node::Group(_, s, children) => apply_layout(children, s, layout, zoom),
            Node::Line(runs) if model::reading::navigation_labels(runs, style).is_none() => {
                if layout.apply(runs) {
                    translation::scale(runs, zoom);
                }
            }
            _ => (),
        }
    }
}

/// 按阅读偏好调整可见文字大小。
fn scale_text(nodes: &mut [Node], step: i8) {
    for node in nodes {
        match node {
            Node::Group(_, _, children) => scale_text(children, step),
            Node::Line(runs) => {
                for run in runs {
                    run.font.size = ((run.font.size as f32 * (1. + 0.1 * step as f32)).round()
                        as u8)
                        .clamp(9, 72);
                }
            }
            _ => (),
        }
    }
}
/// 组织一段可选择的原信文字。
fn paragraph(runs: &[Run], style: &LayoutStyle) -> Div {
    // GPUI 的单个 StyledText 共用字号。按显式换行拆分，让标题字号只影响所在行。
    if runs.windows(2).all(|w| w[0].font.size == w[1].font.size)
        || !runs.iter().any(|r| r.text.contains('\n'))
    {
        return styled_line(runs, style);
    }
    let mut area = v_flex().w_full().min_w_0();
    let mut parts = vec![];
    for r in runs {
        for (i, s) in r.text.split('\n').enumerate() {
            if i > 0 {
                area = area.child(styled_line(&parts, style));
                parts.clear();
            }
            if !s.is_empty() || parts.is_empty() {
                if !s.is_empty() && matches!(parts.as_slice(),[Run{text,..}] if text=="\u{200b}") {
                    parts.clear();
                }
                parts.push(Run {
                    anchor: None,
                    font: r.font,
                    href: None,
                    text: if s.is_empty() {
                        "\u{200b}".into()
                    } else {
                        s.into()
                    },
                });
            }
        }
    }
    area.child(styled_line(&parts, style))
}

/// 按行内样式绘制文字与链接。
fn styled_line(runs: &[Run], style: &LayoutStyle) -> Div {
    let mut content = String::new();
    let mut highlights = vec![];
    let mut families = vec![];
    let mut size = 10;
    for run in runs {
        let start = content.len();
        content.push_str(&run.text);
        let range = start..content.len();
        let f = run.font;
        size = size.max(f.size);
        if let Some(name) = f.family {
            families.push((range.clone(), family(name).into()));
        }
        if !range.is_empty() {
            highlights.push((range, document::highlight(f)));
        }
    }
    let size = size.clamp(10, 42) as f32;
    let height = if style.line_height == 0 {
        size * 1.55
    } else {
        (style.line_height as f32).clamp(size * 1.12, 80.)
    };
    document::frame(size, height)
        .when(style.align == Align::Right, |d| d.text_right())
        .when(style.align == Align::Center, |d| d.text_center())
        .child(
            StyledText::new(content)
                .with_highlights(highlights)
                .with_font_family_overrides(families),
        )
}

/// 将原信对齐方式换算为弹性布局规则。
fn flex_alignment(mut v: Div, l: &model::reading::Layout) -> Div {
    v = match l.items {
        Some(Placement::Center) => v.items_center(),
        Some(Placement::Start) => v.items_start(),
        Some(Placement::End) => v.items_end(),
        Some(Placement::Stretch) => v.items_stretch(),
        _ => v,
    };
    match l.justify {
        Some(Placement::Center) => v.justify_center(),
        Some(Placement::Start) => v.justify_start(),
        Some(Placement::End) => v.justify_end(),
        Some(Placement::Between) => v.justify_between(),
        Some(Placement::Around) => v.justify_around(),
        Some(Placement::Evenly) => v.justify_evenly(),
        _ => v,
    }
}

/// 将同一结构中的节点组合到阅读区。
fn group(kind: Block, s: &LayoutStyle, stretch: bool) -> Div {
    let mut view = if kind == Block::Row {
        h_flex().items_stretch()
    } else {
        v_flex()
    };
    view = view.min_w_0().flex_shrink_0();
    if !matches!(kind, Block::Cell(_)) {
        view = match if stretch { None } else { s.width } {
            Some(Width::Px(w)) => view.w_full().max_w(px(w as f32)),
            Some(Width::Percent(w)) => view.w(relative(w as f32 / 100.)),
            None => view.w_full(),
        };
    }
    let flush = s.layout.as_deref().is_some_and(|l| l.flush);
    match kind {
        Block::Paragraph if s.line_height == 0 && !flush => view = view.py_1(),
        Block::Quote if s.left_accent.is_none() => {
            view = view.border_l_2().border_color(rgb(0xb1b8c4)).pl_3().my_1()
        }
        Block::List => view = view.pl_4(),
        Block::Cell(_) if s.padding == [0; 4] && !flush => view = view.p_1(),
        _ => {}
    }
    if s.padding != [0; 4] {
        let [t, r, b, l] = s.padding.map(|n| px(n.min(40) as f32));
        view = view.pt(t).pr(r).pb(b).pl(l);
    }
    if let Some(l) = s.layout.as_deref() {
        if l.horizontal && l.column {
            view = flex_alignment(view, l);
        }
        let [t, r, b, left] = l.margin.map(|v| px(v as f32));
        view = view
            .mt(t)
            .mb(b)
            .when(l.centered, |v| v.mx_auto())
            .when(!l.centered && (left > px(0.) || r > px(0.)), |v| {
                v.ml(left).mr(r).w_auto().items_start()
            })
            .when(l.middle && matches!(kind, Block::Cell(_)), |v| {
                v.justify_center()
            })
            .when(l.min_height > 0, |v| v.min_h(px(l.min_height as f32)))
            .when(l.column, |v| v.gap(px(l.gap as f32)));
        if let Some(limit) = l.max_width {
            view = match limit {
                Width::Px(n) => {
                    let limit = match s.width {
                        Some(Width::Px(w)) if !stretch => n.min(w),
                        _ => n,
                    };
                    view.max_w(px(f32::from(limit)))
                }
                Width::Percent(n) => view.max_w(relative(n as f32 / 100.)),
            };
        }
        let [t, r, b, left] = l.edges;
        view = view
            .when_some(t, |v, c| v.border_t_1().border_color(rgb(c)))
            .when_some(r, |v, c| v.border_r_1().border_color(rgb(c)))
            .when_some(b, |v, c| v.border_b_1().border_color(rgb(c)))
            .when_some(left, |v, c| v.border_l_1().border_color(rgb(c)));
    }
    view.when_some(s.background, |v, c| v.bg(rgb(c)))
        .when_some(s.border, |v, c| v.border_1().border_color(rgb(c)))
        .when_some(s.left_accent, |v, c| {
            v.border_l(px(3.)).border_color(rgb(c))
        })
        .when(kind == Block::Table && s.radius > 0, |v| {
            v.overflow_hidden()
        })
        .when(s.radius > 0, |v| v.rounded(px(s.radius as f32)))
        .when(
            s.align == Align::Center
                && kind != Block::Row
                && s.layout.as_deref().is_none_or(|l| l.items.is_none()),
            |v| v.items_center(),
        )
        .when(
            s.align == Align::Right
                && kind != Block::Row
                && s.layout.as_deref().is_none_or(|l| l.items.is_none()),
            |v| v.items_end(),
        )
}

/// 在原生行内布局中呈现连续内容。
fn span(node: &Node) -> usize {
    if let Node::Group(Block::Cell(n), _, _) = node {
        (*n).clamp(1, 32) as usize
    } else {
        1
    }
}

/// 展示已解析的图片或安全占位。
pub(in crate::ui) fn picture(image: &Arc<Image>, width: Option<Width>, height: Option<u16>) -> Div {
    // 输入仅为受限解码并转码后的静态 PNG。按实际像素比例缩放，限制占用高度。
    let dimensions = dimensions(image);
    let ratio = dimensions.0 / dimensions.1;
    let cap = match width {
        Some(Width::Px(n)) => n as f32,
        Some(Width::Percent(_)) => 1600.,
        None => height.map_or(dimensions.0, |h| h as f32 * ratio),
    };
    let fraction = if let Some(Width::Percent(n)) = width {
        n as f32 / 100.
    } else {
        1.
    };
    // 先限制容器宽度，再让内层按实际宽度计算高度。否则布局引擎会在应用
    // max-width 前按整行宽度计算纵向空间，小图和 1px 图片也会撑高整页。
    div()
        .w(relative(fraction))
        .max_w(px(cap.min(900. * ratio)))
        .min_w_0()
        .flex_shrink_0()
        .child(
            div()
                .w_full()
                .aspect_ratio(ratio)
                .child(img(image.clone()).size_full()),
        )
}

/// 按原始比例与可用宽度推导图片尺寸。
fn dimensions(image: &Image) -> (f32, f32) {
    image
        .bytes()
        .get(16..24)
        .map(|n| {
            let w = u32::from_be_bytes(n[..4].try_into().unwrap());
            let h = u32::from_be_bytes(n[4..].try_into().unwrap());
            (w.max(1) as f32, h.max(1) as f32)
        })
        .unwrap_or((600., 240.))
}

/// 当前排版过程可用的已授权资源。
#[derive(Default)]
struct Resources<'a> {
    /// 按加载标识索引图片处理状态。
    loaders: std::collections::HashMap<String, (Uuid, WeakEntity<Owl>)>,
    /// 区分不同的异步加载请求。
    load_id: usize,
    /// 尚未完成解析或载入的资源。
    pending: bool,
    /// 已获准访问的外部图片。
    images: &'a [(&'a Item, &'a Pictures)],
    /// 内嵌在邮件中的本地图片。
    local: &'a [(usize, Arc<Image>)],
    /// 为当前邮件提供可选中文本的阅读器。
    reader: Option<kit::Reader>,
    /// 双语阅读用的对齐译文。
    bilingual: Option<crate::ai::TranslatedLayout>,
    /// 缩放和段落操作偏好。
    options: translation::Options,
}

impl Resources<'_> {
    /// 只从当前邮件已经通过授权和解码的图片集合获取，排版阶段没有下载入口。
    fn picture(&self, source: &ImageSource, index: usize) -> Option<&Arc<Image>> {
        let all = match source {
            ImageSource::Remote(host) => self
                .images
                .iter()
                .find(|(item, _)| item.host == *host)?
                .1
                .as_slice(),
            ImageSource::Embedded => self.local,
        };
        all.iter().find(|(n, _)| *n == index).map(|(_, v)| v)
    }
}

/// HTML 的 `<br>` 可在同一行节点内连接多段。配对前按换行拆分，保留已验证的锚点和原始目标。
fn paired_line(
    reader: &mut kit::Reader,
    runs: &[Run],
    style: &LayoutStyle,
    layout: &crate::ai::TranslatedLayout,
    wide: bool,
    options: &mut translation::Options,
) -> Div {
    let mut row = |runs: &[Run]| {
        let original = reader.line_after(runs, style, 0);

        let mut dst = runs.to_vec();
        if !layout.apply(&mut dst) {
            return original;
        }
        translation::scale(&mut dst, options.zoom);
        let translated = reader.line_after(&dst, style, 0);

        let pair = if wide {
            h_flex().gap_4().items_start()
        } else {
            v_flex().gap_1()
        };
        let col = || {
            v_flex()
                .min_w_0()
                .when(wide, |e| e.flex_1())
                .when(!wide, |e| e.w_full())
        };
        let pair = pair
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .pb_2()
            .child(col().child(original))
            .child(
                col()
                    .when(wide || style.align == Align::Left, |e| {
                        e.pl_2().border_l_2().border_color(rgb(0x87b7e6))
                    })
                    .when(!wide && style.align != Align::Left, |e| {
                        e.rounded_md().bg(rgba(0x588bc610)).py_1()
                    })
                    .child(translated),
            );
        options.pair(
            pair,
            layout.paragraph(runs),
            dst.iter().map(|r| r.text.as_str()).collect(),
        )
    };
    if !runs
        .iter()
        .any(|r| r.text.contains('\n') && r.anchor.is_none() && r.href.is_none())
    {
        return row(runs);
    }
    let mut group = v_flex().w_full().min_w_0().flex_shrink_0();
    let mut line = Vec::new();
    for run in runs {
        if run.anchor.is_some() || run.href.is_some() {
            line.push(run.clone());
            continue;
        }
        for (index, part) in run.text.split('\n').enumerate() {
            if index > 0 && !line.is_empty() {
                group = group.child(row(&line));
                line.clear();
            }
            if !part.is_empty() {
                line.push(Run {
                    text: part.into(),
                    font: run.font,
                    href: None,
                    anchor: None,
                })
            }
        }
    }
    if !line.is_empty() {
        group = group.child(row(&line))
    }
    group
}

/// 按内容层次递归绘制静态节点。
fn render_nodes(
    nodes: &[Node],
    style: &LayoutStyle,
    resources: &mut Resources,
    mut parent: Div,
    available_width: Option<f32>,
    mode: Flow,
) -> Div {
    if mode == Flow::Normal
        && resources.reader.is_some()
        && let Some(width) = available_width
        && let Some(grid) = table::merged(nodes, width)
    {
        return grid.render(resources, parent, width);
    }
    let columns = nodes.iter().map(span).sum::<usize>().max(1);
    let tracks = match available_width {
        Some(w) if resources.reader.is_some() && mode == Flow::Normal => table::tracks(nodes, w),
        _ => Vec::new(),
    };
    if mode == Flow::Normal
        && resources.reader.is_some()
        && let Some(width) = available_width
        && let Some((index, image_width, gap)) = flow::media_card(nodes, style, width)
    {
        let mut row = h_flex().w_full().min_w_0().items_center().gap(px(gap));
        for (i, child) in nodes.iter().enumerate() {
            let w = if i == index {
                image_width
            } else {
                width - image_width - gap
            };
            let box_ = v_flex().w(px(w)).min_w_0().flex_shrink_0();
            row = row.child(render_nodes(
                std::slice::from_ref(child),
                style,
                resources,
                box_,
                Some(w),
                Flow::Normal,
            ));
        }
        return parent.child(row);
    }
    let mut column_index = 0;
    if mode == Flow::Normal
        && let Some(w) = available_width
        && let Some(reader) = resources.reader.as_mut()
        && let Some(links) = flow::inline_links(nodes)
    {
        return parent.child(flow::navigation(
            links,
            style,
            w,
            reader,
            &resources.options,
            resources.bilingual.is_some(),
        ));
    }
    let band_width = match available_width {
        Some(w) if matches!(mode, Flow::Columns | Flow::Stacked) => Some(w),
        _ => None,
    };
    let header = band_width.is_some() && flow::masthead(nodes);
    let media = band_width.is_some() && flow::media_pair(nodes);
    let gap = if mode == Flow::Columns && flow::gallery(nodes) {
        (band_width.unwrap_or_default() * 0.04).min(12.)
    } else {
        style.layout.as_deref().map_or(0., |l| f32::from(l.gap))
    };
    let band_columns = band_width
        .filter(|_| mode == Flow::Columns && !media)
        .map(|w| flow::column_widths(nodes, w, gap));
    let mut rest = nodes;
    while let Some((_, tail)) = rest.split_first() {
        if mode == Flow::Normal
            && resources.reader.is_some()
            && !style.layout.as_deref().is_some_and(|l| l.column)
            && resources.bilingual.is_none()
            && let Some((n, icons)) = kit::mixed(rest, resources, style)
        {
            parent = parent.child(icons);
            rest = &rest[n..];
            continue;
        }
        if mode == Flow::Normal
            && resources.reader.is_some()
            && let Some((skip, gap)) = prose::spacing(rest, rest.len() == nodes.len())
        {
            if gap > 0. {
                parent = parent.child(div().flex_shrink_0().h(px(gap)));
            }
            rest = &rest[skip..];
            continue;
        }
        if mode == Flow::Normal
            && let Some(width) = available_width
            && let Some((len, flow)) = flow::band(rest, style, width)
        {
            let (set, next) = rest.split_at(len);
            let mut row = flow::band_view(flow, style);
            if flow::gallery(set) && flow == Flow::Columns {
                row = row.justify_center().gap(px((width * 0.04).min(12.)));
            }
            parent = parent.child(render_nodes(
                set,
                style,
                resources,
                row,
                Some(width.max(1.)),
                flow,
            ));
            // 图文页脚后若紧跟独立说明行，给接下来的文字留出明确的分隔。
            if flow::media_pair(set)
                && style.background.is_some()
                && let [Node::Group(Block::Section, footer, tail)] = next
                && matches!(tail.as_slice(), [Node::Line(_)])
                && footer
                    .layout
                    .as_deref()
                    .is_some_and(|l| l.margin[0] > 0 && l.edges[0].is_none())
            {
                parent = parent.child(div().h(px(1.)).mt_2().flex_shrink_0().bg(rgba(0x0000000d)));
            }
            rest = next;
            continue;
        }
        if mode == Flow::Normal
            && !style
                .layout
                .as_deref()
                .is_some_and(|l| l.horizontal || l.column)
            && let Some(reader) = resources.reader.as_mut()
            && resources.bilingual.is_none()
            && let Some((count, view)) = reader.paragraphs(rest)
        {
            parent = parent.child(view);
            rest = &rest[count..];
            continue;
        }
        let node_index = if mode == Flow::Columns
            && nodes.len() == 2
            && matches!(&nodes[0],Node::Group(_,s,_) if s.layout.as_deref().is_some_and(|l| l.float_right))
        {
            tail.len()
        } else {
            nodes.len() - rest.len()
        };
        let node = &nodes[node_index];
        let first_column = rest.len() == nodes.len();
        rest = tail;
        let cell = if let Flow::Table(widths) = mode {
            let start = column_index;
            column_index += span(node);
            widths
                .get(start..column_index)
                .map(|cols| cols.iter().sum::<f32>())
        } else {
            None
        };
        let column = band_width.and_then(|w| {
            if header && first_column && mode == Flow::Stacked {
                Some(w.min(148.))
            } else if media {
                let w = if mode == Flow::Columns {
                    (w - gap).max(1.)
                } else {
                    w
                };
                let side = flow::image_column_width(nodes, w, mode);
                if first_column {
                    (mode == Flow::Columns).then_some(w - side)
                } else {
                    Some(side)
                }
            } else {
                band_columns.as_ref().map(|widths| widths[node_index])
            }
        });
        let child = match node {
            Node::Line(runs) => {
                if let Some(reader) = resources.reader.as_mut() {
                    flow::legacy_navigation(
                        runs,
                        style,
                        available_width.unwrap_or_default(),
                        reader,
                        &resources.options,
                        resources.bilingual.is_some(),
                    )
                    .unwrap_or_else(|| {
                        if let Some(layout) = &resources.bilingual {
                            paired_line(
                                reader,
                                runs,
                                style,
                                layout,
                                available_width.unwrap_or_default() >= 780.,
                                &mut resources.options,
                            )
                        } else {
                            reader.line_after(runs, style, 0)
                        }
                    })
                } else {
                    paragraph(runs, style)
                }
            }
            Node::Divider => div().w_full().my_2().h(px(1.)).bg(rgb(0xd4d8de)),
            Node::Group(kind, format, children) => {
                let mut container =
                    group(*kind, format, matches!(mode, Flow::Stacked | Flow::Columns));
                let mut nested = available_width;
                if let Some(available) = available_width {
                    let mut width = column
                        .or_else(|| cell.map(|ratio| ratio * available))
                        .unwrap_or_else(|| {
                            if mode == Flow::Stacked {
                                available
                            } else {
                                flow::extent(format.width, available)
                            }
                        });
                    if header && first_column && mode == Flow::Columns {
                        let inset = (width * 0.15).min(((width - 132.) / 2.).max(0.));
                        container = container.px(px(inset));
                        width -= 2. * inset;
                    }
                    let layout = format.layout.as_deref();
                    if let Some(l) = layout {
                        width = width.min(flow::extent(l.max_width, available));
                        if mode == Flow::Normal && *kind == Block::Section {
                            // 对称大外边距常用于居中插图。按阅读栏限制为可用宽度，不得挤扁图片。
                            let [_, right, _, left] = l.margin;
                            if left == right
                                && left > 0
                                && (format.width.is_some() || l.max_width.is_some())
                            {
                                let pad = f32::from(left).min((available - width).max(0.) / 2.);
                                width = width.min(available - 2. * pad);
                                container = container.mx_auto().w(px(width));
                            } else if left != 0 || right != 0 {
                                width = width
                                    .min((available - f32::from(left) - f32::from(right)).max(1.));
                            }
                            if let Some(min) = l.min_width {
                                let min = flow::extent(Some(min), available);
                                width = width.max(min);
                                container = container.min_w(px(min)).max_w(px(width));
                            }
                            if l.column
                                && format.width.is_some()
                                && left == 0
                                && right == 0
                                && style
                                    .layout
                                    .as_deref()
                                    .is_none_or(|parent| !parent.horizontal)
                                && (format.align == Align::Center
                                    || flow::centered_blocks(children))
                            {
                                container = container.mx_auto();
                            }
                        }
                        if l.padding_percent != [0; 4] && !header {
                            let [top, right, bottom, left] = l
                                .padding_percent
                                .map(|v| (available * v as f32 / 100.).min(64.));
                            let cap = if left == right && mode != Flow::Columns {
                                (available * 0.055).clamp(8., 64.)
                            } else {
                                64.
                            };
                            let (left, right) = (left.min(cap), right.min(cap));
                            container = container
                                .when(top > 0., |v| v.pt(px(top)))
                                .when(right > 0., |v| v.pr(px(right)))
                                .when(bottom > 0., |v| v.pb(px(bottom)))
                                .when(left > 0., |v| v.pl(px(left)));
                            width -= left + right;
                        }
                    }
                    if mode == Flow::Stacked
                        && matches!(format.width, Some(Width::Percent(1..=40)))
                        && matches!(children.as_slice(), [Node::Image { .. }])
                    {
                        container = container.max_w(px(180.));
                    }
                    if *kind == Block::Section && layout.is_none() && flow::masthead(children) {
                        container = container.border_b_1().border_color(rgb(0xe6e7ea));
                    }
                    if resources.reader.is_some()
                        && let Some(pad) = prose::inset(*kind, format, width)
                    {
                        container = container.px(px(pad));
                        width -= 2. * pad;
                    } else {
                        let [_, r, _, l] = format.padding;
                        width -= f32::from(r.min(40)) + f32::from(l.min(40));
                        if matches!(kind, Block::Cell(_))
                            && format.padding == [0; 4]
                            && layout.is_none_or(|l| !l.flush)
                        {
                            width -= 8.;
                        }
                    }
                    if *kind == Block::Section
                        && format.background.is_some()
                        && format.padding == [0; 4]
                        && layout.is_none_or(|l| !l.flush)
                        && flow::band(children, format, width).is_some()
                    {
                        let pad = (width * 0.02).clamp(8., 24.);
                        container = container.p(px(pad)).gap_3();
                        width -= 2. * pad;
                    }
                    nested = Some(width.max(1.));
                }
                if matches!(kind, Block::Paragraph | Block::ListItem(_)) && children.is_empty() {
                    container = container.min_h(px(22.));
                }
                if *kind == Block::List
                    && resources.reader.is_some()
                    && format.padding == [0; 4]
                    && format
                        .layout
                        .as_deref()
                        .is_none_or(|l| l.padding_percent[3] == 0)
                {
                    container = container.pl(px(0.));
                }
                if mode == Flow::List
                    && resources.bilingual.is_none()
                    && *kind == Block::Paragraph
                    && let Some(reader) = resources.reader.as_mut()
                    && let Some((mark, body, remaining, indent)) =
                        prose::item(children, format, nodes.len(), reader)
                {
                    let inner = nested.map(|w| (w - indent).max(1.));
                    let content =
                        render_nodes(remaining, format, resources, body, inner, Flow::Normal);
                    parent = parent.child(
                        container.child(
                            h_flex()
                                .items_start()
                                .w_full()
                                .min_w_0()
                                .child(mark)
                                .child(content),
                        ),
                    );
                    continue;
                }
                if let Block::ListItem(n) = kind {
                    let mark = if *n == 0 {
                        "•".into()
                    } else {
                        format!("{n}.")
                    };
                    let line = render_nodes(
                        children,
                        format,
                        resources,
                        v_flex().min_w_0().flex_1(),
                        nested,
                        Flow::Normal,
                    );
                    parent = parent.child(
                        h_flex()
                            .items_start()
                            .w_full()
                            .py(px(2.))
                            .min_w_0()
                            .child(
                                text(mark, 15., 0x536887)
                                    .line_height(px(26.))
                                    .flex_shrink_0()
                                    .min_w(px(32.))
                                    .text_right()
                                    .pr_2(),
                            )
                            .child(line),
                    );
                    continue;
                }
                if let Some(ratio) = cell {
                    container = container
                        .w(relative(ratio))
                        .flex_shrink_0()
                        .overflow_hidden();
                } else if matches!(mode, Flow::Table(_)) {
                    let basis = match format.width {
                        Some(Width::Percent(n)) => relative(n as f32 / 100.),
                        Some(Width::Px(n)) => px(n as f32).into(),
                        None => relative(span(node) as f32 / columns as f32),
                    };
                    container = container.flex_1().flex_basis(basis).overflow_hidden();
                }
                render_nodes(
                    children,
                    format,
                    resources,
                    container,
                    nested,
                    match kind {
                        Block::Row => Flow::Table(&tracks),
                        Block::List if resources.reader.is_some() => Flow::List,
                        _ => Flow::Normal,
                    },
                )
            }
            Node::Image {
                source,
                index,
                width,
                height,
                alt,
            } => {
                if let Some(image) = resources.picture(source, *index) {
                    let w = if mode == Flow::Pictures && matches!(width, Some(Width::Percent(_))) {
                        Some(Width::Percent(100))
                    } else {
                        *width
                    };
                    picture(image, w, *height)
                } else if resources.pending
                    && matches!(source, ImageSource::Remote(_))
                    && let (Some(Width::Px(w)), Some(h)) = (*width, *height)
                    && w > 0
                    && h > 0
                {
                    let ratio = w as f32 / h as f32;
                    div()
                        .w_full()
                        .min_w_0()
                        .max_w(px((w as f32).min(900. * ratio)))
                        .flex_shrink_0()
                        .child(
                            div()
                                .w_full()
                                .aspect_ratio(ratio)
                                .bg(rgb(0xf0f2f5))
                                .rounded_md(),
                        )
                } else if let ImageSource::Remote(host) = source
                    && let Some((token, view)) = resources.loaders.get(host).cloned()
                {
                    resources.load_id += 1;
                    let host = host.clone();
                    div()
                        .w_full()
                        .min_w_0()
                        .rounded_md()
                        .bg(rgb(0xf0f2f5))
                        .child(
                            Button::new(("view-inline", resources.load_id))
                                .ghost()
                                .small()
                                .h(px(32.))
                                .max_w_full()
                                .accessibility_label(format!("仅本次加载 {host} 的普通图片"))
                                .tooltip(format!("仅本次加载来自 {host} 的普通图片"))
                                .child(icon(G::Image, 14.).text_color(rgb(0x47658a)))
                                .child(
                                    text(format!("加载此来源图片 · {host}"), 12., 0x315e93)
                                        .min_w_0()
                                        .truncate(),
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.request_inline(token, &host, cx)
                                    });
                                }),
                        )
                } else {
                    text(
                        if alt.is_empty() {
                            "图片未加载".into()
                        } else {
                            format!("图片未加载 · {alt}")
                        },
                        12.,
                        0x5c6774,
                    )
                    .w_full()
                    .truncate()
                    .bg(rgb(0xf0f2f5))
                    .rounded_md()
                    .px_2()
                    .py_2()
                }
            }
        };
        let child = match (mode, node) {
            (Flow::Stacked, _) => {
                child.when_some(column, |v, w| v.max_w(px(w)).when(media, |v| v.mx_auto()))
            }
            (Flow::Columns, Node::Group(_, s, _)) => {
                let wrapper = div().min_w_0();
                if let Some(width) = column {
                    wrapper.w(px(width))
                } else {
                    match s.width {
                        Some(Width::Percent(n)) => wrapper.w(relative(n as f32 / 100.)),
                        Some(Width::Px(n)) => wrapper.w(px(n as f32)),
                        None => wrapper.flex_1(),
                    }
                }
                .child(child)
            }
            (Flow::Pictures, _) => div().min_w_0().flex_1().child(child),
            _ => child,
        };
        parent = parent.child(child);
    }
    parent
}

/// 恢复图片在正文中的显示位置。
fn load_slots(
    db: Store,
    rt: &Runtime,
    m: &Mail,
    slots: Vec<usize>,
) -> tokio::task::JoinHandle<Vec<(usize, Vec<u8>)>> {
    let files = slots
        .into_iter()
        .filter_map(|idx| {
            m.files
                .get(idx)
                .filter(|f| !executable(&f.name) && f.len <= 4 * 1024 * 1024)
                .map(|f| (idx, f.clone()))
        })
        .collect::<Vec<_>>();
    rt.spawn(async move {
        let mut out = Vec::new();
        for (index, file) in files {
            if let Ok(Ok(data)) = db.data(file).await
                && let Ok(Ok(bytes)) =
                    tokio::task::spawn_blocking(move || owl_app::mail::inline_png(&data)).await
            {
                out.push((index, bytes))
            }
        }
        out
    })
}

/// 建立信内附件与图片槽位的对应关系。
fn local_slots(nodes: &[Node], slots: &mut Vec<usize>) {
    for node in nodes {
        match node {
            Node::Group(_, _, children) => local_slots(children, slots),
            Node::Image {
                source: ImageSource::Embedded,
                index,
                ..
            } if slots.len() < 12 && !slots.contains(index) => slots.push(*index),
            _ => {}
        }
    }
}

impl Owl {
    /// 检查当前安全策略是否允许展示内嵌图像。
    fn local_images_allowed(&self, m: &Mail) -> bool {
        !m.restricted()
            && m.folder != Folder::Spam
            && [Kind::Attachment, Kind::Image].into_iter().all(|kind| {
                !matches!(
                    self.content_decision(m, &Item::new(kind, "")),
                    Decision::Locked | Decision::Block
                )
            })
    }

    /// 异步解码获准的本地附件。
    pub(in crate::ui::view) fn prepare_embedded(&mut self, cx: &mut Context<Self>) {
        if self.prefer_plain
            || self.page.is_some()
            || self.editor.is_some()
            || self.planner.visible
            || self.planner.mail_board
        {
            return;
        }
        let Some(m) = self.selected.and_then(|i| self.mails.get(i)) else {
            return;
        };
        if m.files.is_empty() || !self.local_images_allowed(m) {
            return;
        }
        let p = self.content_preview.as_ref();
        if p.is_some_and(|p| p.embedded.is_some() || p.decoding.is_some()) {
            return;
        }
        let Some(Body::Html(nodes)) = p
            .and_then(|p| p.sources.as_ref())
            .map(|s| &s.reading)
            .or(m.reading.as_deref())
        else {
            return;
        };
        let mut slots = vec![];
        local_slots(nodes, &mut slots);
        if slots.is_empty() {
            return;
        }
        let job = load_slots(self.db.clone(), &self.runtime, m, slots);
        let p = self.content_preview.get_or_insert_with(|| Preview::new(m));
        p.reader = true;
        let key = p.key.clone();
        let handle = job.abort_handle();
        let id = handle.id();
        p.decoding = Some(handle);
        cx.spawn(async move |this, cx| {
            let data = job.await.unwrap_or_default();
            let _ =
                this.update(cx, |this, cx| {
                    if let Some(p) = this.content_preview.as_mut().filter(|p| {
                        p.key == key && p.decoding.as_ref().is_some_and(|j| j.id() == id)
                    }) {
                        p.decoding = None;
                        p.embedded = Some(
                            data.into_iter()
                                .map(|(i, b)| (i, Arc::new(Image::from_bytes(ImageFormat::Png, b))))
                                .collect(),
                        );
                        cx.notify()
                    }
                });
        })
        .detach();
    }

    /// 提供核验并查看原信的操作入口。
    fn read_original_button(
        &self,
        m: &Mail,
        waiting: bool,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Button {
        let key = (m.owner.clone(), m.id.clone());
        Button::new("read-html")
            .small()
            .outline()
            .disabled(self.busy || waiting)
            .accessibility_label("读取 HTML 原信")
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(mail) = this
                    .selected
                    .and_then(|i| this.mails.get(i))
                    .filter(|m| m.owner == key.0 && m.id == key.1 && !m.restricted())
                else {
                    return;
                };
                let p = this
                    .content_preview
                    .get_or_insert_with(|| Preview::new(mail));
                if !p.matches(mail) {
                    return;
                }
                p.reader = true;
                p.requested_html = true;
                let token = p.token;
                this.prefer_plain = false;
                this.inspect_sources(token, cx)
            }))
            .tooltip("从邮箱只读获取原信，补齐排版和链接索引。图片仍按原有授权加载。")
    }

    /// 切换纯文本和原始排版阅读。
    fn reading_switch(
        &self,
        m: &Mail,
        preview: Option<&Preview>,
        _width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let view = cx.entity().downgrade();
        let plain = self.prefer_plain;
        let zoom = self.reading_zoom;
        let switch = Button::new("read-options")
            .ghost()
            .small()
            .h(px(26.))
            .px_1()
            .accessibility_label("阅读选项")
            .child(text(
                if plain { "纯文本" } else { "原始排版" },
                12.,
                palette().sub,
            ))
            .child(icon(G::ChevronDown, 13.))
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in ["原始排版", "纯文本", "放大正文", "缩小正文", "恢复默认字号"]
                    .into_iter()
                    .enumerate()
                {
                    if i == 2 {
                        menu = menu.separator()
                    }
                    let target = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name)
                            .checked(i == usize::from(plain))
                            .disabled(
                                (i == 2 && zoom >= 4)
                                    || (i == 3 && zoom <= -2)
                                    || (i == 4 && zoom == 0),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = target.update(cx, |this, cx| {
                                    match i {
                                        0 | 1 => this.prefer_plain = i == 1,
                                        2 => this.reading_zoom = (this.reading_zoom + 1).min(4),
                                        3 => this.reading_zoom = (this.reading_zoom - 1).max(-2),
                                        _ => this.reading_zoom = 0,
                                    }
                                    cx.notify()
                                });
                            }),
                    );
                }
                menu
            });
        let upgrade = !self.prefer_plain
            && !matches!(m.folder, Folder::Drafts | Folder::Spam)
            && m.web
                .as_ref()
                .is_none_or(|doc| doc.version < model::reading::WebDocument::VERSION)
            && preview.is_none_or(|p| p.sources.is_none())
            && (owl_app::link::Location::original(&m.id).is_some()
                || self.profiles.owner(m).is_some_and(protocol::simulated));
        let mut bar = h_flex().flex_wrap().gap_2().child(switch);
        if upgrade {
            let waiting = preview.is_some_and(|p| p.loading.is_some());
            bar = bar.child(self.read_original_button(
                m,
                waiting,
                if waiting {
                    "读取中…"
                } else if m.web.is_some() {
                    "补齐原信链接"
                } else {
                    "补齐排版"
                },
                cx,
            ));
            if let Some(p) = preview.filter(|p| p.requested_html && !p.note.is_empty() && !waiting)
            {
                bar = bar.child(text(p.note.clone(), 12., palette().sub).min_w_0());
            }
        }
        bar
    }

    /// 按可用宽度准备布局并兼容旧缓存。
    pub(in crate::ui::view) fn prepare_layout(&mut self) {
        if self.prefer_plain || self.selected_mail().is_none() {
            return;
        }
        let Some(m) = self.selected.and_then(|i| self.mails.get_mut(i)) else {
            return;
        };
        if m.restricted() || matches!(m.folder, Folder::Spam | Folder::Drafts) {
            return;
        }
        if let (Some(doc), Some(body)) = (&m.web, &m.reading)
            && let Some(updated) = self
                .layout_cache
                .get_mut()
                .upgrade(doc, body, m.layout_version)
        {
            m.reading = Some(updated);
            m.layout_version = model::reading::LAYOUT_VERSION;
            drop(self.db.upgrade_layout(m));
        }
    }

    /// 选择正文显示方式并组合相关资源。
    pub(in crate::ui::view) fn reader_body(
        &self,
        m: &Mail,
        width: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let preview = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m));
        let body = preview
            .and_then(|p| p.sources.as_ref())
            .filter(|s| {
                s.web.is_none()
                    || s.web != m.web
                    || m.layout_version != model::reading::LAYOUT_VERSION
            })
            .map(|s| &s.reading)
            .or(m.reading.as_deref());
        let variant = if !self.prefer_plain && !m.restricted() && m.folder != Folder::Spam {
            body.and_then(|b| self.layout_cache.borrow_mut().responsive(b, width as u16))
        } else {
            None
        };
        let body = variant.as_deref().or(body);
        if m.restricted() || matches!(body, Some(Body::Plain)) {
            return self.plain_body(m, cx);
        }
        let mut area = v_flex().w_full().min_w_0().gap_2();
        match body {
            Some(Body::Html(nodes)) => {
                let mut toolbar = self.reading_switch(m, preview, width, cx);
                let mut loaders = std::collections::HashMap::new();
                if self.prefer_plain {
                    return area.child(toolbar).child(self.plain_body(m, cx));
                }
                let mut images = Vec::new();
                if let Some(p) = preview {
                    let items = p.image_items(m);
                    if !items.is_empty() {
                        let token = p.token;
                        let mut loaded = 0;
                        let mut missing = 0;
                        let mut trusted = 0;
                        let mut blocked = 0;
                        for item in &items {
                            let decision = self.content_decision(m, item);
                            if matches!(decision, Decision::Locked | Decision::Block) {
                                blocked += 1;
                                continue;
                            }
                            if !self.busy
                                && p.loading.is_none()
                                && !item.host.is_empty()
                                && (decision == Decision::Ask
                                    || p.inline.attempted.contains(&item.host))
                            {
                                loaders.insert(item.host.clone(), (token, cx.entity().downgrade()));
                            }
                            if decision == Decision::Allow {
                                trusted += 1;
                            }
                            let n = p
                                .pictures
                                .iter()
                                .find(|(i, _)| i.kind == item.kind && i.host == item.host)
                                .map_or(0, |(_, v)| v.len());
                            loaded += n;
                            missing += item.count.saturating_sub(n);
                        }
                        let waiting = p.loading.is_some() || p.inline.queued;
                        let failed = missing > 0
                            && !waiting
                            && items.iter().any(|i| {
                                (p.inline.attempted.contains(&i.host)
                                    || (p.inline.inspected
                                        && p.sources.is_none()
                                        && (p.requested(i)
                                            || self.content_decision(m, i) == Decision::Allow)))
                                    && !p
                                        .pictures
                                        .iter()
                                        .any(|(k, v)| k.host == i.host && v.len() >= i.count)
                            });
                        let status = if waiting {
                            format!("图片加载中 · 已加载 {loaded} 张")
                        } else if failed {
                            format!("已加载 {loaded} 张 · 部分图片未加载")
                        } else if blocked > 0 {
                            format!("已阻止 {blocked} 个来源 · 已加载 {loaded} 张")
                        } else if trusted == items.len() {
                            format!("已信任 {trusted} 个来源 · 已加载 {loaded} 张")
                        } else if loaded > 0 && p.once.is_empty() {
                            format!("已加载 {loaded} 张 · {missing} 张待授权")
                        } else if loaded > 0 {
                            format!(
                                "已加载 {loaded} 张 · 仅本次授权 {} 个来源",
                                p.once.iter().filter(|i| i.kind == Kind::Image).count()
                            )
                        } else {
                            format!("远程图片 · {} 个来源", items.len())
                        };
                        let expanded = p.image_details || p.pending.is_some();
                        let label = if expanded {
                            "收起"
                        } else if failed {
                            "查看并重试"
                        } else if !waiting && missing > 0 && trusted + blocked < items.len() {
                            "加载图片"
                        } else {
                            "管理权限"
                        };
                        let quiet = !waiting
                            && !failed
                            && missing == 0
                            && trusted == items.len()
                            && !expanded;
                        toolbar = toolbar.child(spacer()).child(
                            Button::new("image-access")
                                .small()
                                .ghost()
                                .h(px(28.))
                                .accessibility_label(format!("{status} · {label}"))
                                .tooltip(status.clone())
                                .child(icon(G::ShieldCheck, 14.).text_color(rgb(if quiet {
                                    palette().success
                                } else if blocked > 0 {
                                    palette().star
                                } else {
                                    palette().sub
                                })))
                                .when(!quiet && width > 550., |b| {
                                    b.child(text(status, 12., palette().sub).truncate().min_w_0())
                                })
                                .when(width <= 550. && blocked > 0, |b| {
                                    b.child(text(format!("已阻止 {blocked}"), 12., palette().star))
                                })
                                .when(!quiet, |b| b.child(label))
                                .child(icon(
                                    if expanded {
                                        G::ChevronUp
                                    } else {
                                        G::ChevronDown
                                    },
                                    13.,
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(p) =
                                        this.content_preview.as_mut().filter(|p| p.token == token)
                                    {
                                        p.image_details = !expanded;
                                        p.pending = None;
                                        cx.notify();
                                    }
                                })),
                        );
                        if expanded {
                            for (idx, item) in items.iter().enumerate() {
                                area = area.child(self.image_strip(m, p, item, idx, width, cx));
                            }
                        }
                    }
                    for (item, pictures) in &p.pictures {
                        if item.kind == Kind::Image
                            && p.allowed(item, self.content_decision(m, item))
                        {
                            images.push((item, pictures));
                        }
                    }
                }
                let local = preview
                    .filter(|_| self.local_images_allowed(m))
                    .and_then(|p| p.embedded.as_deref())
                    .unwrap_or_default();
                let translation = self.reading_translation();
                let mut fold = None;
                let mut reader = kit::Reader::new(m, cx).with_window(w);
                let mut options = translation::Options::default();
                let mut prepared =
                    (translation.is_some() || self.reading_zoom != 0).then(|| nodes.to_vec());
                if let Some(result) = prepared.as_mut() {
                    if let Some((map, both)) = &translation {
                        reader = reader.with_labels(translation::labels(nodes, map));
                        options.view = Some(cx.weak_entity());
                        options.version = self.paragraph_version();
                        options.zoom = self.outputs.translation_zoom;
                        options.nav = Some(map.clone());
                        fold = translation::fold(result, self.outputs.expanded_tail);
                        if !both {
                            apply_layout(result, &LayoutStyle::default(), map, options.zoom);
                        }
                    }
                    if self.reading_zoom != 0 {
                        scale_text(result, self.reading_zoom);
                    }
                }
                let nodes = prepared.as_deref().unwrap_or(nodes);
                let (page_width, template) = flow::page_layout(nodes, width);
                let pad = flow::page_inset(page_width, template);
                let page = v_flex()
                    .w(px(page_width))
                    .max_w_full()
                    .flex_shrink_0()
                    .min_w_0()
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(0x202124))
                    .rounded(px(7.))
                    .px(px(pad))
                    .when(!template, |v| v.py(px(22.)));
                let content = render_nodes(
                    nodes,
                    &LayoutStyle::default(),
                    &mut Resources {
                        loaders,
                        load_id: 0,
                        pending: preview.is_some_and(|p| p.loading.is_some() || p.inline.queued),
                        images: &images,
                        local,
                        reader: Some(reader),
                        options,
                        bilingual: translation.and_then(|(map, both)| both.then_some(map)),
                    },
                    page,
                    Some((page_width - pad * 2.).max(1.)),
                    Flow::Normal,
                );
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(toolbar)
                    .child(area)
                    .child(v_flex().w_full().min_w_0().items_center().child(content))
                    .when_some(fold, |e, name| {
                        let expanded = self.outputs.expanded_tail;
                        e.child(h_flex().child(self.button(
                            "toggle-tail",
                            if expanded {
                                G::ChevronUp
                            } else {
                                G::ChevronDown
                            },
                            match (name, expanded) {
                                ("历史引用", true) => "收起历史引用",
                                ("历史引用", _) => "展开历史引用",
                                (_, true) => "收起订阅页脚",
                                _ => "展开订阅页脚",
                            },
                            A::Output(OutputOp::ToggleFold),
                            cx,
                        )))
                    })
            }
            Some(Body::Fallback) => area
                .child(text("无法安全还原排版，已显示纯文本。", 12., palette().sub))
                .child(self.plain_body(m, cx)),
            None if owl_app::link::Location::original(&m.id).is_some() => {
                let waiting = preview.is_some_and(|p| p.loading.is_some());
                let note = preview
                    .filter(|p| p.requested_html)
                    .map(|p| p.note.as_str())
                    .unwrap_or("旧缓存仅含纯文本，可从邮箱只读获取原信。");
                area.child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            text(note.to_owned(), 12., palette().sub)
                                .flex_1()
                                .min_w(px(140.)),
                        )
                        .child(self.read_original_button(
                            m,
                            waiting,
                            if waiting {
                                "读取中…"
                            } else {
                                "读取 HTML"
                            },
                            cx,
                        )),
                )
                .child(self.plain_body(m, cx))
            }
            _ => self.plain_body(m, cx),
        }
    }
}

/// 写信和阅读复用表格、分栏、图片约束。预览只能使用本机内嵌资源。
pub(in crate::ui) fn preview_nodes(
    nodes: &[Node],
    pics: &[(usize, Arc<Image>)],
    width: Option<f32>,
) -> Div {
    render_nodes(
        nodes,
        &LayoutStyle::default(),
        &mut Resources {
            local: pics,
            ..Default::default()
        },
        v_flex().w_full().min_w_0(),
        width,
        Flow::Normal,
    )
}

/// 只从已成功解析的图片准备引用副本。
fn quote_images(
    nodes: &mut [Node],
    lookup: &impl Fn(&ImageSource, usize) -> Option<Arc<Image>>,
    files: &mut Vec<File>,
    used: &mut usize,
    ids: &mut HashMap<usize, usize>,
) -> bool {
    let mut missing = false;
    for n in nodes {
        match n {
            Node::Group(_, _, children) => {
                missing |= quote_images(children, lookup, files, used, ids)
            }
            Node::Image {
                source, index, alt, ..
            } => {
                let slot = lookup(source, *index).and_then(|pic| {
                    let id = Arc::as_ptr(&pic) as usize;
                    if let Some(index) = ids.get(&id) {
                        return Some(*index);
                    }
                    if ids.len() >= 12
                        || pic.bytes().len() > protocol::MAX_BYTES.saturating_sub(*used)
                    {
                        return None;
                    }
                    *used += pic.bytes().len();
                    let pos = files.len();
                    files.push(File::new(
                        &format!("image-{}.png", pos + 1),
                        pic.bytes().to_vec(),
                    ));
                    ids.insert(id, pos);
                    Some(pos)
                });
                if let Some(slot) = slot {
                    *source = ImageSource::Embedded;
                    *index = slot;
                } else {
                    missing = true;
                    *n = rich::line(if alt.is_empty() {
                        "[原图未附带]".into()
                    } else {
                        format!("[原图未附带 · {alt}]")
                    });
                }
            }
            _ => (),
        }
    }
    missing
}

impl Owl {
    /// 创建保留原信结构的回复或转发。
    pub(in crate::ui) fn respond_with_layout(
        &mut self,
        m: Mail,
        forward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(&m));
        let mut slots = vec![];
        if self.local_images_allowed(&m)
            && p.is_none_or(|p| p.embedded.is_none())
            && let Some(Body::Html(nodes)) = p
                .and_then(|p| p.sources.as_ref())
                .map(|s| &s.reading)
                .or(m.reading.as_deref())
        {
            local_slots(nodes, &mut slots);
        }
        // 在纯文本模式或预览尚未完成时，仅从本地读取内嵌图，不触发网络加载。
        if slots.is_empty() {
            self.finish_response(&m, forward, &[], w, cx);
            return;
        }
        let job = load_slots(self.db.clone(), &self.runtime, &m, slots);
        self.busy = true;
        self.status = "正在准备原信内嵌图片…".into();
        cx.spawn_in(w, async move |this, cx| {
            let pics = job
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(i, b)| (i, Arc::new(Image::from_bytes(ImageFormat::Png, b))))
                .collect::<Vec<_>>();
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                if let Some(current) = this
                    .mails
                    .iter()
                    .find(|x| x.id == m.id && x.owner == m.owner)
                    .cloned()
                {
                    this.finish_response(&current, forward, &pics, w, cx);
                } else {
                    this.status = "原邮件已不可用".into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// 完成引用准备后进入写信状态。
    fn finish_response(
        &mut self,
        m: &Mail,
        forward: bool,
        pics: &[(usize, Arc<Image>)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(a) = self.profiles.owner(m) else {
            return;
        };
        let mut draft = owl_app::tools::respond(m, a, forward);
        let missing = self.quote_original(m, &mut draft, pics);
        self.start_edit(draft, w, cx);
        if missing {
            self.status = "部分原图未加载、受限或超出上限，将仅发送占位文字。".into();
        }
    }
    /// 从已确认的原始内容构造引文。
    fn quote_original(&self, m: &Mail, draft: &mut Mail, local: &[(usize, Arc<Image>)]) -> bool {
        if m.restricted() || m.folder == Folder::Spam {
            return false;
        }
        let p = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m));
        let body = p
            .and_then(|p| p.sources.as_ref())
            .map(|s| &s.reading)
            .or(m.reading.as_deref());
        let Some(Body::Html(nodes)) = body else {
            return false;
        };
        let mut nodes = nodes.clone();
        // 转发保留普通附件，原始 CID 不再重复作为附件发出。
        let mut slots = vec![];
        local_slots(&nodes, &mut slots);
        draft.files.retain(|f| {
            !slots
                .iter()
                .any(|&i| m.files.get(i).is_some_and(|x| x.id == f.id))
        });
        let mut used = draft.files.iter().map(|f| f.len).sum();
        let lookup = |source: &ImageSource, index: usize| {
            let pics = match source {
                ImageSource::Embedded if self.local_images_allowed(m) => {
                    p.and_then(|p| p.embedded.as_deref()).unwrap_or(local)
                }
                ImageSource::Remote(host) => {
                    let p = p?;
                    &p.pictures
                        .iter()
                        .find(|(item, _)| {
                            item.kind == Kind::Image
                                && &item.host == host
                                && p.allowed(item, self.content_decision(m, item))
                        })?
                        .1
                }
                _ => return None,
            };
            pics.iter()
                .find(|(i, _)| *i == index)
                .map(|(_, pic)| pic.clone())
        };
        let missing = quote_images(
            &mut nodes,
            &lookup,
            &mut draft.files,
            &mut used,
            &mut HashMap::new(),
        );
        let header = format!(
            "-------- 原邮件 --------\n发件人：{}\n主题：{}\n\n",
            m.from,
            m.title()
        );
        nodes.insert(0, rich::line(header));
        draft.reading = Some(Arc::new(Body::Html(vec![Node::Group(
            Block::Quote,
            LayoutStyle::default(),
            nodes,
        )])));
        missing
    }
}

/// 为排版回归构造可控的邮件内容。
#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub fn visual_mail(
    html: &str,
    width: f32,
    window: &Window,
    click: Arc<std::sync::atomic::AtomicUsize>,
) -> Div {
    use gpui_kit::base::ElementExt;
    let raw = format!(
        "Message-ID: <visual@example.invalid>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    let doc = Sources::local(raw.as_bytes(), "visual@example.invalid", |_| None).unwrap();
    let Body::Html(nodes) = doc.reading else {
        panic!("invalid fixture")
    };
    let icon = Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../../../../assets/owl-icon.png").to_vec(),
    ));
    let source = Item::new(Kind::Image, "example.invalid");
    let pictures = vec![(0, icon.clone()), (1, icon)];
    let mut resources = Resources {
        loaders: Default::default(),
        load_id: 0,
        pending: false,
        images: &[(&source, &pictures)],
        local: &[],
        reader: Some(kit::Reader::fixture(window, click)),
        options: Default::default(),
        bilingual: html.contains("<!-- paired -->").then(|| {
            crate::ai::TranslatedLayout::new([
                ("产品更新", "Product update"),
                (
                    "请在下周五前核对账单。",
                    "Please check the invoice by next Friday.",
                ),
                ("项目", "Item"),
                ("发货时间", "Delivery date"),
                ("明天上午", "Tomorrow morning"),
            ])
        }),
    };
    let body = render_nodes(
        &nodes,
        &LayoutStyle::default(),
        &mut resources,
        v_flex().w_full().min_w_0(),
        Some(width),
        Flow::Normal,
    );
    div()
        .w_full()
        .child(body.contain_text_selection("test-reader"))
}

#[cfg(test)]
mod tests {
    use super::{Arc, File, HashMap, Image, ImageFormat, ImageSource, Node, quote_images};
    /// 仅已解析的图片生成独立内嵌副本。
    #[test]
    fn only_resolved_images_become_unique_inline_copies() {
        let make = |index| Node::Image {
            source: ImageSource::Remote("example.invalid".into()),
            index,
            width: None,
            height: None,
            alt: String::new(),
        };
        let mut nodes = vec![make(0), make(1), make(0)];
        let mut files = vec![File::new("regular", vec![1])];
        let pic = Arc::new(Image::from_bytes(ImageFormat::Png, vec![2, 3]));
        let mut used = 1;
        assert!(quote_images(
            &mut nodes,
            &|_, i| (i == 0).then(|| pic.clone()),
            &mut files,
            &mut used,
            &mut HashMap::new()
        ));
        assert_eq!(used, 3);
        assert_eq!(files.len(), 2);
        assert!(matches!(
            nodes[0],
            Node::Image {
                source: ImageSource::Embedded,
                index: 1,
                ..
            }
        ));
        assert!(matches!(nodes[1], Node::Line(_)));
        assert!(matches!(
            nodes[2],
            Node::Image {
                source: ImageSource::Embedded,
                index: 1,
                ..
            }
        ));
    }
}
