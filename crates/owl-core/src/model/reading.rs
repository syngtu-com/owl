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
    pub font: Font,
    pub text: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
