//! 阅读用的静态排版。没有可执行内容、任意 CSS、资源 URL 或网络能力。
//! @author Andersen
use serde::{Deserialize, Serialize};

/// 原信的可用阅读方式。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum Body {
    /// 只展示纯文本。
    #[default]
    Plain,
    /// 展示解析后的网页布局。
    Html(Vec<Node>),
    /// 无法解析时使用替代文本。
    Fallback,
}

/// 行内文字的水平对齐方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    /// 从左侧起排。
    #[default]
    Left,
    /// 以容器中心对齐。
    Center,
    /// 从右侧起排。
    Right,
}

/// 行内文字的显示属性。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Font {
    /// 字号，单位为像素。
    pub size: u8,
    /// 前景颜色值。
    pub color: u32,
    /// 可选文字底色。
    pub background: Option<u32>,
    /// 可移植的字体类别。
    pub family: Option<Family>,
    /// 是否使用粗体。
    pub bold: bool,
    /// 是否使用斜体。
    pub italic: bool,
    /// 是否绘制下划线。
    pub underline: bool,
    /// 是否绘制删除线。
    pub strike: bool,
}

impl Default for Font {
    /// 无显式样式时的正文字体。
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

/// 阅读器能够识别的字体系列。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    /// 通用无衬线字体。
    Sans,
    /// 通用衬线字体。
    Serif,
    /// 等宽代码字体。
    Mono,
    /// 西文宽体无衬线。
    Verdana,
    /// 西文衬线正文。
    Georgia,
    /// 西文紧凑无衬线。
    Tahoma,
    /// 中日韩无衬线字形。
    CjkSans,
    /// 中日韩衬线字形。
    CjkSerif,
}

/// 原信块级元素的受限样式。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Style {
    /// 文字横向对齐规则。
    pub align: Align,
    /// 块的填充颜色。
    pub background: Option<u32>,
    /// 四边内间距，单位为像素。
    pub padding: [u8; 4],
    /// 边框颜色。
    pub border: Option<u32>,
    /// 左侧强调线颜色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_accent: Option<u32>,
    /// 圆角半径，单位为像素。
    pub radius: u8,
    /// 指定宽度及计量方式。
    pub width: Option<Width>,
    /// 文本行高设置。
    pub line_height: u8,
    /// 仅含有界的盒模型信息，旧缓存缺失时按结构推断分栏。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Box<Layout>>,
}

/// 可选的布局约束集合。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// 只为使用扩展样式的节点分配内存，历史文档缺省无装饰。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Box<Effects>>,
    /// 单元格跨越的行数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u8>,
    /// 容器宽度下限。
    pub min_width: Option<Width>,
    /// 主轴上的排列方式。
    pub justify: Option<Placement>,
    /// 交叉轴上的对齐方式。
    pub items: Option<Placement>,
    /// 容器宽度上限。
    pub max_width: Option<Width>,
    /// 四边外间距，单位为像素。
    pub margin: [u8; 4],
    /// 按容器宽度计算的内间距百分比。
    pub padding_percent: [u8; 4],
    /// 是否让块自身居中。
    pub centered: bool,
    /// 是否参与行内流。
    pub inline: bool,
    /// 是否靠右浮动。
    pub float_right: bool,
    /// 是否单独占用一行。
    pub block: bool,
    /// 是否横向排列子元素。
    pub horizontal: bool,
    /// 是否按列组织内容。
    pub column: bool,
    /// 子项间隔像素数。
    pub gap: u8,
    /// 各边独立的边框颜色。
    pub edges: [Option<u32>; 4],
    /// 保留的最小像素高度。
    pub min_height: u16,
    /// 是否垂直居中。
    pub middle: bool,
    /// 是否贴紧相邻内容。
    pub flush: bool,
}
/// 列表前缀的视觉样式，不改变原文和段落翻译匹配。
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ListMarker {
    /// 隐藏标记且取消悬挂缩进。
    None,
    /// 实心圆点。
    Disc,
    /// 空心圆点。
    Circle,
    /// 方形标记。
    Square,
    /// 普通数字。
    Decimal,
    /// 不足两位补零。
    Padded,
    /// 拉丁字母，参数表示大写。
    Alpha(bool),
    /// 罗马数字，参数表示大写。
    Roman(bool),
}

