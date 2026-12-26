//! 将安全排版树的相邻分栏组合成一行，不改变正文、图片序号或授权。
//! @author Andersen
use super::*;

/// 原信内容区域的排列策略。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow<'a> {
    /// 普通纵向正文。
    Normal,
    /// 带项目标记的条目。
    List,
    /// 按单元格对齐的内容。
    Table(&'a [f32]),
    /// 同行排列多个内容区。
    Columns,
    /// 宽度不足时依次纵向显示。
    Stacked,
    /// 连续图片组成的区域。
    Pictures,
}

/// 根据固定宽度或百分比计算实际占用。
pub(super) fn extent(width: Option<Width>, available: f32) -> f32 {
    match width {
        Some(Width::Px(px)) => available.min(px as f32),
        Some(Width::Percent(p)) => available * p as f32 / 100.,
        None => available,
    }
}

/// 检查节点及其后代是否含有图片。
fn has_image(node: &Node) -> bool {
    match node {
        Node::Image { .. } => true,
        Node::Group(_, _, nodes) => nodes.iter().any(has_image),
        _ => false,
    }
}

/// 由短链接组成的行应当按词组换行，不能把每个链接当作等宽正文栏。
pub(super) fn inline_links(nodes: &[Node]) -> Option<Vec<&Run>> {
    if !(3..=12).contains(&nodes.len()) {
        return None;
    }
    nodes
        .iter()
        .map(|n| {
            let Node::Group(Block::Section, s, c) = n else {
                return None;
            };
            let [Node::Line(runs)] = c.as_slice() else {
                return None;
            };
            let [r] = runs.as_slice() else { return None };
            (s.width.is_none()
                && s.background.is_none()
                && s.layout.as_ref().is_some_and(|l| l.inline)
                && r.anchor.is_some()
                && (1..=12).contains(&r.text.trim().chars().count())
                && r.font.size <= 16
                && !r.text.contains('\n'))
            .then_some(r)
        })
        .collect()
}

/// 判断连续内容是否可作为图集排列。
pub(super) fn gallery(nodes: &[Node]) -> bool {
    (2..=4).contains(&nodes.len())
        && nodes.iter().all(|node| {
            matches!(node, Node::Group(Block::Section,s,c)
            if matches!(s.width, Some(Width::Percent(1..=50)))
                && matches!(c.as_slice(),[Node::Image{..}]))
        })
}

/// 仅在原信明确的横向容器内组合插图和文案。窄栏继续使用上下排列。
pub(super) fn media_card(
    nodes: &[Node],
    s: &LayoutStyle,
    available: f32,
) -> Option<(usize, f32, f32)> {
    let layout = s.layout.as_deref()?;
    if !layout.horizontal || layout.column || nodes.len() != 2 {
        return None;
    }
    let index = usize::from(!matches!(nodes[0], Node::Image { .. }));
    let Node::Image { width, .. } = &nodes[index] else {
        return None;
    };
    if !matches!(
        &nodes[1 - index],
        Node::Group(Block::Section | Block::Paragraph, _, _) | Node::Line(_)
    ) {
        return None;
    }
    let image = match width {
        Some(Width::Px(n)) if *n > 72 => f32::from(*n),
        Some(Width::Percent(n @ 1..=50)) => available * f32::from(*n) / 100.,
        _ => return None,
    };
    let gap = f32::from(layout.gap);
    (available - image - gap >= 224.).then_some((index, image, gap))
}

/// 识别可并排展示的媒体组合。
pub(super) fn media_pair(nodes: &[Node]) -> bool {
    matches!(nodes,[Node::Group(Block::Section,_,_), Node::Group(Block::Section,s,c)]
        if matches!(s.width, Some(Width::Percent(1..=40))) && gallery(c))
}

