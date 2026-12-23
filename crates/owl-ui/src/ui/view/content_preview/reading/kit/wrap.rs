//! 在系统字体塑形后的字素边界断行。软换行只影响几何，不插入复制文本。
use std::ops::Range;

#[derive(Debug)]
pub(super) struct Unit {
    pub part: usize,
    pub bytes: Range<usize>,
    pub first: char,
    pub width: f32,
    pub link: bool,
}
fn after_open(ch: char) -> bool {
    "（〔【《「『〈“‘([{".contains(ch)
}
fn before_close(ch: char) -> bool {
    "，。！？；：、）》】〕」』〉”’％…,.!?:;%)]}".contains(ch)
}
pub(super) fn punctuation(ch: char) -> bool {
    after_open(ch) || before_close(ch)
}
fn word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || "_'-".contains(ch)
}

pub(super) fn rows(units: &[Unit], width: f32) -> Vec<Range<usize>> {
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
                    if !(in_link || word(prev.first) && word(unit.first)) {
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
#[cfg(test)]
mod tests {
    use super::*;
    fn lines(text: &str, capacity: usize) -> Vec<String> {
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
        rows(&units, capacity as f32)
            .iter()
            .map(|r| units[r.clone()].iter().map(|u| u.first).collect())
            .collect()
    }
    #[test]
    fn avoids_open_and_close_across_font_boundaries() {
        assert_eq!(lines("甲乙丙，丁", 3), ["甲乙", "丙，丁"]);
        assert_eq!(lines("甲乙（丙）丁", 3), ["甲乙", "（丙）", "丁"]);
        assert_eq!(lines("A (go!)", 5), ["A ", "(go!)"]);
        assert_eq!(lines("A BC,DE", 4), ["A ", "BC,", "DE"]);
    }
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
