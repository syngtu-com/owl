//! The layout supplies boundaries only. Every outgoing character is taken from
//! the already protected, size-limited text. Never serialize the reading tree.
use super::*;
use owl_core::model::reading::{Body, Node, Run, Style, navigation_labels, visible_urls};
use std::collections::{HashMap, HashSet};

fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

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
fn visit(nodes: &[Node], style: &Style, f: &mut impl FnMut(&[&str])) {
    for node in nodes {
        match node {
            Node::Group(_, s, children) => visit(children, s, f),
            Node::Line(runs) if navigation_labels(runs, style).is_none() => {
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
                            f(&sentence);
                            sentence.clear();
                        }
                        last = range.end;
                        sentence.push(&run.text[range]);
                        gap = false;
                    });
                    let tail = &run.text[last..];
                    if tail.contains('\n') {
                        if !sentence.is_empty() {
                            f(&sentence);
                            sentence.clear()
                        }
                        gap = false;
                    } else if run.anchor.is_some() || visible_urls(tail).next().is_some() {
                        gap = true
                    }
                }
                if !sentence.is_empty() {
                    f(&sentence)
                }
            }
            _ => (),
        }
    }
}

fn slot(index: usize) -> String {
    format!("{{LINK{index}}}")
}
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
    pub fn for_mail(m: &Mail, protected: &str, target: Language, automatic: bool) -> Self {
        let mut plan = Self::new(protected, target, automatic);
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            return plan;
        };
        let allowed = normalized(&clip(protected, limit(automatic)));
        let mut seen = HashSet::new();
        let mut remaining = limit(automatic);
        visit(nodes, &Style::default(), &mut |values| {
            let mut parts = vec![];
            for value in values {
                let src = normalized(value);
                if src.is_empty() || src.contains("{LINK") || plan.info.blocks.len() >= 160 {
                    plan.info.partial = true;
                    continue;
                }
                let key = stamp(&src);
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

#[derive(Default, Clone)]
pub struct TranslatedLayout(std::sync::Arc<HashMap<[u8; 32], String>>);
impl TranslatedLayout {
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
    pub fn matches(&self, nodes: &[Node]) -> bool {
        let mut matched = false;
        visit(nodes, &Style::default(), &mut |s| {
            if !matched {
                matched = s
                    .iter()
                    .any(|v| self.0.contains_key(&stamp(&normalized(v))));
            }
        });
        matched
    }
    pub fn apply(&self, runs: &mut [Run]) -> bool {
        let mut changed = false;
        for run in runs {
            let mut edits = Vec::new();
            spans(run, |range| {
                if let Some(value) = self.0.get(&stamp(&normalized(&run.text[range.clone()])))
                    && value.len() <= range.len().saturating_mul(12).max(128)
                {
                    edits.push((range, value));
                }
            });
            for (range, value) in edits.into_iter().rev() {
                run.text.replace_range(range, value);
                changed = true;
            }
        }
        changed
    }
}
fn safe(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.contains(['\n', '\r'])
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
    pub fn layout(&self, original: &str, output: &str) -> Option<TranslatedLayout> {
        if self.blocks.is_empty()
            || self.alignment? != stamp(&clip(original, limit(self.automatic)))
            || self.blocks.len() != output.lines().count()
        {
            return None;
        }
        Some(TranslatedLayout(
            self.blocks
                .iter()
                .copied()
                .zip(output.lines())
                .filter(|(_, v)| safe(v))
                .map(|(k, v)| (k, v.to_string()))
                .collect::<HashMap<_, _>>()
                .into(),
        ))
    }
}