/// 计算图片所在栏的可用宽度。
pub(super) fn image_column_width(nodes: &[Node], available: f32, mode: Flow) -> f32 {
    let Some(Node::Group(_, style, _)) = nodes.last() else {
        return available;
    };
    if mode == Flow::Stacked {
        available.min(230.)
    } else {
        extent(style.width, available)
            .max(180.)
            .min(available * 0.4)
    }
}

/// 根据当前结构与空间选择排列策略。
pub(super) fn band(
    nodes: &[Node],
    style: &LayoutStyle,
    available: f32,
) -> Option<(usize, Flow<'static>)> {
    let layout = style.layout.as_deref();
    if nodes.len() < 2 || layout.is_some_and(|l| l.column) {
        return None;
    }
    let flex = layout.is_some_and(|l| l.horizontal);
    if flex || matches!(style.width, Some(Width::Percent(1..=40))) {
        let count = nodes
            .iter()
            .take(4)
            .take_while(|n| matches!(n, Node::Image { .. }))
            .count();
        if count >= 2 {
            return Some((count, Flow::Pictures));
        }
    }
    let mut total = 0;
    let mut fixed_width = 0.;
    let mut count = 0;
    let mut inline = true;
    let mut legacy = true;
    // 老缓存仅保留百分比。只在图文分栏的宽度互补时推断，不能吞掉下一段。
    for node in nodes.iter().take(12) {
        let Node::Group(Block::Section, s, _) = node else {
            break;
        };
        let l = s.layout.as_deref();
        let explicit = flex || l.is_some_and(|l| l.inline);
        let percent = match s.width {
            Some(Width::Percent(n)) => u16::from(n),
            _ => 0,
        };
        if !explicit && (percent == 0 || percent == 100 || l.is_some_and(|l| l.block)) {
            break;
        }
        if total + percent > 100 {
            break;
        }
        if let Some(Width::Px(w)) = s.width {
            fixed_width += f32::from(w).min(extent(l.and_then(|l| l.max_width), available));
        }
        inline &= explicit;
        legacy &= percent > 0;
        total += percent;
        count += 1;
    }
    if count < 2 || !(inline || legacy && total >= 85 && nodes[..count].iter().any(has_image)) {
        return None;
    }
    // 混合百分比、固定宽度和间距时，保留容器可容纳的并排布局。
    let gap = f32::from(layout.map_or(0, |l| l.gap)) * (count - 1) as f32;
    // 小型图片组常被嵌在窄侧栏中，整组随外层折行，内部仍按图片比例并排。
    let set = &nodes[..count];
    let stacked = (available < 460. && (total > 0 || count <= 2) && !gallery(set))
        || (available < 570. && media_pair(set))
        || (available < 640. && masthead(set))
        || (fixed_width > 0.
            && fixed_width + gap + available * f32::from(total) / 100. > available);
    Some((
        count,
        if stacked {
            Flow::Stacked
        } else {
            Flow::Columns
        },
    ))
}

/// 判断块级子项是否整体居中。
pub(super) fn centered_blocks(children: &[Node]) -> bool {
    !children.is_empty()
        && children
            .iter()
            .all(|n| matches!(n,Node::Group(_,s,_) if s.align==Align::Center))
}

/// 识别需要限制整体宽度的邮件模板。
pub(super) fn template(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| {
        matches!(n, Node::Group(Block::Section, s, c)
        if band(c,s,1200.).is_some() || template(c))
    })
}

/// 为当前排列方式建立容器。
pub(super) fn band_view(flow: Flow, s: &LayoutStyle) -> Div {
    let l = s.layout.as_deref();
    let gap = l.map_or(0, |l| l.gap);
    let view = match flow {
        Flow::Stacked => v_flex().gap(px(gap.max(12) as f32)),
        Flow::Pictures => h_flex()
            .items_start()
            .max_w(px(300.))
            .gap(px(gap.max(5) as f32)),
        _ => h_flex().justify_between().gap(px(gap as f32)).when(
            s.background.is_some() && !l.is_some_and(|l| l.middle),
            |v| v.items_start(),
        ),
    };
    let view = match l {
        Some(l) if l.horizontal && flow == Flow::Columns => flex_alignment(view, l),
        _ => view,
    };
    view.w_full().min_w_0().flex_shrink_0()
}

