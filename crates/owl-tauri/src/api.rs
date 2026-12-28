//! 受信任窗口的业务请求。只投影展示字段，不向前端暴露账户凭据或文件系统路径。
//! @author Andersen
use super::*;
#[cfg(test)]
use owl_app::store::layout::MailSort;
use owl_app::store::listing::snippet;
use owl_app::{model, store::modules::ModulePreferences, todo};
use serde::de::DeserializeOwned;

/// 全部邮箱共用的本机双语顺序，不关联邮件内容或模型权限。
pub(super) const TRANSLATION_FIRST: &str = "owl.translation-first";

/// 仅展示宿主已校验的操作对象，按邮箱去重，禁止将原始组合键写入确认框。
pub(super) fn mailbox_scope<'a>(
    profiles: &Profiles,
    keys: impl IntoIterator<Item = &'a str>,
) -> String {
    let owners: std::collections::HashSet<_> = keys.into_iter().collect();
    let count = owners.len();
    if count == 1
        && let Some((_, a)) = profiles
            .enabled()
            .find(|(_, a)| owners.contains(a.key().as_str()))
    {
        return a.email.clone();
    }
    if count > 0
        && profiles.all_selected()
        && count == profiles.enabled().count()
        && profiles
            .enabled()
            .all(|(_, a)| owners.contains(a.key().as_str()))
    {
        return format!("全部邮箱（{count}）");
    }
    format!("已选邮箱（{count}）")
}
/// 解析必填参数，禁止隐式使用首个账号。
pub(super) fn arg<T: DeserializeOwned>(input: &Value, key: &str) -> Result<T> {
    serde_json::from_value(input.get(key).context("缺少参数")?.clone()).context("参数类型错误")
}
/// 仅解析非敏感短文本。
pub(super) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input[key].as_str().unwrap_or_default()
}
/// 从已启用邮箱及双键查找当前记录，拒绝跨邮箱串用。
pub(super) fn find<'a>(d: &'a Application, p: &Value) -> Result<(usize, &'a Mail, &'a Account)> {
    let owner = text(p, "owner");
    let id = text(p, "id");
    let account = d
        .profiles
        .enabled()
        .map(|(_, a)| a)
        .find(|a| a.key() == owner && d.profiles.includes(a))
        .context("邮箱不可用")?;
    let (index, m) = d
        .mails
        .iter()
        .enumerate()
        .find(|(_, m)| m.id == id && m.owner == owner)
        .context("邮件已变化，请刷新")?;
    Ok((index, m, account))
}
/// 对非阅读操作按双键取信，原件只在本次业务调用期间存活。
pub(super) async fn fetch(d: &Application, p: &Value) -> Result<Mail> {
    let owner = text(p, "owner");
    ensure!(
        d.profiles
            .enabled()
            .any(|(_, a)| a.key() == owner && d.profiles.includes(a)),
        "邮箱不可用"
    );
    let id = text(p, "id");
    d.db.message(owner.to_owned(), id.to_owned())
        .await??
        .filter(|m| m.id == id)
        .context("邮件已变化，请刷新")
}

