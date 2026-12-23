//! 将安全排版树的相邻分栏组合成一行，不改变正文、图片序号或授权。
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Surface {
    Mail(f32),
    Preview,
    Answer,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Flow<'a> {
    Normal,
    List,
    Table(&'a [f32]),
    Columns,
    Stacked,
    Pictures,
}

pub(super) fn extent(width: Option<Width>, available: f32) -> f32 {
    match width {
        Some(Width::Px(px)) => available.min(px as f32),
        Some(Width::Percent(p)) => available * p as f32 / 100.,
        None => available,
    }
}

fn has_image(node: &Node) -> bool {
    match node {
        Node::Image { .. } => true,
        Node::Group(_, _, nodes) => nodes.iter().any(has_image),
        _ => false,
    }
}

// 由短链接组成的行应当按词组换行，不能把每个链接当作等宽正文栏。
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

pub(super) fn gallery(nodes: &[Node]) -> bool {
    (2..=4).contains(&nodes.len())
        && nodes.iter().all(|node| {
            matches!(node, Node::Group(Block::Section,s,c)
            if matches!(s.width, Some(Width::Percent(1..=50)))
                && matches!(c.as_slice(),[Node::Image{..}]))
        })
}

pub(super) fn media_pair(nodes: &[Node]) -> bool {
    matches!(nodes,[Node::Group(Block::Section,_,_), Node::Group(Block::Section,s,c)]
        if matches!(s.width, Some(Width::Percent(1..=40))) && gallery(c))
}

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

pub(super) fn template(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| {
        matches!(n, Node::Group(Block::Section, s, c)
        if band(c,s,1200.).is_some() || template(c))
    })
}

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
    view.w_full().min_w_0().flex_shrink_0()
}

use crate::model::reading::navigation_labels as labels;

pub(super) fn masthead(nodes: &[Node]) -> bool {
    matches!(nodes,[Node::Group(Block::Section,_,left),Node::Group(Block::Section,s,right)]
        if matches!(left.as_slice(),[Node::Image{..}]) && (matches!(right.as_slice(),[Node::Line(r)] if labels(r,s).is_some()) || inline_links(right).is_some()))
}

pub(super) fn navigation(
    links: Vec<&Run>,
    s: &LayoutStyle,
    width: f32,
    reader: &mut kit::Reader,
) -> Div {
    // 每一项单独参与折行，中文标签不在字间拆开。宽屏保留链接之间的留白。
    let sizes = links
        .iter()
        .map(|r| r.text.chars().count() as f32 * f32::from(r.font.size) + 1.);
    let spare = width - sizes.clone().sum::<f32>();
    let gap = (width * 0.065)
        .min(spare / (links.len() - 1) as f32)
        .clamp(10., 56.);
    let mut row = h_flex()
        .flex_wrap()
        .gap_x(px(gap))
        .gap_y_1()
        .w_full()
        .min_w_0();
    for (label, size) in links.iter().zip(sizes) {
        row = row.child(
            reader
                .nav_item(label, s)
                .w(px(size))
                .max_w_full()
                .flex_shrink_0(),
        );
    }
    row
}

pub(super) fn legacy_navigation(
    runs: &[Run],
    s: &LayoutStyle,
    width: f32,
    reader: &mut kit::Reader,
) -> Option<Div> {
    Some(navigation(labels(runs, s)?, s, width, reader))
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

/// 返回实际纸面宽度和是否沿用模板自身留白。窄栏重排正文，字号不随宽度缩小。
pub(super) fn page_layout(nodes: &[Node], available: f32) -> (f32, bool) {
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

    fn image() -> Node {
        Node::Image {
            source: ImageSource::Embedded,
            index: 0,
            width: None,
            height: None,
            alt: String::new(),
        }
    }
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

    #[test]
    fn html_fits_the_pane_and_restores_nominal_width_when_expanded() {
        let doc = [fixed(1200, vec![fixed(1600, vec![])])];
        for width in [1440., 700., 390., 322., 1200., 1800.] {
            assert_eq!(page_layout(&doc, width), (width.min(1200.), true));
        }
        assert_eq!(page_layout(&[fixed(600, vec![])], 950.), (600., true));
        assert_eq!(page_layout(&[fixed(1440, vec![])], 1800.), (1440., true));
    }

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
}