use crate::model::reading::navigation_labels as labels;

/// 判断当前结构是否具有模板页头特征。
pub(super) fn masthead(nodes: &[Node]) -> bool {
    matches!(nodes,[Node::Group(Block::Section,_,left),Node::Group(Block::Section,s,right)]
        if matches!(left.as_slice(),[Node::Image{..}]) && (matches!(right.as_slice(),[Node::Line(r)] if labels(r,s).is_some()) || inline_links(right).is_some()))
}

/// 按可用宽度组织可独立点击的导航项。
pub(super) fn navigation(
    links: Vec<&Run>,
    s: &LayoutStyle,
    width: f32,
    reader: &mut kit::Reader,
    options: &translation::Options,
    both: bool,
) -> Div {
    let mut translated: Vec<_> = links.iter().map(|r| (*r).clone()).collect();
    if let Some(map) = &options.nav
        && map.apply(&mut translated)
    {
        translation::scale(&mut translated, options.zoom)
    }
    let sizes: Vec<_> = translated
        .iter()
        .zip(&links)
        .map(|(r, original)| {
            let w = reader.label_width(r);
            if both {
                w.max(reader.label_width(original))
            } else {
                w
            }
        })
        .collect();
    let rows = nav_rows(&sizes, width);
    let multiple = rows.len() > 1;
    let mut nav = v_flex().min_w_0().w_full().gap_2();
    for range in rows {
        let spare = width - sizes[range.clone()].iter().sum::<f32>();
        let gap = (width * 0.065)
            .min(spare / range.len().saturating_sub(1).max(1) as f32)
            .clamp(0., 56.);
        let mut row = h_flex()
            .gap_x(px(gap))
            .w_full()
            .min_w_0()
            .when(multiple, |r| r.justify_center());
        for i in range {
            let mut item = v_flex().min_w_0().gap_1();
            if both && translated[i].text != links[i].text {
                item = item.child(reader.nav_item(links[i], s));
            }
            row = row.child(
                item.child(reader.nav_item(&translated[i], s))
                    .w(px(sizes[i]))
                    .max_w_full()
                    .flex_shrink_0(),
            );
        }
        nav = nav.child(row);
    }
    nav
}

/// 在至多十二个短项目之间选断行，先最少行数，再平衡各行剩余宽度。
fn nav_rows(sizes: &[f32], width: f32) -> Vec<std::ops::Range<usize>> {
    let n = sizes.len();
    let mut best = vec![(usize::MAX, f32::INFINITY, n); n + 1];
    best[n] = (0, 0., n);
    for i in (0..n).rev() {
        let mut used = 0.;
        for j in i..n {
            used += sizes[j] + if j == i { 0. } else { 10. };
            if used > width && j != i {
                break;
            }
            let (lines, cost, _) = best[j + 1];
            let candidate = (lines + 1, cost + (width - used).powi(2), j + 1);
            if candidate < best[i] {
                best[i] = candidate;
            }
        }
    }
    let mut i = 0;
    let mut out = Vec::new();
    while i < n {
        let end = best[i].2;
        out.push(i..end);
        i = end;
    }
    out
}
/// 为缺少新布局信息的历史导航恢复排列。
pub(super) fn legacy_navigation(
    runs: &[Run],
    s: &LayoutStyle,
    width: f32,
    reader: &mut kit::Reader,
    options: &translation::Options,
    both: bool,
) -> Option<Div> {
    Some(navigation(
        labels(runs, s)?,
        s,
        width,
        reader,
        options,
        both,
    ))
}

