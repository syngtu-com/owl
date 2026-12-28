//! 邮件资源仅按本地记录定位，窗口不可指定 URL、凭据或磁盘路径。
//! @author Andersen
use super::*;
use api::{arg, find, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use owl_app::{
    automation::Dispatcher,
    mail,
    model::reading::{Body, ImageSource},
    safety::content::{self, Decision, Item, Kind},
};

/// 使用与原生阅读器相同的布局映射。界面只取得双语文本，段落校验值留在宿主。
pub(super) struct Paragraph {
    /// 可见原文。
    pub original: String,
    /// 已对应的文字。
    pub translated: String,
    /// 仅供重新核对单段请求。
    pub keys: Vec<[u8; 32]>,
}
/// 遍历本地可见行，不按行号猜测合并或未对齐的译文。
pub(super) fn paragraphs(m: &Mail, item: &store::results::Artifact) -> Result<Vec<Paragraph>> {
    use owl_app::model::reading::{Node, Run};
    fn lines<'a>(nodes: &'a [Node], f: &mut impl FnMut(&'a [Run])) {
        for node in nodes {
            match node {
                Node::Group(_, _, nodes) => lines(nodes, f),
                Node::Line(runs) => f(runs),
                _ => {}
            }
        }
    }
    let Some(Body::Html(nodes)) = m.reading.as_deref() else {
        anyhow::bail!("原文排版已变化")
    };
    let info = item.translation.as_ref().context("缺少译文")?;
    let layout = info
        .layout(&m.body, &item.body)
        .context("原文或译文已变化")?;
    let mut pairs = vec![];
    let text = |runs: &[Run]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
    let mut bytes = 0;
    lines(nodes, &mut |runs| {
        if bytes > 512 * 1024 || pairs.len() >= 1024 {
            return;
        }
        let keys = layout.paragraph(runs);
        if keys.is_empty() {
            return;
        }
        let mut mapped = runs.to_vec();
        if layout.apply(&mut mapped) {
            let original = text(runs);
            let translated = text(&mapped);
            bytes += original.len() + translated.len();
            pairs.push(Paragraph {
                original,
                translated,
                keys,
            });
        }
    });
    ensure!(
        !pairs.is_empty() && bytes <= 512 * 1024 && pairs.len() < 1024,
        "无法安全对齐段落"
    );
    Ok(pairs)
}
/// 受限内容只允许过滤后的纯文本。
fn permitted(m: &Mail) -> bool {
    !m.restricted() && m.folder != Folder::Spam
}
/// 组合消息和组织权限。没有显式允许的内容仍需确认。
async fn guard(d: &Application, m: &Mail, kind: Kind, domain: &str) -> Result<Decision> {
    let org = d
        .assistant
        .enterprise_protection()
        .is_some_and(|p| p.blocks_content(kind));
    let rules = d.db.content_book().await??.rules;
    let decision = content::decide(&rules, m, &Item::new(kind, domain), org);
    ensure!(
        permitted(m) && matches!(decision, Decision::Allow | Decision::Ask),
        "内容受限"
    );
    Ok(decision)
}
/// 单封原信的展示快照，关联邮箱、邮件和文档实例，不延长正文或附件生命期。
#[derive(Default)]
pub(super) struct Displayed {
    /// 跨账号不可共用授权。
    owner: String,
    /// 同一账号中只有当前阅读的邮件可用。
    id: String,
    /// 列表刷新替换文档后旧图片失效。
    document: std::sync::Weak<owl_app::model::reading::WebDocument>,
    /// 仅保存远程槽位摘要及是否依赖长期授权。
    approved: std::collections::HashMap<usize, (mail::PixelProof, bool)>,
}
impl Displayed {
    /// 离线验收同时检查标识、文档和临时授权未滞留。
    #[cfg(debug_assertions)]
    pub(super) fn idle(&self) -> bool {
        self.owner.is_empty()
            && self.id.is_empty()
            && self.document.ptr_eq(&std::sync::Weak::new())
            && self.approved.is_empty()
    }
    /// 邮件被替换或 WebView 销毁后不能沿用原记录。
    fn matches(&self, m: &Mail) -> bool {
        self.owner == m.owner
            && self.id == m.id
            && m.web
                .as_ref()
                .is_some_and(|web| self.document.ptr_eq(&Arc::downgrade(web)))
    }
}
/// 引用本机图片需同时允许阅读图片和附件。
pub(super) async fn can_quote_local(d: &Application, m: &Mail) -> bool {
    permitted(m)
        && guard(d, m, Kind::Image, "").await.is_ok()
        && guard(d, m, Kind::Attachment, "").await.is_ok()
}
/// 只接受当前视图实际加载过的同一张图，拒绝改写、隐藏、跨域或已撤销的图片。不会发起下载。
pub(super) async fn quoted_remote(
    s: &Session,
    d: &Application,
    m: &Mail,
    host: &str,
    index: usize,
    p: &Value,
) -> Option<owl_app::model::File> {
    let web = m.web.as_ref()?;
    let slot = web.images.iter().position(|(_, source, n)| {
        *n == index && matches!(source,ImageSource::Remote(h) if h==host)
    })?;
    let encoded = p["visiblePictures"].get(slot.to_string())?.as_str()?;
    if encoded.len() > mail::MAX_BYTES.div_ceil(3) * 4 {
        return None;
    }
    let (proof, needs_allow) = {
        let displayed = s.pixels.lock().ok()?;
        if !displayed.matches(m) {
            return None;
        }
        *displayed.approved.get(&slot)?
    };
    let decision = guard(d, m, Kind::Image, host).await.ok()?;
    if (needs_allow && decision != Decision::Allow) || !proof.matches(encoded) {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    Some(owl_app::model::File::new(
        &format!("image-{}.png", slot + 1),
        bytes,
    ))
}

/// 静态缓存只输出数字槽位，前端在隔离文档中替换成已批准的像素。
fn markup(m: &Mail) -> Option<String> {
    if !permitted(m) {
        return None;
    }
    if let Some(web) = &m.web {
        let mut n = 0;
        return web.materialize(|_, _| {
            n += 1;
            Some(n - 1)
        });
    }
    if let Some(Body::Html(nodes)) = m.reading.as_deref() {
        return mail::preview_html(nodes, None, |source, index| {
            matches!(source, ImageSource::Embedded).then_some(index)
        })
        .ok();
    }
    None
}
/// 存储对话框打开后可能发生同步，不能把旧索引套到替换过的附件上。
fn unchanged_file(m: &Mail, index: usize, expected: &owl_app::model::File) -> bool {
    permitted(m)
        && m.files.get(index).is_some_and(|f| {
            f.id == expected.id && f.name == expected.name && f.len == expected.len
        })
}

/// 存储层复核文档、规则、有效期和摘要。缓存命中仍须在沙箱重新解码。
async fn cached_pixels(
    db: &store::Store,
    doc: store::pictures::Document,
    item: Item,
) -> Option<store::pictures::Pixels> {
    let (_, pixels) = db
        .cached_pictures(doc, vec![(item, vec![])])
        .await
        .ok()?
        .ok()?
        .pop()?;
    tauri::async_runtime::spawn_blocking(move || {
        pixels
            .into_iter()
            .map(|(i, bytes)| Some((i, mail::inline_png(&bytes).ok()?)))
            .collect::<Option<Vec<_>>>()
    })
    .await
    .ok()?
}

/// 每封邮件只有当前显示的内容可以被访问。
pub(super) async fn handle(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    let d = s.data.lock().await;
    let (_, m, a) = find(&d, p)?;
    let db = d.db.clone();
    let title = m.filtered(m.title()).to_string();
    if op == "read" {
        {
            // 排队期间主窗口可能已经销毁，不能再写回旧视图。
            let mut displayed = s.pixels.lock().unwrap();
            ensure!(s.foreground.load(Ordering::Acquire), "主窗口已关闭");
            *displayed = Displayed {
                owner: m.owner.clone(),
                id: m.id.clone(),
                document: m.web.as_ref().map(Arc::downgrade).unwrap_or_default(),
                ..Default::default()
            };
        }
        // 先计算可操作状态，确认打开、导出时还会按当前策略重验。
        let mut files = super::compose::attachments(m);
        let targets = if permitted(m) {
            content::links(m)
        } else {
            vec![]
        };
        let rules =
            if permitted(m) && (!m.files.is_empty() || m.web.is_some() || !targets.is_empty()) {
                db.content_book().await??.rules
            } else {
                vec![]
            };
        let decision_for = |kind, domain: &str| {
            let locked = d
                .assistant
                .enterprise_protection()
                .is_some_and(|org| org.blocks_content(kind));
            content::decide(&rules, m, &Item::new(kind, domain), locked)
        };
        let export = permitted(m)
            && matches!(
                decision_for(Kind::Attachment, ""),
                Decision::Ask | Decision::Allow
            );
        for (i, f) in m.files.iter().enumerate() {
            files[i]["blocked"] = json!(!export || owl_app::safety::executable(&f.name));
        }
        // 只返回沙箱中可显示的普通来源，跟踪像素永不进入自动加载列表。
        let mut sources = vec![];
        let mut domains = vec![];
        let mut approved = vec![];
        if permitted(m)
            && let Some(web) = &m.web
        {
            let items = content::inventory(m);
            if items
                .iter()
                .any(|v| v.kind == Kind::Image && !v.host.is_empty())
            {
                for item in items
                    .iter()
                    .filter(|v| v.kind == Kind::Image && !v.host.is_empty())
                {
                    let count=web.images.iter().filter(|(_,source,_)|matches!(source,ImageSource::Remote(h) if h==&item.host)).count();
                    if count == 0 {
                        continue;
                    }
                    let decision = decision_for(Kind::Image, &item.host);
                    if decision == Decision::Allow {
                        approved.push(item.host.clone());
                    }
                    let matching = rules
                        .iter()
                        .filter(|v| {
                            // 保留已暂停的匹配规则供恢复，授权决定仍使用原始规则。
                            let mut candidate = (*v).clone();
                            candidate.paused = false;
                            candidate.matches(m, item)
                        })
                        .collect::<Vec<_>>();
                    let sender = content::Rule::sender(m, item).and_then(|v| match v.scope {
                        content::Scope::Sender(s) => Some(s),
                        _ => None,
                    });
                    sources.push(json!({"host":item.host,"count":count,"approved":decision==Decision::Allow,"blocked":decision==Decision::Block,"locked":decision==Decision::Locked,"sender":sender,"rules":matching}));
                    domains.push(item.host.clone());
                }
            }
        }
        // 目的地来自核心的受控枚举，已去除 URL 账户和密码。仅供当前阅读窗口核对。
        let links = targets
            .iter()
            .enumerate()
            .map(|(id, l)| {
                let visit = l.visit
                    && matches!(
                        decision_for(Kind::Link, &l.host),
                        Decision::Allow | Decision::Ask
                    );
                json!({"id":id,"host":l.host,"address":l.address,"blocked":!visit})
            })
            .collect::<Vec<_>>();
        // 处理记录只用已核对的邮件双键读取。辅助数据缺失时仍可正常阅读，受限内容不显示记录。
        let trace = if permitted(m) {
            db.mail_trace(m.owner.clone(),m.id.clone()).await.ok().and_then(Result::ok).flatten().map(|run| json!({
                "run":run.id,"label":run.label,"state":run.state,"updated":run.updated,
                "events":run.events.iter().map(|e|json!([e.at,e.state,e.detail])).collect::<Vec<_>>()
            }))
        } else {
            None
        };
        return Ok(
            json!({"trace":trace,"title":title,"from":m.filtered(&m.from),"to":m.filtered(&m.to),"cc":m.filtered(&m.cc),"body":m.display_body(),"html":markup(m),"files":files,"links":links,"domains":domains,"approved":approved,"sources":sources,"remote":m.has_remote_images(),"reason":m.security.as_ref().map(|v|v.reason())}),
        );
    }
    let m = m.clone();
    let a = a.clone();
    let rt = d.runtime.clone();
    let index = arg::<usize>(p, "index").unwrap_or(usize::MAX);
    ensure!(permitted(&m), "受限邮件禁止此操作");
    if op == "images" && text(p, "domain").is_empty() {
        for kind in [Kind::Image, Kind::Attachment] {
            if guard(&d, &m, kind, "").await.is_err() {
                return Ok(json!({}));
            }
        }
    }
    if op == "file" {
        guard(&d, &m, Kind::Attachment, "").await?;
    }
    if op == "link" {
        let links = content::links(&m);
        let l = links
            .get(index)
            .filter(|l| l.visit)
            .context("链接不可访问")?;
        guard(&d, &m, Kind::Link, &l.host).await?;
    }
    drop(d);
    if op == "file" {
        let f = m.files.get(index).context("附件已变化")?.clone();
        ensure!(!owl_app::safety::executable(&f.name), "请勿导出可执行附件");
        let dialog = app.dialog().file().set_file_name(&f.name);
        let path = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
            .await?
            .context("已取消")?
            .into_path()?;
        ensure!(
            !owl_app::safety::executable(&path.to_string_lossy()),
            "不支持此文件类型"
        );
        let d = s.data.lock().await;
        let live = find(&d, p)?.1;
        ensure!(
            unchanged_file(live, index, &f),
            "附件已变化，请重新打开邮件"
        );
        guard(&d, live, Kind::Attachment, "").await?;
        let data = db.data(f).await??;
        db.content_event(m.owner, m.id, Kind::Attachment, "保存附件")
            .await??;
        std::io::Write::write_all(
            &mut std::fs::File::create_new(path).context("请选择未使用的文件名")?,
            &data,
        )?;
        return Ok(Value::Null);
    }
    if op == "link" {
        let links = content::links(&m);
        let l = links
            .get(index)
            .filter(|l| l.visit)
            .context("链接不可访问")?;
        alerts::require(app, "在浏览器中打开链接？", l.address.clone(), "打开链接").await?;
        let d = s.data.lock().await;
        let live = find(&d, p)?.1;
        ensure!(
            content::links(live)
                .get(index)
                .is_some_and(|v| v.visit && v.address == l.address),
            "链接已变化"
        );
        guard(&d, live, Kind::Link, &l.host).await?;
        db.content_event(m.owner, m.id, Kind::Link, "打开链接")
            .await??;
        open::that(&l.address)?;
        return Ok(Value::Null);
    }
    let domain = text(p, "domain");
    if m.web.is_none() && domain.is_empty() {
        ensure!(permitted(&m), "内容受限");
        let Some(Body::Html(nodes)) = m.reading.as_deref() else {
            return Ok(json!({}));
        };
        let mut ids = std::collections::BTreeSet::new();
        mail::preview_html(nodes, None, |source, i| {
            if *source == ImageSource::Embedded {
                ids.insert(i);
            }
            None
        })?;
        let mut slots = std::collections::BTreeMap::new();
        let mut total = 0;
        for i in ids.into_iter().take(12) {
            if let Some(f) = m.files.get(i).filter(|f| f.len <= 4 * 1024 * 1024) {
                let bytes = db.data(f.clone()).await??;
                if let Ok(png) =
                    tauri::async_runtime::spawn_blocking(move || mail::inline_png(&bytes)).await?
                {
                    total += png.len();
                    ensure!(total <= mail::MAX_BYTES, "图片总量过大");
                    slots.insert(i, STANDARD.encode(png));
                }
            }
        }
        return Ok(json!(slots));
    }
    let web = m.web.as_ref().context("没有图片排版")?;
    let mut images = std::collections::BTreeMap::new();
    let mut decoded = 0usize;
    if domain.is_empty() {
        for (i, (_, source, index)) in web.images.iter().enumerate().take(32) {
            if matches!(source, ImageSource::Embedded)
                && let Some(file) = m.files.get(*index)
                && file.len < 8 * 1024 * 1024
            {
                let data = db.data(file.clone()).await??;
                if let Ok(png) =
                    tauri::async_runtime::spawn_blocking(move || mail::inline_png(&data)).await?
                {
                    decoded = decoded.saturating_add(png.len());
                    ensure!(decoded <= 24 * 1024 * 1024, "图片总量过大");
                    images.insert(i, STANDARD.encode(png));
                }
            }
        }
    } else {
        ensure!(
            content::inventory(&m)
                .iter()
                .any(|item| item.kind == Kind::Image && item.host == domain),
            "图片来源不匹配"
        );
        let allowed = {
            let d = s.data.lock().await;
            matches!(
                guard(&d, find(&d, p)?.1, Kind::Image, domain).await?,
                Decision::Allow
            )
        };
        if !allowed && p["automatic"] == true {
            return Ok(json!({}));
        }
        if !allowed {
            alerts::require(
                app, "加载远程图片？",
                format!("来源：{domain}\n\n仅加载这封邮件中的普通图片。该来源可能获知你的 IP 地址和阅读时间。"),
                "仅本次加载",
            )
            .await?;
        }
        {
            let d = s.data.lock().await;
            let live = find(&d, p)?.1;
            let decision = guard(&d, live, Kind::Image, domain).await?;
            ensure!(
                live.web == m.web && (!allowed || matches!(decision, Decision::Allow)),
                "图片授权或邮件已变化"
            );
        }
        // 仅持续授权允许命中同一邮箱、原信、文档、域名的完整缓存。
        let document = allowed
            .then(|| store::pictures::Document::new(&m))
            .flatten();
        let mut item = Item::new(Kind::Image, domain);
        let cached = if let Some(doc) = &document {
            cached_pixels(&db, doc.clone(), item.clone()).await
        } else {
            None
        };
        let mut save = None;
        let loaded = if let Some(pixels) = cached {
            pixels
        } else {
            let source = mail::image_sources(db.clone(), rt, a, m.id.clone(), m.message_id.clone())
                .await
                .context("无法回读原信，请检查邮箱连接和原信是否可用")?;
            ensure!(
                source.matches_document(web),
                "原信与本地排版不一致，已停止加载图片"
            );
            {
                let d = s.data.lock().await;
                let live = find(&d, p)?.1;
                let decision = guard(&d, live, Kind::Image, domain).await?;
                ensure!(
                    live.web == m.web
                        && live.message_id == m.message_id
                        && (!allowed || matches!(decision, Decision::Allow)),
                    "授权已变化"
                );
            }
            db.content_event(
                m.owner.clone(),
                m.id.clone(),
                Kind::Image,
                if allowed {
                    "按授权加载"
                } else {
                    "仅本次加载"
                },
            )
            .await??;
            let pixels = source.load_indexed(Kind::Image, domain).await?;
            if let Some(doc) = document
                && !source.is_local()
            {
                let keys = source.static_keys(domain);
                if keys.len() == pixels.len() {
                    item.count = keys.len();
                    save = Some((doc, keys));
                }
            }
            pixels
        };
        for (i, (_, source, index)) in web.images.iter().enumerate() {
            if matches!(source,ImageSource::Remote(host) if host==domain)
                && let Some((_, png)) = loaded.iter().find(|(n, _)| n == index)
            {
                decoded = decoded.saturating_add(png.len());
                ensure!(decoded <= 24 * 1024 * 1024, "图片总量过大");
                images.insert(i, STANDARD.encode(png));
            }
        }
        let d = s.data.lock().await;
        let live = find(&d, p)?.1;
        let decision = guard(&d, live, Kind::Image, domain).await?;
        ensure!(
            live.web == m.web
                && live.message_id == m.message_id
                && (!allowed || decision == Decision::Allow),
            "图片授权或邮件已变化"
        );
        ensure!(!images.is_empty(), "没有与原信匹配的普通图片");
        if let Some((doc, keys)) = save {
            // 入库时再次核对持续授权，缓存失败不影响本次展示。
            drop(db.put_pictures(doc, item, keys, loaded));
        }
        let mut displayed = s.pixels.lock().unwrap();
        if displayed.matches(live) {
            for (&slot, encoded) in &images {
                displayed
                    .approved
                    .insert(slot, (mail::PixelProof::new(encoded), allowed));
            }
        }
    }
    Ok(json!(images))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 同名附件换了编号、被删除或进入垃圾箱，旧的另存为回调一律失效。
    #[test]
    fn save_dialog_rechecks_attachment_identity() {
        use owl_app::model::File;
        let original = File::new("data.csv", vec![1]);
        let mut m = Mail {
            folder: Folder::Inbox,
            files: vec![original.clone()],
            ..Default::default()
        };
        assert!(unchanged_file(&m, 0, &original));
        assert!(!unchanged_file(&m, 1, &original));
        m.folder = Folder::Spam;
        assert!(!unchanged_file(&m, 0, &original));
        m.folder = Folder::Inbox;
        m.files[0] = File::new("data.csv", vec![2]);
        assert!(!unchanged_file(&m, 0, &original));
    }

    /// 垃圾邮件即使带有旧版缓存也不能返回布局。
    #[test]
    fn image_proof_is_bound_to_content_and_source() {
        let proof = mail::PixelProof::new("fixture");
        assert!(proof.matches("fixture"));
        assert!(!proof.matches("modified"));
        let mut m = Mail {
            id: "id".into(),
            owner: "work".into(),
            web: Some(Arc::new(owl_app::model::reading::WebDocument {
                version: 2,
                markup: "".into(),
                images: vec![],
            })),
            ..Default::default()
        };
        let d = Displayed {
            owner: m.owner.clone(),
            id: m.id.clone(),
            document: Arc::downgrade(m.web.as_ref().unwrap()),
            ..Default::default()
        };
        assert!(d.matches(&m));
        m.owner = "another".into();
        assert!(!d.matches(&m));
        m.owner = "work".into();
        m.web = Some(Arc::new(m.web.as_deref().unwrap().clone()));
        assert!(!d.matches(&m));
    }
    /// 垃圾邮件不能渲染受信布局。
    #[test]
    fn spam_cannot_render() {
        let mut m = Mail {
            web: Some(Arc::new(owl_app::model::reading::WebDocument {
                version: 2,
                markup: "<b>safe</b>".into(),
                images: vec![],
            })),
            ..Default::default()
        };
        assert!(markup(&m).is_some());
        m.folder = Folder::Spam;
        assert!(markup(&m).is_none());
    }
}
