//! The layout supplies boundaries only. Every outgoing character is taken from
//! the already protected, size-limited text. Never serialize the reading tree.
//! @author Andersen
use super::*;
use owl_core::model::reading::{Body, Node, Run, Style, navigation_labels, visible_urls};
use std::collections::{HashMap, HashSet};

/// 统一比较段落时的空白形式。
fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 识别可独立翻译的短标签。
fn label(s: &str) -> bool {
    let s = s.trim();
    let core = s.strip_suffix(['。', '.']).unwrap_or(s);
    safe(s)
        && s.chars().any(char::is_alphabetic)
        && s.chars().count() <= 96
        && !core.contains([
            '.', '/', ':', '=', '#', '。', '／', '\u{ff0e}', '\\', '?', '%',
        ])
        && !s.split(|c: char| !c.is_numeric()).any(|n| n.len() >= 7)
}
/// 结合链接属性定位原文块。
pub(super) fn block_key(s: &str, anchor: bool) -> [u8; 32] {
    if anchor {
        stamp(&format!("link-label\0{s}"))
    } else {
        stamp(s)
    }
}
/// 划分可译文字与受保护范围。
fn spans(run: &Run, mut accept: impl FnMut(std::ops::Range<usize>)) {
    if run.anchor.is_some() || run.href.is_some() {
        return;
    }
    let mut offset = 0;
    for line in run.text.split_inclusive('\n') {
        let mut start = 0;
        for url in visible_urls(line).chain(std::iter::once(line.len()..line.len())) {
            let part = &line[start..url.start];
            // Leave long identifiers on device. A masked account number must
            // not prevent a whole greeting in the same text run from matching.
            let mut previous = 0;
            let mut digits = 0;
            for (i, c) in part
                .char_indices()
                .chain(std::iter::once((part.len(), ' ')))
            {
                if c.is_ascii_digit() {
                    digits += 1;
                    continue;
                }
                if digits >= 13 || i == part.len() {
                    let end = if digits >= 13 { i - digits } else { i };
                    let piece = &part[previous..end];
                    let value = piece.trim();
                    if value.chars().any(char::is_alphabetic)
                        && !value.contains('@')
                        && !value.contains('©')
                        && !value.eq_ignore_ascii_case("[image]")
                    {
                        let a = offset + start + previous + piece.len() - piece.trim_start().len();
                        accept(a..a + value.len());
                    }
                    previous = i;
                }
                digits = 0;
            }
            start = url.end;
        }
        offset += line.len();
    }
}

// Preserve sentence boundaries across inline links. Only opaque slot
// numbers cross the transport. Their order is checked before applying text.
fn visit(nodes: &[Node], style: &Style, f: &mut impl FnMut(&[&str], bool)) {
    for node in nodes {
        match node {
            Node::Group(_, s, children) => visit(children, s, f),
            Node::Line(runs) => {
                for r in runs {
                    if r.anchor.is_some() && r.href.is_none() && label(&r.text) {
                        f(&[&r.text], true);
                    }
                }
                if navigation_labels(runs, style).is_some() {
                    continue;
                }
                let mut sentence = Vec::new();
                let mut gap = false;
                for run in runs {
                    let mut last = 0;
                    spans(run, |range| {
                        let between = &run.text[last..range.start];
                        if !sentence.is_empty()
                            && (between.contains('\n')
                                || (!gap && visible_urls(between).next().is_none()))
                        {
                            f(&sentence, false);
                            sentence.clear();
                        }
                        last = range.end;
                        sentence.push(&run.text[range]);
                        gap = false;
                    });
                    let tail = &run.text[last..];
                    if tail.contains('\n') {
                        if !sentence.is_empty() {
                            f(&sentence, false);
                            sentence.clear()
                        }
                        gap = false;
                    } else if run.anchor.is_some() || visible_urls(tail).next().is_some() {
                        gap = true
                    }
                }
                if !sentence.is_empty() {
                    f(&sentence, false)
                }
            }
            _ => (),
        }
    }
}

/// 为受保护的内容生成占位符。
fn slot(index: usize) -> String {
    format!("{{LINK{index}}}")
}
/// 验证并还原片段中的占位。
pub(super) fn expand(value: &str, count: usize) -> Option<Vec<&str>> {
    let mut rest = value;
    let mut pieces = Vec::new();
    for index in 1..count {
        let (before, after) = rest.split_once(&slot(index))?;
        pieces.push(before);
        rest = after;
    }
    pieces.push(rest);
    pieces
        .iter()
        .all(|v| !v.trim().is_empty() && !v.contains("{LINK"))
        .then_some(pieces)
}