/// 只沿单一外层容器寻找模板宽度。内嵌表格、签名和并排栏的尺寸不能决定整封邮件的宽度。
fn outer_width(mut nodes: &[Node]) -> Option<u16> {
    while let [Node::Group(Block::Section | Block::Table, style, children)] = nodes {
        let layout = style.layout.as_deref();
        let fixed = [style.width, layout.and_then(|l| l.max_width)]
            .into_iter()
            .filter_map(|w| match w {
                Some(Width::Px(n)) => Some(n),
                _ => None,
            })
            .min();
        if fixed.is_some() {
            return fixed;
        }
        if matches!(style.width, Some(Width::Percent(0..=99)))
            || style.padding != [0; 4]
            || layout.is_some_and(|l| l.padding_percent != [0; 4] || l.margin != [0; 4])
        {
            break;
        }
        nodes = children;
    }
    None
}

/// 模板已在正文或第一层单元格提供左右留白时，不再从声明宽度内重复扣除纸面边距。
pub fn has_inset(mut nodes: &[Node]) -> bool {
    while let [
        Node::Group(Block::Section | Block::Table | Block::Row | Block::Cell(1), s, children),
    ] = nodes
    {
        if s.padding[1] >= 8 && s.padding[3] >= 8 {
            return true;
        }
        if s.layout
            .as_deref()
            .is_some_and(|l| l.padding_percent[1] > 0 && l.padding_percent[3] > 0)
        {
            return true;
        }
        nodes = children;
    }
    false
}

/// 纸面统一留边，背景、表格、图文和正文共用同一内容宽度。
pub fn page_inset(width: f32, template: bool) -> f32 {
    let pad = if template {
        (width * 0.025).clamp(8., 24.)
    } else {
        (width * 0.05).clamp(14., 36.)
    };
    pad.min(((width - 1.) / 2.).max(0.))
}

/// 先扣除所有间隔，再分配固定列、百分比列和弹性列。
/// 将同一结果用于外层 GPUI 容器和内部文字测量，避免由布局引擎再次压缩。
pub(super) fn column_widths(nodes: &[Node], width: f32, gap: f32) -> Vec<f32> {
    let usable = (width - gap * nodes.len().saturating_sub(1) as f32).max(0.);
    let mut fixed = 0.;
    let mut percent = 0.;
    let mut auto = 0;
    let sizes = nodes
        .iter()
        .map(|node| {
            let Node::Group(_, style, _) = node else {
                return None;
            };
            match style.width {
                Some(Width::Px(n)) => {
                    let size = f32::from(n).min(extent(
                        style.layout.as_deref().and_then(|l| l.max_width),
                        usable,
                    ));
                    fixed += size;
                    Some((size, true))
                }
                Some(Width::Percent(n)) => {
                    let size = f32::from(n) * usable / 100.;
                    percent += size;
                    Some((size, false))
                }
                None => {
                    auto += 1;
                    None
                }
            }
        })
        .collect::<Vec<_>>();
    let rest = (usable - fixed).max(0.);
    sizes
        .into_iter()
        .map(|size| match size {
            Some((w, true)) => w * (usable / fixed.max(1.)).min(1.),
            Some((w, false)) => w * (rest / percent.max(1.)).min(1.),
            None => (rest - percent).max(0.) / auto.max(1) as f32,
        })
        .collect()
}

/// 返回实际纸面宽度和是否沿用模板自身留白。窄栏重排正文，字号不随宽度缩小。
pub fn page_layout(nodes: &[Node], available: f32) -> (f32, bool) {
    let declared = outer_width(nodes).filter(|n| *n >= 320);
    let limit = declared.map_or(1200., |n| f32::from(n.min(1600)));
    (
        available.clamp(1., limit),
        declared.is_some() || template(nodes),
    )
}

#[cfg(test)]
mod tests {
    use super::{Block, Flow, ImageSource, LayoutStyle, Node, Width, band, page_layout};

