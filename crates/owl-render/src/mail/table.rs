//! 同表各行共用一组列宽。只接收结构一致的行，异形布局保留逐行排版。
//! @author Andersen
use super::{Block, Node, Width, span};

/// 计算所有行共用的列边界。
pub(super) fn tracks(
    rows: &[Node],
    available: f32,
    measure: impl Fn(&super::Run) -> f32,
) -> Vec<f32> {
    let [Node::Group(Block::Row, _, first), _, ..] = rows else {
        return vec![];
    };
    let count = first.iter().map(span).sum::<usize>();
    if !(2..=64).contains(&count) {
        return vec![];
    }
    let mut widths = vec![0.; count];
    // 通知表经常让中间列声明 100%，两侧只放图标和短表头。
    let mut fill = None;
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
                    Some(Width::Percent(100)) => {
                        fill = Some(index);
                        1.
                    }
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
    if let Some(i) = fill
        && count <= 6
        && widths.iter().filter(|w| **w >= 1.).count() == 1
    {
        let space = available.max(1.);
        for (j, w) in widths.iter_mut().enumerate() {
            if i != j {
                // 限量抽取表头与明细，按字形、货币符号及内边距为短列留足空间。
                let mut intrinsic = 0.0f32;
                for row in rows.iter().take(8) {
                    let Node::Group(_, _, cells) = row else {
                        continue;
                    };
                    let mut start = 0;
                    for cell in cells {
                        if start == j
                            && let Node::Group(Block::Cell(1), style, content) = cell
                            && let [Node::Line(runs)] = content.as_slice()
                            && let [run] = runs.as_slice()
                            && run.text.len() <= 96
                            && !run.text.contains('\n')
                        {
                            let width = measure(run)
                                + f32::from(style.padding[1])
                                + f32::from(style.padding[3]);
                            intrinsic = intrinsic.max(width);
                        }
                        start += span(cell);
                        if start > j {
                            break;
                        }
                    }
                }
                if intrinsic == 0. {
                    intrinsic = if *w == 0. { 96. } else { 56. };
                }
                *w = (*w).max(intrinsic.clamp(32., (space * 0.32).max(32.)) / space);
            }
        }
        widths[i] = 0.;
    }
    normalize(widths)
}

/// 将表格行转换为可对齐的网格。
fn normalize(mut widths: Vec<f32>) -> Vec<f32> {
    let count = widths.len();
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

/// 一个单元格占用的行列区域。
struct Slot<'a> {
    /// 起始行序号。
    row: usize,
    /// 起始列序号。
    col: usize,
    /// 纵向跨越的行数。
    rows: usize,
    /// 横向合并的列数。
    cols: usize,
    /// 单元格自身的排版属性。
    style: &'a super::LayoutStyle,
    /// 所属行的继承属性。
    row_style: &'a super::LayoutStyle,
    /// 在单元格内排列的子节点。
    children: &'a [Node],
}
/// 表格共享的几何与内容信息。
pub(super) struct Grid<'a> {
    /// 已定位的所有单元格。
    cells: Vec<Slot<'a>>,
    /// 共享列边界的位置。
    edges: Vec<i16>,
}

/// 行跨度只在本级表内占位，嵌套表重新建网格。超限或非表格内容保留原来的递归路径。
pub(super) fn merged(rows: &[Node], width: f32) -> Option<Grid<'_>> {
    if rows.len() > 512 || !rows.iter().any(|row| matches!(row, Node::Group(Block::Row,_,cells)
        if cells.iter().any(|c| matches!(c, Node::Group(Block::Cell(_),s,_) if s.layout.as_deref().and_then(|l|l.row_span).is_some())))) {
        return None;
    }
    let mut occupied = [0usize; 64];
    let mut widths = [0.; 64];
    let mut count = 0;
    let mut cells = Vec::new();
    for (row, node) in rows.iter().enumerate() {
        let Node::Group(Block::Row, row_style, items) = node else {
            return None;
        };
        let mut col = 0;
        for item in items {
            let Node::Group(Block::Cell(_), style, children) = item else {
                return None;
            };
            let cols = span(item);
            let height = usize::from(
                style
                    .layout
                    .as_deref()
                    .and_then(|l| l.row_span)
                    .unwrap_or(1)
                    .clamp(1, 64),
            )
            .min(rows.len() - row);
            while occupied
                .get(col..col + cols)?
                .iter()
                .any(|until| *until > row)
            {
                col += 1;
            }
            occupied[col..col + cols].fill(row + height);
            if cols == 1 && widths[col] == 0. {
                widths[col] = match style.width {
                    Some(Width::Percent(p)) => f32::from(p) / 100.,
                    Some(Width::Px(p)) => f32::from(p) / width.max(1.),
                    None => 0.,
                };
            }
            cells.push(Slot {
                row,
                col,
                rows: height,
                cols,
                style,
                row_style,
                children,
            });
            col += cols;
            count = count.max(col);
        }
    }
    // GPUI 的等分网格使用百分位列线。每个逻辑列至少占一格，行高交给内容撑开。
    let mut edges = vec![1i16];
    let mut total = 0.;
    for (i, w) in normalize(widths[..count].to_vec()).iter().enumerate() {
        total += 100. * w;
        edges.push((1 + total.round() as i16).clamp(edges[i] + 1, 102 - (count - i) as i16));
    }
    Some(Grid { cells, edges })
}

