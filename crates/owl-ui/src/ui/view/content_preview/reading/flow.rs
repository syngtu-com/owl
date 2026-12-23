//! 将安全排版树的相邻分栏组合成一行，不改变正文、图片序号或授权。
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Surface {
    Mail(f32),
    Preview,
    Answer,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Flow {
    Normal,
    Table,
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

pub(super) fn band(nodes: &[Node], style: &LayoutStyle, available: f32) -> Option<(usize, Flow)> {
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
        inline &= explicit;
        legacy &= percent > 0;
        total += percent;
        count += 1;
    }
    if count < 2 || !(inline || legacy && total >= 85 && nodes[..count].iter().any(has_image)) {
        return None;
    }
    let stacked = available < 460. && (total > 0 || count <= 2);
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
        if matches!(left.as_slice(),[Node::Image{..}]) && matches!(right.as_slice(),[Node::Line(r)] if labels(r,s).is_some()))
}

pub(super) fn navigation(runs: &[Run], s: &LayoutStyle, reader: &mut kit::Reader) -> Option<Div> {
    let labels = labels(runs, s)?;
    let mut row = h_flex()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .w_full()
        .min_w_0();
    for label in labels {
        row = row.child(
            reader
                .line(std::slice::from_ref(label), s)
                .w_auto()
                .flex_shrink_0(),
        );
    }
    Some(row)
}

/// 原信模式保留模板的声明宽度，横向滚动仅发生在正文内。
pub(super) fn page_width(nodes: &[Node], available: f32, original: bool) -> f32 {
    fn declared(nodes: &[Node]) -> u16 {
        nodes
            .iter()
            .filter_map(|node| {
                let Node::Group(_, s, children) = node else {
                    return None;
                };
                let fixed = match (s.width, s.layout.as_deref().and_then(|l| l.max_width)) {
                    (Some(Width::Px(n)), Some(Width::Px(max))) => n.min(max),
                    (Some(Width::Px(n)), _) | (_, Some(Width::Px(n))) => n,
                    _ => 0,
                };
                Some(fixed.max(declared(children)))
            })
            .max()
            .unwrap_or(0)
    }
    let fit = available.clamp(1., 1200.);
    if !original {
        return fit;
    }
    let n = declared(nodes);
    let desired = if n >= 460 {
        f32::from(n)
    } else if template(nodes) {
        1000.
    } else {
        700.
    };
    desired.clamp(fit.min(700.), 1600.)
}

#[cfg(test)]
mod tests {
    use super::{Block, Flow, ImageSource, LayoutStyle, Node, Width, band, page_width};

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
    #[test]
    fn native_layout_respects_template_width_and_bounds() {
        let doc = vec![Node::Group(
            Block::Section,
            LayoutStyle {
                width: Some(Width::Px(1200)),
                ..Default::default()
            },
            vec![],
        )];
        assert_eq!(page_width(&doc, 390., false), 390.);
        assert_eq!(page_width(&doc, 390., true), 1200.);
        assert_eq!(page_width(&doc, 1440., false), 1200.);
    }
}
