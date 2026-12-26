//! 安全的 Markdown 扩展。解析器只产生有界的文字和节点，不接受指令、文件、URL 或可执行代码。
//! @author Andersen
use super::*;
use gpui_kit::base::text::{
    CodeBlock, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use std::{collections::BTreeMap, ops::Range, sync::LazyLock};

/// 由 Kit 在每个代码块的独立作用域内注册复制动作。
pub(super) fn actions(code: &CodeBlock, _: &mut Window, _: &mut App) -> Div {
    let value = code.code();
    h_flex()
        .gap_2()
        .child(
            div()
                .max_w(px(90.))
                .truncate()
                .child(code.lang().unwrap_or_default()),
        )
        .child(
            Button::new("copy-code")
                .small()
                .ghost()
                .label("复制代码")
                .accessibility_label("复制代码")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()))
                }),
        )
}
/// 高亮按字节定位，避免复制时带入装饰或改写代码。Kit 缓存同一高亮函数的结果。
type Highlight = dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;
/// 仅共享无状态函数，不持有任何用户文档。
pub(super) fn highlighter(dark: bool) -> Arc<Highlight> {
    static LIGHT: LazyLock<Arc<Highlight>> = LazyLock::new(|| Arc::new(|c| tokens(c, false)));
    static DARK: LazyLock<Arc<Highlight>> = LazyLock::new(|| Arc::new(|c| tokens(c, true)));
    if dark { DARK.clone() } else { LIGHT.clone() }
}
/// 对常用配置、SQL 和程序文本进行线性扫描，跳过未声明语言和超大代码块。
fn tokens(code: &CodeBlock, dark: bool) -> Vec<(Range<usize>, HighlightStyle)> {
    let s = code.code();
    let mut out = Vec::new();
    if s.len() > 32768 || code.lang().is_none() {
        return out;
    }
    let colors = if dark {
        [0x8ddab1, 0xb6a3ff, 0xffbd82, 0x9aa3af]
    } else {
        [0x146444, 0x7242ab, 0x984a08, 0x697383]
    };
    let mut it = s.char_indices().peekable();
    while let Some((start, c)) = it.next() {
        let kind = if matches!(c, '"' | '\'' | '`') {
            let mut escape = false;
            for (_, x) in it.by_ref() {
                if !escape && (x == c || x == '\n') {
                    break;
                }
                escape = !escape && x == '\\';
            }
            0
        } else if c == '#' || s[start..].starts_with("//") || s[start..].starts_with("-- ") {
            while it.next_if(|(_, x)| *x != '\n').is_some() {}
            3
        } else if c.is_ascii_digit() {
            while it
                .next_if(|(_, x)| x.is_ascii_digit() || *x == '.')
                .is_some()
            {}
            2
        } else if c.is_ascii_alphabetic() || c == '_' {
            while it
                .next_if(|(_, x)| x.is_ascii_alphanumeric() || *x == '_')
                .is_some()
            {}
            let end = it.peek().map_or(s.len(), |x| x.0);
            if !matches!(
                s[start..end].to_ascii_lowercase().as_str(),
                "if" | "else"
                    | "for"
                    | "while"
                    | "match"
                    | "use"
                    | "return"
                    | "fn"
                    | "let"
                    | "mut"
                    | "const"
                    | "var"
                    | "function"
                    | "export"
                    | "true"
                    | "false"
                    | "null"
                    | "none"
                    | "async"
                    | "await"
                    | "def"
                    | "class"
                    | "import"
                    | "from"
                    | "select"
                    | "where"
                    | "order"
                    | "by"
                    | "join"
                    | "as"
                    | "in"
                    | "pub"
                    | "struct"
                    | "impl"
                    | "enum"
                    | "type"
                    | "self"
            ) {
                continue;
            }
            1
        } else {
            continue;
        };
        let end = it.peek().map_or(s.len(), |x| x.0);
        out.push((
            start..end,
            HighlightStyle {
                color: Some(rgb(colors[kind]).into()),
                ..Default::default()
            },
        ));
        if out.len() == 2048 {
            break;
        }
    }
    out
}

