//! 仅从结构化排版生成 MIME。原信 HTML、远程地址、任意样式都不会透传。
use super::*;
use owl_core::model::reading::*;
use std::{collections::BTreeMap, fmt::Write};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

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

fn span(html: &mut String, run: &Run) -> Result<()> {
    let f = run.font;
    if let Some(link) = &run.href {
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
    if run.href.is_some() {
        html.push_str("</a>");
    }
    Ok(())
}

fn width(html: &mut String, w: Option<Width>) -> Result<()> {
    match w {
        Some(Width::Px(n)) => write!(html, "width:{n}px;")?,
        Some(Width::Percent(n)) => write!(html, "width:{n}%;")?,
        None => (),
    }
    Ok(())
}

type Images = BTreeMap<usize, String>;
fn same_list(node: Option<&Node>, ordinal: u32) -> bool {
    matches!(node, Some(Node::Group(Block::ListItem(n), _, _)) if (*n == 0) == (ordinal == 0))
}

fn render(html: &mut String, nodes: &[Node], images: &mut Images, parent: Align) -> Result<()> {
    for (i, node) in nodes.iter().enumerate() {
        match node {
            Node::Line(runs) => {
                for run in runs {
                    span(html, run)?;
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
                html.push_str("\">");
                if children.is_empty() && matches!(block, Block::Paragraph | Block::ListItem(_)) {
                    html.push_str("<br>");
                }
                render(html, children, images, style.align)?;
                write!(html, "</{tag}>")?;
                if let Block::ListItem(n) = block
                    && !same_list(nodes.get(i + 1), *n)
                {
                    html.push_str(if *n == 0 { "</ul>" } else { "</ol>" });
                }
            }
            Node::Image {
                source: ImageSource::Embedded,
                index,
                width: w,
                height,
                alt,
            } => {
                let id = images
                    .entry(*index)
                    .or_insert_with(|| format!("{}@owl.invalid", uuid::Uuid::new_v4()));
                write!(
                    html,
                    r#"<img src="cid:{id}" alt="{}" style="display:block;max-width:100%;"#,
                    escape(alt)
                )?;
                match parent {
                    Align::Center => html.push_str("margin:0 auto;"),
                    Align::Right => html.push_str("margin-left:auto;"),
                    Align::Left => (),
                }
                width(html, *w)?;
                if let Some(h) = height {
                    write!(html, "height:{h}px;")?;
                }
                html.push_str("\">");
            }
            Node::Image { .. } => anyhow::bail!("原信远程图片需先转换为内嵌图片"),
        }
        ensure!(html.len() <= MAX_BYTES, "邮件正文过长");
    }
    Ok(())
}

pub(super) fn parts(m: &Mail) -> Result<MultiPart> {
    let mut images = Images::new();
    let plain = SinglePart::plain(m.body.clone());
    let mut parts;
    if let Some(Body::Html(nodes)) = m.reading.as_deref() {
        let mut html = String::from(
            "<!doctype html><html><head><meta charset=\"utf-8\"></head><body style=\"background-color:#ffffff;color:#202124;white-space:pre-wrap;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',Arial,sans-serif;font-size:15px;line-height:1.7;overflow-wrap:anywhere;\">",
        );
        html.push_str(r#"<div style="max-width:780px;margin:0 auto;padding:16px 4%;">"#);
        render(&mut html, nodes, &mut images, Align::Left)?;
        html.push_str("</div></body></html>");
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
    fn link(url: &str) -> Node {
        Node::Line(vec![Run {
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
    fn picture(source: ImageSource) -> Node {
        Node::Image {
            source,
            index: 1,
            width: Some(Width::Px(240)),
            height: None,
            alt: "\"><script>".into(),
        }
    }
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
        render(&mut html, &nodes, &mut Images::new(), Align::Left).unwrap();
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
    #[test]
    fn markdown_source_only_travels_as_an_explicit_attachment() {
        use std::sync::Arc;
        let raw = "# 原文 🦉\n\n**正文**\n";
        let mut m = draft(vec![Node::Line(vec![Run {
            text: "正文".into(),
            font: Font {
                bold: true,
                ..Default::default()
            },
            href: None,
        }])]);
        m.markdown = Some(Arc::new(MarkdownDraft {
            source: vec![Node::Line(vec![Run {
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