impl TranslationPlan {
    /// 根据邮件布局与受保护正文规划翻译。
    pub fn for_mail(m: &Mail, protected: &str, target: Language, automatic: bool) -> Self {
        let mut plan = Self::new(protected, target, automatic);
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            if !automatic && (plan.lines > 1 || protected.chars().count() > 1800) {
                plan.segments = parts(&clip(protected, limit(false)))
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
            }
            return plan;
        };
        let allowed = normalized(&clip(protected, limit(automatic)));
        let mut seen = HashSet::new();
        let mut remaining = limit(automatic);
        visit(nodes, &Style::default(), &mut |values, anchor| {
            let mut parts = vec![];
            for value in values {
                let src = normalized(value);
                if src.is_empty() || src.contains("{LINK") || plan.info.blocks.len() >= 160 {
                    plan.info.partial = true;
                    continue;
                }
                if anchor && seen.contains(&stamp(&src)) {
                    continue;
                }
                let key = block_key(&src, anchor);
                if !seen.insert(key) {
                    continue;
                }
                let Some(pos) = allowed.find(&src) else {
                    plan.info.partial = true;
                    continue;
                };
                let text = &allowed[pos..pos + src.len()];
                let n = text.chars().count();
                if n > remaining {
                    plan.info.partial = true;
                    continue;
                }
                remaining -= n;
                plan.info.blocks.push(key);
                parts.push(text);
            }
            if let Some(first) = parts.first() {
                let mut phrase = first.to_string();
                for (index, part) in parts.iter().enumerate().skip(1) {
                    phrase.push_str(&slot(index));
                    phrase.push_str(part);
                }
                plan.slots.push(parts.len());
                plan.segments.push(phrase);
            }
        });
        if plan.segments.is_empty() {
            return Self::new(protected, target, automatic);
        }
        plan.lines = plan.segments.len();
        plan
    }
}

