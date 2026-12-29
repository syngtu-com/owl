// 写信与两个客户端共用受限节点，附件编号仅在当前会话有效。@author Andersen
mod quote;
use super::*;
use api::{arg, find, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use owl_app::{
    mail,
    model::{
        File, markup,
        reading::{Align, Block, Body, Font, ImageSource, Node, Run, Style, Width, web_link},
    },
    typeset,
};

/// 自动保存不丢弃撤销历史仍可能引用的本地图片，关闭后释放。
pub(super) struct Editing {
    /// 本机草稿，普通附件和正文图片分开存放。
    mail: Mail,
    /// 仅包含经过本机规范化的 PNG。
    images: Vec<File>,
    /// 独立原信不进入编辑器、模板、翻译和 Markdown 源码。
    quote: Option<Original>,
}

/// 引文只由宿主创建和恢复。页面只能预览纯文本或移除，不能传入节点或图片槽位。
struct Original {
    node: Node,
    files: Vec<File>,
    /// 仅保存经过授权和规范化的预览，原附件保持原有字节和标识。
    pixels: Vec<Option<Arc<Vec<u8>>>>,
}
/// 从当前来信正文、主题推断引文语言，不请求模型或改变翻译设置。
fn quote_language(m: &Mail, fallback: i18n::Locale) -> i18n::Locale {
    ai::Language::correspondence(&m.body)
        .or_else(|| ai::Language::correspondence(&m.subject))
        .and_then(|v| i18n::Locale::parse(v.code()))
        .unwrap_or(fallback)
}
impl Original {
    /// 正式版通过固定标题和末尾引用块保存原信，正文中的普通引用不作拆分。
    fn take(m: &mut Mail) -> Option<Self> {
        let Body::Html(nodes) = m.reading.as_mut().map(Arc::make_mut)? else {
            return None;
        };
        let Node::Group(Block::Quote, _, content) = nodes.last()? else {
            return None;
        };
        let Node::Line(header) = content.first()? else {
            return None;
        };
        if !m.original_quote
            && !header
                .first()?
                .text
                .starts_with("-------- 原邮件 --------\n发件人：")
        {
            return None;
        }
        let mut node = nodes.pop()?;
        m.original_quote = false;
        let mut files = vec![];
        typeset::collect(std::slice::from_mut(&mut node), &m.files, &mut files);
        Some(Self {
            node,
            files,
            pixels: vec![],
        })
    }

    /// 原信图片独立编号，避免附件增减后 CID 指向其他文件。
    fn append(&self, body: &mut Body, plain: &mut String, files: &mut Vec<File>) -> Result<()> {
        let Body::Html(nodes) = body else {
            anyhow::bail!("无法保留原邮件引用")
        };
        let mut node = self.node.clone();
        typeset::collect(std::slice::from_mut(&mut node), &self.files, files);
        plain.push('\n');
        plain.push_str(markup::plain(std::slice::from_ref(&node)).trim_end_matches('\n'));
        ensure!(plain.len() <= 2 * 1024 * 1024, "正文过长");
        nodes.push(node);
        Ok(())
    }
}

/// 校验图像类型和大小后再传递到正文。
fn preview(file: &File) -> Result<Value> {
    let data = file.bytes.as_ref().context("缺少正文图片")?;
    ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "图片格式错误");
    Ok(json!({"name":file.name,"data":STANDARD.encode(data.as_slice())}))
}
/// 小表格限制行列和总量。文字永不作为 HTML 解释。
fn grid(v: &Value) -> Result<Node> {
    let rows: Vec<Vec<String>> = serde_json::from_value(v.clone())?;
    ensure!(
        (1..=30).contains(&rows.len())
            && (1..=10).contains(&rows[0].len())
            && rows
                .iter()
                .all(|r| r.len() == rows[0].len() && r.iter().all(|c| c.len() <= 4096)),
        "表格过大或列数不一致"
    );
    Ok(typeset::table(rows))
}
/// 段落与字体采用有限枚举，显式插入的链接由核心重新检查。
fn rich(v: &Value, meta: &Value, images: &[File]) -> Result<(String, Body)> {
    let rows = v.as_array().context("正文格式异常")?;
    ensure!(rows.len() <= 5000, "正文过长");
    let mut nodes = Vec::new();
    let mut total = 0;
    let mut count = 0;
    let mut pictures = 0;
    for (i, row) in rows.iter().enumerate() {
        let mut parts = Vec::new();
        let mut children = Vec::new();
        let fields = row.as_array().context("段落格式异常")?;
        ensure!(fields.len() <= 4096, "段落过长");
        for part in fields {
            total += part.to_string().len();
            ensure!(total <= 4 * 1024 * 1024, "正文过长");
            if part.get("table").is_some() || part.get("picture").is_some() {
                if !parts.is_empty() {
                    children.push(Node::Line(std::mem::take(&mut parts)))
                }
                if part.get("table").is_some() {
                    children.push(grid(&part["table"])?)
                } else {
                    pictures += 1;
                    ensure!(pictures <= 12, "正文图片最多 12 张");
                    let index: usize = arg(part, "picture")?;
                    let file = images.get(index).context("图片不存在")?;
                    children.push(Node::Image {
                        source: ImageSource::Embedded,
                        index,
                        width: part["width"]
                            .as_u64()
                            .map(|n| Width::Px(n.clamp(24, 1200) as u16)),
                        height: None,
                        alt: file.name.clone(),
                    });
                }
                continue;
            }
            let t = part["text"].as_str().context("文字内容无效")?;
            let mut font = Font {
                bold: part["bold"] == true,
                italic: part["italic"] == true,
                underline: part["underline"] == true,
                strike: part["strike"] == true,
                ..Font::default()
            };
            if !part["family"].is_null() {
                font.family = Some(arg(part, "family")?)
            }
            if let Some(n) = part["size"].as_u64() {
                ensure!((8..=64).contains(&n), "字号不支持");
                font.size = n as u8
            }
            if let Some(n) = part["color"].as_u64() {
                ensure!(n <= 0xffffff, "颜色无效");
                font.color = n as u32
            }
            let href = part["link"]
                .as_str()
                .map(|v| web_link(v).context("仅支持有效的网页链接"))
                .transpose()?;
            parts.push(Run {
                text: t.into(),
                href,
                anchor: None,
                font,
            });
        }
        if !parts.is_empty() {
            children.push(Node::Line(parts))
        }
        let kind = match meta[i]["list"].as_str() {
            Some("bulletList") => {
                count = 0;
                Block::ListItem(0)
            }
            Some("orderedList") => {
                count += 1;
                Block::ListItem(count)
            }
            _ => {
                count = 0;
                Block::Paragraph
            }
        };
        let align = match meta[i]["align"].as_str() {
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            _ => Align::Left,
        };
        nodes.push(Node::Group(
            kind,
            Style {
                align,
                ..Default::default()
            },
            children,
        ));
    }
    typeset::body(&mut nodes);
    let plain = nodes
        .iter()
        .map(|n| {
            markup::plain(std::slice::from_ref(n))
                .trim_end_matches('\n')
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    ensure!(plain.len() <= 2 * 1024 * 1024, "正文过长");
    Ok((plain, Body::Html(nodes)))
}
/// 纯文本与 Markdown 的原始行不携带外部资源。
fn document(v: &Value) -> Result<(String, Body)> {
    rich(v, &Value::Null, &[])
}
/// 只读回旧版生成的普通表格。
fn cells(rows: &[Node]) -> Option<Vec<Vec<String>>> {
    rows.iter()
        .map(|r| {
            let Node::Group(Block::Row, _, cols) = r else {
                return None;
            };
            cols.iter()
                .map(|c| {
                    let Node::Group(Block::Cell(1), _, content) = c else {
                        return None;
                    };
                    let [Node::Line(runs)] = content.as_slice() else {
                        return None;
                    };
                    if runs.iter().any(|r| r.href.is_some() || r.anchor.is_some()) {
                        return None;
                    }
                    Some(runs.iter().map(|r| r.text.as_str()).collect())
                })
                .collect()
        })
        .collect()
}
/// 可逆恢复应用创建的文字、列表、图像和表格。陌生节点走保留原件的副本路径。
fn editable(m: &Mail) -> Option<Value> {
    let Body::Html(nodes) = m.reading.as_deref()? else {
        return None;
    };
    let mut blocks = vec![];
    for n in nodes {
        let Node::Group(Block::Paragraph | Block::ListItem(_), style, children) = n else {
            return None;
        };
        if style.background.is_some()
            || style.layout.is_some()
            || style.border.is_some()
            || style.width.is_some()
        {
            return None;
        }
        let mut row = vec![];
        for child in children {
            match child {
                Node::Line(runs) => {
                    for r in runs {
                        if r.anchor.is_some() || r.font.background.is_some() {
                            return None;
                        }
                        let link = match r.href.as_deref() {
                            Some(url) => Some(web_link(url)?),
                            None => None,
                        };
                        row.push(json!({
                            "text":r.text, "bold":r.font.bold, "italic":r.font.italic,
                            "strike":r.font.strike, "underline":r.font.underline,
                            "size":r.font.size, "family":r.font.family,
                            "color":r.font.color,"link":link
                        }));
                    }
                }
                Node::Group(Block::Table, _, rows) => row.push(json!({"table":cells(rows)?})),
                Node::Image {
                    source: ImageSource::Embedded,
                    index,
                    width,
                    ..
                } => {
                    let pixels = if let Some(Width::Px(n)) = width {
                        Some(n)
                    } else {
                        None
                    };
                    row.push(json!({"picture":index,"width":pixels}));
                }
                _ => return None,
            }
        }
        blocks.push(row)
    }
    Some(json!(blocks))
}
/// 空段落也能恢复对齐和列表类型。
fn metadata(m: &Mail) -> Value {
    let Some(Body::Html(nodes)) = m.reading.as_deref() else {
        return Value::Null;
    };
    let meta: Vec<_> = nodes
        .iter()
        .map(|n| {
            let Node::Group(kind, s, _) = n else {
                return Value::Null;
            };
            let align = match s.align {
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
            };
            let list = match kind {
                Block::ListItem(0) => "bulletList",
                Block::ListItem(_) => "orderedList",
                _ => "",
            };
            json!({"align":align,"list":list})
        })
        .collect();
    Value::Array(meta)
}
/// 使用与正式版相同的权限、模型能力与预算检查，确认后只翻译指定片段。
async fn translate(app: &AppHandle, s: &Session, m: &Mail, p: &Value) -> Result<Value> {
    let body = text(p, "body");
    ensure!(
        !body.trim().is_empty() && body.chars().count() <= 12000,
        "请选择不超过一万二千字的正文"
    );
    let d = s.data.lock().await;
    let db = d.db.clone();
    let assistant = d.assistant.clone();
    ensure!(
        d.profiles.can_process(&m.owner) && assistant.allows(ai::Kind::TranslateMail),
        "当前账号无法翻译"
    );
    drop(d);
    let base = db.ai_settings().await??;
    let scope = base.scoped([m.owner.as_str()], ai::Source::Assistant);
    let needs = &[
        ai::Capability::MailRead,
        ai::Capability::Read,
        ai::Capability::Reply,
    ];
    ensure!(
        scope.evaluate(needs).decision != ai::Decision::Deny,
        "当前权限禁止翻译草稿"
    );
    let scope = scope
        .for_approved_operation(needs)
        .context("请检查邮箱权限")?;
    let draft = Mail {
        owner: m.owner.clone(),
        folder: Folder::Drafts,
        body: body.into(),
        ..Default::default()
    };
    let mut req = scope.conversation_request(ai::Kind::TranslateMail, &[&draft], &[], "")?;
    let target = ai::Language::suggest(body);
    req.translate_to(target)?;
    let plan = req.translation_plan().context("缺少翻译上下文")?;
    let lang = i18n::locale(app);
    alerts::require(
        app,
        lang,
        lang.compose_translate(),
        lang.compose_translate_body(
            &base.current().context("请先配置模型")?.model,
            body.chars().count() as u64,
            lang.language(target),
        ),
        lang.access_once(),
    )
    .await?;
    let mut history = db.permission_history().await??;
    history.insert(
        0,
        ai::AuditEvent::Translate.entry(chrono::Local::now().timestamp()),
    );
    history.truncate(200);
    db.save_preference("permission_history", history).await??;
    let out = assistant.call(req, None).await;
    if !out.logs.is_empty() {
        let mut stats = db.ai_preferences().await??.1;
        for log in out.logs {
            stats.add(log)
        }
        db.save_preference("ai_stats", stats).await??;
    }
    let raw = out.result.context("翻译失败，已保留原文")?;
    ensure!(!raw.trim().is_empty(), "译文为空");
    Ok(json!(plan.finish(&raw).1))
}
/// 仅恢复本地可编辑源码，绝不把已渲染的富文本当作 Markdown。
fn markdown_source(m: &Mail) -> Option<String> {
    let md = m.markdown.as_ref()?;
    if md.source.iter().any(|n| !matches!(n,Node::Group(Block::Paragraph,_,ch) if ch.iter().all(|c|matches!(c,Node::Line(_))))) {
        return None;
    }
    let temp = Mail {
        reading: Some(Arc::new(Body::Html(md.source.clone()))),
        ..Default::default()
    };
    let rows = editable(&temp)?;
    Some(
        rows.as_array()?
            .iter()
            .map(|r| {
                r.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["text"].as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
/// 恢复页面时复用当前草稿，避免分配新邮件编号或向页面传递附件数据。
fn view(current: &Editing, source: Option<String>, copy: bool) -> Value {
    let m = &current.mail;
    let quote = current.quote.as_ref().map(Original::summary);
    json!({"quote":quote,"owner":m.owner,"meta":metadata(m),"pictures":current.images.iter().filter_map(|f|preview(f).ok()).collect::<Vec<_>>(),"attachSource":m.markdown.as_ref().is_some_and(|md|md.attachment_id.is_some()),"markdown":source,"id":m.id,"from":m.from,"to":m.to,"cc":m.cc,"subject":m.subject,"body":m.body,"blocks":editable(m),"copy":copy,"files":attachments(m)})
}
/// 一批文件全部通过普通文件和合计字节数校验后再写入草稿。限制实际读取量，防止读取期间增长。
fn pick_attachments(paths: Vec<std::path::PathBuf>, mut remaining: usize) -> Result<Vec<File>> {
    use std::io::Read;
    let mut files = Vec::new();
    ensure!(!paths.is_empty(), alerts::Cancelled);
    for path in paths {
        let meta = std::fs::symlink_metadata(&path)?;
        ensure!(
            meta.is_file() && meta.len() <= remaining as u64,
            "请选择普通文件，图片和附件合计不超过 16 MiB"
        );
        let mut data = Vec::new();
        std::fs::File::open(&path)?
            .take(remaining as u64 + 1)
            .read_to_end(&mut data)?;
        remaining = remaining
            .checked_sub(data.len())
            .context("图片和附件合计超过 16 MiB")?;
        files.push(File::new(
            path.file_name().and_then(|v| v.to_str()).unwrap_or("附件"),
            data,
        ));
    }
    Ok(files)
}

/// 按当前正文实际引用的图片计算剩余字节数，不计入只为撤销保留的旧图。保存时再次校验快照。
fn remaining_bytes(m: &Mail, images: &[File], p: &Value) -> Result<usize> {
    let mut used = m.files.iter().map(|f| f.len).sum::<usize>();
    let indices: Vec<usize> = arg(p, "usedImages")?;
    ensure!(indices.len() <= 12, "正文图片最多 12 张");
    for i in indices
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
    {
        used += images.get(i).context("正文图片已变化")?.len;
    }
    mail::MAX_BYTES
        .checked_sub(used)
        .context("图片和附件合计超过 16 MiB")
}

/// 任何附件读取或投递均要求正在编辑的那一封草稿。
pub(super) async fn handle(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    if op == "resumeDraft" {
        let current = s.draft.lock().await;
        return Ok(current
            .as_ref()
            .map(|m| view(m, markdown_source(&m.mail), false))
            .unwrap_or(Value::Null));
    }
    // 预览只读，不抢占自动保存的忙碌标志。草稿锁保证引文和窗口身份一致。
    if op == "quotePreview" {
        let mut draft = s.draft.lock().await;
        let current = draft
            .as_mut()
            .filter(|v| v.mail.id == text(p, "id"))
            .context("草稿已变化")?;
        let q = current.quote.as_mut().context("引用已移除")?;
        if q.pixels.is_empty() {
            let d = s.data.lock().await;
            q.restore_preview(&d, &current.mail).await;
        }
        return Ok(q.view());
    }
    let _lock = Guard::claim(&s.busy)?;
    let mut draft = s.draft.lock().await;
    if op == "compose" {
        ensure!(draft.is_none(), "已有草稿正在编辑");
        let mut d = s.data.lock().await;
        let mut copy = false;
        let mut source = None;
        let mut quote = None;
        let mut m = match text(p, "mode") {
            "reply" | "forward" => {
                api::load_mail(&mut d, p).await?;
                let (_, m, a) = find(&d, p)?;
                let lang = quote_language(m, i18n::locale(app));
                let header = lang.mail_header(&lang.filtered(m, &m.from), &lang.subject(m));
                let mut reply = m.response_with(
                    a,
                    text(p, "mode") == "forward",
                    &header,
                    lang.risk_blocked(),
                );
                quote = Original::from_mail(s, &d, m, &mut reply, p, lang, header).await;
                reply
            }
            "edit" => {
                api::load_mail(&mut d, p).await?;
                let (_, m, a) = find(&d, p)?;
                ensure!(m.folder == Folder::Drafts, "非草稿不能编辑");
                let mut m = m.clone();
                source = markdown_source(&m);
                if m.web.is_none() && !m.restricted() {
                    quote = Original::take(&mut m);
                }
                if source.is_none()
                    && (m.markdown.is_some()
                        || m.web.is_some()
                        || m.reading.is_some() && editable(&m).is_none())
                {
                    copy = true;
                    quote = None;
                    m.id = Mail::draft(a).id;
                    m.markdown = None;
                    m.reading = None;
                    m.web = None;
                }
                m
            }
            "new" => Mail::draft(
                d.profiles
                    .sender(arg(p, "index")?)
                    .filter(|a| a.key() == text(p, "sender"))
                    .context("请先启用邮箱")?,
            ),
            _ => anyhow::bail!("未知写信操作"),
        };
        let mut images = vec![];
        if let Some(md) = m.markdown.as_ref() {
            m.files.retain(|f| Some(&f.id) != md.attachment_id.as_ref());
        } else if let Some(Body::Html(nodes)) = m.reading.as_mut().map(Arc::make_mut) {
            typeset::collect(nodes, &m.files, &mut images);
            ensure!(
                images.len() <= 12
                    && images.iter().map(|f| f.len).sum::<usize>() <= mail::MAX_BYTES,
                "正文图片过多"
            );
            m.files.retain(|f| !images.iter().any(|i| i.id == f.id));
            for f in &mut images {
                f.bytes = Some(Arc::new(d.db.data(f.clone()).await??));
                preview(f)?;
            }
        }
        if let Some(q) = &quote {
            m.files.retain(|f| !q.files.iter().any(|i| i.id == f.id));
        }
        let current = Editing {
            mail: m,
            images,
            quote,
        };
        let value = view(&current, source, copy);
        *draft = Some(current);
        s.editing.store(true, Ordering::SeqCst);
        return Ok(value);
    }
    let Editing {
        mail: m,
        images,
        quote,
    } = draft.as_mut().context("请重新打开草稿")?;
    ensure!(m.id == text(p, "id"), "草稿已变化");
    if op == "cancelDraft" {
        *draft = None;
        s.finish_editing();
        return Ok(Value::Null);
    }
    if op == "draftTranslation" {
        let _policy = s.policy.write().await;
        return translate(app, s, m, p).await;
    }
    // 附加文件时预留仍会随信保存的引文图片大小。最终保存还会按实际文件复核。
    let available = || -> Result<usize> {
        let total = remaining_bytes(m, images, p)?;
        if p["removeQuote"] == true {
            return Ok(total);
        }
        let used = quote
            .as_ref()
            .map_or(0, |q| q.files.iter().map(|f| f.len).sum());
        total.checked_sub(used).context("图片和附件合计超过 16 MiB")
    };
    if op == "picture" {
        let active = p["usedImages"].as_array().map_or(0, Vec::len);
        let free = available()?
            .min(mail::MAX_BYTES.saturating_sub(images.iter().map(|f| f.len).sum::<usize>()));
        let slots = 12usize
            .saturating_sub(active)
            .min(24usize.saturating_sub(images.len()));
        ensure!(slots > 0, "正文图片最多 12 张，历史已满时请保存并重新打开");
        let raw = if let Some(b) = p["bytes"].as_str() {
            ensure!(b.len() <= 5_592_408, "图片过大");
            vec![File::new("image.png", STANDARD.decode(b)?)]
        } else {
            let dialog = app
                .dialog()
                .file()
                .add_filter("图片", &["png", "jpg", "jpeg", "webp", "gif"]);
            tauri::async_runtime::spawn_blocking(move || -> Result<Vec<File>> {
                let selected = dialog.blocking_pick_files().context(alerts::Cancelled)?;
                ensure!(selected.len() <= slots, "正文图片过多，请减少所选图片");
                let paths = selected
                    .into_iter()
                    .map(|v| v.into_path())
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                pick_attachments(paths, free)
            })
            .await??
        };
        let files = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<File>> {
            let mut remaining = free;
            let mut batch = Vec::new();
            for file in raw {
                let bytes = file.bytes.context("缺少图片内容")?;
                ensure!(bytes.len() <= 4194304, "单张图片不得超过 4 MiB");
                let png = mail::inline_png(&bytes)?;
                remaining = remaining
                    .checked_sub(png.len())
                    .context("图片和附件合计超过 16 MiB")?;
                let stem = std::path::Path::new(&file.name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image");
                batch.push(File::new(&format!("{stem}.png"), png));
            }
            Ok(batch)
        })
        .await??;
        let mut result = Vec::new();
        for (i, f) in files.iter().enumerate() {
            result.push(json!({"index":images.len()+i,"picture":preview(f)?}));
        }
        images.extend(files);
        return Ok(Value::Array(result));
    }
    if op == "stationery" {
        // 切换发件人不必先写入草稿，签名始终限于当前选中的已启用发件身份。
        let d = s.data.lock().await;
        let db = d.db.clone();
        let owner = d
            .profiles
            .enabled()
            .find(|(_, a)| a.key() == text(p, "sender"))
            .context("请重新选择已启用的发件邮箱")?
            .1
            .key();
        drop(d);
        let signature = p["signature"] == true;
        if matches!(text(p, "action"), "load" | "remove") {
            let entry: i64 = arg(p, "entry")?;
            ensure!(
                db.stationery(owner.clone())
                    .await??
                    .iter()
                    .any(|v| v.id == entry && v.owner.is_empty() != signature),
                "签名或模板已变化，请重新打开"
            );
        }
        match text(p, "action") {
            "save" => {
                let (body, Body::Html(mut nodes)) = rich(&p["blocks"], &p["meta"], images)? else {
                    anyhow::bail!("模板格式错误")
                };
                let mut files = vec![];
                typeset::collect(&mut nodes, images, &mut files);
                ensure!(
                    !body.trim().is_empty() || !files.is_empty(),
                    "请先撰写正文或选中要保存的内容"
                );
                db.save_stationery(
                    if signature {
                        owner.clone()
                    } else {
                        String::new()
                    },
                    text(p, "name").trim().into(),
                    store::stationery::Content {
                        subject: if signature {
                            String::new()
                        } else {
                            text(p, "subject").into()
                        },
                        nodes,
                        files,
                    },
                )
                .await??;
            }
            "load" => {
                let mut value = db.load_stationery(arg(p, "entry")?, owner).await??;
                let offset = images.len();
                ensure!(
                    value.files.iter().map(|f| f.len).sum::<usize>()
                        <= remaining_bytes(m, images, p)?
                        && p["usedImages"].as_array().map_or(0, Vec::len) + value.files.len() <= 12,
                    "插入后超过 12 张图片或 16 MiB 附件上限"
                );
                ensure!(
                    offset + value.files.len() <= 24
                        && images
                            .iter()
                            .chain(&value.files)
                            .map(|f| f.len)
                            .sum::<usize>()
                            <= mail::MAX_BYTES,
                    "图片总量过大"
                );
                let mut merged = images.clone();
                typeset::collect(&mut value.nodes, &value.files, &mut merged);
                let pictures = merged[offset..]
                    .iter()
                    .map(preview)
                    .collect::<Result<Vec<_>>>()?;
                let body = markup::plain(&value.nodes);
                let temp = Mail {
                    reading: Some(Arc::new(Body::Html(value.nodes))),
                    ..Default::default()
                };
                let blocks = editable(&temp).context("模板含有不支持的排版，已保留原件")?;
                *images = merged;
                return Ok(
                    json!({"offset":offset,"pictures":pictures,"meta":metadata(&temp),"subject":value.subject,"body":body,"blocks":blocks}),
                );
            }
            "remove" => {
                let lang = i18n::locale(app);
                let (title, body) = if signature {
                    (lang.compose_signature(), lang.compose_signature_body())
                } else {
                    (lang.compose_template(), lang.compose_template_body())
                };
                alerts::destructive(app, lang, title, body.into(), title).await?;
                db.remove_stationery(arg(p, "entry")?, owner.clone())
                    .await??;
            }
            "list" => {}
            _ => anyhow::bail!("未知模板操作"),
        }
        return Ok(json!(
            db.stationery(owner)
                .await??
                .into_iter()
                .filter(|v| v.owner.is_empty() != signature)
                .map(|v| json!({"id":v.id,"name":v.name}))
                .collect::<Vec<_>>()
        ));
    }
    if op == "attach" {
        let dialog = app.dialog().file();
        let remaining = available()?;
        let batch = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<File>> {
            let selected = dialog.blocking_pick_files().context(alerts::Cancelled)?;
            let paths = selected
                .into_iter()
                .map(|v| v.into_path())
                .collect::<std::result::Result<Vec<_>, _>>()?;
            pick_attachments(paths, remaining)
        })
        .await??;
        m.files.extend(batch);
        return Ok(attachments(m));
    }
    if op == "detach" {
        let index = arg::<usize>(p, "index")?;
        ensure!(index < m.files.len(), "找不到附件");
        m.files.remove(index);
        return Ok(attachments(m));
    }
    ensure!(matches!(op, "save" | "send"), "未知写信操作");
    let previous = m.owner.clone();
    let mut candidate = m.clone();
    let m = &mut candidate;
    let (mut body, mut rich) = if let Some(source) = p["markdown"].as_str() {
        ensure!(source.len() <= 128 * 1024, "Markdown 超过 128 KiB");
        let mut nodes = markup::parse(source);
        typeset::body(&mut nodes);
        let (_, Body::Html(original)) = document(&json!(
            source
                .split('\n')
                .map(|v| json!([{"text":v}]))
                .collect::<Vec<_>>()
        ))?
        else {
            anyhow::bail!("无效源码")
        };
        m.markdown = Some(Arc::new(owl_app::model::reading::MarkdownDraft {
            source: original,
            attachment_id: if p["attachSource"] == true {
                let f = File::new("message.md", source.as_bytes().to_vec());
                let id = f.id.clone();
                m.files.push(f);
                Some(id)
            } else {
                None
            },
        }));
        (markup::plain(&nodes), Body::Html(nodes))
    } else {
        let mut value = rich(&p["blocks"], &p["meta"], images)?;
        if let Body::Html(nodes) = &mut value.1 {
            typeset::collect(nodes, images, &mut m.files);
        }
        m.markdown = None;
        value
    };
    let keep_quote = p["removeQuote"] != true && quote.is_some();
    m.original_quote = keep_quote;
    if keep_quote && let Some(q) = quote.as_ref() {
        q.append(&mut rich, &mut body, &mut m.files)?;
    }
    m.subject = text(p, "subject").into();
    m.to = text(p, "to").into();
    m.cc = text(p, "cc").into();
    m.body = body;
    m.reading = Some(Arc::new(rich));
    m.web = None;
    m.time = chrono::Local::now().timestamp();
    let owner = s
        .data
        .lock()
        .await
        .profiles
        .enabled()
        .find(|(_, a)| a.key() == p["sender"].as_str().unwrap_or(&previous))
        .context("发件邮箱已停用")?
        .1
        .clone();
    m.from = owner.address().into();
    ensure!(
        m.files.iter().map(|f| f.len).sum::<usize>() <= mail::MAX_BYTES,
        "图片和附件合计超过 16 MiB"
    );
    let send = op == "send";
    let simulated = send && mail::simulated(&owner);
    if send {
        ensure!(
            !m.to.trim().is_empty()
                && ![&m.to, &m.cc, &m.subject]
                    .iter()
                    .any(|s| s.contains(['\r', '\n'])),
            "请检查收件人、抄送和主题"
        );
        let lang = i18n::locale(app);
        let (title, action) = if simulated {
            (lang.send_test(), lang.send_test_action())
        } else {
            (lang.send_title(), lang.send_action())
        };
        let subject = if m.subject.trim().is_empty() {
            lang.send_empty()
        } else {
            &m.subject
        };
        alerts::require(
            app,
            lang,
            title,
            lang.send_body(&m.from, &m.to, &m.cc, subject, m.files.len() as u64),
            action,
        )
        .await?;
    }
    let d = s.data.lock().await;
    let (db, rt, id) = (
        d.db.clone(),
        d.runtime.clone(),
        d.profiles.vault.get(&owner.key()).cloned(),
    );
    drop(d);
    let delivery = mail::save(db, rt, owner, id, m.clone(), send).await;
    if delivery.saved {
        let mut d = s.data.lock().await;
        d.mails.retain(|v| v.owner != previous || v.id != m.id);
        let current = draft.as_mut().context("草稿已关闭")?;
        let ordinary = std::mem::take(&mut current.mail.files);
        current.mail = m.clone();
        current.mail.original_quote = false;
        current.mail.owner = delivery.message.owner.clone();
        current.mail.files = ordinary;
        if keep_quote {
            // 只移除工作副本中的末尾引文，下一次自动保存按最新槽位重新追加。
            if let Some(Body::Html(nodes)) = current.mail.reading.as_mut().map(Arc::make_mut) {
                nodes.pop();
            }
        } else {
            current.quote = None;
        }
        if current.mail.markdown.is_none()
            && let Some(Body::Html(nodes)) = current.mail.reading.as_mut().map(Arc::make_mut)
        {
            typeset::collect(nodes, &m.files, &mut current.images);
        }
        d.mails
            .retain(|v| v.owner != delivery.message.owner || v.id != delivery.message.id);
        s.changed();
    }
    if delivery.delivered || (!send && delivery.saved && p["finish"] == true) {
        *draft = None;
        s.finish_editing();
    }
    if delivery.delivered {
        let saved = delivery.result.is_ok();
        s.status(match (simulated, saved) {
            (true, _) => Status::Simulated { saved },
            (false, true) => Status::Sent,
            (false, false) => Status::Delivered,
        });
        if !saved {
            return Ok(json!("delivered"));
        }
    }
    delivery.result.context("操作失败，请保留草稿并检查账户")?;
    Ok(json!("ok"))
}
/// 读信与写信只向页面传递文件名和字节数。保留原始顺序，让同名附件仍可按索引移除。
pub(super) fn attachments(m: &Mail) -> Value {
    Value::Array(
        m.files
            .iter()
            .map(|file| json!({"name":file.name,"len":file.len}))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 英文原信和旧中文草稿可独立恢复。普通引用不因英文内容被拆走。
    #[test]
    fn reply_language_and_structure() -> Result<()> {
        let en = i18n::Locale::parse("en").unwrap();
        let zh = i18n::Locale::DEFAULT;
        let mut m = Mail {
            body: "Please confirm the meeting.".into(),
            ..Mail::default()
        };
        assert_eq!(quote_language(&m, zh), en);
        let header = en.mail_header("qa@example.invalid", &en.subject(&m));
        assert!(header.contains("Subject: (No subject)"));
        for forward in [false, true] {
            let reply = m.response_with(&Account::default(), forward, &header, en.risk_blocked());
            assert!(reply.body.contains(&header));
        }
        m.body = "请确认会议时间".into();
        assert_eq!(quote_language(&m, en), zh);
        m.body = "123".into();
        assert_eq!(quote_language(&m, en), en);
        m.reading = Some(Arc::new(Body::Html(vec![Node::Group(
            Block::Quote,
            Style::default(),
            vec![typeset::line(header)],
        )])));
        assert!(Original::take(&mut m).is_none());
        m.original_quote = true;
        let mut restored: Mail = serde_json::from_str(&serde_json::to_string(&m)?)?;
        assert!(Original::take(&mut restored).is_some());
        assert!(!restored.original_quote);
        Ok(())
    }
    /// 旧版引用不作为可编辑内容，移除普通附件后仍能重排原图槽位。
    #[test]
    fn old_reply_quote_roundtrip() -> Result<()> {
        let (_, mut body) = document(&json!([[{"text":"新的回复"}]]))?;
        let mut files = vec![
            File::new("a.txt", vec![]),
            File::new("image-2.gif", vec![1]),
        ];
        let original = Original {
            pixels: vec![],
            node: Node::Group(
                Block::Quote,
                Style::default(),
                vec![
                    typeset::line("-------- 原邮件 --------\n发件人：alice@example.invalid".into()),
                    Node::Image {
                        source: ImageSource::Embedded,
                        index: 0,
                        width: None,
                        height: None,
                        alt: "原图".into(),
                    },
                ],
            ),
            files: vec![files[1].clone()],
        };
        let mut plain = "新的回复".to_string();
        original.append(&mut body, &mut plain, &mut files)?;
        let mut draft = Mail {
            reading: Some(Arc::new(body)),
            files,
            ..Default::default()
        };
        let restored = Original::take(&mut draft).unwrap();
        assert_eq!(restored.files[0].name, "image-2.gif");
        assert_eq!(editable(&draft).unwrap().as_array().unwrap().len(), 1);
        assert!(Original::take(&mut draft).is_none());
        draft.files.clear();
        let mut plain = "修改回复".to_string();
        restored.append(
            Arc::make_mut(draft.reading.as_mut().unwrap()),
            &mut plain,
            &mut draft.files,
        )?;
        assert_eq!(draft.files.len(), 1);
        assert_eq!(plain.matches("原邮件").count(), 1);
        assert_eq!(
            Original::take(&mut draft).unwrap().files[0].name,
            "image-2.gif"
        );
        Ok(())
    }

    /// 批量选择保留用户给定顺序，任何一个超限或无效都应整批拒绝。
    #[test]
    fn attachment_batch() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("a.csv");
        let b = temp.path().join("b.csv");
        std::fs::write(&a, b"first")?;
        std::fs::write(&b, b"second")?;
        let paths = vec![b, a];
        let files = pick_attachments(paths.clone(), 11)?;
        assert_eq!(files[0].name, "b.csv");
        assert_eq!(files[1].len, 5);
        assert!(pick_attachments(paths, 10).is_err());
        assert!(pick_attachments(vec![temp.path().to_owned()], 11).is_err());
        let m = Mail {
            files,
            ..Default::default()
        };
        let history = [
            File::new("a.png", vec![0; 3]),
            File::new("b.png", vec![1; 2]),
        ];
        assert_eq!(
            remaining_bytes(&m, &history, &json!({"usedImages":[1,1]}))?,
            mail::MAX_BYTES - 13
        );
        assert!(remaining_bytes(&m, &history, &json!({"usedImages":[2]})).is_err());
        Ok(())
    }

    /// 恢复和增减附件都沿用同一份元数据。旧草稿未读入二进制时仍显示大小，不传库内编号。
    #[test]
    fn draft_attachments() {
        let mut stored = File::new("archive/data.csv", vec![0; 1536]);
        stored.bytes = None;
        let mut draft = Editing {
            mail: Mail {
                files: vec![stored],
                ..Default::default()
            },
            images: vec![],
            quote: None,
        };
        let first = json!({"name":"data.csv", "len":1536});
        assert_eq!(view(&draft, None, false)["files"], json!([first]));
        let empty = json!({"name":"data.csv", "len":0});
        draft.mail.files.push(File::new("data.csv", vec![]));
        assert_eq!(attachments(&draft.mail), json!([first, empty]));
        draft.mail.files.remove(0);
        assert_eq!(view(&draft, None, false)["files"], json!([empty]));
    }

    /// 跨版本草稿通过已有格式持久化，未经审核的链接与活动属性不传递给 MIME。
    #[test]
    fn roundtrip() -> Result<()> {
        let (text, body) = document(
            &json!([[{"text":"客户","bold":true,"href":"https://example.invalid"}],[],[{"text":"报价"}]]),
        )?;
        assert_eq!(text, "客户\n\n报价");
        let m = Mail {
            reading: Some(Arc::new(body)),
            ..Default::default()
        };
        let value = editable(&m).unwrap();
        assert_eq!(value[0][0]["bold"], true);
        assert!(value[0][0].get("href").is_none());
        Ok(())
    }

    /// 验证跨编辑器排版与外链白名单、空行、表格和图片槽位。
    #[test]
    fn formatted_content_roundtrip() -> Result<()> {
        let pic = File::new("sample.png", vec![]);
        let blocks = json!([[{"text":"链接","link":"https://example.org/","color":255,"size":21,"family":"Georgia"}],[],[{"table":[["A","B"],["C","D"]]},{"picture":0,"width":304}]]);
        let meta = json!([{"align":"center","list":"orderedList"},{},{"align":"right"}]);
        let (_, body) = rich(&blocks, &meta, &[pic])?;
        let m = Mail {
            reading: Some(Arc::new(body)),
            ..Default::default()
        };
        let out = editable(&m).unwrap();
        for k in ["color", "size", "family", "link"] {
            assert_eq!(out[0][0][k], blocks[0][0][k]);
        }
        assert_eq!(out[1], json!([]));
        assert_eq!(out[2], blocks[2]);
        assert_eq!(metadata(&m)[0], meta[0]);
        assert!(document(&json!([[{"text":"x","link":"file:///unsafe"}]])).is_err());
        assert!(document(&json!([[{"picture":0}]])).is_err());
        assert!(document(&json!([[{"table":[["x"],[]]}]])).is_err());
        Ok(())
    }
}
