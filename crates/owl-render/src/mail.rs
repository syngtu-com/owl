//! HTML 阅读只消费受限的排版树。控件和图片授权始终由 Owl 绘制。
//! @author Andersen
use super::*;
pub mod flow;
pub mod kit;
mod prose;
mod table;
pub mod translation;
use owl_core::safety::content::Item;
/// 按原信序号索引的已核准图片。
pub type Pictures = Vec<(usize, Arc<Image>)>;
/// 仅请求宿主核验并加载指定来源。
pub type Request = std::rc::Rc<dyn Fn(&str, &mut App)>;
use document::family;
use flow::Flow;
use model::reading::{Align, Block, Node, Run, Style as LayoutStyle, Width};
use model::reading::{ImageSource, Placement};

/// 把受限的布局属性应用到阅读容器。
pub fn apply_layout(
    nodes: &mut [Node],
    style: &LayoutStyle,
    layout: &dyn translation::Translation,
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
pub fn scale_text(nodes: &mut [Node], step: i8) {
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
    if let Some(c) = s.background {
        view = view.bg(rgb(c));
    }
    if let Some(e) = s.effects() {
        if let Some((a, b, angle)) = e.gradient {
            view = view.bg(linear_gradient(
                f32::from(angle),
                linear_color_stop(rgb(a), 0.),
                linear_color_stop(rgb(b), 1.),
            ));
        }
        if let Some((x, y, blur, c)) = e.shadow {
            view = view.shadow(vec![BoxShadow {
                offset: point(px(x.into()), px(y.into())),
                blur_radius: px(blur.into()),
                spread_radius: px(0.),
                color: rgba((c << 8) | 52).into(),
                inset: false,
            }]);
        }
        if let Some([a, b, c, d]) = e.corners {
            view = view
                .rounded_tl(px(a.into()))
                .rounded_tr(px(b.into()))
                .rounded_br(px(c.into()))
                .rounded_bl(px(d.into()))
                .overflow_hidden();
        }
        if e.bottom && matches!(kind, Block::Cell(_)) {
            view = view.justify_end();
        }
        if !e.collapse {
            match kind {
                Block::Row => view = view.gap_x(px(e.spacing[0].into())),
                Block::Table => view = view.gap_y(px(e.spacing[1].into())),
                _ => {}
            }
        }
    }
    view.when_some(s.border, |v, c| v.border_1().border_color(rgb(c)))
        .when_some(s.left_accent, |v, c| {
            v.border_l(px(3.)).border_color(rgb(c))
        })
        .when(kind == Block::Table && s.radius > 0, |v| {
            v.overflow_hidden()
        })
        .when(
            s.radius > 0 && s.effects().is_none_or(|e| e.corners.is_none()),
            |v| v.rounded(px(s.radius as f32)),
        )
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
pub fn picture(image: &Arc<Image>, width: Option<Width>, height: Option<u16>) -> Div {
    // 输入仅为经预算限制并重新编码的 PNG 或 GIF。按实际像素比例缩放，限制占用高度。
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
    if let Some(bytes) = image.bytes().get(..10).filter(|b| b.starts_with(b"GIF8")) {
        return (
            f32::from(u16::from_le_bytes([bytes[6], bytes[7]]).max(1)),
            f32::from(u16::from_le_bytes([bytes[8], bytes[9]]).max(1)),
        );
    }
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
pub struct Resources<'a> {
    /// 按加载标识索引图片处理状态。
    pub loaders: std::collections::HashMap<String, Request>,
    /// 区分不同的异步加载请求。
    pub load_id: usize,
    /// 尚未完成解析或载入的资源。
    pub pending: bool,
    /// 已获准访问的外部图片。
    pub images: &'a [(&'a Item, &'a Pictures)],
    /// 内嵌在邮件中的本地图片。
    pub local: &'a [(usize, Arc<Image>)],
    /// 为当前邮件提供可选中文本的阅读器。
    pub reader: Option<kit::Reader>,
    /// 双语阅读用的对齐译文。
    pub bilingual: Option<std::rc::Rc<dyn translation::Translation>>,
    /// 缩放和段落操作偏好。
    pub options: translation::Options,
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
    layout: &dyn translation::Translation,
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
pub fn render_nodes(
    nodes: &[Node],
    style: &LayoutStyle,
    resources: &mut Resources,
    mut parent: Div,
    available_width: Option<f32>,
    mode: Flow,
) -> Div {
    // 背景只占原容器面积，授权缺失时沿用原有底色，绝不改变正文或点击位置。
    let nodes = if style.effects().is_some_and(|e| e.backdrop)
        && let [Node::Image { source, index, .. }, rest @ ..] = nodes
    {
        if let Some(image) = resources.picture(source, *index) {
            parent = parent.relative().overflow_hidden().child(
                img(image.clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        rest
    } else {
        nodes
    };
    if mode == Flow::Normal
        && resources.reader.is_some()
        && let Some(width) = available_width
        && let Some(grid) = table::merged(nodes, width)
    {
        return grid.render(resources, parent, width);
    }
    let available_width = if matches!(mode, Flow::Table(_)) {
        let gap = style.effects().map_or(0, |e| e.spacing[0]);
        available_width.map(|w| (w - f32::from(gap) * nodes.len().saturating_sub(1) as f32).max(1.))
    } else {
        available_width
    };
    let columns = nodes.iter().map(span).sum::<usize>().max(1);
    let tracks = match available_width {
        Some(w) if mode == Flow::Normal => {
            resources.reader.as_ref().map_or_else(Vec::new, |reader| {
                table::tracks(nodes, w, |r| reader.label_width(r))
            })
        }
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
                        if let Some(layout) = resources.bilingual.as_deref() {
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
                    // 使用 Kit 控件接管完整点击区域，仅接收有唯一原信槽位的单个标签。
                    if matches!(mode, Flow::Normal | Flow::Columns | Flow::Stacked)
                        && *kind == Block::Section
                        && resources.bilingual.is_none()
                        && (format.background.is_some()
                            || format.border.is_some()
                            || format.effects().is_some_and(|e| e.gradient.is_some()))
                        && (format.padding != [0; 4]
                            || format.layout.as_deref().is_some_and(|l| l.inline))
                        && let [Node::Line(runs)] = children.as_slice()
                        && let [r] = runs.as_slice()
                        && let Some(slot) = r.anchor
                        && !r.text.trim().is_empty()
                        && !r.text.contains(['\r', '\n'])
                        && r.text.len() <= 512
                        && let Some(reader) = resources.reader.as_mut()
                    {
                        parent =
                            parent.child(reader.action_link(slot, r, format, container, width));
                        continue;
                    }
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
                        .overflow_hidden()
                        .when(
                            matches!(
                                children.first(),
                                Some(Node::Image {
                                    width: Some(Width::Px(2..=64)),
                                    ..
                                })
                            ),
                            |v| v.justify_center(),
                        );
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
                } else if let Some(Width::Px(w @ 2..=64)) = *width
                    && height.is_none_or(|h| h <= 64)
                    && (nodes.len() == 1
                        || alt.is_empty()
                        || w <= 24
                        || matches!(
                            nodes,
                            [Node::Image { .. }, Node::Group(Block::Paragraph, _, _), ..]
                        ))
                {
                    // 小图用固定占位，避免授权控件撑开状态列。统一加载入口仍在正文工具条。
                    resources.load_id += 1;
                    let h = height.unwrap_or(w).max(2);
                    div()
                        .w(px(w as f32))
                        .max_w_full()
                        .h(px(h as f32))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .items_center()
                        .overflow_hidden()
                        .rounded_sm()
                        .bg(rgb(0xf0f2f5))
                        .child(
                            div()
                                .id(("mail-icon", resources.load_id))
                                .aria_label(format!("未加载图片 {alt}"))
                                .child(
                                    icon(G::Image, f32::from(w.min(h).min(16)))
                                        .text_color(rgb(0x65748a)),
                                ),
                        )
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
                    && let Some(request) = resources.loaders.get(host).cloned()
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
                                    request(&host, cx);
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

/// 写信和阅读复用表格、分栏、图片约束。预览只能使用本机内嵌资源。
pub fn preview_nodes(nodes: &[Node], pics: &[(usize, Arc<Image>)], width: Option<f32>) -> Div {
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