/// 阅读区保留最近两封的原始文档身份，供延迟图片等操作复核，跨账号共享上限。
pub(super) async fn load_mail(d: &mut Application, p: &Value) -> Result<()> {
    if let Ok((i, _, _)) = find(d, p) {
        let m = d.mails.remove(i);
        d.mails.push(m);
    } else {
        let m = fetch(d, p).await?;
        d.mails.push(m);
    }
    let remove = d.mails.len().saturating_sub(2);
    d.mails.drain(..remove);
    Ok(())
}
/// 列表分页，避免向 WebView 复制所有邮件正文。
pub(super) fn row(m: &Mail, planner: &todo::PlannerData) -> Value {
    json!({"id":m.id,"owner":m.owner,"folder":m.folder,"title":m.filtered(m.title()),"sender":m.filtered(m.contact()),
        "time":m.time,"starred":m.starred,"unread":m.unread,"files":m.files.len(),
        "restricted":m.restricted(),"review":m.needs_security_review(),"awaiting":m.awaiting_confirmation,
        "quadrant":planner.analysis(m).quadrant,
        "snippet":if m.restricted(){"受限内容"}else{snippet(&m.body)}})
}
/// 与原生客户端共用全部语义色，界面不接触 GPUI，也不用自行推导颜色。
fn palettes(custom: Option<store::layout::CustomColors>) -> Value {
    use owl_app::palette::{AMBER, NIGHT, OCEAN, Palette, SNOW, VIOLET};
    let color = |n: u32| format!("#{n:06x}");
    let roles = |p: Palette| json!({"dark":p.dark,"bar":color(p.bar),"side":color(p.side),"list":color(p.list),"page":color(p.page),"edge":color(p.edge),"hover":color(p.hover),"field":color(p.field),"active":color(p.active),"outline":color(p.outline),"selected":color(p.selected),"text":color(p.text),"sub":color(p.sub),"dim":color(p.dim),"accent":color(p.accent),"on_accent":color(p.on_accent),"switch_off":color(p.switch_off),"primary_hover":color(p.primary_hover),"primary_active":color(p.primary_active),"star":color(p.star),"unread":color(p.unread),"warning":color(p.warning),"success":color(p.success),"error":color(p.error),"info":color(p.info)});
    json!({"night":roles(NIGHT),"snow":roles(SNOW),"violet":roles(VIOLET),
    "ocean":roles(OCEAN),"amber":roles(AMBER),"custom":custom.map(Palette::custom).map(roles)})
}
/// 首屏只读取展示所需偏好，登录表单不接触凭据索引。
async fn initial(app: &AppHandle, s: &Session) -> Result<Value> {
    let d = s.data.lock().await;
    if !s.foreground.swap(true, Ordering::AcqRel) {
        // 已排队的旧窗口请求不能在销毁后重新载入正文。
        if app.get_webview_window("main").is_none() {
            s.foreground.store(false, Ordering::Release);
            anyhow::bail!("主窗口已关闭");
        }
    }
    let a = &d.profiles;
    let accounts=a.accounts.iter().enumerate().map(|(i,x)|json!({"key":x.key(),"deliveryMode":s.smart.mode(&x.key()),"link":a.links.get(&x.key()).copied().unwrap_or_default(),"imap":x.imap,"smtp":x.smtp,"email":x.email,"provider":a.provider(x).id,"icon":a.custom_icon(x),"simulated":owl_app::mail::simulated(x),
        "visible":a.includes(x),"enabled":a.can_process(&x.key()),"index":i,"hasCredential":a.vault.contains_key(&x.key()),"oauth":a.vault.get(&x.key()).is_some_and(|id|id.starts_with("oauth:"))})).collect::<Vec<_>>();
    let providers = model::PROVIDERS
        .iter()
        .map(|p| {
            json!({"id":p.id,"name":p.name,"imap":p.imap,"smtp":p.smtp,"hint":p.hint,"domains":p.domains(),"help":p.help_url().is_some(),
        "oauth":owl_app::oauth::Provider::from_preset(*p).map(|o|o.configured())})
        })
        .collect::<Vec<_>>();
    let models = d.db.ai_settings().await??;
    let appearance = d.db.appearance().await??;
    alerts::sync(app, s, appearance);
    let lang = ModulePreferences::new(&d.db, "owl.language")?
        .load::<String>()
        .await?
        .unwrap_or_else(|| "zh".into());
    let translation_first = ModulePreferences::new(&d.db, TRANSLATION_FIRST)?
        .load::<bool>()
        .await?
        .unwrap_or(false);
    Ok(
        json!({"name":d.product.name,"version":d.product.version,"platform":format!("{} · {}",std::env::consts::OS,std::env::consts::ARCH),"debug":cfg!(debug_assertions),
        "models":models.keys.iter().map(|m|json!({"id":m.id,"name":m.name,"model":m.model,"provider":m.provider})).collect::<Vec<_>>(),"activeModel":models.active,"canAskGuide":models.available(ai::Kind::Chat)&&d.assistant.allows(ai::Kind::Chat),"onDemand":models.access.on_demand,"accounts":accounts,"all":a.all_selected(),"providers":providers,"active":a.active,"lang":lang,
        "translationFirst":translation_first,
        "delivery":s.smart.prefs(),"mailSort":d.db.mail_sort().await??,"appearance":appearance,"palettes":palettes(appearance.custom),"notifications":d.db.desktop_preferences().await??,
        "proxy":a.network,"auto":!d.db.updates_disabled().await??,"dock":d.db.assistant_layout().await??,"layout":d.db.main_layout().await??}),
    )
}
/// 同一次查询固定可见范围。只保留借用的邮件，不缓存正文或跨请求复用邮箱权限。
/// 发行包全局优化体积，万封邮件每次滚动和筛选都会调用的循环单独优化速度。
#[cfg(test)]
#[optimize(speed)]
fn filter_mail<'a>(
    profiles: &Profiles,
    mails: &'a [Mail],
    planner: &todo::PlannerData,
    p: &Value,
) -> (
    Vec<&'a Mail>,
    std::collections::BTreeMap<&'static str, usize>,
) {
    use todo::Quadrant;
    // 与序列化名称一致。计数和展示仍用 Folder::matches 的垃圾箱及聚合规则。
    const FOLDERS: [(Folder, &str); 9] = [
        (Folder::Inbox, "Inbox"),
        (Folder::Sent, "Sent"),
        (Folder::Drafts, "Drafts"),
        (Folder::Trash, "Trash"),
        (Folder::Archive, "Archive"),
        (Folder::Spam, "Spam"),
        (Folder::Files, "Files"),
        (Folder::Unread, "Unread"),
        (Folder::Starred, "Starred"),
    ];
    let owners: std::collections::HashSet<_> = profiles
        .enabled()
        .map(|(_, a)| a)
        .filter(|a| profiles.includes(a))
        .map(Account::key)
        .collect();
    let folder = text(p, "folder");
    let q = text(p, "query").trim().to_lowercase();
    let awaiting = folder == "Drafts" && p["awaiting"] == true;
    let pin = (folder == "Unread" && p["matrix"] != true)
        .then(|| (text(&p["pin"], "id"), text(&p["pin"], "owner")));
    let quadrant = text(p, "quadrant");
    let expected = match quadrant {
        "Q1" => Some(Quadrant::Q1),
        "Q2" => Some(Quadrant::Q2),
        "Q3" => Some(Quadrant::Q3),
        "Q4" => Some(Quadrant::Q4),
        _ => None,
    };
    let mut totals = [0usize; FOLDERS.len()];
    let (mut review, mut security) = (0, 0);
    let mut matches = vec![];
    for m in mails {
        if !owners.contains(&m.owner) {
            continue;
        }
        let mut include = folder == "All";
        for (i, &(f, name)) in FOLDERS.iter().enumerate() {
            if f.matches(m) {
                include |= folder == name;
                if f != Folder::Inbox || m.unread {
                    totals[i] += 1;
                }
            }
        }
        if m.folder == Folder::Drafts && m.awaiting_confirmation {
            review += 1;
        }
        if awaiting && !m.awaiting_confirmation {
            continue;
        }
        if m.needs_security_review() || m.restricted() {
            security += 1;
            include |= folder == "Security";
        }
        // 保留阅读中刚标为已读的那一行，不改变未读计数或四象限。
        if !include
            && !(pin == Some((&m.id, &m.owner))
                && !matches!(m.folder, Folder::Trash | Folder::Spam))
        {
            continue;
        }
        // 未知象限按无匹配处理，不能回落成展示全部。
        if !quadrant.is_empty() && (expected.is_none() || planner.analysis(m).quadrant != expected)
        {
            continue;
        }
        if q.is_empty() || m.contains(&q) {
            matches.push(m);
        }
    }
    let counts = FOLDERS
        .iter()
        .map(|(_, name)| *name)
        .zip(totals)
        .chain([("ReviewDrafts", review), ("Security", security)])
        .filter(|(_, n)| *n > 0)
        .collect();
    (matches, counts)
}
/// 先排序再定位和分页。只调整引用顺序，同时间的邮件保留原有次序。
#[cfg(test)]
fn order_mail(matches: &mut [&Mail], planner: &todo::PlannerData, p: &Value) -> Result<()> {
    use std::cmp::Reverse;
    let order = if p.get("sort").is_some() {
        arg(p, "sort")?
    } else if p["oldest"] == true {
        MailSort::Oldest
    } else {
        MailSort::Newest
    };
    match order {
        MailSort::Newest => matches.sort_by_key(|m| Reverse(m.time)),
        MailSort::Oldest => matches.sort_by_key(|m| m.time),
        // 看板本身按象限分列，列内只需要时间顺序。列表只为每封信查一次标签。
        MailSort::Priority if p["matrix"] == true || planner.labels.is_empty() => {
            matches.sort_by_key(|m| Reverse(m.time));
        }
        MailSort::Priority => matches.sort_by_cached_key(|m| {
            (
                planner
                    .analysis(m)
                    .quadrant
                    .map_or(4, todo::Quadrant::index),
                Reverse(m.time),
            )
        }),
        MailSort::Unread => {
            // 自动标为已读时暂留正在阅读的行，避免下一封跳过尚未阅读的邮件。
            let held = (p["holdUnread"] == true && p["matrix"] != true)
                .then(|| (text(&p["focus"], "owner"), text(&p["focus"], "id")));
            matches.sort_by_key(|m| {
                (
                    !m.unread && held != Some((&m.owner, &m.id)),
                    Reverse(m.time),
                )
            });
        }
    }
    Ok(())
}

