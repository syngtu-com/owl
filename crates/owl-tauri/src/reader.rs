//! 邮件资源仅按本地记录定位，窗口不可指定 URL、凭据或磁盘路径。
//! @author Andersen
use super::*;
use api::{arg, find, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use owl_app::{
    automation::Dispatcher,
    mail,
    model::reading::{Body, ImageSource, LAYOUT_VERSION, WebDocument},
    safety::content::{self, Decision, Item, Kind},
};

/// 使用与原生阅读器相同的布局映射。界面只取得双语文本，段落校验值留在宿主。
pub(super) struct Paragraph {
    /// 可见原文。
    pub original: String,
    /// 已对应的文字。
    pub translated: String,
    /// 原文、译文及是否属于原信链接。绝不传递链接地址或样式指令。
    edits: Vec<(String, String, bool)>,
    /// 仅供重新核对单段请求。
    pub keys: Vec<[u8; 32]>,
}
/// 遍历本地可见行，不按行号猜测合并或未对齐的译文。
pub(super) fn paragraphs(
    m: &Mail,
    item: &store::results::Artifact,
    privacy: &ai::Privacy,
) -> Result<Vec<Paragraph>> {
    use owl_app::model::reading::{Node, Run};
    /// 只遍历安全阅读树中已显示的行。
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
    ensure!(permitted(m) && item.matches(m), "原信已变化或受限");
    let info = item.translation.as_ref().context("缺少译文")?;
    let layout = if info.blocks.is_empty() {
        // 旧版仅接受已核对且原文唯一的行，不允许普通文字替换链接。
        let mut unique = std::collections::HashMap::new();
        for (src, dst) in info
            .pairs(&m.body, &item.body)
            .context("原文或译文已变化")?
        {
            unique
                .entry(src.split_whitespace().collect::<Vec<_>>().join(" "))
                .and_modify(|v| *v = "")
                .or_insert(dst);
        }
        ai::TranslatedLayout::new(unique.iter().map(|(src, dst)| (src.as_str(), *dst)))
    } else {
        // 结构化翻译按授权后正文生成校验值。旧版直传原文的结果优先匹配，
        // 仅在必要时本机复算脱敏输入，仍逐块核对标识，不向模型追加任何请求。
        info.layout(&m.body, &item.body)
            .or_else(|| info.layout(&privacy.protect(m).body, &item.body))
            .context("原文或译文已变化")?
    };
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
            let edits = runs
                .iter()
                .zip(&mapped)
                .filter(|(src, dst)| src.text != dst.text)
                .map(|(src, dst)| (src.text.clone(), dst.text.clone(), src.anchor.is_some()))
                .collect();
            pairs.push(Paragraph {
                edits,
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
/// 原位排版和单段操作共享同一份已验证的顺序。仅为正在查看的版本生成。
pub(super) fn presentation(
    m: &Mail,
    item: &store::results::Artifact,
    privacy: &ai::Privacy,
) -> Value {
    let rows = paragraphs(m, item, privacy).unwrap_or_default();
    json!({
        "pairs":rows.iter().map(|r| (&r.original, &r.translated)).collect::<Vec<_>>(),
        "edits":rows.iter().flat_map(|r| &r.edits).collect::<Vec<_>>()
    })
}

/// 受限内容只允许过滤后的纯文本。
fn permitted(m: &Mail) -> bool {
    !m.restricted() && !m.is_junk()
}
/// 只投影已知的分类来源。旧邮件缺少判定信息时，不推断为手动操作。
fn spam_source(m: &Mail) -> Option<&'static str> {
    if !m.is_junk() {
        None
    } else if m.server_spam {
        Some("server")
    } else if m.ai_spam {
        Some("ai")
    } else {
        m.spam_checked.then_some("manual")
    }
}
/// 组合消息和组织权限。没有显式允许的内容仍需确认。
async fn guard(d: &Application, m: &Mail, kind: Kind, domain: &str) -> Result<Decision> {
    let org = d
        .assistant
        .enterprise_protection()
        .is_some_and(|p| p.blocks_content(kind));
    let rules = d.db.content_rules().await??;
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
    if let Some(web) = &m.web
        && !web.markup.trim().is_empty()
        && let Some(html) = web.materialize({
            let mut slots = 0..;
            move |_, _| slots.next()
        })
    {
        return Some(html);
    }
    if let Some(Body::Html(nodes)) = m.reading.as_deref() {
        return mail::preview_html(nodes, None, |source, index| {
            // 静态文档损坏时，不能把附件编号当成该文档的授权图片槽。
            (m.web.is_none() && matches!(source, ImageSource::Embedded)).then_some(index)
        })
        .ok();
    }
    None
}

/// 只有持有原信定位和授权的普通邮件可以只读回取，包括离线验证账号。
fn can_read_source(m: &Mail, account: &Account, authorized: bool) -> bool {
    permitted(m)
        && m.folder != Folder::Drafts
        && !m.message_id.is_empty()
        && (mail::simulated(account)
            || (authorized && owl_app::link::Location::original(&m.id).is_some()))
}

/// 明确的纯文本和本版解析超限不反复回读。
fn can_restore(m: &Mail, account: &Account, authorized: bool) -> bool {
    can_read_source(m, account, authorized)
        && m.web
            .as_ref()
            .is_none_or(|w| w.version < WebDocument::VERSION)
        && !matches!(m.reading.as_deref(), Some(Body::Plain))
        && !(matches!(m.reading.as_deref(), Some(Body::Fallback))
            && m.layout_version >= LAYOUT_VERSION)
}

/// 普通文本链接占用前 64 个编号，独立保留 HTML 目标的原始槽位。
const ANCHOR_BASE: usize = 64;

/// 每个槽位只展示首个可读标签。核对目标使用完整文字，不使用译文或前端传来的标签。
fn anchors(body: Option<&Body>) -> std::collections::BTreeMap<usize, &str> {
    use owl_app::model::reading::Node;
    let mut labels = std::collections::BTreeMap::new();
    if let Some(Body::Html(nodes)) = body {
        let mut pending = vec![nodes.iter()];
        while let Some(iter) = pending.last_mut() {
            match iter.next() {
                Some(Node::Group(_, _, children)) => pending.push(children.iter()),
                Some(Node::Line(runs)) => {
                    for run in runs {
                        if let Some(slot) = run.anchor
                            && usize::from(slot) < ANCHOR_BASE
                            && !run.text.trim().is_empty()
                        {
                            labels.entry(usize::from(slot)).or_insert(run.text.as_str());
                        }
                    }
                }
                None => {
                    pending.pop();
                }
                _ => (),
            }
        }
    }
    labels
}

/// 链接确认前后都须仍是同一份原信；内容刷新时旧编号失效。
fn same_source(before: &Mail, live: &Mail) -> bool {
    permitted(live)
        && before.owner == live.owner
        && before.id == live.id
        && store::results::fingerprint(before) == store::results::fingerprint(live)
        && live.web == before.web
        && live.reading.as_deref().map(std::ptr::from_ref)
            == before.reading.as_deref().map(std::ptr::from_ref)
}

/// 只修改排版字段。原信被替换、状态收紧或其他窗口已补齐时丢弃延迟结果。
fn restored_mail(before: &Mail, live: &Mail, sources: mail::Sources) -> Result<Mail> {
    ensure!(
        same_source(before, live)
            && live.folder != Folder::Drafts
            && live
                .files
                .iter()
                .map(|f| &f.id)
                .eq(before.files.iter().map(|f| &f.id)),
        "邮件已变化，请重新打开"
    );
    let web = sources.web.context("原信没有可安全显示的排版")?;
    ensure!(
        web.version == WebDocument::VERSION
            && matches!(*sources.reading, Body::Html(_))
            && web
                .images
                .iter()
                .all(|(_, src, i)| *src != ImageSource::Embedded || *i < live.files.len()),
        "原信排版与本地记录不匹配"
    );
    let mut next = live.clone();
    next.web = Some(web);
    next.reading = Some(sources.reading);
    next.layout_version = LAYOUT_VERSION;
    Ok(next)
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
    let mut d = s.data.lock().await;
    api::load_mail(&mut d, p).await?;
    let (_, m, a) = find(&d, p)?;
    let db = d.db.clone();
    let lang = i18n::locale(app);
    let title = lang.subject(m);
    let restore = can_restore(m, a, d.profiles.vault.contains_key(&m.owner));
    if op == "restoreLayout" {
        ensure!(restore, "此邮件无法补齐排版");
        let (before, account, rt) = (m.clone(), a.clone(), d.runtime.clone());
        drop(d);
        // 复用原信只读通道。这里只请求邮箱，不访问图片或链接目标。
        let sources = mail::image_sources(
            db.clone(),
            rt,
            account.clone(),
            before.id.clone(),
            before.message_id.clone(),
        )
        .await
        .context("无法回读原信，请检查邮箱连接和原信是否可用")?;
        let mut d = s.data.lock().await;
        let (index, live, current) = find(&d, p)?;
        ensure!(
            s.foreground.load(Ordering::Acquire)
                && *current == account
                && can_restore(live, current, d.profiles.vault.contains_key(&live.owner)),
            "邮箱或权限已变化"
        );
        let next = restored_mail(&before, live, sources)?;
        ensure!(db.cache_reading(&next).await??, "邮件已变化，请重新打开");
        d.mails[index] = next;
        return Ok(Value::Null);
    }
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
                db.content_rules().await??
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
        let mut links = targets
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
        if can_read_source(m, a, d.profiles.vault.contains_key(&m.owner)) {
            for (slot, label) in anchors(m.reading.as_deref()) {
                if !targets.iter().any(|l| l.address == label.trim()) {
                    links.push(json!({"id":ANCHOR_BASE + slot,"label":label.trim().chars().take(96).collect::<String>(),"host":""}));
                }
            }
        }
        // 处理记录只用已核对的邮件双键读取。辅助数据缺失时仍可正常阅读，受限内容不显示记录。
        let trace = if permitted(m) {
            db.mail_status(m.owner.clone(), m.id.clone(), false)
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .map(|run| {
                    json!({
                        "run":run.id,"label":lang.run_text(&run.label),"state":run.state,"updated":run.updated
                    })
                })
        } else {
            None
        };
        let html = markup(m);
        let fallback = if html.is_some() || !permitted(m) {
            None
        } else {
            Some(match m.reading.as_deref() {
                Some(Body::Plain) => "plain",
                Some(Body::Fallback) => "limited",
                Some(Body::Html(_)) => "invalid",
                None => "missing",
            })
        };
        return Ok(
            json!({"restoreLayout":restore,"fallback":fallback,"trace":trace,"title":title,"from":lang.filtered(m,&m.from),"to":lang.filtered(m,&m.to),"cc":lang.filtered(m,&m.cc),"body":lang.filtered(m,&m.body),"html":html,"files":files,"links":links,"domains":domains,"approved":approved,"sources":sources,"remote":m.has_remote_images(),"spamSource":spam_source(m),"serverReadOnly":m.server_read_only,"reason":m.security.as_ref().map(|v|lang.risks(v.risks.iter().copied())),"risks":m.security.as_ref().map(|v|&v.risks)}),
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
    let link = if op == "link" {
        if let Some(slot) = index.checked_sub(ANCHOR_BASE) {
            ensure!(
                can_read_source(&m, &a, d.profiles.vault.contains_key(&m.owner)),
                "原信不可用"
            );
            let label = *anchors(m.reading.as_deref())
                .get(&slot)
                .context("链接不可用")?;
            drop(d);
            let src = mail::image_sources(
                db.clone(),
                rt.clone(),
                a.clone(),
                m.id.clone(),
                m.message_id.clone(),
            )
            .await
            .context("无法回读原信，请检查邮箱连接和原信是否可用")?;
            ensure!(
                anchors(Some(&src.reading)).get(&slot) == Some(&label),
                "原信链接已变化"
            );
            Some(
                src.links
                    .get(slot)
                    .filter(|l| l.visit)
                    .context("链接不可访问")?
                    .clone(),
            )
        } else {
            drop(d);
            Some(
                content::links(&m)
                    .get(index)
                    .filter(|l| l.visit)
                    .context("链接不可访问")?
                    .clone(),
            )
        }
    } else {
        drop(d);
        None
    };
    if op == "file" {
        let f = m.files.get(index).context("附件已变化")?.clone();
        ensure!(!owl_app::safety::executable(&f.name), "请勿导出可执行附件");
        let dialog = app.dialog().file().set_file_name(&f.name);
        let path = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
            .await?
            .context(alerts::Cancelled)?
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
    if let Some(l) = link {
        // 回读和用户确认均在锁外，前后分别复核账号、原信、来源限制和组织策略。
        let check = async || -> Result<()> {
            let d = s.data.lock().await;
            let (_, live, current) = find(&d, p)?;
            ensure!(
                same_source(&m, live)
                    && *current == a
                    && s.foreground.load(Ordering::Acquire)
                    && (index < ANCHOR_BASE
                        || can_read_source(
                            live,
                            current,
                            d.profiles.vault.contains_key(&live.owner)
                        )),
                "链接已变化"
            );
            guard(&d, live, Kind::Link, &l.host).await?;
            Ok(())
        };
        check().await?;
        let lang = i18n::locale(app);
        alerts::require(
            app,
            lang,
            lang.security_open(),
            l.address.clone(),
            lang.security_open_action(),
        )
        .await?;
        check().await?;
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
            let lang = i18n::locale(app);
            alerts::require(
                app,
                lang,
                lang.security_images(),
                lang.security_images_body(domain),
                lang.security_load(),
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
    /// 损坏的槽位不能让整封邮件降级，也不能把远程图序号当作本地附件。
    #[test]
    fn invalid_document_uses_reading_tree_without_mixing_slots() {
        use owl_app::model::reading::{Node, Run};
        let mut m = Mail {
            web: Some(Arc::new(WebDocument {
                version: WebDocument::VERSION,
                markup: "<p>old</p>".into(),
                images: vec![(99, ImageSource::Embedded, 0)],
            })),
            reading: Some(Arc::new(Body::Html(vec![
                Node::Line(vec![Run {
                    text: "Recovered".into(),
                    font: Default::default(),
                    anchor: None,
                    href: None,
                }]),
                Node::Image {
                    source: ImageSource::Embedded,
                    index: 0,
                    width: None,
                    height: None,
                    alt: String::new(),
                },
            ]))),
            ..Default::default()
        };
        let html = markup(&m).unwrap();
        assert!(html.contains("Recovered") && !html.contains("src="));
        m.folder = Folder::Spam;
        assert!(markup(&m).is_none());
    }

    /// 回读只补排版。保留并发星标和已读变化，拒绝同编号替换、垃圾邮件和本来就是纯文本的邮件。
    #[test]
    fn restore_rechecks_original_and_keeps_flags() {
        let before = Mail {
            id: "imap-1-2".into(),
            message_id: "test".into(),
            folder: Folder::Inbox,
            ..Default::default()
        };
        let account = Account::default();
        assert!(can_restore(&before, &account, true));
        assert!(!can_restore(&before, &account, false));
        let source = || {
            let mut src = mail::Sources::default();
            src.web = Some(Arc::new(WebDocument {
                version: WebDocument::VERSION,
                markup: "<hr>".into(),
                images: vec![],
            }));
            src.reading = Arc::new(Body::Html(vec![owl_app::model::reading::Node::Divider]));
            src
        };
        let mut live = before.clone();
        live.starred = true;
        live.unread = false;
        let next = restored_mail(&before, &live, source()).unwrap();
        assert!(next.starred && !next.unread && next.web.is_some());
        assert!(!can_restore(&next, &account, true));
        live.body = "changed".into();
        assert!(restored_mail(&before, &live, source()).is_err());
        live = before.clone();
        live.folder = Folder::Spam;
        assert!(restored_mail(&before, &live, source()).is_err());
        live.folder = Folder::Inbox;
        live.reading = Some(Arc::new(Body::Plain));
        assert!(!can_restore(&live, &account, true));
    }

    /// 文字与链接标签同名也必须分开核验，未匹配的行不占用重译序号。
    #[test]
    fn presentation_keeps_roles_and_paragraph_order() {
        use owl_app::model::reading::{Node, Run};
        let line = |text: &str, anchor| {
            Node::Line(vec![Run {
                text: text.into(),
                font: Default::default(),
                anchor,
                href: None,
            }])
        };
        let m = Mail {
            body: "Review".into(),
            reading: Some(Arc::new(Body::Html(vec![
                line("Review", Some(0)),
                line("unmatched", None),
                line("Review", None),
            ]))),
            ..Default::default()
        };
        let mut item = store::results::Artifact::new(
            store::results::Kind::Translation,
            &m,
            String::new(),
            ai::Source::Assistant,
            &ai::Config::preset(0),
        );
        item.set_translation(
            ai::TranslationPlan::for_mail(&m, &m.body, ai::Language::Chinese, false),
            "[[1]] 查看\n[[2]] 审查",
        );
        let value = presentation(&m, &item, &Default::default());
        assert_eq!(
            value["edits"],
            json!([["Review", "查看", true], ["Review", "审查", false]])
        );
        assert_eq!(value["pairs"][1][1], "审查");
    }

    /// 脱敏导致源摘要不同的部分译文仍可还原排版，错信、隐私条件不符时不复用。
    #[test]
    fn masked_newsletter_keeps_verified_layout() {
        use owl_app::model::reading::{Node, Run};
        let mut m = Mail {
            id: "qa".into(),
            owner: "offline".into(),
            body: "Industry news\nContact reader@example.invalid".into(),
            reading: Some(Arc::new(Body::Html(vec![Node::Line(vec![Run {
                text: "Industry news".into(),
                font: Default::default(),
                anchor: None,
                href: None,
            }])]))),
            ..Default::default()
        };
        let privacy = ai::Privacy {
            mask_email: true,
            ..Default::default()
        };
        let protected = privacy.protect(&m).body;
        assert_ne!(protected, m.body);
        let mut item = store::results::Artifact::new(
            store::results::Kind::Translation,
            &m,
            String::new(),
            ai::Source::Assistant,
            &ai::Config::preset(0),
        );
        item.set_translation(
            ai::TranslationPlan::for_mail(&m, &protected, ai::Language::Chinese, false),
            "[[1]] 行业新闻",
        );
        item.translation.as_mut().unwrap().partial = true;
        assert_eq!(
            presentation(&m, &item, &privacy)["edits"],
            json!([["Industry news", "行业新闻", false]])
        );
        assert!(paragraphs(&m, &item, &Default::default()).is_err());
        m.body.push('!');
        assert!(paragraphs(&m, &item, &privacy).is_err());
    }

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
        assert_eq!(spam_source(&m), None);
        m.server_spam = true;
        assert_eq!(spam_source(&m), Some("server"));
        m.trash_or_restore();
        assert_eq!(spam_source(&m), Some("server"));
        assert!(markup(&m).is_none());
        m.trash_or_restore();
        m.toggle_spam();
        assert_eq!(spam_source(&m), None);
        assert!(markup(&m).is_some());
        m.toggle_spam();
        assert_eq!(spam_source(&m), Some("manual"));
        m.ai_spam = true;
        assert_eq!(spam_source(&m), Some("ai"));
    }
}