/// 附加样式仅保留有界数值，无脚本、原始 CSS 或资源地址。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    /// 正向字距，像素。
    pub tracking: u8,
    /// 按字素优先折行。
    pub anywhere: bool,
    /// 表格横纵间距，像素。
    pub spacing: [u8; 2],
    /// 合并相邻边界。
    pub collapse: bool,
    /// 两端颜色和角度。
    pub gradient: Option<(u32, u32, u16)>,
    /// 左上、右上、右下、左下圆角，像素。
    pub corners: Option<[u8; 4]>,
    /// 投影偏移、模糊半径及颜色。
    pub shadow: Option<(i8, i8, u8, u32)>,
    /// 单元格底部对齐。
    pub bottom: bool,
    /// 右起阅读，交由系统塑形。
    pub rtl: bool,
    /// 首个图片节点用作容器背景，仍按原图授权与缓存。
    pub backdrop: bool,
    /// 明确标识的邮件签名，只允许用户主动收起。
    pub signature: bool,
    /// 列表标记类型。未指定时保留原始编号或圆点。
    pub marker: Option<ListMarker>,
}
impl Style {
    /// 惰性分配扩展信息。
    pub fn effects_mut(&mut self) -> &mut Effects {
        self.layout_mut()
            .effects
            .get_or_insert_with(Default::default)
    }
    /// 仅读取有效样式。
    pub fn effects(&self) -> Option<&Effects> {
        self.layout.as_deref()?.effects.as_deref()
    }
}
/// 容器内的子项分布。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Placement {
    /// 靠近起始边缘。
    Start,
    /// 沿轴居中。
    Center,
    /// 靠近结束边缘。
    End,
    /// 两端贴边，间距置于子项之间。
    Between,
    /// 两端间距为内部间距的一半。
    Around,
    /// 各段空白保持相等。
    Evenly,
    /// 沿可用空间扩展。
    Stretch,
}

/// 独立于静态 HTML 和锚点索引版本。只用于阅读树。
pub const LAYOUT_VERSION: u8 = 4;
impl Style {
    /// 按需创建可修改的布局约束。
    pub fn layout_mut(&mut self) -> &mut Layout {
        self.layout.get_or_insert_with(Default::default)
    }
}
/// 支持的容器宽度表达。
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Width {
    /// 固定像素宽度。
    Px(u16),
    /// 相对父容器的百分比。
    Percent(u8),
}

/// 原信布局中的结构单元。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// 内容分区。
    Section,
    /// 独立文本段。
    Paragraph,
    /// 落在引用范围内的文字。
    Quote,
    /// 有序或无序列表。
    List,
    /// 发信段落。0 为无序项，其余为当前序号。
    ListItem(u32),
    /// 表格整体。
    Table,
    /// 表格中的一行。
    Row,
    /// 包含内容的表格单元。
    Cell(u8),
}

/// 同一组样式下连续的文字。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    /// 仅由写信界面创建。收信解析不保留可点击的外部地址。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// 收信只存原信中链接的序号。实际目标须在当前邮件的临时来源表中核对。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<u8>,
    /// 该段文字采用的字体样式。
    pub font: Font,
    /// 当前片段的可见内容。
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

/// 供原生阅读器排版的节点。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Node {
    /// 承载子项的结构容器。
    Group(Block, Style, Vec<Node>),
    /// 由多个文字片段组成的一行。
    Line(Vec<Run>),
    /// 内容分隔线。
    Divider,
    /// 按受控来源引用的图片。
    Image {
        /// 远程图片按域名索引，本地内嵌图片按本封邮件的附件序号索引。
        source: ImageSource,
        /// 对应图片资源的槽位。
        index: usize,
        /// 期望的显示宽度。
        width: Option<Width>,
        /// 期望的显示高度。
        height: Option<u16>,
        /// 图片不可用时的替代文字。
        alt: String,
    },
}

/// 图片内容的获取方式。
#[derive(PartialEq, Eq, Clone, Debug, Serialize, Deserialize)]
pub enum ImageSource {
    /// 需单独授权的远端资源。
    Remote(String),
    /// 邮件内附带的本地资源。
    Embedded,
}

/// 可继续编辑的标记文本草稿。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarkdownDraft {
    /// 原始编辑节点。
    pub source: Vec<Node>,
    /// 显式附带源码时的附件编号。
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
    /// 在正文中定位可见网址。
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

/// 核对多字节范围并排除带登录信息的网址。
#[test]
fn visible_addresses_use_utf8_ranges_and_skip_userinfo() {
    let text = "网站www.example.com已开通。参考 https://docs.example.org/a?x=1，勿信 https://a.example@other.example";
    let links = visible_urls(text).map(|r| &text[r]).collect::<Vec<_>>();
    assert_eq!(links, ["www.example.com", "https://docs.example.org/a?x=1"]);
}

/// 已清洗的静态正文。图片槽只保存字节位置和资源编号，不持有授权或请求 URL。
#[derive(PartialEq, Eq, Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebDocument {
    /// 缓存文档格式版本。
    pub version: u8,
    /// 经过限制的原信标记。
    pub markup: String,
    /// 图片槽位及其来源映射。
    pub images: Vec<(usize, ImageSource, usize)>,
}
impl WebDocument {
    /// 第二版补齐同批次原生排版树的锚点序号，静态文档格式保持兼容。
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

/// 旧缓存补全锚点之前仍须可读。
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