impl Grid<'_> {
    /// 在可用宽度内按统一列位置绘制内容。
    pub(super) fn render(
        self,
        res: &mut super::Resources,
        parent: super::Div,
        width: f32,
    ) -> super::Div {
        use gpui_kit::{ParentElement, Styled};
        let mut view = super::div().grid().grid_cols(100).w_full().min_w_0();
        for c in self.cells {
            let (left, right) = (self.edges[c.col], self.edges[c.col + c.cols]);
            let top = c.row as i16 + 1;
            let mut s = c.style.clone();
            s.background = s.background.or(c.row_style.background);
            let flush = s.layout.as_deref().is_some_and(|l| l.flush);
            let padding = if s.padding == [0; 4] && !flush {
                8.
            } else {
                f32::from(s.padding[1].min(40) + s.padding[3].min(40))
            };
            let inner = width * f32::from(right - left) / 100. - padding;
            let cell = super::group(Block::Cell(c.cols as u8), &s, false)
                .col_start(left)
                .col_end(right)
                .row_start(top)
                .row_end(top + c.rows as i16)
                .overflow_hidden();
            view = view.child(super::render_nodes(
                c.children,
                &s,
                res,
                cell,
                Some(inner.max(1.)),
                super::Flow::Normal,
            ));
        }
        parent.child(view)
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, Node, Width, tracks};
    use crate::model::reading::Style;

    /// 创建指定跨度的测试单元格。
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
    /// 构造测试用的表格行。
    fn row(cells: Vec<Node>) -> Node {
        Node::Group(Block::Row, Style::default(), cells)
    }

    /// 合并单元格只占用实际跨越的行。
    #[test]
    fn merged_cells_reserve_tracks_only_for_their_own_rows() {
        let mut merged = cell(1, Some(Width::Percent(30)));
        if let Node::Group(_, s, _) = &mut merged {
            s.layout_mut().row_span = Some(2);
        }
        let rows = [
            row(vec![merged, cell(2, None)]),
            row(vec![cell(1, None), cell(1, None)]),
            row(vec![cell(3, None)]),
        ];
        let grid = super::merged(&rows, 360.).unwrap();
        assert_eq!(grid.edges, [1, 31, 66, 101]);
        assert_eq!(
            grid.cells.iter().map(|s| s.col).collect::<Vec<_>>(),
            [0, 1, 1, 2, 0]
        );
        assert!(super::merged(&[row(vec![cell(1, None)])], 300.).is_none());
    }

    /// 表头、明细和合计行应共用列位置。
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
            assert_eq!(tracks(&table, w, |_| 0.), [0.5, 0.25, 0.25]);
        }
    }

    /// 通知模板的整宽任务列与两侧短列均可见。
    #[test]
    fn fill_column_reserves_space_for_status_and_notes() {
        let rows = [
            row(vec![
                cell(1, Some(Width::Px(24))),
                cell(1, Some(Width::Percent(100))),
                cell(1, None),
            ]),
            row(vec![cell(1, None), cell(1, None), cell(1, None)]),
        ];
        for width in [320., 480., 600., 1200.] {
            let w = tracks(&rows, width, |_| 0.);
            assert!((w.iter().sum::<f32>() - 1.).abs() < 0.001);
            assert!(w[0] * width >= 55. && w[2] * width >= 95. && w[1] > w[2]);
        }
    }
    /// 固定列按比例分配空间且异常结构可降级。
    #[test]
    fn fixed_widths_share_space_and_irregular_rows_fall_back() {
        let mut rows = [
            row(vec![cell(1, None), cell(1, None)]),
            row(vec![cell(1, Some(Width::Px(400))), cell(1, None)]),
        ];
        assert_eq!(tracks(&rows, 800., |_| 0.), [0.5, 0.5]);
        assert_eq!(tracks(&rows, 320., |_| 0.), [0.75, 0.25]);
        rows[0] = row(vec![cell(1, None)]);
        assert!(tracks(&rows, 320., |_| 0.).is_empty());
    }
}
