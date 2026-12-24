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
            let value = part.trim();
            if value.chars().any(char::is_alphabetic)
                && !value.contains('@')
                && !value.contains('©')
                && !value.eq_ignore_ascii_case("[image]")
            {
                let a = offset + start + part.len() - part.trim_start().len();
                accept(a..a + value.len());
            }
            start = url.end;
        }
        offset += line.len();
    }
}

fn visit(nodes: &[Node], style: &Style, f: &mut impl FnMut(&str)) {
    for node in nodes {
        match node {
            Node::Group(_, s, children) => visit(children, s, f),
            Node::Line(runs) if navigation_labels(runs, style).is_none() => {
                for run in runs {
                    spans(run, |range| f(&run.text[range]));
                }
            }
            _ => (),
        }
    }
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
        let mut covered = 0;
        visit(nodes, &Style::default(), &mut |value| {
            let src = normalized(value);
            if src.is_empty() || plan.segments.len() >= 160 {
                plan.info.partial = true;
                return;
            }
            let key = stamp(&src);
            if !seen.insert(key) {
                return;
            }
            let Some(pos) = allowed.find(&src) else {
                plan.info.partial = true;
                return;
            };
            let text = &allowed[pos..pos + src.len()];
            let n = text.chars().count();
            if n > remaining {
                plan.info.partial = true;
                return;
            }
            remaining -= n;
            covered += n;
            plan.info.blocks.push(key);
            plan.segments.push(text.to_owned());
        });
        if covered == 0 {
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
                matched = self.0.contains_key(&stamp(&normalized(s)));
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
