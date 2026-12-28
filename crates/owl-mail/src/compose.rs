//! 仅从结构化排版生成 MIME。原信 HTML、远程地址、任意样式都不会透传。
//! @author Andersen
use super::*;
use owl_core::model::reading::*;
use std::{collections::BTreeMap, fmt::Write};

/// 转义将写入邮件标记的文字。
pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// 将字体类别映射为兼容样式。
fn family(f: Family) -> &'static str {
    match f {
        Family::Sans => "Arial,sans-serif",
        Family::Serif => "Times New Roman,serif",
        Family::Mono => "Consolas,Menlo,monospace",
        Family::Georgia => "Georgia,serif",
        Family::Verdana => "Verdana,sans-serif",
        Family::Tahoma => "Tahoma,sans-serif",
        Family::CjkSans => "PingFang SC,Microsoft YaHei,sans-serif",
        Family::CjkSerif => "Songti SC,SimSun,serif",
    }
}

/// 输出安全链接与行内字体格式。
fn span(html: &mut String, run: &Run, preview: bool) -> Result<()> {
    let f = run.font;
    if !preview && let Some(link) = &run.href {
        let url = web_link(link).context("超链接地址无效")?;
        write!(html, r#"<a href="{}">"#, escape(&url))?;
    }
    write!(
        html,
        r#"<span style="font-size:{}px;color:#{:06x};"#,
        f.size, f.color
    )?;
    if let Some(bg) = f.background {
        write!(html, "background-color:#{bg:06x};")?;
    }
    if let Some(font) = f.family {
        write!(html, "font-family:{};", family(font))?;
    }
    if f.bold {
        html.push_str("font-weight:bold;");
    }
    if f.italic {
        html.push_str("font-style:italic;");
    }
    if f.underline || f.strike {
        html.push_str("text-decoration:");
        if f.underline {
            html.push_str("underline ");
        }
        if f.strike {
            html.push_str("line-through");
        }
        html.push(';');
    }
    write!(
        html,
        "\">{}</span>",
        escape(&run.text).replace('\n', "<br>")
    )?;
    if !preview && run.href.is_some() {
        html.push_str("</a>");
    }
    Ok(())
}

/// 写入带正确单位的宽度。
fn width(html: &mut String, w: Option<Width>) -> Result<()> {
    match w {
        Some(Width::Px(n)) => write!(html, "width:{n}px;")?,
        Some(Width::Percent(n)) => write!(html, "width:{n}%;")?,
        None => (),
    }
    Ok(())
}

/// 图片槽位与正文引用的对应关系。
type Images = BTreeMap<usize, String>;
/// 预览只接受由宿主分配的数字槽位。投递只允许本机嵌入的 CID。
enum Target<'a> {
    /// 输出 MIME，记录收件人可见的附件编号。
    Mail(&'a mut Images),
    /// 输出本机预览，拒绝的图片没有 src。
    Preview(&'a mut dyn FnMut(&ImageSource, usize) -> Option<usize>),
}

/// 小图标与旁边的状态文字共用一行，不能被误当成一组大图。
fn inline_icon(node: &Node) -> bool {
    matches!(
        node,
        Node::Image {
            width: Some(Width::Px(1..=48)),
            height: None | Some(1..=48),
            ..
        } | Node::Image {
            width: None,
            height: Some(1..=48),
            ..
        }
    )
}

/// 判断相邻条目能否沿用同一列表。
fn same_list(node: Option<&Node>, ordinal: u32) -> bool {
    matches!(node, Some(Node::Group(Block::ListItem(n), _, _)) if (*n == 0) == (ordinal == 0))
}

/// 旧版引用缺失 display 信息。仅对含图且宽度互补的两个分区推断横排。
fn paired_sections(nodes: &[Node]) -> bool {
    /// 检查排版中是否引用图片。
    fn has_image(node: &Node) -> bool {
        match node {
            Node::Image { .. } => true,
            Node::Group(_, _, children) => children.iter().any(has_image),
            _ => false,
        }
    }
    let [
        Node::Group(Block::Section, a, _),
        Node::Group(Block::Section, b, _),
    ] = nodes
    else {
        return false;
    };
    let (Some(Width::Percent(x)), Some(Width::Percent(y))) = (a.width, b.width) else {
        return false;
    };
    x > 0
        && y > 0
        && (85..=100).contains(&(u16::from(x) + u16::from(y)))
        && [a, b]
            .iter()
            .all(|s| s.layout.as_ref().is_none_or(|l| !l.block && !l.inline))
        && nodes.iter().any(has_image)
}

/// 递归输出受支持的正文结构。
fn render(
    html: &mut String,
    nodes: &[Node],
    target: &mut Target<'_>,
    parent: &Style,
    quoted: bool,
) -> Result<()> {
    let columns = quoted
        && parent
            .layout
            .as_ref()
            .is_none_or(|l| !l.column && !l.horizontal)
        && nodes.get(..2).is_some_and(paired_sections);
    let preview = matches!(target, Target::Preview(_));
    let gallery = quoted
        && !nodes.iter().any(inline_icon)
        && matches!(parent.width, Some(Width::Percent(1..=40)))
        && matches!(nodes, [Node::Image { .. }, Node::Image { .. }]);
    for (i, node) in nodes.iter().enumerate() {
        match node {
            Node::Line(runs) => {
                if quoted && i > 0 && matches!(nodes[i - 1], Node::Line(_)) {
                    html.push_str("<br>");
                }
                if quoted
                    && nodes.len() == 1
                    && let Some(labels) = navigation_labels(runs, parent)
                {
                    html.push_str(r#"<div style="display:flex;justify-content:space-between;flex-wrap:wrap;gap:8px;padding-left:12px;">"#);
                    for label in labels {
                        span(html, label, preview)?;
                    }
                    html.push_str("</div>");
                } else {
                    for run in runs {
                        span(html, run, preview)?;
                    }
                }
            }
            Node::Divider => {
                html.push_str(r#"<hr style="border:0;border-top:1px solid #dce3ee;margin:14px 0">"#)
            }
            Node::Group(block, style, children) => {
                let tag = match block {
                    Block::Table => "table",
                    Block::Row => "tr",
                    Block::Cell(_) => "td",
                    Block::Quote => "blockquote",
                    Block::Paragraph => "div",
                    Block::ListItem(n) => {
                        if !same_list(i.checked_sub(1).and_then(|p| nodes.get(p)), *n) {
                            if *n == 0 {
                                html.push_str("<ul style=\"margin:0;padding-left:2em\">");
                            } else {
                                write!(
                                    html,
                                    "<ol start=\"{n}\" style=\"margin:0;padding-left:2em\">"
                                )?;
                            }
                        }
                        "li"
                    }
                    _ => "div",
                };
                write!(html, "<{tag}")?;
                if let Block::Cell(n) = block {
                    write!(html, " colspan=\"{n}\"")?;
                    if let Some(rows) = style
                        .layout
                        .as_ref()
                        .and_then(|l| l.row_span)
                        .filter(|&n| n > 1)
                    {
                        write!(html, r#" rowspan="{rows}""#)?;
                    }
                }
                let align = match style.align {
                    Align::Left => "left",
                    Align::Center => "center",
                    Align::Right => "right",
                };
                let [t, r, b, l] = style.padding;
                write!(
                    html,
                    " style=\"text-align:{align};padding:{t}px {r}px {b}px {l}px;max-width:100%;"
                )?;
                if columns && i < 2 {
                    html.push_str("display:inline-block;vertical-align:top;box-sizing:border-box;");
                }
                if *block == Block::Quote && style.left_accent.is_none() {
                    html.push_str("margin:12px 0;padding-left:12px;border-left:2px solid #dce3ee;");
                }
                if *block == Block::Table {
                    if style.radius > 0 {
                        html.push_str("border-collapse:separate;border-spacing:0;overflow:hidden;table-layout:fixed;");
                    } else {
                        html.push_str("border-collapse:collapse;");
                    }
                }
                if let Some(c) = style.left_accent {
                    write!(html, "margin:0;border-left:3px solid #{c:06x};")?;
                }
                if let Some(bg) = style.background {
                    write!(html, "background-color:#{bg:06x};")?;
                }
                if let Some(border) = style.border {
                    write!(html, "border:1px solid #{border:06x};")?;
                }
                if style.line_height > 0 {
                    write!(html, "line-height:{}px;", style.line_height)?;
                }
                if style.radius > 0 {
                    write!(html, "border-radius:{}px;", style.radius)?;
                }
                width(html, style.width)?;
                layout_css(html, style)?;
                html.push_str("\">");
                if children.is_empty() && matches!(block, Block::Paragraph | Block::ListItem(_)) {
                    html.push_str("<br>");
                }
                render(
                    html,
                    children,
                    target,
                    style,
                    quoted || *block == Block::Quote,
                )?;
                write!(html, "</{tag}>")?;
                if let Block::ListItem(n) = block
                    && !same_list(nodes.get(i + 1), *n)
                {
                    html.push_str(if *n == 0 { "</ul>" } else { "</ol>" });
                }
            }
            Node::Image {
                source,
                index,
                width: w,
                height,
                alt,
            } => {
                // 不对整份 HTML 做 CID 字符串替换。未授权的图保留原盒子，不产生 src。
                html.push_str("<img");
                let missing = match target {
                    Target::Mail(images) => {
                        ensure!(
                            *source == ImageSource::Embedded,
                            "原信远程图片需先转换为内嵌图片"
                        );
                        let id = images
                            .entry(*index)
                            .or_insert_with(|| format!("{}@owl.invalid", uuid::Uuid::new_v4()));
                        write!(html, r#" src="cid:{id}""#)?;
                        false
                    }
                    Target::Preview(resolve) => match resolve(source, *index) {
                        Some(slot) => {
                            write!(html, r#" src="{slot}.png""#)?;
                            false
                        }
                        None => true,
                    },
                };
                let icon = inline_icon(node);
                let placeholder = if missing && !icon {
                    "图片未加载 "
                } else {
                    ""
                };
                write!(html, r#" alt="{placeholder}{}" style=""#, escape(alt))?;
                if icon {
                    html.push_str("display:inline-block;vertical-align:middle;object-fit:contain;");
                    width(html, *w)?;
                    if let Some(h) = height {
                        write!(html, "height:{h}px;")?;
                    }
                } else if gallery {
                    html.push_str(
                        "display:inline-block;vertical-align:top;max-width:49%;height:auto;",
                    );
                } else {
                    html.push_str("display:block;max-width:100%;");
                    match parent.align {
                        Align::Center => html.push_str("margin:0 auto;"),
                        Align::Right => html.push_str("margin-left:auto;"),
                        Align::Left => (),
                    }
                    width(html, *w)?;
                    if let Some(h) = height {
                        write!(html, "height:{h}px;")?;
                    }
                }
                html.push_str("\">");
            }
        }
        ensure!(html.len() <= MAX_BYTES, "邮件正文过长");
    }
    Ok(())
}

/// 拼装可发送的完整富文本文档。
fn document(nodes: &[Node], quote: Option<&Node>, target: &mut Target<'_>) -> Result<String> {
    let mut html = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\"></head><body style=\"background-color:#ffffff;color:#202124;white-space:pre-wrap;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',Arial,sans-serif;font-size:15px;line-height:1.7;overflow-wrap:anywhere;\">",
    );
    html.push_str(r#"<div style="max-width:780px;margin:0 auto;padding:16px 4%;">"#);
    render(&mut html, nodes, target, &Style::default(), false)?;
    if let Some(q) = quote {
        render(
            &mut html,
            std::slice::from_ref(q),
            target,
            &Style::default(),
            false,
        )?;
    }
    html.push_str("</div></body></html>");
    Ok(html)
}

/// 预览与 SMTP 共用编码。只有本机已准许的 PNG 能获得本次渲染的相对路径。
pub fn preview_html(
    nodes: &[Node],
    quote: Option<&Node>,
    mut resolve: impl FnMut(&ImageSource, usize) -> Option<usize>,
) -> Result<String> {
    document(nodes, quote, &mut Target::Preview(&mut resolve))
}

/// 输出邮件客户端可识别的布局样式。
fn layout_css(html: &mut String, style: &Style) -> Result<()> {
    let Some(l) = style.layout.as_deref() else {
        return Ok(());
    };
    if l.horizontal {
        html.push_str("display:flex;");
    } else if l.inline {
        html.push_str("display:inline-block;vertical-align:top;");
    }
    if l.column {
        html.push_str("flex-direction:column;");
    }
    if l.middle {
        html.push_str("vertical-align:middle;align-items:center;");
    }
    if l.float_right {
        html.push_str("float:right;");
    }
    if l.gap > 0 {
        write!(html, "gap:{}px;", l.gap)?;
    }
    if l.min_height > 0 {
        write!(html, "min-height:{}px;", l.min_height)?;
    }
    if let Some(Width::Px(n)) = l.max_width {
        write!(html, "max-width:{n}px;")?;
    }
    if l.margin != [0; 4] {
        let [t, r, b, left] = l.margin;
        write!(html, "margin:{t}px {r}px {b}px {left}px;")?;
    }
    if l.centered {
        html.push_str("margin-left:auto;margin-right:auto;");
    }
    for (i, side) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
        if let Some(c) = l.edges[i] {
            write!(html, "border-{side}:1px solid #{c:06x};")?;
        }
        if l.padding_percent[i] != 0 {
            write!(html, "padding-{side}:{}%;", l.padding_percent[i])?;
        }
    }
    Ok(())
}

/// 组合纯文本、富文本和关联附件。
pub(super) fn parts(m: &Mail) -> Result<MultiPart> {
    let mut images = Images::new();
    let plain = SinglePart::plain(m.body.clone());
    let mut parts;
    if let Some(Body::Html(nodes)) = m.reading.as_deref() {
        let html = document(nodes, None, &mut Target::Mail(&mut images))?;
        let alternatives = MultiPart::alternative().singlepart(plain);
        let rich = SinglePart::html(html);
        parts = MultiPart::mixed().multipart(if images.is_empty() {
            alternatives.singlepart(rich)
        } else {
            let mut related = MultiPart::related().singlepart(rich);
            for (&index, id) in &images {
                let file = m.files.get(index).context("正文图片缺失")?;
                let data = file.bytes.as_deref().context("正文图片不可用")?;
                ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "正文图片格式不正确");
                related = related.singlepart(
                    Attachment::new_inline_with_name(id.clone(), file.name.clone())
                        .body(data.clone(), "image/png".parse()?),
                );
            }
            alternatives.multipart(related)
        });
    } else {
        parts = MultiPart::mixed().singlepart(plain);
    }
    for (i, f) in m.files.iter().enumerate() {
        if images.contains_key(&i) {
            continue;
        }
        let data = f.bytes.as_ref().context("附件不可用")?;
        parts = parts.singlepart(
            Attachment::new(f.name.clone())
                .body((**data).clone(), "application/octet-stream".parse()?),
        );
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 构造富文本测试草稿。
    fn draft(nodes: Vec<Node>) -> Mail {
        let mut m = Mail::draft(&Account {
            email: "sender@example.invalid".into(),
            ..Default::default()
        });
        m.to = "b@example.com".into();
        m.body = "正文与链接".into();
        m.reading = Some(Body::Html(nodes).into());
        m
    }
    /// 构造带目标的行内文字。
    fn link(url: &str) -> Node {
        Node::Line(vec![Run {
            anchor: None,
            text: "看 <script> & \"附件\"\n第二行".into(),
            href: Some(url.to_owned()),
            font: Font {
                family: Some(Family::Georgia),
                size: 20,
                bold: true,
                color: 0x123456,
                ..Font::default()
            },
        }])
    }
    /// 构造带尺寸的图片节点。
    fn picture(source: ImageSource) -> Node {
        Node::Image {
            source,
            index: 1,
            width: Some(Width::Px(240)),
            height: None,
            alt: "\"><script>".into(),
        }
    }
    /// 验证多种正文、内嵌图片与附件往返一致。
    #[test]
    fn rich_alternatives_cid_and_attachment_roundtrip() {
        let mut m = draft(vec![
            link("https://example.com/?a=2&b=1"),
            Node::Group(
                Block::Quote,
                Style::default(),
                vec![Node::Group(
                    Block::Table,
                    Style::default(),
                    vec![Node::Group(
                        Block::Row,
                        Style::default(),
                        vec![Node::Group(
                            Block::Cell(2),
                            Style::default(),
                            vec![
                                picture(ImageSource::Embedded),
                                picture(ImageSource::Embedded),
                            ],
                        )],
                    )],
                )],
            ),
        ]);
        let mut png = std::io::Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(32, 32)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        m.files = vec![
            File::new("file.txt", vec![42]),
            File::new("inline.png", png.into_inner()),
        ];
        let data = build(&m).unwrap().formatted();
        let msg = MessageParser::default().parse(&data).unwrap();
        assert_eq!(msg.body_text(0).unwrap().trim(), m.body);
        let html = msg.body_html(0).unwrap();
        for s in [
            "&lt;script&gt;",
            "font-family:Georgia",
            "font-weight:bold",
            "font-size:20px",
            "color:#123456",
            "<table",
            "<blockquote",
            "<br>",
            "https://example.com/?a=2&amp;b=1",
            "colspan=\"2\"",
        ] {
            assert!(html.contains(s), "{s}: {html}");
        }
        assert!(!html.contains("<script>"));
        let cid = msg.parts.iter().find_map(|p| p.content_id()).unwrap();
        assert_eq!(html.matches(&format!("cid:{cid}")).count(), 2);
        let parsed = decode(&data).unwrap();
        assert_eq!(parsed.files.len(), 2);
        assert_eq!(parsed.files[0].name, "inline.png");
        assert_eq!(parsed.files[1].name, "file.txt");
        assert!(matches!(parsed.reading.as_deref(), Some(Body::Html(_))));
        assert!(format!("{:?}", parsed.reading).contains("source: Embedded, index: 0"));
    }
    /// 拒绝不安全链接和不完整的内嵌资源。
    #[test]
    fn rejects_unsafe_links_remote_resources_and_broken_inline_files() {
        for url in [
            "javascript:alert(1)",
            "file:///etc",
            "data:text/html,x",
            "https://a@b.test",
            "https://evil.test/\nx",
        ] {
            assert!(build(&draft(vec![link(url)])).is_err());
        }
        assert!(build(&draft(vec![picture(ImageSource::Remote("a.test".into()))])).is_err());
        assert!(build(&draft(vec![picture(ImageSource::Embedded)])).is_err());
    }

    /// 列表、对齐与缩放尺寸应编码到富文本。
    #[test]
    fn lists_alignment_and_resized_image_are_encoded_as_html() {
        let mut n = picture(ImageSource::Embedded);
        if let Node::Image { width, .. } = &mut n {
            *width = Some(Width::Px(357));
        }
        let nodes = vec![
            Node::Group(
                Block::Paragraph,
                Style {
                    align: Align::Center,
                    ..Style::default()
                },
                vec![n],
            ),
            Node::Group(
                Block::ListItem(1),
                Style::default(),
                vec![link("https://example.com")],
            ),
            Node::Group(Block::ListItem(2), Style::default(), vec![]),
            Node::Group(
                Block::ListItem(0),
                Style {
                    align: Align::Right,
                    ..Style::default()
                },
                vec![],
            ),
        ];
        let mut html = String::new();
        render(
            &mut html,
            &nodes,
            &mut Target::Mail(&mut Images::new()),
            &Style::default(),
            false,
        )
        .unwrap();
        assert_eq!(html.matches("<ol ").count(), 1);
        assert_eq!(html.matches("<li ").count(), 3);
        for value in [
            "text-align:center",
            "margin:0 auto;width:357px",
            "<ol start=\"1\"",
            "<ul ",
            "<li ",
            "text-align:right",
        ] {
            assert!(html.contains(value), "{html}");
        }
    }

    /// 历史引文保留双栏和内嵌图片。
    #[test]
    fn legacy_quote_keeps_paired_columns_and_inline_pictures() {
        let section = |n, children| {
            Node::Group(
                Block::Section,
                Style {
                    width: Some(Width::Percent(n)),
                    ..Default::default()
                },
                children,
            )
        };
        let nodes = vec![
            section(80, vec![Node::Divider]),
            section(
                20,
                vec![
                    picture(ImageSource::Embedded),
                    picture(ImageSource::Embedded),
                ],
            ),
            section(100, vec![Node::Divider]),
        ];
        assert!(
            !preview_html(&nodes, None, |_, _| Some(0))
                .unwrap()
                .contains("inline-block")
        );
        let quote = Node::Group(Block::Quote, Style::default(), nodes);
        let html = preview_html(&[], Some(&quote), |_, _| Some(0)).unwrap();
        assert_eq!(html.matches("display:inline-block").count(), 4);
        assert_eq!(html.matches("max-width:49%").count(), 2);
    }

    /// 引用导航保留标签间距。
    #[test]
    fn quote_navigation_keeps_label_spacing() {
        let runs = ["主页", " ", "帮助", " ", "关于"]
            .into_iter()
            .map(|label| Run {
                anchor: None,
                href: None,
                text: label.into(),
                font: Font {
                    size: 12,
                    ..Default::default()
                },
            })
            .collect();
        let quote = Node::Group(
            Block::Quote,
            Style::default(),
            vec![Node::Group(
                Block::Section,
                Style {
                    width: Some(Width::Percent(70)),
                    ..Default::default()
                },
                vec![Node::Line(runs)],
            )],
        );
        let html = preview_html(&[], Some(&quote), |_, _| None).unwrap();
        assert!(html.contains("justify-content:space-between"));
        assert_eq!(html.matches("<span").count(), 3);
    }

    /// 被拦截的行内图不占用整行，授权后只补数字槽位，左右单元格宽度保持不变。
    #[test]
    fn quoted_icon_layout_matches_with_or_without_pixels() {
        let icon = Node::Image {
            source: ImageSource::Remote("assets.example.org".into()),
            index: 2,
            width: Some(Width::Px(16)),
            height: Some(16),
            alt: "状态".into(),
        };
        let mut style = Style {
            width: Some(Width::Percent(20)),
            ..Default::default()
        };
        style.layout_mut().row_span = Some(2);
        let quote = Node::Group(
            Block::Quote,
            Style::default(),
            vec![Node::Group(Block::Cell(1), style, vec![icon.clone(), icon])],
        );
        let blocked = preview_html(&[], Some(&quote), |_, _| None).unwrap();
        let allowed = preview_html(&[], Some(&quote), |_, index| Some(index)).unwrap();
        assert_eq!(blocked, allowed.replace(r#" src="2.png""#, ""));
        assert_eq!(blocked.matches("width:16px;height:16px").count(), 2);
        assert_eq!(blocked.matches("display:inline-block").count(), 2);
        assert!(blocked.contains(r#"rowspan="2""#));
        for forbidden in ["图片未加载", "src=", "assets.example", "max-width:49%"] {
            assert!(!blocked.contains(forbidden), "{blocked}");
        }
        assert!(document(&[], Some(&quote), &mut Target::Mail(&mut Images::new())).is_err());
    }

    /// 预览仅解析本地槽位并去除跳转目标。
    #[test]
    fn web_preview_resolves_only_local_slots_and_never_preserves_targets() {
        let nodes = [
            link("https://example.org/private"),
            picture(ImageSource::Embedded),
        ];
        let quote = Node::Group(
            Block::Quote,
            Style::default(),
            vec![picture(ImageSource::Remote("example.org".into()))],
        );
        let preview = preview_html(&nodes, Some(&quote), |source, i| {
            (matches!(source, ImageSource::Embedded) && i == 1).then_some(3)
        })
        .unwrap();
        for expected in [
            "&lt;script&gt;",
            "src=\"3.png\"",
            "<blockquote",
            "图片未加载",
        ] {
            assert!(preview.contains(expected), "{preview}");
        }
        for forbidden in ["example.org", "href=", "cid:", "<script>"] {
            assert!(!preview.contains(forbidden), "{preview}");
        }
    }

    /// 写入行内样式以兼容邮件客户端。
    #[test]
    fn preview_styles_are_inlined_for_email_clients() {
        let m = draft(vec![
            Node::Group(
                Block::Quote,
                Style {
                    left_accent: Some(0x3667b3),
                    background: Some(0xf0f5fc),
                    ..Default::default()
                },
                vec![],
            ),
            Node::Group(
                Block::Table,
                Style {
                    radius: 8,
                    ..Default::default()
                },
                vec![],
            ),
        ]);
        let bytes = build(&m).unwrap().formatted();
        let parsed = MessageParser::default().parse(&bytes).unwrap();
        let html = parsed.body_html(0).unwrap();
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            panic!()
        };
        assert_eq!(preview_html(nodes, None, |_, _| None).unwrap(), html.trim());
        for rule in [
            "max-width:780px",
            "border-left:3px solid #3667b3",
            "background-color:#f0f5fc",
            "border-radius:8px",
            "table-layout:fixed",
        ] {
            assert!(html.contains(rule), "{html}");
        }
    }
    /// 仅在用户选择时附加标记源码。
    #[test]
    fn markdown_source_only_travels_as_an_explicit_attachment() {
        use std::sync::Arc;
        let raw = "# 原文 🦉\n\n**正文**\n";
        let mut m = draft(vec![Node::Line(vec![Run {
            anchor: None,
            text: "正文".into(),
            font: Font {
                bold: true,
                ..Default::default()
            },
            href: None,
        }])]);
        m.markdown = Some(Arc::new(MarkdownDraft {
            source: vec![Node::Line(vec![Run {
                anchor: None,
                text: raw.into(),
                font: Font::default(),
                href: None,
            }])],
            attachment_id: None,
        }));
        let bytes = build(&m).unwrap().formatted();
        let parsed = MessageParser::default().parse(&bytes).unwrap();
        assert!(parsed.attachments.is_empty());
        assert!(!parsed.body_text(0).unwrap().contains("# 原文"));
        let html = parsed.body_html(0).unwrap();
        assert!(html.contains("font-weight:bold"));
        assert!(!html.contains("**正文**"));
        let file = File::new("message.md", raw.as_bytes().to_vec());
        Arc::make_mut(m.markdown.as_mut().unwrap()).attachment_id = Some(file.id.clone());
        m.files.push(file);
        let decoded = decode(&build(&m).unwrap().formatted()).unwrap();
        assert_eq!(decoded.files.len(), 1);
        assert_eq!(decoded.files[0].name, "message.md");
        assert_eq!(
            decoded.files[0].bytes.as_deref().unwrap().as_slice(),
            raw.as_bytes()
        );
        assert!(decoded.markdown.is_none());
    }
}
