//! 在系统字体塑形后的字素边界断行。软换行只影响几何，不插入复制文本。
//! @author Andersen
use std::ops::Range;

/// 断行算法不可再拆分的字素单元。
#[derive(Debug)]
pub(super) struct Unit {
    /// 所属内容片段序号。
    pub part: usize,
    /// 在原文字节串中的有效范围。
    pub bytes: Range<usize>,
    /// 判断断行标点约束的首字符。
    pub first: char,
    /// 字形测量后的实际宽度。
    pub width: f32,
    /// 是否位于同一链接范围。
    pub link: bool,
}
/// 识别不宜单独留在行尾的起始标点。
fn after_open(ch: char) -> bool {
    "（〔【《「『〈“‘([{".contains(ch)
}
/// 识别不宜单独出现在行首的结束标点。
fn before_close(ch: char) -> bool {
    "，。！？；：、）》】〕」』〉”’％…,.!?:;%)]}".contains(ch)
}
/// 判断是否参与标点避头尾规则。
pub(super) fn punctuation(ch: char) -> bool {
    after_open(ch) || before_close(ch)
}
/// 识别应尽量保持完整的单词字符。
fn word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || "_'-".contains(ch)
}

/// 按可用宽度选择连续字素区间。
pub(super) fn rows(units: &[Unit], width: f32, anywhere: bool) -> Vec<Range<usize>> {
    let mut rows = vec![];
    let mut start = 0;
    while start < units.len() {
        let mut x = 0.;
        let mut preferred = None;
        let mut fallback = None;
        let mut end = start;
        while let Some(unit) = units.get(end) {
            if end > start {
                let prev = &units[end - 1];
                if !after_open(prev.first)
                    && !before_close(unit.first)
                    && !unit.first.is_whitespace()
                {
                    fallback = Some(end);
                    let in_link = unit.link && unit.part == prev.part;
                    if anywhere || !(in_link || word(prev.first) && word(unit.first)) {
                        preferred = Some(end);
                    }
                }
                if x + unit.width > width {
                    break;
                }
            }
            x += unit.width;
            end += 1;
        }
        if end < units.len() {
            end = preferred.or(fallback).unwrap_or(end);
        }
        rows.push(start..end);
        start = end;
    }
    rows
}

/// 构造中文断行测试所用的字素序列。
pub(super) fn chinese(ch: char) -> bool {
    ('㐀'..='鿿').contains(&ch)
}

/// 保留原字素范围。正文只修正末行孤字，居中的短标题才均衡整段。
pub(super) fn balanced(
    units: &[Unit],
    width: f32,
    centered: bool,
    anywhere: bool,
) -> Vec<Range<usize>> {
    let mut lines = rows(units, width, anywhere);
    let n = lines.len();
    if n < 2 || !units.iter().any(|u| chinese(u.first)) {
        return lines;
    }
    let title = centered && n <= 4 && units.len() <= 128;
    let begin = if title { 1 } else { n - 1 };
    for i in (begin..n).rev() {
        let start = lines[i - 1].start;
        let pivot = lines[i].start;
        let end = lines[i].end;
        let mut right = units[pivot..end].iter().map(|u| u.width).sum::<f32>();
        let mut left = units[start..pivot].iter().map(|u| u.width).sum::<f32>();
        if !title
            && (end - pivot > 2
                || right > width * 0.25
                || !units[pivot..end].iter().any(|u| chinese(u.first)))
        {
            continue;
        }
        let mut best = (left - right).abs();
        for k in (start + 2..pivot).rev() {
            let (prev, next) = (&units[k - 1], &units[k]);
            left -= next.width;
            right += next.width;
            if right > width || (left - right).abs() >= best {
                break;
            }
            if after_open(prev.first)
                || before_close(next.first)
                || next.first.is_whitespace()
                || (word(prev.first) && word(next.first))
                || (next.link && next.part == prev.part)
                || (!title && end - k < 3)
            {
                continue;
            }
            best = (left - right).abs();
            lines[i - 1].end = k;
            lines[i].start = k;
            if !title {
                break;
            }
        }
    }
    lines
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 按测试宽度还原各行的实际文字。
    fn lines(text: &str, capacity: usize) -> Vec<String> {
        formatted(text, capacity, None)
    }
    /// 构造含不同文字样式的换行输入。
    fn formatted(text: &str, capacity: usize, center: Option<bool>) -> Vec<String> {
        let units = text
            .chars()
            .enumerate()
            .map(|(i, c)| Unit {
                part: i / 2,
                bytes: i..i + 1,
                first: c,
                width: 1.,
                link: false,
            })
            .collect::<Vec<_>>();
        center
            .map_or_else(
                || rows(&units, capacity as f32, false),
                |c| balanced(&units, capacity as f32, c, false),
            )
            .iter()
            .map(|r| units[r.clone()].iter().map(|u| u.first).collect())
            .collect()
    }
    /// 跨字体边界仍须遵守标点断行规则。
    #[test]
    fn avoids_open_and_close_across_font_boundaries() {
        assert_eq!(lines("甲乙丙，丁", 3), ["甲乙", "丙，丁"]);
        assert_eq!(lines("甲乙（丙）丁", 3), ["甲乙", "（丙）", "丁"]);
        assert_eq!(lines("A (go!)", 5), ["A ", "(go!)"]);
        assert_eq!(lines("A BC,DE", 4), ["A ", "BC,", "DE"]);
    }
    /// 均衡标题并避免末行只剩单个汉字。
    #[test]
    fn balances_headings_and_avoids_chinese_orphans() {
        assert_eq!(
            formatted("欢迎使用邮件助手", 7, Some(true)),
            ["欢迎使用", "邮件助手"]
        );
        assert_eq!(
            formatted("欢迎使用邮件助手", 7, Some(false)),
            ["欢迎使用邮", "件助手"]
        );
        assert_eq!(
            formatted("说明（GPUI）正文", 8, Some(true)).concat(),
            "说明（GPUI）正文"
        );
        assert_eq!(
            formatted("hello world", 10, Some(true)),
            lines("hello world", 10)
        );
    }
    /// 极端宽度下每轮都必须消耗字素。
    #[test]
    fn extreme_widths_always_progress() {
        for width in 0..18 {
            let text = "《标题》：A.10，(user@example.org)……";
            let wrapped = lines(text, width);
            assert!(wrapped.iter().all(|s| !s.is_empty()));
            assert_eq!(wrapped.concat(), text);
        }
    }
}