/// 常见 TeX 数学记号。未知控制序列完整回退，绝不调用外部解释器。
fn formula(input: &str, depth: u8) -> Option<String> {
    if depth > 8 || input.len() > 1536 || input.trim().is_empty() {
        return None;
    }
    /// 提取平衡花括号内的一个参数或单个字符。
    fn argument<'a>(s: &mut &'a str) -> Option<&'a str> {
        if let Some(rest) = s.strip_prefix('{') {
            let mut level = 0;
            for (i, c) in rest.char_indices() {
                match c {
                    '{' => level += 1,
                    '}' if level == 0 => {
                        *s = &rest[i + 1..];
                        return Some(&rest[..i]);
                    }
                    '}' => level -= 1,
                    _ => {}
                }
            }
            None
        } else {
            let (a, b) = s.split_at(s.chars().next()?.len_utf8());
            *s = b;
            Some(a)
        }
    }
    let mut s = input;
    let mut out = String::new();
    while let Some(c) = s.chars().next() {
        s = &s[c.len_utf8()..];
        match c {
            '\\' => {
                let len = s.bytes().take_while(u8::is_ascii_alphabetic).count();
                let cmd = &s[..len];
                s = &s[len..];
                match cmd {
                    "frac" | "dfrac" | "tfrac" => {
                        let n = formula(argument(&mut s)?, depth + 1)?;
                        let d = formula(argument(&mut s)?, depth + 1)?;
                        out.push_str(&format!("({n})⁄({d})"));
                    }
                    "sqrt" => {
                        out.push_str(&format!("√({})", formula(argument(&mut s)?, depth + 1)?))
                    }
                    "text" | "mathrm" | "mathbf" => {
                        out.push_str(&formula(argument(&mut s)?, depth + 1)?)
                    }
                    _ => out.push_str(match cmd {
                        "alpha" => "α",
                        "beta" => "β",
                        "gamma" => "γ",
                        "delta" => "δ",
                        "theta" => "θ",
                        "pi" => "π",
                        "mu" => "μ",
                        "sigma" => "σ",
                        "omega" => "ω",
                        "lambda" => "λ",
                        "epsilon" => "ε",
                        "Delta" => "Δ",
                        "Sigma" => "Σ",
                        "sum" => "∑",
                        "int" => "∫",
                        "prod" => "∏",
                        "times" => "×",
                        "cdot" => "·",
                        "div" => "÷",
                        "infty" => "∞",
                        "to" => "→",
                        "Rightarrow" => "⇒",
                        "pm" => "±",
                        "le" | "leq" => "≤",
                        "ge" | "geq" => "≥",
                        "neq" => "≠",
                        "approx" => "≈",
                        "partial" => "∂",
                        "sin" => "sin",
                        "cos" => "cos",
                        "log" => "log",
                        "ln" => "ln",
                        "lim" => "lim",
                        "left" | "right" => "",
                        _ => return None,
                    }),
                }
            }
            '^' | '_' => {
                let a = formula(argument(&mut s)?, depth + 1)?;
                let chars = if c == '^' {
                    "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱⁿ"
                } else {
                    "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ᵢₙ"
                };
                let mapped: Option<String> = a
                    .chars()
                    .map(|v| chars.chars().nth("0123456789+-=()in".find(v)?))
                    .collect();
                if let Some(a) = mapped {
                    out.push_str(&a)
                } else {
                    out.push_str(&format!("{c}({a})"));
                }
            }
            '{' => {
                let mut r = &input[input.len() - s.len() - 1..];
                out.push_str(&formula(argument(&mut r)?, depth + 1)?);
                s = r;
            }
            '}' | '<' if s.starts_with('!') => return None,
            '}' | '$' => return None,
            _ => out.push(c),
        }
    }
    Some(out)
}
/// 区分行内公式和独立公式；货币和未支持的语法继续显示源文。
struct Math(bool);
impl MarkdownPlugin for Math {
    fn name(&self) -> &str {
        if self.0 {
            "owl-equation"
        } else {
            "owl-inline-math"
        }
    }
    fn is_block(&self) -> bool {
        self.0
    }
    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let value = match node {
            Node::Math(m) if self.0 => &m.value,
            Node::Code(c)
                if self.0 && matches!(c.lang.as_deref(), Some("math" | "latex" | "tex")) =>
            {
                &c.value
            }
            Node::InlineMath(m)
                if !self.0
                    && !m.value.contains('\n')
                    && (m.value.contains(['^', '_', '+', '=', '\\', '*', '/'])
                        || m.value.chars().count() == 1
                            && m.value.starts_with(char::is_alphabetic)) =>
            {
                &m.value
            }
            _ => return None,
        };
        let display = formula(value, 0)?;
        Some(
            MarkdownNode::new(self.name(), ())
                .text(display)
                .markdown(cx.node_source(node)?.to_owned()),
        )
    }
    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .font_family("Times New Roman")
            .when(self.0, |v| {
                v.w_full().text_center().py_2().text_size(px(18.))
            })
            .child(node.as_text().to_owned())
    }
}