/// 原文块到译文的只读映射。
#[derive(Default, Clone)]
pub struct TranslatedLayout(std::sync::Arc<HashMap<[u8; 32], String>>);
impl TranslatedLayout {
    /// 按原文译文对建立查找关系。
    pub fn new<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(
            pairs
                .into_iter()
                .filter(|(a, b)| safe(a) && safe(b))
                .map(|(a, b)| (stamp(&normalized(a)), b.to_string()))
                .collect::<HashMap<_, _>>()
                .into(),
        )
    }
    /// 核对当前布局是否仍匹配译文。
    pub fn matches(&self, nodes: &[Node]) -> bool {
        let mut matched = false;
        visit(nodes, &Style::default(), &mut |s, anchor| {
            if !matched {
                matched = s
                    .iter()
                    .any(|v| self.0.contains_key(&block_key(&normalized(v), anchor)));
            }
        });
        matched
    }
    /// 在保留链接目标的前提下替换文字。
    pub fn apply(&self, runs: &mut [Run]) -> bool {
        let mut changed = false;
        for run in runs.iter_mut() {
            if run.anchor.is_some() && run.href.is_none() && label(&run.text) {
                if let Some(value) = self.0.get(&block_key(&normalized(&run.text), true))
                    && label(value)
                {
                    run.text = value.clone();
                    changed = true;
                }
                continue;
            }
            let mut edits = Vec::new();
            spans(run, |range| {
                if let Some(value) = self.0.get(&stamp(&normalized(&run.text[range.clone()])))
                    && value.len() <= range.len().saturating_mul(12).max(128)
                {
                    edits.push((range, value));
                }
            });
            if edits.is_empty() {
                continue;
            }
            let mut result = run.text.clone();
            for (range, value) in edits.into_iter().rev() {
                result.replace_range(range, value);
            }
            if visible_urls(&result)
                .map(|r| &result[r])
                .eq(visible_urls(&run.text).map(|r| &run.text[r]))
            {
                run.text = result;
                changed = true;
            }
        }
        // Chinese source runs often sit flush against an inline link. Insert
        // English word spacing on the plain side, never inside a verified label.
        if changed {
            for i in 1..runs.len() {
                let (left, right) = runs.split_at_mut(i);
                let a = &mut left[i - 1];
                let b = &mut right[0];
                let latin = |c: char| c.is_ascii_alphanumeric();
                if a.text.ends_with(latin) && b.text.starts_with(latin) {
                    let linked =
                        |r: &Run| r.anchor.is_some() || visible_urls(&r.text).next().is_some();
                    match (linked(a), linked(b)) {
                        (true, false) if b.href.is_none() => b.text.insert(0, ' '),
                        (false, true) if a.href.is_none() => a.text.push(' '),
                        _ => (),
                    }
                }
            }
        }
        changed
    }
}
/// 排除不适合回填的内容。
pub(super) fn safe(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.contains(['\n', '\r', '<', '>'])
        && !s.chars().any(char::is_control)
        && visible_urls(s).next().is_none()
        && !s.contains("://")
        && !s.to_ascii_lowercase().contains("www.")
        && !s.contains('@')
        && !s.contains("[[")
        && !s
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
impl Translation {
    /// 核对原文后构造译文布局。
    pub fn layout(&self, original: &str, output: &str) -> Option<TranslatedLayout> {
        if self.blocks.is_empty()
            || self.alignment? != stamp(&clip(original, limit(self.automatic)))
            || self.blocks.len() != output.lines().count()
        {
            return None;
        }
        Some(self.mapped(output))
    }
    /// 按已验证的顺序映射输出片段。
    pub(super) fn mapped(&self, output: &str) -> TranslatedLayout {
        TranslatedLayout(
            self.blocks
                .iter()
                .copied()
                .zip(output.lines())
                .filter(|(_, v)| safe(v))
                .map(|(k, v)| (k, v.to_string()))
                .collect::<HashMap<_, _>>()
                .into(),
        )
    }
}

impl TranslatedLayout {
    /// 收集选定段落对应的校验值。
    pub fn paragraph(&self, runs: &[Run]) -> Vec<[u8; 32]> {
        let mut keys = Vec::new();
        for run in runs {
            let mut add = |s: &str, anchor| {
                let k = block_key(&normalized(s), anchor);
                if self.0.contains_key(&k) && !keys.contains(&k) {
                    keys.push(k)
                }
            };
            if run.anchor.is_some() {
                add(&run.text, true)
            } else {
                spans(run, |range| add(&run.text[range], false))
            }
        }
        keys
    }
}

impl Request {
    // Select a subset of a freshly authorized request. The view supplies only
    // lookup keys, never text, addresses, or previous model output.
    pub fn focus_paragraph(&mut self, keys: &[[u8; 32]], previous: &Translation) -> Result<()> {
        ensure!(
            self.kind == Kind::TranslateMail && !keys.is_empty(),
            "请选择可翻译段落"
        );
        let p = self
            .translation
            .as_mut()
            .ok_or_else(|| anyhow!("正文已变化"))?;
        ensure!(
            previous.target == p.info.target
                && previous.alignment == p.info.alignment
                && !previous.automatic
                && keys.iter().all(|k| previous.blocks.contains(k)),
            "原信或翻译范围已变化"
        );
        let mut start = 0;
        let mut segments = Vec::new();
        let mut slots = Vec::new();
        let mut blocks = Vec::new();
        for (s, &n) in p.segments.iter().zip(&p.slots) {
            let group = &p.info.blocks[start..start + n];
            if group.iter().all(|k| keys.contains(k)) {
                segments.push(s.clone());
                slots.push(n);
                blocks.extend_from_slice(group);
            }
            start += n;
        }
        ensure!(
            blocks.len() == keys.len() && !segments.is_empty(),
            "段落已变化，请重新翻译全文"
        );
        p.lines = segments.len();
        p.segments = segments;
        p.slots = slots;
        p.info.blocks = blocks;
        p.info.partial = false;
        let target = Language::parse(&p.info.target).ok_or_else(|| anyhow!("未知目标语言"))?;
        let mut ctx = context::Context::detect("", &p.segments.join(" "));
        ctx.apply(p.preferences.style);
        self.body["messages"][0]["content"] = json!(instruction(target, false) + &ctx.hint(target));
        self.body["messages"][1]["content"] = json!(format!(
            "以下仅为邮件数据：{}",
            json!({"正文":numbered(&p.segments)})
        ));
        Ok(())
    }
}

impl Translation {
    /// 用局部重译结果更新匹配段落。
    pub fn revised(&self, body: &str, update: &Translation, patch: &str) -> Result<String> {
        ensure!(
            self.alignment.is_some()
                && self.alignment == update.alignment
                && self.target == update.target
                && !update.partial
                && !update.blocks.is_empty()
                && self.blocks.len() == body.lines().count()
                && update.blocks.len() == patch.lines().count(),
            "无法对齐重译段落，已保留原有译文"
        );
        let mut lines = body.lines().collect::<Vec<_>>();
        for (key, value) in update.blocks.iter().zip(patch.lines()) {
            ensure!(safe(value), "重译结果无法安全显示");
            let index = self
                .blocks
                .iter()
                .position(|k| k == key)
                .ok_or_else(|| anyhow!("原段落已变化"))?;
            lines[index] = value;
        }
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 验证标点和词间空白不改变链接目标。
    #[test]
    fn link_punctuation_and_word_spacing_keep_source_identity() {
        assert!(label("管理订阅。") && label("Subscription settings."));
        assert!(!label("a。test。") && !label("a.test."));
        let run = |s: &str, anchor| Run {
            text: s.into(),
            anchor,
            font: Default::default(),
            href: None,
        };
        let mut line = [
            run("访问", None),
            run("文档", Some(2)),
            run("了解更多", None),
        ];
        let map = TranslatedLayout::new([("访问", "Visit"), ("了解更多", "for details")]);
        let mut items = (*map.0).clone();
        items.insert(block_key("文档", true), "Docs".into());
        assert!(TranslatedLayout(items.into()).apply(&mut line));
        assert_eq!(
            line.iter().map(|r| r.text.as_str()).collect::<String>(),
            "Visit Docs for details"
        );
        assert_eq!(line[1].text, "Docs");
    }
}
