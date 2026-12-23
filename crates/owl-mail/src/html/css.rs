//! 邮件的静态样式子集。仅匹配当前元素及其真实祖先，不访问外部资源。
use super::style::attr;
use html5ever::tokenizer::Tag;

#[derive(Default)]
pub(super) struct Element {
    name: String,
    classes: Vec<String>,
    id: String,
}
impl Element {
    pub fn new(tag: &Tag) -> Self {
        Self {
            name: tag.name.to_string(),
            id: attr(tag, "id")
                .filter(|v| v.len() <= 200)
                .unwrap_or("")
                .to_owned(),
            classes: attr(tag, "class")
                .unwrap_or("")
                .split_ascii_whitespace()
                .take(24)
                .filter(|v| v.len() <= 80)
                .map(str::to_owned)
                .collect(),
        }
    }
}

struct Step {
    atoms: Vec<String>,
    direct: bool,
}
impl Step {
    fn matches(&self, e: &Element) -> bool {
        self.atoms.iter().all(|v| match v.as_bytes()[0] {
            b'#' => e.id == v[1..],
            b'.' => e.classes.iter().any(|s| s == &v[1..]),
            _ => v == "*" || v.eq_ignore_ascii_case(&e.name),
        })
    }
}
pub(super) struct Rule {
    steps: Vec<Step>,
    weight: (u8, u8, u8),
    css: String,
}

impl Rule {
    fn parse(selector: &str, body: &str) -> Option<Self> {
        if selector.len() > 160 {
            return None;
        }
        let mut steps = Vec::new();
        let mut direct = false;
        let mut weight = (0, 0, 0);
        for part in selector.replace('>', " > ").split_ascii_whitespace() {
            if part == ">" {
                if direct || steps.is_empty() {
                    return None;
                }
                direct = true;
                continue;
            }
            if steps.len() >= 6 {
                return None;
            }
            let mut atoms = Vec::new();
            let mut rest = part;
            while !rest.is_empty() {
                if atoms.len() >= 6 {
                    return None;
                }
                let skip = usize::from(rest.starts_with(['.', '#']));
                let len = rest[skip..]
                    .find(['.', '#'])
                    .map_or(rest.len(), |n| n + skip);
                let token = &rest[..len];
                if token != "*"
                    && (len == skip
                        || !token[skip..]
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
                {
                    return None;
                }
                match token.as_bytes()[0] {
                    b'#' => weight.0 += 1,
                    b'.' => weight.1 += 1,
                    b'*' => {}
                    _ => weight.2 += 1,
                }
                atoms.push(token.to_owned());
                rest = &rest[len..];
            }
            steps.push(Step { atoms, direct });
            direct = false;
        }
        (!direct && !steps.is_empty()).then(|| Self {
            steps,
            weight,
            css: body.to_owned(),
        })
    }

    // 位集记录每一层可匹配的祖先，避免重复类名造成回溯或漏匹配。树深由 Builder 限制在 24。
    pub fn matches(&self, parents: &[&Element], current: &Element) -> bool {
        let (last, rest) = self.steps.split_last().unwrap();
        if !last.matches(current) {
            return false;
        }
        let mut positions = 1u32 << parents.len();
        let mut direct = last.direct;
        for step in rest.iter().rev() {
            let candidates = if direct {
                positions >> 1
            } else {
                (1u32 << (31 - positions.leading_zeros())) - 1
            };
            positions = 0;
            for (i, e) in parents.iter().enumerate() {
                if candidates & (1 << i) != 0 && step.matches(e) {
                    positions |= 1 << i
                }
            }
            if positions == 0 {
                return false;
            }
            direct = step.direct;
        }
        true
    }
    pub fn declarations(&self) -> &str {
        &self.css
    }
}

fn media(query: &str) -> Option<(u16, u16)> {
    let q = query.strip_prefix("@media")?.trim();
    let q = q.strip_prefix("only ").unwrap_or(q);
    let q = q
        .strip_prefix("screen and ")
        .or_else(|| q.strip_prefix("all and "))
        .unwrap_or(q);
    let mut range = (0, u16::MAX);
    for part in q.split(" and ") {
        let (key, value) = part
            .trim()
            .strip_prefix('(')?
            .strip_suffix(')')?
            .split_once(':')?;
        let px = value
            .trim()
            .strip_suffix("px")?
            .trim()
            .parse::<u16>()
            .ok()?;
        match key.trim() {
            "max-width" => range.1 = range.1.min(px),
            "min-width" => range.0 = range.0.max(px),
            _ => return None,
        }
    }
    Some(range)
}

pub(super) fn blocks(raw: &str, mut visit: impl FnMut(&str, &str)) {
    let mut clean = String::new();
    let mut rest = raw;
    while let Some((prefix, tail)) = rest.split_once("/*") {
        clean.push_str(prefix);
        rest = tail.split_once("*/").map_or("", |(_, s)| s);
    }
    clean.push_str(rest);
    let mut raw = clean.as_str();
    for _ in 0..128 {
        let Some((selector, body)) = raw.split_once('{') else {
            break;
        };
        let mut depth = 1;
        let Some(end) = body.char_indices().find_map(|(i, ch)| {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        }) else {
            break;
        };
        visit(selector.trim(), &body[..end]);
        raw = &body[end + 1..];
    }
}

pub(super) fn extend(rules: &mut Vec<Rule>, raw: &str, width: Option<u16>) {
    let mut add = |selector: &str, body: &str| {
        if body.len() > 2048 || body.contains('{') {
            return;
        }
        for key in selector.split(',').map(str::trim) {
            if rules.len() >= 128 {
                return;
            }
            if let Some(rule) = Rule::parse(key, body) {
                rules.push(rule)
            }
        }
    };
    blocks(raw, |key, body| {
        if key.starts_with('@') {
            if let (Some(w), Some((lo, hi))) = (width, media(key))
                && (lo..=hi).contains(&w)
            {
                blocks(body, &mut add)
            }
        } else {
            add(key, body)
        }
    });
    rules.sort_by_key(|r| r.weight);
}

pub(crate) fn breakpoints(markup: &str) -> Vec<u16> {
    let mut points = Vec::new();
    for css in markup.split("<style>").skip(1).take(32) {
        if let Some((sheet, _)) = css.split_once("</style>") {
            blocks(sheet, |key, _| {
                if let Some((lo, hi)) = media(key) {
                    if lo != 0 {
                        points.push(lo)
                    }
                    if hi < u16::MAX {
                        points.push(hi + 1)
                    }
                }
            });
        }
    }
    points.sort_unstable();
    points.dedup();
    points
}
