//! 阅读用的静态排版。没有可执行内容、任意 CSS、资源 URL 或网络能力。
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum Body {
    #[default]
    Plain,
    Html(Vec<Node>),
    Fallback,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Font {
    pub size: u8,
    pub color: u32,
    pub background: Option<u32>,
    pub family: Option<Family>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            size: 15,
            color: 0x202124,
            background: None,
            family: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    Sans,
    Serif,
    Mono,
    Verdana,
    Georgia,
    Tahoma,
    CjkSans,
    CjkSerif,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Style {
    pub align: Align,
    pub background: Option<u32>,
    pub padding: [u8; 4],
    pub border: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_accent: Option<u32>,
    pub radius: u8,
    pub width: Option<Width>,
    pub line_height: u8,
    /// 仅含有界的盒模型信息，旧缓存缺失时按结构推断分栏。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Box<Layout>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u8>,
    pub min_width: Option<Width>,
    pub justify: Option<Placement>,
    pub items: Option<Placement>,
    pub max_width: Option<Width>,
    pub margin: [u8; 4],
    pub padding_percent: [u8; 4],
    pub centered: bool,
    pub inline: bool,
    pub float_right: bool,
    pub block: bool,
    pub horizontal: bool,
    pub column: bool,
    pub gap: u8,
    pub edges: [Option<u32>; 4],
    pub min_height: u16,
    pub middle: bool,
    pub flush: bool,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Placement {
    Start,
    Center,
    End,
    Between,
    Around,
    Evenly,
    Stretch,
}

/// 独立于静态 HTML 和锚点索引版本。只用于阅读树。
pub const LAYOUT_VERSION: u8 = 2;
impl Style {
    pub fn layout_mut(&mut self) -> &mut Layout {
        self.layout.get_or_insert_with(Default::default)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Width {
    Px(u16),
    Percent(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    Section,
    Paragraph,
    Quote,
    List,
    /// 发信段落。0 为无序项，其余为当前序号。
    ListItem(u32),
    Table,
    Row,
    Cell(u8),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    /// 仅由写信界面创建。收信解析不保留可点击的外部地址。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// 收信只存原信中链接的序号。实际目标须在当前邮件的临时来源表中核对。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<u8>,
    pub font: Font,
    pub text: String,
}
/// 原生展示和邮件引用共用旧版导航识别条件。
pub fn navigation_labels<'a>(runs: &'a [Run], s: &Style) -> Option<Vec<&'a Run>> {
    if !matches!(s.width, Some(Width::Percent(50..=100))) {
        return None;
    }
    let labels = runs
        .iter()
        .filter(|r| !r.text.trim().is_empty())
        .collect::<Vec<_>>();
    if !(3..=12).contains(&labels.len())
        || labels
            .iter()
            .any(|r| r.font.size > 14 || r.text.contains('\n') || r.text.chars().count() > 12)
        || !runs.iter().any(|r| r.text.trim().is_empty())
    {
        return None;
    }
    Some(labels)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Node {
    Group(Block, Style, Vec<Node>),
    Line(Vec<Run>),
    Divider,
    Image {
        /// 远程图片按域名索引，本地内嵌图片按本封邮件的附件序号索引。
        source: ImageSource,
        index: usize,
        width: Option<Width>,
        height: Option<u16>,
        alt: String,
    },
}

#[derive(PartialEq, Eq, Clone, Debug, Serialize, Deserialize)]
pub enum ImageSource {
    Remote(String),
    Embedded,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarkdownDraft {
    pub source: Vec<Node>,
    pub attachment_id: Option<String>,
}

/// 写信界面和最终 MIME 编码共享校验，任何输入都不能直接作为 HTML。
pub fn web_link(input: &str) -> Option<String> {
    let value = input.trim();
    if value.len() > 2048
        || value.chars().any(char::is_control)
        || !(value.starts_with("https://") || value.starts_with("http://"))
    {
        return None;
    }
    let url = url::Url::parse(value).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

/// 识别正文可见地址范围，是否允许打开由阅读区单独核验。
pub fn visible_urls(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    static ADDRESS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:https?://|www\.)[a-z0-9-]+(?:\.[a-z0-9-]+)+(?::[0-9]+)?(?:[/?#][a-z0-9._~:/?#\[\]@!$&'()*+,;=%-]*)?").unwrap()
    });
    ADDRESS
        .find_iter(text)
        .take(128)
        .filter(|m| {
            !text[m.end()..].starts_with('@')
                && !text[..m.start()]
                    .ends_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '@' | '_' | '.'))
        })
        .map(|m| {
            let n = m
                .as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', ')', ']'])
                .len();
            m.start()..m.start() + n
        })
}

#[test]
fn visible_addresses_use_utf8_ranges_and_skip_userinfo() {
    let text = "网站www.example.com已开通。参考 https://docs.example.org/a?x=1，勿信 https://a.example@other.example";
    let links = visible_urls(text).map(|r| &text[r]).collect::<Vec<_>>();
    assert_eq!(links, ["www.example.com", "https://docs.example.org/a?x=1"]);
}

/// 已清洗的静态正文。图片槽只保存字节位置和资源编号，不持有授权或请求 URL。
#[derive(PartialEq, Eq, Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebDocument {
    pub version: u8,
    pub markup: String,
    pub images: Vec<(usize, ImageSource, usize)>,
}
impl WebDocument {
    // 第二版补齐同批次原生排版树的锚点序号，静态文档格式保持兼容。
    pub const VERSION: u8 = 2;
    /// 仅由宿主插入当前会话可见的图片，邮件文本不能伪造占位符。
    pub fn materialize(
        &self,
        mut lookup: impl FnMut(&ImageSource, usize) -> Option<usize>,
    ) -> Option<String> {
        if !(1..=Self::VERSION).contains(&self.version)
            || self.markup.len() > 768 * 1024
            || self.images.len() > 128
        {
            return None;
        }
        let mut html = String::new();
        let mut start = 0;
        for (pos, source, index) in &self.images {
            let chunk = self.markup.get(start..*pos)?;
            if !chunk.ends_with("<img") {
                return None;
            }
            html.push_str(chunk);
            if let Some(slot) = lookup(source, *index) {
                html.push_str(&format!(" src=\"{slot}.png\""));
            }
            start = *pos;
        }
        html.push_str(self.markup.get(start..)?);
        Some(html)
    }
}

#[test]
fn legacy_static_layout_stays_readable_until_anchor_refresh() {
    let mut doc = WebDocument {
        version: 1,
        markup: "<b>hello</b>".into(),
        images: vec![],
    };
    assert_eq!(
        doc.materialize(|_, _| None).as_deref(),
        Some("<b>hello</b>")
    );
    doc.version = WebDocument::VERSION + 1;
    assert!(doc.materialize(|_, _| None).is_none());
}
