//! 将有限的 Mermaid 单系列数据映射到 GPUI Kit，无脚本、外链和自定义配置。
//! @author Andersen
use super::*;
use gpui_kit::component::chart::{BarChart, LineChart, PieChart};

/// 限定三种静态图表。
#[derive(Debug, PartialEq)]
enum Kind {
    /// 饼图。
    Pie,
    /// 柱状图。
    Bar,
    /// 折线图。
    Line,
}
/// 一个有界的数值系列。
#[derive(Debug)]
pub(super) struct Series {
    /// 绘制方式。
    kind: Kind,
    /// 标题。
    title: String,
    /// 对应的类别与数值。
    data: Vec<(String, f64)>,
}
/// 解析简单方括号列表。
fn fields(s: &str) -> Option<Vec<&str>> {
    Some(
        s.trim()
            .strip_prefix('[')?
            .strip_suffix(']')?
            .split(',')
            .map(|k| k.trim().trim_matches('"'))
            .collect(),
    )
}
/// 限制图表尺度，拒绝异常浮点数。
fn number(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| *n == 0. || (1e-6..=1e12).contains(n))
}
impl Series {
    /// 不支持的语法、重复标签和多组数据退回代码块。
    pub(super) fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 2048 || raw.contains(['<', '>', '%']) {
            return None;
        }
        let mut lines = raw.lines().map(str::trim).filter(|s| !s.is_empty());
        let first = lines.next()?;
        let (head, rest) = first.split_once(' ').unwrap_or((first, ""));
        let mut title = String::new();
        let mut data = Vec::new();
        let kind = match head {
            "pie" => {
                for line in std::iter::once(rest.strip_prefix("showData").unwrap_or(rest).trim())
                    .chain(lines)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(s) = line.strip_prefix("title ")
                        && title.is_empty()
                    {
                        title = s.to_string();
                        continue;
                    }
                    let (key, value) = line.split_once(':')?;
                    data.push((
                        key.trim().strip_prefix('"')?.strip_suffix('"')?.to_string(),
                        number(value)?,
                    ));
                }
                Kind::Pie
            }
            "xychart-beta" | "xychart" if rest.is_empty() => {
                let mut x = lines.next()?;
                if let Some(s) = x.strip_prefix("title ") {
                    title = s.trim_matches('"').to_string();
                    x = lines.next()?;
                }
                let keys = fields(x.strip_prefix("x-axis ")?)?;
                let (shape, values) = lines.next()?.split_once(' ')?;
                let values = fields(values)?;
                if keys.len() != values.len() || lines.next().is_some() {
                    return None;
                }
                for (k, v) in keys.into_iter().zip(values) {
                    data.push((k.to_string(), number(v)?));
                }
                match shape {
                    "bar" => Kind::Bar,
                    "line" => Kind::Line,
                    _ => return None,
                }
            }
            _ => return None,
        };
        if title.len() > 128
            || !(2..=12).contains(&data.len())
            || data.iter().all(|(_, y)| *y == 0.)
            || data.iter().enumerate().any(|(i, (s, _))| {
                s.is_empty() || s.chars().count() > 16 || data[..i].iter().any(|(k, _)| k == s)
            })
        {
            return None;
        }
        Some(Self { kind, title, data })
    }
    /// 禁用入场和悬停动画，附带数值供窄栏阅读。
    pub(super) fn view(&self) -> Div {
        // 按类别顺序配色，限制为解析器允许的 12 项。名称和数值独立可读。
        const COLORS: [u32; 12] = [
            0x387ceb, 0x16a084, 0xe29332, 0x9c69da, 0xd3466e, 0x4998b5, 0xc06a43, 0x76a235,
            0x6468bb, 0xb34e9b, 0x238aa2, 0xb6a043,
        ];
        let plot = div().w_full().min_w_0().px(px(6.)).h(px(156.));
        let data = self.data.clone();
        let plot = match self.kind {
            Kind::Pie => plot.child(
                PieChart::new(data.into_iter().enumerate())
                    .value(|(_, (_, value))| *value as f32)
                    .label(|(_, (label, _))| label.clone().into())
                    .color(|(i, _)| rgb(COLORS[*i]))
                    .pad_angle(0.018)
                    .interactive(false)
                    .appear(false),
            ),
            Kind::Bar => plot.child(
                BarChart::new(data)
                    .band(|p| p.0.clone())
                    .value(|p| p.1)
                    .value_axis(true)
                    .interactive(false)
                    .appear(false),
            ),
            Kind::Line => plot.child(
                LineChart::new(data)
                    .x(|p| p.0.clone())
                    .y(|p| p.1)
                    .y_axis(true)
                    .dot()
                    .interactive(false)
                    .appear(false),
            ),
        };
        let values = self
            .data
            .iter()
            .map(|(s, n)| format!("{s} {n}"))
            .collect::<Vec<_>>()
            .join("  ·  ");
        v_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .when(!self.title.is_empty(), |e| e.child(self.title.clone()))
            .child(plot)
            .child(div().text_size(px(12.)).child(values))
    }
}
#[cfg(test)]
mod tests {
    use super::{Kind, Series};
    /// 非法序列必须保留代码，避免绘制误导性图表。
    #[test]
    fn bounded_series() {
        assert_eq!(
            Series::parse("pie showData title 邮件\n\"已读\" : 4\n\"未读\" : 2")
                .unwrap()
                .kind,
            Kind::Pie
        );
        for name in ["line", "bar"] {
            let input = format!("xychart-beta\n x-axis [一,二]\n {name} [1, 2]");
            assert_eq!(Series::parse(&input).unwrap().data.len(), 2);
            for bad in ["[1]", "[0,0]", "[-1,2]", "[NaN,2]", "[1,2]\nclick"] {
                assert!(Series::parse(&input.replace("[1, 2]", bad)).is_none());
            }
        }
    }
}