/// 流程边或时序消息。仅保留本地标签，绝不解释样式、点击和初始化指令。
#[derive(Debug)]
struct Diagram {
    /// 竖向流程布局。
    vertical: bool,
    /// 按原文顺序保留全部边、分支和说明。
    edges: Vec<(String, String, String)>,
}
/// 解析有限的 Mermaid 节点标签。
fn endpoint(s: &str, labels: &mut BTreeMap<String, String>) -> Option<String> {
    let s = s.trim();
    let end = s.find(['[', '(', '{']).unwrap_or(s.len());
    let id = s[..end].trim();
    if id.is_empty() || id.len() > 96 || !id.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    if end < s.len() {
        let label = s[end..].trim_matches(['[', ']', '(', ')', '{', '}', '"']);
        if label.is_empty() {
            return None;
        }
        labels.insert(id.into(), label.into());
    }
    Some(id.into())
}
/// 支持普通有向图、带标签的分支和时序消息，超限或未知语句回退至代码块。
fn diagram(s: &str) -> Option<Diagram> {
    if s.len() > 4096 || s.contains(['<', '`']) {
        return None;
    }
    let mut lines = s
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let head = lines.next()?;
    let seq = head == "sequenceDiagram";
    let vertical = matches!(
        head,
        "flowchart TD" | "graph TD" | "graph TB" | "flowchart TB"
    );
    if !seq && !vertical && !matches!(head, "graph LR" | "flowchart LR") {
        return None;
    }
    let mut labels = BTreeMap::new();
    let mut edges = Vec::new();
    for line in lines {
        if seq && let Some(s) = line.strip_prefix("participant ") {
            let (key, v) = s.split_once(" as ").unwrap_or((s, s));
            labels.insert(key.to_owned(), v.to_owned());
            continue;
        }
        if seq {
            let (s, msg) = line.split_once(':')?;
            let (a, b) = s
                .split_once("-->>")
                .or_else(|| s.split_once("->>"))
                .or_else(|| s.split_once("->"))?;
            edges.push((
                endpoint(a, &mut labels)?,
                msg.trim().to_string(),
                endpoint(b, &mut labels)?,
            ));
        } else {
            let mut chain = line.split("-->");
            let mut from = endpoint(chain.next()?, &mut labels)?;
            for to in chain {
                let (msg, node) = if let Some(v) = to.trim().strip_prefix('|') {
                    v.split_once('|')?
                } else {
                    ("", to)
                };
                let dest = endpoint(node, &mut labels)?;
                edges.push((from, msg.to_owned(), dest.clone()));
                from = dest;
            }
        }
        if edges.len() > 32 {
            return None;
        }
    }
    if edges.is_empty() {
        return None;
    }
    for (a, _, b) in &mut edges {
        for name in [a, b] {
            if let Some(v) = labels.get(name) {
                name.clone_from(v);
            }
        }
    }
    Some(Diagram { vertical, edges })
}
/// 原生流程图组件；保留 Markdown 来源供选择和复制。
struct Chart;
impl MarkdownPlugin for Chart {
    fn name(&self) -> &str {
        "owl-mermaid"
    }
    fn is_block(&self) -> bool {
        true
    }
    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Code(code) = node else {
            return None;
        };
        if code.lang.as_deref() != Some("mermaid") {
            return None;
        }
        if let Some(series) = super::series::Series::parse(&code.value) {
            return Some(
                MarkdownNode::new(self.name(), series)
                    .text(code.value.clone())
                    .markdown(cx.node_source(node)?.to_owned()),
            );
        }
        let graph = diagram(&code.value)?;
        Some(
            MarkdownNode::new(self.name(), graph)
                .text(code.value.clone())
                .markdown(cx.node_source(node)?.to_owned()),
        )
    }
    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut chart = v_flex().w_full().min_w_0().items_center().gap_2().py_2();
        if let Some(series) = node.data::<super::series::Series>() {
            return chart.child(series.view());
        }
        let Some(g) = node.data::<Diagram>() else {
            return chart.child(node.as_text().to_owned());
        };
        let label = |s: &str| {
            div()
                .min_w_0()
                .max_w_full()
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(rgba(0x558ddd99))
                .bg(rgba(0x558ddd19))
                .text_center()
                .child(s.to_string())
        };
        let mut prev = None;
        for (a, msg, b) in &g.edges {
            let row = if g.vertical {
                v_flex().items_center()
            } else {
                h_flex().justify_center().flex_wrap()
            };
            let row = row
                .w_full()
                .min_w_0()
                .gap_1()
                .when(!g.vertical || prev != Some(a), |r| r.child(label(a)));
            let arrow = if g.vertical { "↓" } else { "→" };
            chart = chart.child(
                row.child(
                    div()
                        .text_center()
                        .min_w_0()
                        .child(format!("{msg} {arrow}")),
                )
                .child(label(b)),
            );
            prev = Some(b);
        }
        chart
    }
}
/// 使用固定的解析版本使 GPUI Kit 复用未变化的块及增量选区。
pub(super) fn extensions() -> MarkdownExtensions {
    MarkdownExtensions::default()
        .plugin(Math(false))
        .plugin(Math(true))
        .plugin(Chart)
        .raw_html(false)
        .parser_revision(1)
}
#[cfg(test)]
mod tests {
    use super::{diagram, formula};
    /// 验证常用公式、复杂度上限与未知命令。
    #[test]
    fn equations_are_bounded() {
        assert_eq!(
            formula(r"E=mc^2+\sqrt{\alpha_1}", 0).as_deref(),
            Some("E=mc²+√(α₁)")
        );
        assert_eq!(formula(r"\frac{x}{y}", 0).unwrap(), "(x)⁄(y)");
        assert!(formula(r"\input{secret}", 0).is_none());
        assert!(formula(&"{".repeat(512), 0).is_none());
    }
    /// 只解析数据边，不接受脚本、指令或超量数据。
    #[test]
    fn diagrams_have_no_actions() {
        let d = diagram("flowchart TD\nA[收信] -->|检查| B{安全} --> C[展示]").unwrap();
        assert_eq!(d.edges[0].0, "收信");
        assert_eq!(d.edges[1].0, "安全");
        assert!(diagram("sequenceDiagram\nA->>B: hello").is_some());
        assert!(diagram("graph LR;A-->B;click B href").is_none());
        assert!(diagram(&format!("graph TD;{}", "A-->B;".repeat(33))).is_none());
    }
}
