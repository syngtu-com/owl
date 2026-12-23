//! 同表各行共用一组列宽。只接收结构一致的行，异形布局保留逐行排版。
use super::{Block, Node, Width, span};

pub(super) fn tracks(rows: &[Node], available: f32) -> Vec<f32> {
    let [Node::Group(Block::Row, _, first), _, ..] = rows else {
        return vec![];
    };
    let count = first.iter().map(span).sum::<usize>();
    if !(2..=64).contains(&count) {
        return vec![];
    }
    let mut widths = vec![0.; count];
    for row in rows {
        let Node::Group(Block::Row, _, cells) = row else {
            return vec![];
        };
        let mut index = 0;
        for cell in cells {
            let Node::Group(Block::Cell(_), style, _) = cell else {
                return vec![];
            };
            if index >= count {
                return vec![];
            }
            // 跨列的标题、合计行不决定单列宽度。优先采用每列最先声明的尺寸。
            if span(cell) == 1 && widths[index] == 0. {
                widths[index] = match style.width {
                    Some(Width::Percent(n)) => f32::from(n) / 100.,
                    Some(Width::Px(n)) => f32::from(n) / available.max(1.),
                    None => 0.,
                };
            }
            index += span(cell);
        }
        if index != count {
            return vec![];
        }
    }
    let specified = widths.iter().sum::<f32>();
    let auto = widths.iter().filter(|w| **w == 0.).count() as f32;
    if specified == 0. {
        return vec![1. / count as f32; count];
    }
    // 固定列过宽时按比例收缩，未声明宽度的列仍分得可用空间。
    let free = (1. - specified).max(0.5 * auto / count as f32);
    let scale = if auto == 0. { 1. } else { 1. - free } / specified;
    for width in &mut widths {
        if *width == 0. {
            *width = free / auto;
        } else {
            *width *= scale;
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::{Block, Node, Width, tracks};
    use crate::model::reading::Style;

    fn cell(n: u8, width: Option<Width>) -> Node {
        Node::Group(
            Block::Cell(n),
            Style {
                width,
                ..Default::default()
            },
            vec![],
        )
    }
    fn row(cells: Vec<Node>) -> Node {
        Node::Group(Block::Row, Style::default(), cells)
    }

    #[test]
    fn header_detail_and_merged_total_share_tracks() {
        let table = [
            row(vec![cell(3, Some(Width::Percent(100)))]),
            row(vec![
                cell(1, Some(Width::Percent(50))),
                cell(1, None),
                cell(1, None),
            ]),
            row(vec![cell(1, None), cell(1, None), cell(1, None)]),
            row(vec![cell(2, None), cell(1, None)]),
        ];
        for w in [320., 600., 1200.] {
            assert_eq!(tracks(&table, w), [0.5, 0.25, 0.25]);
        }
    }

    #[test]
    fn fixed_widths_share_space_and_irregular_rows_fall_back() {
        let mut rows = [
            row(vec![cell(1, None), cell(1, None)]),
            row(vec![cell(1, Some(Width::Px(400))), cell(1, None)]),
        ];
        assert_eq!(tracks(&rows, 800.), [0.5, 0.5]);
        assert_eq!(tracks(&rows, 320.), [0.75, 0.25]);
        rows[0] = row(vec![cell(1, None)]);
        assert!(tracks(&rows, 320.).is_empty());
    }
}