    /// 创建带占位来源的测试图片。
    fn image() -> Node {
        Node::Image {
            source: ImageSource::Embedded,
            index: 0,
            width: None,
            height: None,
            alt: String::new(),
        }
    }
    /// 构造指定宽度的测试内容栏。
    fn column(w: u8, children: Vec<Node>) -> Node {
        Node::Group(
            Block::Section,
            LayoutStyle {
                width: Some(Width::Percent(w)),
                ..Default::default()
            },
            children,
        )
    }
    /// 遇到通栏节点或窄屏时结束旧式分栏。
    #[test]
    fn legacy_columns_stop_at_full_width_and_stack_on_small_screens() {
        let s = LayoutStyle::default();
        let nodes = [
            column(80, vec![]),
            column(20, vec![image(), image()]),
            column(100, vec![]),
        ];
        assert_eq!(band(&nodes, &s, 1000.), Some((2, Flow::Columns)));
        assert_eq!(band(&nodes, &s, 390.), Some((2, Flow::Stacked)));
        let Node::Group(_, s, pics) = &nodes[1] else {
            panic!()
        };
        assert_eq!(band(pics, s, 160.), Some((2, Flow::Pictures)));
    }
    /// 显式样式和普通段落采用不同的布局依据。
    #[test]
    fn explicit_css_and_ordinary_paragraphs_do_not_share_heuristics() {
        let mut s = LayoutStyle::default();
        let nodes = [column(50, vec![]), column(50, vec![])];
        assert_eq!(band(&nodes, &s, 800.), None);
        s.layout_mut().horizontal = true;
        assert_eq!(band(&nodes, &s, 800.), Some((2, Flow::Columns)));
        s.layout_mut().column = true;
        assert_eq!(band(&nodes, &s, 800.), None);
        assert_eq!(
            band(&[image(), image()], &LayoutStyle::default(), 800.),
            None
        );
    }
    /// 创建指定固定宽度的布局样例。
    fn fixed(w: u16, children: Vec<Node>) -> Node {
        Node::Group(
            Block::Section,
            LayoutStyle {
                width: Some(Width::Px(w)),
                ..Default::default()
            },
            children,
        )
    }

    /// 固定栏与间距无法同时放下时改为换行。
    #[test]
    fn fixed_columns_reflow_when_gap_no_longer_fits() {
        let mut style = LayoutStyle::default();
        style.layout_mut().horizontal = true;
        style.layout_mut().gap = 16;
        let nodes = [fixed(300, vec![]), fixed(300, vec![])];
        assert_eq!(band(&nodes, &style, 616.), Some((2, Flow::Columns)));
        assert_eq!(band(&nodes, &style, 610.), Some((2, Flow::Stacked)));
        assert_eq!(band(&nodes, &style, 390.), Some((2, Flow::Stacked)));
    }

    /// 扩大阅读区后恢复原信标称宽度。
    #[test]
    fn html_fits_the_pane_and_restores_nominal_width_when_expanded() {
        let doc = [fixed(1200, vec![fixed(1600, vec![])])];
        for width in [1440., 700., 390., 322., 1200., 1800.] {
            assert_eq!(page_layout(&doc, width), (width.min(1200.), true));
        }
        assert_eq!(page_layout(&[fixed(600, vec![])], 950.), (600., true));
        assert_eq!(page_layout(&[fixed(1440, vec![])], 1800.), (1440., true));
    }

    /// 模板上限只约束整页而不取签名或单元格宽度。
    #[test]
    fn full_width_wrapper_honors_template_cap_but_not_signature_or_cell_widths() {
        let mut style = LayoutStyle {
            width: Some(Width::Px(960)),
            ..Default::default()
        };
        style.layout_mut().max_width = Some(Width::Px(640));
        let table = Node::Group(Block::Table, style, vec![]);
        let doc = [column(100, vec![table])];
        assert_eq!(page_layout(&doc, 900.), (640., true));
        assert_eq!(page_layout(&doc, 350.), (350., true));
        let mixed = [Node::Divider, fixed(360, vec![])];
        assert_eq!(page_layout(&mixed, 900.), (900., false));
        assert_eq!(page_layout(&[fixed(80, vec![])], 900.), (900., false));
        assert_eq!(
            page_layout(&[column(50, vec![fixed(400, vec![])])], 850.),
            (850., false)
        );
    }