/// 查询限定为当前邮箱集合与已下载内容。
pub(super) fn visible_keys(v: &Profiles) -> Vec<String> {
    v.enabled()
        .filter(|(_, a)| v.includes(a))
        .map(|(_, a)| a.key())
        .collect()
}
/// 列表在数据库分批处理期间释放应用锁，返回前复核邮箱。
async fn list(s: &Session, p: &Value) -> Result<Value> {
    if text(p, "folder") != "Security" && p["matrix"] != true {
        s.security_query.fetch_add(1, Ordering::AcqRel);
    }
    let d = s.data.lock().await;
    let db = d.db.clone();
    let profiles = d.profiles.clone();
    drop(d);
    let keys = visible_keys;
    use std::hash::{Hash, Hasher};
    let mut scope = std::hash::DefaultHasher::new();
    (keys(&profiles), text(p, "query")).hash(&mut scope);
    let stamp = scope.finish();
    let matrix = p["matrix"] == true;
    if !matrix {
        s.list_query.store(stamp, Ordering::Release);
    }
    let result = db
        .mail_page_while(&profiles, p.clone(), || {
            matrix || s.list_query.load(Ordering::Acquire) == stamp
        })
        .await?;
    let d = s.data.lock().await;
    ensure!(
        keys(&d.profiles) == keys(&profiles),
        "邮箱范围已变化，请刷新"
    );
    Ok(result)
}
/// 全量命中先分组再分页，各象限独立滚动，避免按前一百封错误计数。
#[cfg(test)]
fn matrix(matches: &[&Mail], planner: &todo::PlannerData, p: &Value) -> Value {
    let mut groups: [Vec<&Mail>; 5] = Default::default();
    for m in matches {
        let slot = planner
            .analysis(m)
            .quadrant
            .map_or(4, todo::Quadrant::index);
        groups[slot].push(*m);
    }
    let mut result = serde_json::Map::new();
    for (bucket, items) in ["Q1", "Q2", "Q3", "Q4", "none"].into_iter().zip(groups) {
        let start = p["offsets"][bucket].as_u64().unwrap_or_default() as usize;
        let offset = start.min(items.len().saturating_sub(1) / 50 * 50);
        let rows = items
            .iter()
            .skip(offset)
            .take(50)
            .map(|m| row(m, planner))
            .collect::<Vec<_>>();
        result.insert(
            bucket.into(),
            json!({"total":items.len(),"offset":offset,"rows":rows}),
        );
    }
    Value::Object(result)
}
/// 与旧版共享截止时间判断，跨邮箱独立创建的任务始终可见。
fn visible_task(t: &todo::Todo, profiles: &Profiles) -> bool {
    t.source.as_ref().is_none_or(|src| {
        profiles
            .enabled()
            .any(|(_, a)| a.key() == src.owner && profiles.includes(a))
    })
}
/// 搜索命中后计算各筛选项，未确认建议不会混入普通任务。
fn task_board(mut todos: Vec<todo::Todo>, query: &str) -> Value {
    let now = chrono::Local::now().timestamp();
    let query = query.trim().to_lowercase();
    todos.retain(|v| {
        query.is_empty()
            || format!(
                "{} {} {} {}",
                v.title,
                v.person,
                v.source.as_ref().map_or("", |s| s.subject.as_str()),
                todo::format_time(v.due)
            )
            .to_lowercase()
            .contains(&query)
    });
    todos.sort_by_key(|t| (t.due.unwrap_or(i64::MAX), std::cmp::Reverse(t.created)));
    let mut counts = std::collections::BTreeMap::new();
    let rows = todos
        .iter()
        .map(|v| {
            let mut filters = vec![];
            for f in todo::Filter::ALL {
                if f.includes(v, now) {
                    let id = format!("{f:?}");
                    *counts.entry(id.clone()).or_insert(0usize) += 1;
                    filters.push(id);
                }
            }
            json!({"item":v,"filters":filters})
        })
        .collect::<Vec<_>>();
    json!({"rows":rows,"counts":counts})
}
/// 先完成存储和服务商联动排队，再更新内存。
async fn mutate(s: &Session, p: &Value) -> Result<Value> {
    use owl_app::link::Operation;
    let mut d = s.data.lock().await;
    load_mail(&mut d, p).await?;
    let (i, current, a) = find(&d, p)?;
    let mut m = current.clone();
    let op = match text(p, "action") {
        "star" => {
            m.starred = !m.starred;
            Operation::Star(m.starred)
        }
        "seen" => {
            m.unread = !arg::<bool>(p, "value")?;
            Operation::Seen(!m.unread)
        }
        "archive" if matches!(m.folder, Folder::Inbox | Folder::Archive) => {
            m.folder = if m.folder == Folder::Inbox {
                Folder::Archive
            } else {
                Folder::Inbox
            };
            Operation::Archive(m.folder == Folder::Archive)
        }
        "trash" => {
            m.trash_or_restore();
            Operation::Trash(m.folder == Folder::Trash)
        }
        "spam" if matches!(m.folder, Folder::Inbox | Folder::Spam) => {
            m.toggle_spam();
            Operation::Junk(m.folder == Folder::Spam)
        }
        "review" => {
            let action = match text(p, "value") {
                "ack" => owl_app::safety::RiskReview::Acknowledge,
                "restore" => owl_app::safety::RiskReview::Reinstate,
                _ => anyhow::bail!("未知安全操作"),
            };
            m.security = Some(d.db.review_security(&m, action).await??);
            d.mails[i] = m;
            s.changed();
            return Ok(Value::Null);
        }
        "quadrant" => {
            let mut a = d.db.planner().await??.analysis(&m);
            a.quadrant = arg(p, "value")?;
            d.db.save_todos(todo::Change {
                label: Some((m.owner, m.id, a)),
                ..Default::default()
            })
            .await??;
            s.changed();
            return Ok(Value::Null);
        }
        _ => anyhow::bail!("此文件夹不支持该操作"),
    };
    let queued = d.db.save_action(a, &m, op).await??;
    if queued {
        s.queue_writer(a.key());
    }
    d.mails[i] = m;
    s.changed();
    Ok(json!(queued))
}
/// 待办更改从本机原记录生成，保留邮件关联、提取标识和通知状态。
async fn tasks(app: &AppHandle, s: &Session, p: &Value) -> Result<Value> {
    let d = s.data.lock().await;
    if text(p, "action") == "proposal" {
        let m = &fetch(&d, &p["mail"]).await?;
        ensure!(
            !m.restricted() && m.folder != Folder::Spam,
            "受限邮件无法建立关联待办"
        );
        let scoped =
            d.db.ai_settings()
                .await??
                .scoped([m.owner.as_str()], ai::Source::Assistant);
        match scoped.access.decision(ai::Capability::Tasks) {
            ai::Decision::Deny => anyhow::bail!("未授权创建待办"),
            ai::Decision::Ask => {
                alerts::confirm(
                    app,
                    "添加到待办事项",
                    "允许将此建议保存到待办事项？".into(),
                    "添加",
                    false,
                )
                .await?
            }
            ai::Decision::Allow => {}
        }
    }
    // 旧窗口的关闭操作不能清掉新到的一批提醒。此入口只消费提醒，不改动待办。
    if text(p, "action") == "dismissAlerts" {
        let batch = arg::<u64>(p, "batch")?;
        return Ok(json!(
            s.due_batch
                .compare_exchange(batch, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        ));
    }
    let mut list = d.db.planner().await??;
    if text(p, "action") == "alerts" {
        // 与正式版一样跨邮箱查看到期项。只投影待办摘要，原信和编辑仍受原邮箱范围限制。
        let batch = arg::<u64>(p, "batch")?;
        ensure!(batch > 0, "提醒已失效");
        if batch != s.due_batch.load(Ordering::Acquire) {
            return Ok(json!([]));
        }
        let now = chrono::Local::now().timestamp();
        let mut alerts = list
            .todos
            .iter()
            .filter(|item| {
                todo::Filter::Alerts.includes(item, now)
                    && item
                        .source
                        .as_ref()
                        .is_none_or(|src| d.profiles.can_process(&src.owner))
            })
            .collect::<Vec<_>>();
        alerts.sort_by_key(|t| std::cmp::Reverse(t.due));
        if alerts.is_empty() {
            s.due_batch.store(0, Ordering::Release);
        }
        return Ok(json!(
            alerts
                .iter()
                .map(|t| json!({"id":t.id,"title":t.title,"due":t.due}))
                .collect::<Vec<_>>()
        ));
    }
    list.todos.retain(|t| visible_task(t, &d.profiles));
    let action = text(p, "action");
    // 关联待办限于当前有权查看的同一封邮件，不能仅按主题匹配。
    if action == "linked" {
        let m = &fetch(&d, &p["mail"]).await?;
        ensure!(
            !m.restricted() && m.folder != Folder::Spam,
            "受限邮件无法读取关联待办"
        );
        return Ok(json!(
            list.todos
                .iter()
                .filter(|t| t.source.as_ref().is_some_and(|src| src.matches(m)))
                .collect::<Vec<_>>()
        ));
    }
    if action == "board" {
        return Ok(task_board(list.todos, text(p, "query")));
    }
    if action == "source" {
        let t = list.task(arg(p, "id")?)?;
        let source = t.source.context("没有关联邮件")?;
        let m = &fetch(&d, &json!({"owner":source.owner,"id":source.id}))
            .await
            .context("原邮件不在当前邮箱范围或已清除缓存")?;
        return Ok(row(m, &list));
    }
    if !action.is_empty() {
        let mut item = if matches!(action, "new" | "proposal") {
            let source = if p["mail"].is_object() {
                Some(todo::Source::of(&fetch(&d, &p["mail"]).await?))
            } else {
                None
            };
            todo::Todo::new(arg(p, "quadrant")?, source)
        } else {
            list.task(arg(p, "id")?)?
        };
        match action {
            "delete" => {
                alerts::confirm(
                    app,
                    "删除待办事项",
                    "删除后无法撤销，关联邮件将保留。".into(),
                    "删除",
                    true,
                )
                .await?;
                let change = todo::Change {
                    delete: Some(item.id),
                    ..Default::default()
                };
                d.db.save_todos(change.clone()).await??;
                list.apply(change);
                s.changed();
                return Ok(json!(list.todos));
            }
            "done" if !item.suggested => item.done = !item.done,
            "accept" if item.suggested => item.suggested = false,
            "new" | "edit" | "proposal" => {
                item.title = text(p, "title").trim().to_string();
                item.person = text(p, "person").to_string();
                let due = arg(p, "due")?;
                item.remind = p["remind"].as_bool().unwrap_or(true);
                if due != item.due || !item.remind {
                    item.notified = false
                }
                item.due = due;
                item.suggested = false;
                if action == "proposal" {
                    item.extracted_title = Some(item.title.clone());
                    ensure!(!list.has(&item), "已经添加过这项待办");
                    if let Some(existing) =
                        list.todos.iter().find(|v| v.matches(&item) && v.suggested)
                    {
                        item.id = existing.id;
                    }
                }
                item.quadrant = arg(p, "quadrant")?;
            }
            _ => anyhow::bail!("未知待办操作"),
        }
        item.validate()?;
        let change = todo::Change {
            put: vec![item],
            ..Default::default()
        };
        d.db.save_todos(change.clone()).await??;
        list.apply(change);
        s.changed();
    }
    Ok(json!(list.todos))
}
/// 封闭的调用表。所有带副作用的方法只接受主界面产生的业务意图。
async fn dispatch(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    match op {
        "initial" => initial(app, s).await,
        "openAssistant" | "hideAssistant" | "toAssistant" | "fromAssistant" => {
            windows::action(app, s, op, p).await
        }
        "previewColors" => Ok(palettes(Some(arg(p, "colors")?))["custom"].take()),
        "state" => {
            if let Some(focused) = p["focused"].as_bool() {
                s.smart
                    .activity(focused, p["inbox"] == true, p["active"] == true);
            }
            let update = s.update.lock().unwrap().clone();
            Ok(
                json!({"deliveries":*s.deliveries.lock().unwrap(),"dueBatch":s.due_batch.load(Ordering::Acquire),"revision":s.revision.load(Ordering::SeqCst),"syncing":s.syncing.load(Ordering::SeqCst),"reporting":s.reporting.load(Ordering::Acquire),"status":s.status.lock().unwrap().clone(),"update":update.as_ref().and_then(|v|v.as_ref().ok()).map(String::as_str).unwrap_or_default(),"checked":update.is_some(),"updateError":update.as_ref().and_then(|v|v.as_ref().err())}),
            )
        }
        "list" => list(s, p).await,
        "read" | "restoreLayout" | "images" | "link" | "file" => {
            reader::handle(app, s, op, p).await
        }
        "security" => security::handle(app, s, p).await,
        "mutate" => mutate(s, p).await,
        "tasks" => tasks(app, s, p).await,
        "resumeDraft" | "quotePreview" | "compose" | "save" | "send" | "attach" | "detach"
        | "cancelDraft" | "picture" | "draftTranslation" | "stationery" => {
            compose::handle(app, s, op, p).await
        }
        "preferencesOpen" => {
            s.preferences.store(arg(p, "open")?, Ordering::Release);
            Ok(Value::Null)
        }
        "rulesDirty" => {
            let dirty: bool = arg(p, "dirty")?;
            s.rules_dirty.store(dirty, Ordering::SeqCst);
            if !dirty {
                let mut status = s.status.lock().unwrap();
                if *status == RULES_GUARD {
                    status.clear();
                    s.changed();
                }
            }
            Ok(Value::Null)
        }
        "discardRules" => {
            alerts::confirm(
                app,
                "放弃未保存的设置？",
                "本页的修改还未保存。返回后可继续编辑或保存。".into(),
                "放弃更改",
                true,
            )
            .await?;
            Ok(Value::Null)
        }
        "cancelAutomation" => {
            ensure!(s.backfill.load(Ordering::Acquire), "没有正在执行的历史处理");
            s.stop_backfill.store(true, Ordering::Release);
            Ok(Value::Null)
        }
        "cancelSync" => {
            s.stop_sync.store(true, Ordering::Release);
            s.smart.cancel();
            jobs::cancel_skipped(s);
            Ok(Value::Null)
        }
        #[cfg(debug_assertions)]
        "deliveryPreview" => jobs::smart::preview(s, text(p, "key"), p["recovered"] == true).await,
        "recheckLive" => {
            s.smart.recheck(s, text(p, "key")).await?;
            Ok(Value::Null)
        }
        "syncLogs" => jobs::sync_logs(s, text(p, "key")).await,
        "skippedMail" => jobs::skipped(s, text(p, "key"), None).await,
        "recoverMail" => jobs::skipped(s, text(p, "key"), Some(text(p, "token"))).await,
        "syncAccount" => {
            jobs::sync_scoped(app, s, true, Some(text(p, "key"))).await?;
            Ok(Value::Null)
        }
        "sync" => {
            let a = app.clone();
            tauri::async_runtime::spawn(async move {
                jobs::sync(&a, true).await;
            });
            Ok(Value::Null)
        }
        "settings" | "account" | "verify" | "authorize" | "cancelLogin" | "reopenLogin"
        | "config" | "ask" | "stopTranslation" | "stopModel" | "stopGuide" | "guide"
        | "template" => services::handle(app, s, op, p).await,
        "destination" => {
            if text(p, "id") == "storage" {
                let home = s.layout_db.usage().await??.home;
                ensure!(home.is_dir(), "存储目录不可用");
                open::that(home)?;
                return Ok(Value::Null);
            }
            let url = match text(p, "id") {
                "provider" => model::MailProvider::by_id(text(p, "provider"))
                    .and_then(|v| v.help_url())
                    .context("没有对应的服务商页面")?,
                "notifications" if cfg!(windows) => "ms-settings:notifications",
                "notifications" if cfg!(target_os = "macos") => {
                    "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
                }
                "site" => "https://www.syngtu.com",
                "source" => "https://github.com/syngtu-com/owl",
                "license" => s.data.lock().await.product.terms.1,
                "commercial" => "https://github.com/syngtu-com/owl/blob/main/COMMERCIAL.md",
                "third" => "https://github.com/syngtu-com/owl/blob/main/THIRD_PARTY_LICENSES.txt",
                "releases" => "https://github.com/syngtu-com/owl/releases",
                _ => anyhow::bail!("不支持的目标"),
            };
            open::that(url)?;
            Ok(Value::Null)
        }
        "testNotification" | "historyBatch" | "report" | "automation" | "approve" | "upgrade" => {
            jobs::handle(app, s, op, p).await
        }
        _ => anyhow::bail!("不支持的命令"),
    }
}
/// 不返回远端响应、底层文件路径和错误链。
#[tauri::command]
pub(crate) async fn command(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Session>,
    op: String,
    input: Value,
) -> Result<Value, String> {
    let child = window.label() == "assistant"
        && (matches!(
            op.as_str(),
            "revokeGrant"
                | "guide"
                | "stopGuide"
                | "ask"
                | "historyBatch"
                | "cancelAutomation"
                | "fromAssistant"
                | "hideAssistant"
                | "windowAction"
                | "quitApp"
        ) || (op == "config"
            && matches!(text(&input, "page"), "turns" | "history" | "chatPicker"))
            || (op == "settings"
                && matches!(
                    text(&input, "action"),
                    "deleteSession"
                        | "pinSession"
                        | "renameSession"
                        | "bindMail"
                        | "demand"
                        | "activate"
                ))
            || (op == "tasks" && input["action"] == "proposal"));
    if !(child || window.label() == "main" && op != "fromAssistant")
        || !window.url().is_ok_and(|u| trusted(&u))
    {
        return Err("无权访问".into());
    }
    // 窗口由 Tauri 注入，拒绝调用者指定其他窗口。关闭仍经过草稿和托盘保护。
    #[cfg(windows)]
    if op == "quitApp" {
        let app = window.app_handle().clone();
        window
            .run_on_main_thread(move || super::request(&app, "quit"))
            .map_err(|_| "无法退出".to_owned())?;
        return Ok(Value::Null);
    }
    #[cfg(windows)]
    if op == "windowAction" {
        return windows::caption(&window, &input).map_err(|_| "窗口操作失败".into());
    }
    #[cfg(target_os = "macos")]
    if op == "dragTitle" {
        window
            .start_dragging()
            .map_err(|_| "无法拖动窗口".to_owned())?;
        return Ok(Value::Null);
    }
    if matches!(
        op.as_str(),
        "revokeGrant" | "openAssistant" | "hideAssistant"
    ) {
        state.grants.revoke();
        if op == "revokeGrant" {
            return Ok(Value::Null);
        }
    }
    windows::ORIGIN
        .scope(
            window.label().to_owned(),
            dispatch(window.app_handle(), &state, &op, &input),
        )
        .await
        .map_err(|e| {
            let msg = e.to_string();
            if msg.chars().count() <= 100
                && msg.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
                && !msg.contains(['@', '/', '\\', '\n', '\r'])
            {
                msg
            } else {
                "操作未完成，请检查当前设置和授权。".into()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 同邮箱多封邮件只计一次，未参与本批的邮箱不计入，停用邮箱不影响全选。
    #[test]
    fn mailbox_scope_uses_verified_batch() {
        let accounts = ["work", "studio", "archive"].map(|name| Account {
            email: format!("{name}@example.invalid"),
            imap: "imap.example.invalid".into(),
            smtp: "smtp.example.invalid".into(),
        });
        let [a, b, c] = accounts.each_ref().map(Account::key);
        let mut profiles = Profiles::from_legacy(accounts[0].clone());
        profiles.accounts = accounts.to_vec();
        profiles.all();
        assert_eq!(
            mailbox_scope(&profiles, [a.as_str(), &a]),
            accounts[0].email
        );
        assert_eq!(mailbox_scope(&profiles, [a.as_str(), &b]), "已选邮箱（2）");
        assert_eq!(
            mailbox_scope(&profiles, [a.as_str(), &b, &c]),
            "全部邮箱（3）"
        );
        profiles.toggle(2).unwrap();
        assert_eq!(mailbox_scope(&profiles, [a.as_str(), &b]), "全部邮箱（2）");
    }

    /// 直接对照原来的全量算法，覆盖同秒、重复编号、搜索、四象限、已读固定及深页。
    #[test]
    fn paged_matches_reference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (db, mut profiles, _) = store::Store::open_paged(dir.path())?;
        let rt = tokio::runtime::Runtime::new()?;
        for i in 0..2 {
            let a = Account {
                email: format!("qa{i}@example.invalid"),
                imap: "demo".into(),
                ..Default::default()
            };
            profiles.accounts.push(a.clone());
            let mails = (0..182)
                .map(|j| Mail {
                    id: format!("mail-{j:03}"),
                    time: j / 3,
                    folder: match j % 12 {
                        0 => Folder::Drafts,
                        1 => Folder::Spam,
                        2 => Folder::Trash,
                        3 => Folder::Sent,
                        4 => Folder::Archive,
                        _ => Folder::Inbox,
                    },
                    unread: j % 3 == 0,
                    starred: j % 5 == 0,
                    awaiting_confirmation: j % 24 == 0,
                    subject: format!("Sample {j}"),
                    body: if j % 2 == 0 {
                        "ABC 📬 Straße".into()
                    } else {
                        "second".into()
                    },
                    ..Default::default()
                })
                .collect::<Vec<_>>();
            db.ingest(a.clone(), mails).blocking_recv()??;
            for j in [5, 7, 9, 11] {
                db.save_todos(todo::Change {
                    label: Some((
                        a.key(),
                        format!("mail-{j:03}"),
                        todo::Analysis {
                            quadrant: Some(if j == 5 {
                                todo::Quadrant::Q1
                            } else {
                                todo::Quadrant::Q4
                            }),
                            ..Default::default()
                        },
                    )),
                    ..Default::default()
                })
                .blocking_recv()??;
            }
        }
        profiles.all();
        let mails = db.visible(profiles.clone()).blocking_recv()??;
        let plan = db.planner().blocking_recv()??;
        let focus = json!({"owner":profiles.accounts[1].key(),"id":"mail-005"});
        for (folder, query, extra) in [
            ("Inbox", "", json!({})),
            ("All", "STRaße", json!({})),
            ("Unread", "", json!({})),
            ("Drafts", "", json!({"awaiting":true})),
            ("Starred", "", json!({})),
            ("Inbox", "", json!({"quadrant":"Q4"})),
            ("Inbox", "", json!({"matrix":true,"offsets":{"none":50}})),
        ] {
            for sort in ["newest", "oldest", "priority", "unread"] {
                let mut p = json!({"folder":folder,"query":query,"sort":sort,"focus":focus,"pin":focus,"holdUnread":true,"offset":101});
                p.as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                let (mut matches, mut counts) = filter_mail(&profiles, &mails, &plan, &p);
                order_mail(&mut matches, &plan, &p)?;
                let got = rt.block_on(db.mail_page(&profiles, p.clone()))?;
                if p["matrix"] == true {
                    assert_eq!(got, matrix(&matches, &plan, &p));
                    continue;
                }
                let offset = 101.min(matches.len().saturating_sub(100));
                counts.insert("Tasks", 0);
                assert_eq!(got["counts"], json!(counts));
                assert_eq!(got["total"], matches.len());
                assert_eq!(got["offset"], offset);
                let expected = matches
                    .iter()
                    .skip(offset)
                    .take(100)
                    .map(|m| row(m, &plan))
                    .collect::<Vec<_>>();
                for (i, r) in expected.iter().enumerate() {
                    assert_eq!(got["rows"][i], *r, "{p} row {i}");
                }
            }
        }
        Ok(())
    }

    /// 中文、表情和首尾空白都沿用原先按字符截断的行为。
    #[test]
    fn snippets_match_original_unicode_boundaries() {
        for body in [
            "  邮件  ".to_owned(),
            "📬".repeat(105),
            "A中📬".repeat(50),
            " ".repeat(500),
        ] {
            assert_eq!(
                snippet(&body),
                body.trim().chars().take(105).collect::<String>()
            );
        }
    }

    /// 可见范围每次按启用状态和当前选择重算。跨邮箱同编号、已读固定行都不得串入其它集合。
    #[test]
    fn scan_scopes_badges_and_pins_to_visible_accounts() {
        let mut profiles = Profiles::from_legacy(Account {
            email: "a@example.invalid".into(),
            imap: "demo".into(),
            ..Default::default()
        });
        profiles.accounts.push(Account {
            email: "b@example.invalid".into(),
            imap: "demo".into(),
            ..Default::default()
        });
        let make = |index: usize, folder, unread| Mail {
            owner: profiles.accounts[index].key(),
            id: "same".into(),
            folder,
            unread,
            starred: true,
            ..Default::default()
        };
        let messages = [
            make(0, Folder::Inbox, false),
            make(1, Folder::Inbox, true),
            make(0, Folder::Spam, true),
            make(0, Folder::Trash, true),
        ];
        let planner = todo::PlannerData::default();
        let mut args = json!({"folder":"Unread","pin":{"id":"same","owner":messages[0].owner}});
        profiles.all();
        let (rows, counts) = filter_mail(&profiles, &messages, &planner, &args);
        assert_eq!(rows.len(), 2);
        assert_eq!(counts["Unread"], 1);
        assert_eq!(counts["Inbox"], 1);
        assert_eq!(counts["Starred"], 2);
        assert_eq!(counts["Spam"], 1);
        assert_eq!(counts["Trash"], 1);
        args["matrix"] = json!(true);
        let (rows, _) = filter_mail(&profiles, &messages, &planner, &args);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].owner, messages[1].owner);
        profiles.select(0).unwrap();
        assert!(
            filter_mail(&profiles, &messages, &planner, &args)
                .0
                .is_empty()
        );
        profiles.all();
        profiles.toggle(1).unwrap();
        let (rows, counts) = filter_mail(&profiles, &messages, &planner, &args);
        assert!(rows.is_empty());
        assert!(!counts.contains_key("Unread"));
        assert_eq!(counts["Starred"], 1);
    }

    /// 搜索、待确认与象限过滤只影响列表，徽标仍统计可见邮箱中的所有草稿。
    #[test]
    fn scan_filters_drafts_without_changing_totals() {
        let profiles = Profiles::from_legacy(Account {
            email: "a@example.invalid".into(),
            imap: "demo".into(),
            ..Default::default()
        });
        let messages = [true, false].map(|pending| Mail {
            owner: profiles.accounts[0].key(),
            id: pending.to_string(),
            folder: Folder::Drafts,
            subject: "Owl 通知".into(),
            awaiting_confirmation: pending,
            ..Default::default()
        });
        let mut planner = todo::PlannerData::default();
        planner
            .labels
            .entry((messages[0].owner.clone(), messages[0].id.clone()))
            .or_default()
            .quadrant = Some(todo::Quadrant::Q2);
        let mut args =
            json!({"folder":"Drafts","awaiting":true,"query":" OWL 通知 ","quadrant":"Q2"});
        let (rows, counts) = filter_mail(&profiles, &messages, &planner, &args);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].awaiting_confirmation);
        assert_eq!(counts["Drafts"], 2);
        assert_eq!(counts["ReviewDrafts"], 1);
        for quadrant in ["Q1", "unknown"] {
            args["quadrant"] = json!(quadrant);
            assert!(
                filter_mail(&profiles, &messages, &planner, &args)
                    .0
                    .is_empty()
            );
        }
    }

    /// 固定原版外观值，避免更新后界面各自调色。
    #[test]
    fn palette_roles_match_desktop() {
        let data = palettes(Some(owl_app::palette::NIGHT.editable()));
        let dark = &data["night"];
        for (role, hex) in [
            ("page", "#1d2025"),
            ("selected", "#23364b"),
            ("field", "#24282e"),
            ("edge", "#30343b"),
            ("switch_off", "#747c86"),
            ("accent", "#94c9ff"),
        ] {
            assert_eq!(dark[role], hex);
        }
        assert_eq!(data["custom"]["page"], dark["page"]);
        assert_eq!(data["violet"]["selected"], "#402f60");
    }
    /// 排序覆盖跨邮箱重号、同组时间、未分类、未读保位和跨页命中。
    #[test]
    fn mail_sort_orders_full_result_without_mutating_mail() -> Result<()> {
        let mut plan = todo::PlannerData::default();
        let messages = (0..125)
            .map(|i| Mail {
                owner: if i == 0 { "other" } else { "qa" }.into(),
                id: (i % 124).to_string(),
                time: i,
                unread: matches!(i, 3 | 9),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        for (i, q) in [0, 7, 2, 6, 4].into_iter().zip([
            todo::Quadrant::Q1,
            todo::Quadrant::Q1,
            todo::Quadrant::Q2,
            todo::Quadrant::Q3,
            todo::Quadrant::Q4,
        ]) {
            let m = &messages[i];
            plan.labels
                .entry((m.owner.clone(), m.id.clone()))
                .or_default()
                .quadrant = Some(q);
        }
        let sorted = |args: Value| -> Result<Vec<i64>> {
            let mut refs = messages.iter().collect::<Vec<_>>();
            order_mail(&mut refs, &plan, &args)?;
            Ok(refs.into_iter().map(|m| m.time).collect())
        };
        assert_eq!(&sorted(json!({}))?[..2], &[124, 123]);
        assert_eq!(&sorted(json!({"sort":"oldest"}))?[..2], &[0, 1]);
        assert_eq!(
            &sorted(json!({"sort":"priority"}))?[..7],
            &[7, 0, 2, 6, 4, 124, 123]
        );
        assert_eq!(&sorted(json!({"sort":"unread"}))?[..4], &[9, 3, 124, 123]);
        assert_eq!(
            &sorted(json!({"sort":"unread","holdUnread":true,"focus":{"owner":"other","id":"0"}}))?
                [..4],
            &[9, 3, 0, 124]
        );
        assert!(sorted(json!({"sort":"invalid"})).is_err());
        assert_eq!(messages.iter().filter(|m| m.unread).count(), 2);
        Ok(())
    }

    /// 每一列按自己的总数分页，不能先截断邮件列表再分组。
    #[test]
    fn independent_pages_preserve_account_identity() {
        let mut plan = todo::PlannerData::default();
        let messages = (0..154)
            .map(|i| Mail {
                owner: if i == 153 {
                    "other".into()
                } else {
                    "qa".into()
                },
                id: (i % 153).to_string(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        for m in messages.iter().take(152) {
            plan.labels
                .entry((m.owner.clone(), m.id.clone()))
                .or_default()
                .quadrant = Some(if m.id == "151" {
                todo::Quadrant::Q4
            } else {
                todo::Quadrant::Q1
            });
        }
        let groups = matrix(
            &messages.iter().collect::<Vec<_>>(),
            &plan,
            &json!({"offsets":{"Q1":150,"Q4":50}}),
        );
        assert_eq!(groups["Q1"]["total"], 151);
        assert_eq!(groups["Q1"]["rows"][0]["id"], "150");
        assert_eq!(groups["Q4"]["rows"][0]["id"], "151");
        assert_eq!(groups["none"]["total"], 2);
        assert_eq!(groups["none"]["rows"][1]["owner"], "other");
    }

    /// 待确认建议和已完成项不得混入未完成，搜索按人员和标题匹配。
    #[test]
    fn task_filter_counts_follow_selection() {
        let mut t = todo::Todo::new(todo::Quadrant::Q1, None);
        t.title = "review".into();
        t.person = "Alice".into();
        let mut suggested = t.clone();
        suggested.suggested = true;
        let mut done = t.clone();
        done.done = true;
        let v = task_board(vec![t.clone(), suggested, done], "alice");
        for id in ["Open", "Review", "Done"] {
            assert_eq!(v["counts"][id], 1)
        }
        assert_eq!(task_board(vec![t], "Bob")["rows"], json!([]));
    }
}
