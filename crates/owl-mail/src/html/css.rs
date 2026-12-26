//! 邮件的静态样式子集。仅匹配当前元素及其真实祖先，不访问外部资源。
//! @author Andersen
use super::style::attr;
use html5ever::tokenizer::Tag;

/// 样式匹配所需的元素特征。
#[derive(Default)]
pub(super) struct Element {
    /// 标签名称。
    name: String,
    /// 元素声明的样式类。
    classes: Vec<String>,
    /// 文档内的元素标识。
    id: String,
}
impl Element {
    /// 从已解析属性提取选择器输入。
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

/// 选择器路径中的单步匹配。
struct Step {
    /// 同步满足的简单条件。
    atoms: Vec<String>,
    /// 是否要求直接父子关系。
    direct: bool,
}
impl Step {
    /// 核对当前元素和祖先关系。
    fn matches(&self, e: &Element) -> bool {
        self.atoms.iter().all(|v| match v.as_bytes()[0] {
            b'#' => e.id == v[1..],
            b'.' => e.classes.iter().any(|s| s == &v[1..]),
            _ => v == "*" || v.eq_ignore_ascii_case(&e.name),
        })
    }
}
/// 带优先级的样式规则。
pub(super) struct Rule {
    /// 按层级匹配的选择器步骤。
    steps: Vec<Step>,
    /// 层叠匹配的优先级。
    weight: (u8, u8, u8),
    /// 可应用的样式声明。
    css: String,
}

impl Rule {
    /// 解析支持的选择器形式。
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

    /// 位集记录每一层可匹配的祖先，避免重复类名造成回溯或漏匹配。树深由 Builder 限制在 48。
    pub fn matches(&self, parents: &[&Element], current: &Element) -> bool {
        let (last, rest) = self.steps.split_last().unwrap();
        if !last.matches(current) {
            return false;
        }
        let mut positions = 1u64 << parents.len();
        let mut direct = last.direct;
        for step in rest.iter().rev() {
            let candidates = if direct {
                positions >> 1
            } else {
                (1u64 << (63 - positions.leading_zeros())) - 1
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
    /// 提取属性和值的对应关系。
    pub fn declarations(&self) -> &str {
        &self.css
    }
}

/// 按可用宽度判断媒体条件。
fn media(query: &str) -> Option<(u16, u16, Option<bool>)> {
    let compact = query
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<String>();
    let q = compact.strip_prefix("@media")?;
    let q = q.strip_prefix("only").unwrap_or(q);
    let q = q
        .strip_prefix("screenand")
        .or_else(|| q.strip_prefix("alland"))
        .unwrap_or(q);
    let mut range = (0, u16::MAX);
    let mut scheme = None;
    for part in q.split("and") {
        let (key, value) = part
            .trim()
            .strip_prefix('(')?
            .strip_suffix(')')?
            .split_once(':')?;
        if key == "prefers-color-scheme" {
            scheme = Some(match value {
                "light" => false,
                "dark" => true,
                _ => return None,
            });
            continue;
        }
        let px = value
            .trim()
            .strip_suffix("px")
            .and_then(|n| n.parse::<u16>().ok())
            .or_else(|| {
                let n = value
                    .strip_suffix("rem")
                    .or_else(|| value.strip_suffix("em"))?
                    .parse::<f32>()
                    .ok()?;
                (n.is_finite() && (0.0..=4095.0).contains(&n)).then_some((n * 16.).round() as u16)
            })?;
        match key.trim() {
            "max-width" => range.1 = range.1.min(px),
            "min-width" => range.0 = range.0.max(px),
            _ => return None,
        }
    }
    Some((range.0, range.1, scheme))
}

/// 拆分嵌套样式块。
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

/// 追加当前宽度下有效的规则。
pub(super) fn extend(rules: &mut Vec<Rule>, raw: &str, width: Option<u16>, dark: bool) {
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
            if let (Some(w), Some((lo, hi, scheme))) = (width, media(key))
                && scheme.is_none_or(|v| v == dark)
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

/// 提取需要触发重排的宽度边界。
pub(crate) fn breakpoints(markup: &str) -> Vec<u16> {
    let mut points = Vec::new();
    for css in markup.split("<style>").skip(1).take(32) {
        if let Some((sheet, _)) = css.split_once("</style>") {
            blocks(sheet, |key, _| {
                if let Some((lo, hi, scheme)) = media(key) {
                    if scheme.is_some() {
                        points.push(0);
                    }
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