    /// 窄图片栏内的链接卡片仍然成组显示。
    #[test]
    fn narrow_media_column_keeps_linked_tiles_together() {
        let tiles = vec![column(45, vec![image()]), column(45, vec![image()])];
        let nodes = [column(80, vec![]), column(20, tiles.clone())];
        let s = LayoutStyle::default();
        for (w, mode) in [
            (1152., Flow::Columns),
            (718., Flow::Columns),
            (490., Flow::Stacked),
            (322., Flow::Stacked),
        ] {
            assert_eq!(band(&nodes, &s, w), Some((2, mode)));
            let inner = super::image_column_width(&nodes, w, mode);
            assert!((180. ..=231.).contains(&inner));
            assert_eq!(band(&tiles, &s, inner), Some((2, Flow::Columns)));
        }
        assert!(!super::gallery(&[
            column(45, vec![image()]),
            column(45, vec![Node::Divider])
        ]));
    }

    /// 短行内链接可整体换行且不误判为文章分栏。
    #[test]
    fn short_inline_links_wrap_as_units_but_are_not_article_columns() {
        let links = (0..5)
            .map(|i| {
                let mut s = LayoutStyle::default();
                s.layout_mut().inline = true;
                let font = crate::model::reading::Font {
                    size: 12,
                    ..Default::default()
                };
                Node::Group(
                    Block::Section,
                    s,
                    vec![Node::Line(vec![crate::model::reading::Run {
                        text: format!("栏目{i}"),
                        font,
                        anchor: Some(i),
                        href: None,
                    }])],
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(super::inline_links(&links).unwrap().len(), 5);
        let header = [column(20, vec![image()]), column(70, links)];
        assert!(super::masthead(&header));
        assert_eq!(
            band(&header, &LayoutStyle::default(), 517.),
            Some((2, Flow::Stacked))
        );
        assert_eq!(
            band(&header, &LayoutStyle::default(), 748.),
            Some((2, Flow::Columns))
        );
        assert!(super::inline_links(&[image(), image(), image()]).is_none());
    }
    /// 页面宽度计算包含边距、分栏和链接换行。
    #[test]
    fn page_budget_accounts_for_gutters_columns_and_wrapped_links() {
        let nodes = [column(20, vec![image()]), column(70, vec![])];
        for width in [320., 390., 560., 640., 680., 740., 900., 960., 1200.] {
            let inset = super::page_inset(width, true);
            let inner = width - 2. * inset;
            let sizes = super::column_widths(&nodes, inner, 12.);
            assert!(inset >= 8. && sizes.iter().sum::<f32>() + 12. + inset * 2. <= width + 0.01);
            let labels = [26., 48., 60., 48., 24., 36., 60.];
            let rows = super::nav_rows(&labels, sizes[1]);
            for row in rows {
                assert!(
                    labels[row.clone()].iter().sum::<f32>() + 10. * (row.len() - 1) as f32
                        <= sizes[1] + 0.01
                );
            }
        }
        let pair = [column(50, vec![]), column(50, vec![])];
        assert_eq!(super::column_widths(&pair, 740., 20.), vec![360., 360.]);
    }

    /// 窄导航在各行间均衡分配短链接。
    #[test]
    fn narrow_nav_balances_short_links() {
        let sizes = [26., 50., 62., 50., 26., 38., 62.];
        let rows = super::nav_rows(&sizes, 342.);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.len() >= 3));
        assert_eq!(super::nav_rows(&sizes, 600.).len(), 1);
        assert_eq!(super::nav_rows(&sizes, 12.).len(), 7);
    }
}
