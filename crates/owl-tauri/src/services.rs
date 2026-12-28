//! 账户、权限和设置。所有凭据只在显式提交后进入现有保险库。
//! @author Andersen
use super::*;
use api::{arg, fetch, text};
use owl_app::{
    accounts::{self, Change},
    model::MailProvider,
    oauth::{self, Tenant},
    store::modules::ModulePreferences,
};
mod activity;

/// 只确认替换已存在邮箱的授权，登录结果、地址匹配和凭据写入均由调用者负责。
pub(super) async fn confirm_renewal(app: &AppHandle, email: &str) -> Result<()> {
    let message = format!(
        "{email} 已添加。仅更新此邮箱的登录授权，现有邮件、草稿、联动、代理和启用状态将保留。"
    );
    alerts::require(app, "更新已有邮箱的授权？", message, "更新授权").await
}
/// 已有邮箱必须同时匹配索引和稳定标识，避免旧窗口操作错位。
fn index(profiles: &Profiles, p: &Value) -> Result<usize> {
    let i = arg(p, "index")?;
    ensure!(
        profiles
            .accounts
            .get(i)
            .is_some_and(|a: &Account| a.key() == text(p, "key")),
        "邮箱列表已变化"
    );
    Ok(i)
}
/// 仅允许微软预设选择已知目录类别或 GUID。
fn tenant(p: &Value, provider: MailProvider) -> Result<Tenant> {
    Ok(match text(p, "tenant") {
        "common" => Tenant::Common,
        "personal" => Tenant::Personal,
        "organizations" => Tenant::Organizations,
        "directory" => Tenant::directory(text(p, "directory"))?,
        _ => Tenant::for_preset(provider, None),
    })
}
/// 发现、测试、登录和保存沿用同一个路由选择。仅改动本邮箱的副本。
fn account_network(
    base: &owl_app::network::Network,
    a: &Account,
    p: &Value,
) -> Result<owl_app::network::Network> {
    use owl_app::network::ProxyMode;
    let mut net = base.clone();
    net.clear_account(&a.key());
    match text(p, "route") {
        "Direct" => {}
        "Shared" => {
            net.selected.insert(a.key());
        }
        _ => {
            let mode: ProxyMode = arg(p, "route")?;
            let address = if matches!(mode, ProxyMode::Http | ProxyMode::Socks5) {
                text(p, "proxyEndpoint").trim().to_owned()
            } else {
                String::new()
            };
            net.overrides.insert(a.key(), (mode, address));
        }
    }
    net.route(a)?;
    Ok(net)
}
/// 共享设置页只能取消现有独立路由，不能直接从前端注入新的覆盖地址。
fn shared_network(profiles: &Profiles, p: &Value) -> Result<owl_app::network::Network> {
    let mut net = profiles.network.clone();
    net.mode = arg(p, "mode")?;
    // 系统模式不落盘已经隐藏的手填地址。
    net.endpoint = if matches!(
        net.mode,
        owl_app::network::ProxyMode::Http | owl_app::network::ProxyMode::Socks5
    ) {
        text(p, "endpoint").trim().into()
    } else {
        String::new()
    };
    net.selected = arg(p, "selected")?;
    ensure!(
        net.selected
            .iter()
            .all(|k| profiles.accounts.iter().any(|a| a.key() == *k)),
        "邮箱不存在"
    );
    // 取消独立代理后重新勾选应使用共享设置。旧调用方省略 keep 时仍保留已选独立路由。
    if p.get("keep").is_some() {
        let keep: std::collections::HashSet<String> = arg(p, "keep")?;
        ensure!(
            keep.iter()
                .all(|k| net.selected.contains(k) && net.overrides.contains_key(k)),
            "邮箱代理已改变，请重新打开设置"
        );
        net.overrides.retain(|key, _| keep.contains(key));
    }
    net.overrides.retain(|k, _| net.selected.remove(k));
    net.configured()?;
    Ok(net)
}
/// 当前登录的内存状态。页面只允许重新打开由本次 OAuth 流程提供的地址。
pub(super) struct Login {
    /// 等待授权、测试和保存共用本次取消信号。
    stop: Arc<AtomicBool>,
    /// 仅在浏览器回调或设备码轮询期间有效，不接受来自页面的地址。
    url: Option<String>,
}
impl Login {
    /// 保证取消后不再发起浏览器操作。
    fn destination(&self) -> Result<&str> {
        ensure!(!self.stop.load(Ordering::Acquire), "已取消登录");
        self.url.as_deref().context("登录页面尚未就绪或已结束")
    }
}
/// 撤回未完成的授权。取消时即时移除可重新打开的地址和设备码提示。
pub(super) fn cancel_login(s: &Session) {
    if let Some(login) = s.login.lock().unwrap().as_mut() {
        login.stop.store(true, Ordering::Release);
        login.url = None;
        clear_challenge(s);
    }
}
/// 不清空同期收到的同步错误或其他无关提示。
fn clear_challenge(s: &Session) {
    let mut status = s.status.lock().unwrap();
    if status.starts_with("请在微软页面输入设备码") {
        status.clear();
        s.changed();
    }
}
/// 只在原来账户、服务商与收发端点全都一致时向授权模块传入凭据引用。
fn renewal_id(
    profiles: &Profiles,
    edit: Option<usize>,
    account: &Account,
    preset: MailProvider,
) -> Result<String> {
    ensure!(
        edit.and_then(|i| profiles.accounts.get(i)) == Some(account)
            && profiles.provider(account).id == preset.id,
        "邮箱或服务商已更改，请重新配置授权"
    );
    profiles
        .vault
        .get(&account.key())
        .filter(|id| id.starts_with("oauth:"))
        .cloned()
        .context("原登录授权不可用")
}
/// 注册本次页面。浏览器启动失败不会将包含授权参数的错误输出到页面。
fn show_login(s: &Session, stop: &Arc<AtomicBool>, url: &str, code: Option<&str>) -> Result<()> {
    let mut slot = s.login.lock().unwrap();
    let current = slot
        .as_mut()
        .filter(|v| Arc::ptr_eq(&v.stop, stop))
        .context("登录已结束")?;
    ensure!(!stop.load(Ordering::Acquire), "已取消登录");
    current.url = Some(url.to_owned());
    if let Some(code) = code {
        s.status(format!("请在微软页面输入设备码 {code}"));
    }
    drop(slot);
    open::that(url).map_err(|_| anyhow::anyhow!("无法打开登录页面，请检查默认浏览器"))
}
/// 浏览器及设备码在阻塞池中等待，令牌不会进入 WebView。
async fn login(
    app: &AppHandle,
    p: &Value,
    preset: MailProvider,
    a: Account,
    route: owl_app::network::Route,
    renewal: Option<String>,
    stop: Arc<AtomicBool>,
) -> Result<oauth::Authorized> {
    let provider = oauth::Provider::from_preset(preset).context("邮箱不支持授权")?;
    let policy = oauth::Policy::current()?;
    let mut id = text(p, "client").trim().to_owned();
    if id.is_empty() {
        id = provider.client_id();
    }
    let mut tenant = if renewal.is_some() {
        Tenant::Common
    } else {
        tenant(p, preset)?
    };
    if provider == oauth::Provider::Microsoft
        && let Some(managed) = policy.managed
    {
        ensure!(renewal.is_none(), "请使用组织指定的应用重新登录");
        id = managed.id.to_string();
        tenant = managed.tenant;
    }
    let device = p["device"] == true;
    let secret = text(p, "clientSecret").to_string();
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ensure!(!stop.load(Ordering::Acquire), "已取消登录");
        let s = handle.state::<Session>();
        if device {
            ensure!(
                provider == oauth::Provider::Microsoft && !policy.block_device,
                "设备码登录不可用"
            );
            let flow = oauth::DeviceFlow::start(&a, id, tenant, renewal.as_deref(), route)?;
            show_login(&s, &stop, flow.verification_url(), Some(flow.challenge().0))?;
            flow.finish(&stop)
        } else {
            let flow = match renewal {
                Some(ref saved) => oauth::Flow::renew(&a, saved),
                None => oauth::Flow::start_in(provider, &a, id, secret, tenant),
            }?
            .with_route(route);
            show_login(&s, &stop, flow.url.as_str(), None)?;
            flow.finish(&stop)
        }
    })
    .await;
    let s = app.state::<Session>();
    if let Some(login) = s.login.lock().unwrap().as_mut() {
        login.url = None;
    }
    clear_challenge(&s);
    result?
}
/// 浏览器返回的地址可能只在回调时才得知。只接受原收发端点，不能借登录替换另一条配置。
fn renewal_target<'a>(
    profiles: &'a Profiles,
    edit: Option<usize>,
    authorized: &Account,
) -> Result<Option<&'a Account>> {
    let Some((i, old)) = profiles
        .accounts
        .iter()
        .enumerate()
        .find(|(_, a)| a.email.eq_ignore_ascii_case(&authorized.email))
    else {
        return Ok(None);
    };
    if edit == Some(i) {
        return Ok(None);
    }
    ensure!(edit.is_none(), "此邮箱已添加，请编辑已有配置");
    ensure!(
        authorized.imap == old.imap && authorized.smtp == old.smtp,
        "服务器与原账号不同，请返回邮箱管理编辑原账号"
    );
    Ok(Some(old))
}

/// 从现有偏好复制后提交，网络校验失败不会替换已保存的账号。
async fn account(
    app: &AppHandle,
    s: &Session,
    op: &str,
    p: &Value,
    stop: Arc<AtomicBool>,
) -> Result<Value> {
    let _busy = Guard::claim(&s.busy)?;
    ensure!(!s.editing.load(Ordering::SeqCst), "请先保存并关闭草稿");
    let d = s.data.lock().await;
    let (db, rt, mut next) = (d.db.clone(), d.runtime.clone(), d.profiles.clone());
    drop(d);
    let previous = next.vault.clone();
    let change = match text(p, "action") {
        "all" => {
            next.all();
            Change::Switch
        }
        "select" => {
            next.select(index(&next, p)?)?;
            Change::Switch
        }
        "visible" => {
            next.toggle_visible(index(&next, p)?)?;
            Change::Switch
        }
        "toggle" => {
            next.toggle(index(&next, p)?)?;
            Change::Toggle
        }
        "forget" | "clear" => {
            let i = index(&next, p)?;
            let email = &next.accounts[i].email;
            if p["action"] == "forget" {
                alerts::destructive(
                    app,
                    "移除邮箱？",
                    format!("将从 Owl 移除 {email} 和登录凭据。本机邮件将保留。"),
                    "移除邮箱",
                )
                .await?;
                next.remove(i)?;
                Change::Forget
            } else {
                alerts::destructive(
                    app,
                    "清除登录凭据？",
                    format!("将清除 {email} 的登录凭据。邮箱配置和本机邮件将保留。"),
                    "清除凭据",
                )
                .await?;
                next.vault.remove(&next.accounts[i].key());
                Change::Clear
            }
        }
        "link" => {
            let i = index(&next, p)?;
            let link: owl_app::link::LinkSettings = arg(p, "value")?;
            if link.enabled {
                alerts::require(
                    app,
                    "启用服务商联动？",
                    format!(
                        "允许将选中的操作同步至 {} 的邮件服务器？",
                        next.accounts[i].email
                    ),
                    "启用联动",
                )
                .await?;
            }
            next.links.insert(next.accounts[i].key(), link);
            Change::Link(i)
        }
        "discover" | "probe" => {
            let email = text(p, "email").trim();
            let a = Account {
                email: email.into(),
                imap: text(p, "imap").into(),
                smtp: text(p, "smtp").into(),
            };
            let route = account_network(&next.network, &a, p)?.route(&a)?;
            if p["action"] == "discover" {
                if let Some(v) = MailProvider::suggest(email) {
                    return Ok(
                        json!({"provider":v.id,"imap":v.imap,"smtp":v.smtp,"source":v.name}),
                    );
                }
                let domain = owl_app::mail::discovery::domain(email)?;
                alerts::require(
                    app,
                    "查找邮箱配置？",
                    format!("查询 {domain} 的公开邮箱配置？仅使用域名，不发送邮箱地址或密码。"),
                    "查询配置",
                )
                .await?;
                let v = owl_app::mail::discovery::discover(domain, route).await?;
                return Ok(
                    json!({"provider":v.provider.id,"imap":v.imap,"smtp":v.smtp,"source":v.source}),
                );
            }
            let smtp = p["outgoing"] == true;
            tauri::async_runtime::spawn_blocking(move || {
                if smtp {
                    owl_app::mail::test_smtp(&a, &route)
                } else {
                    owl_app::mail::test_imap(&a, &route)
                }
            })
            .await??;
            return Ok(json!("连接正常"));
        }
        "testRoute" => {
            let account = next.accounts[index(&next, p)?].clone();
            let n = shared_network(&next, p)?;
            let route = n.route(&account)?;
            tauri::async_runtime::spawn_blocking(move || {
                owl_app::mail::test_imap(&account, &route)
            })
            .await??;
            return Ok(json!("连接正常"));
        }
        "network" => {
            next.network = shared_network(&next, p)?;
            Change::Network
        }
        "verify" => {
            let i = index(&next, p)?;
            let a = next.accounts[i].clone();
            let id = next.vault.get(&a.key()).context("未授权")?.clone();
            let route = next.network.route(&a)?;
            let smtp = p["smtp"] == true;
            tauri::async_runtime::spawn_blocking(move || {
                accounts::verify_oauth(&a, &id, &route, smtp)
            })
            .await??;
            return Ok(json!("验证成功"));
        }
        "save" => {
            let preset = MailProvider::by_id(text(p, "provider")).context("未知邮箱")?;
            let mut a = Account {
                email: text(p, "email").trim().to_string(),
                imap: text(p, "imap").trim().to_string(),
                smtp: text(p, "smtp").trim().to_string(),
            };
            let edit = if p["index"].is_number() {
                Some(index(&next, p)?)
            } else {
                None
            };
            let mut renewal = false;
            let oauth = if op == "authorize" {
                let route = account_network(&next.network, &a, p)?.route(&a)?;
                let saved_application = (p["reuseOAuth"] == true)
                    .then(|| renewal_id(&next, edit, &a, preset))
                    .transpose()?;
                let mut grant =
                    login(app, p, preset, a, route, saved_application, stop.clone()).await?;
                ensure!(!stop.load(Ordering::Acquire), "已取消登录");
                a = grant.account().clone();
                if let Some(old) = renewal_target(&next, edit, &a)? {
                    confirm_renewal(app, &old.email).await?;
                    ensure!(!stop.load(Ordering::Acquire), "已取消登录");
                    grant.confirm_address(old.email.clone())?;
                    a = old.clone();
                    renewal = true;
                }
                Some(Arc::new(grant))
            } else {
                None
            };
            owl_app::mail::validate(&a)?;
            if !renewal {
                let icon = if p["icon"].is_object() {
                    arg(p, "icon")?
                } else {
                    next.custom_icon(&a)
                };
                let i = next.save_provider(edit, a.clone(), preset, icon)?;
                next.network = account_network(&next.network, &a, p)?;
                if edit.is_none() && (oauth.is_some() || p["connect"] == true) {
                    next.select(i)?;
                    next.all();
                }
            }
            Change::Save {
                account: a,
                secret: text(p, "secret").to_string(),
                oauth,
                connect: op == "authorize" || p["connect"] == true,
            }
        }
        _ => anyhow::bail!("未知账户操作"),
    };
    let result = accounts::update(&db, &rt, previous, &mut next, &change, stop, |_| Ok(()))
        .await
        .0?;
    let mut d = s.data.lock().await;
    s.deliveries.lock().unwrap().retain(|key, _| {
        next.can_process(key)
            && next.vault.contains_key(key)
            && d.profiles.vault.get(key) == next.vault.get(key)
            && next.links.get(key) == d.profiles.links.get(key)
    });
    if d.profiles
        .accounts
        .iter()
        .any(|a| !next.accounts.iter().any(|n| a.key() == n.key()))
    {
        // 账号变更已提交，清理失效偏好失败不得回滚凭据状态。
        let _ = s.smart.override_mode(&db, &next, "", None).await;
    }
    d.profiles = next;
    s.smart.changed(matches!(change, Change::Switch));
    if s.foreground.load(Ordering::Acquire) {
        d.mails = result.mails;
    }
    s.changed();
    Ok(Value::Null)
}
/// 按页读取设置。返回投影而非包含凭据索引的整份配置。
async fn config(s: &Session, p: &Value) -> Result<Value> {
    let d = s.data.lock().await;
    let db = &d.db;
    if text(p, "page") == "reports" {
        let owners = api::visible_keys(&d.profiles);
        let store = db.clone();
        drop(d);
        let list = store
            .report_headers(owners.clone(), text(p, "query").to_owned())
            .await?;
        ensure!(
            owners == api::visible_keys(&s.data.lock().await.profiles),
            "邮箱范围已变化，请刷新"
        );
        return Ok(Value::Array(list));
    }
    // 选信只返回当前范围的标题等摘要字段，正文和附件留在宿主。
    if matches!(text(p, "page"), "chatPicker" | "chatSelection") {
        let query = text(p, "query").trim().to_lowercase();
        let owners = d
            .profiles
            .enabled()
            .filter(|(_, a)| d.profiles.includes(a))
            .map(|(_, a)| a.key())
            .collect::<std::collections::HashSet<_>>();
        let allowed =
            |m: &Mail| owners.contains(&m.owner) && !m.restricted() && m.folder != Folder::Spam;
        let project = |m: &Mail| json!({"owner":m.owner,"id":m.id,"title":m.filtered(m.title()),"sender":m.filtered(m.contact()),"time":m.time,"folder":m.folder});
        if text(p, "page") == "chatSelection" {
            // 不依赖选信页的前 100 封。按原关联顺序校验邮箱与邮件，移除已失效或变为受限的条目。
            let keys: Vec<store::chats::MailRef> = arg(p, "keys")?;
            ensure!(keys.len() <= ai::MAX_CHAT_MAILS, "最多关联 20 封邮件");
            let mut positions = std::collections::HashMap::new();
            for (i, (owner, id)) in keys.iter().enumerate() {
                ensure!(
                    positions.insert((owner.as_str(), id.as_str()), i).is_none(),
                    "不能重复关联邮件"
                );
            }
            let mut result = vec![];
            for (owner, id) in &keys {
                if owners.contains(owner)
                    && let Some(m) = db.message(owner.clone(), id.clone()).await??
                    && allowed(&m)
                {
                    result.push(project(&m));
                }
            }
            return Ok(Value::Array(result));
        }
        let profiles = d.profiles.clone();
        let store = db.clone();
        drop(d);
        let page = store
            .mail_page(&profiles, json!({"folder":"Chat","query":query}))
            .await?;
        ensure!(
            api::visible_keys(&profiles) == api::visible_keys(&s.data.lock().await.profiles),
            "邮箱范围已变化，请刷新"
        );
        let items=page["rows"].as_array().context("邮件列表不可用")?.iter().map(|m|json!({"owner":m["owner"],"id":m["id"],"title":m["title"],"sender":m["sender"],"time":m["time"],"folder":m["folder"]})).collect::<Vec<_>>();
        return Ok(json!({"total":page["total"],"rows":items,"limit":ai::MAX_CHAT_MAILS}));
    }
    // 展开当前邮件的处理记录时再次核查范围、限制和最新运行，不执行任务。
    if text(p, "page") == "mailTrace" {
        let m = fetch(&d, p).await?;
        ensure!(!m.restricted() && m.folder != Folder::Spam, "受限内容");
        let run = db
            .mail_trace(m.owner, m.id)
            .await??
            .filter(|r| r.id == text(p, "run"))
            .context("处理记录已变化，请刷新")?;
        return Ok(json!(
            run.events
                .iter()
                .map(|e| json!([e.at, e.state, e.detail]))
                .collect::<Vec<_>>()
        ));
    }
    // 读取运行日志不应依赖模型配置可用，也不应额外载入无关的调用记录。
    if text(p, "page") == "activity" {
        return activity::snapshot(&d, text(p, "group")).await;
    }
    if text(p, "page") == "activityMatches" {
        let task = db.step_matches(arg(p, "query")?);
        drop(d);
        return Ok(json!(task.await??));
    }
    if text(p, "page") == "activitySteps" {
        let events = db
            .task_steps(arg(p, "owner")?, arg(p, "run")?, arg(p, "time")?)
            .await??;
        return Ok(json!(
            events
                .iter()
                .map(|e| json!([e.at, e.state, e.detail]))
                .collect::<Vec<_>>()
        ));
    }
    if text(p, "page") == "storage" && p["policyOnly"] == true {
        let (policy, last) = db.maintenance_settings().await??;
        return Ok(json!({"policy":policy,"lastRun":last}));
    }
    // 仅统计与调用记录需要解析用量，独立页面无需模型配置。
    let (settings, stats) = match text(p, "page") {
        "usage" | "calls" => db.ai_preferences().await??,
        "vaultStatus" | "safety" | "analysis" | "accounts" | "history" | "turns"
        | "reportSources" | "reportDetail" | "reports" | "storage" => {
            (ai::Settings::default(), ai::Stats::default())
        }
        _ => (db.ai_settings().await??, ai::Stats::default()),
    };
    let value=match text(p,"page"){
        "control"|"usage"|"calls"|"audit"=>controls::view(&d,&settings,&stats,p).await?,
        "vaultStatus"=>{let v=owl_app::vault_status();json!({"master":v.master_reads,"legacy":v.legacy_reads,"cleanup":v.cleanup_attempts})}
        "credentials"=>{
            use owl_app::credentials::{self,Kind};
            let items=credentials::items(&d.profiles,&settings.keys);
            let status=credentials::inspect(&items)?;
            json!(items.iter().zip(status).enumerate().map(|(i,(item,state))|{
                let name=match item.kind{Kind::ApiKey=>&settings.keys[item.position].name,_=>&d.profiles.accounts[item.position].email};
                json!({"index":i,"name":name,"kind":format!("{:?}",item.kind),"status":format!("{state:?}")})
            }).collect::<Vec<_>>())
        }
        "safety"=>{let book=db.content_book().await??;
            json!({"rules":book.rules.iter().map(|r|json!({"kind":r.kind.label(),"host":r.host,"block":r.block,"paused":r.paused,"rule":r})).collect::<Vec<_>>(),
            "events":book.events.iter().take(100).map(|e|json!({"owner":e.owner,"kind":e.kind.label(),"action":e.action,"time":e.at})).collect::<Vec<_>>()})
        }
        "translation"=>json!(settings.translation),
        "paragraphs"|"readerResult"=>{
            let m=&fetch(&d,p).await?;
            ensure!(!m.restricted()&&m.folder!=Folder::Spam,"受限内容");
            let id:uuid::Uuid=arg(p,"version")?;
            let item=db.reader_item(store::chats::mail_ref(m),id).await??;
            ensure!(item.matches(m),"结果已变化");
            let access=settings.access.scoped([m.owner.as_str()],item.origin.unwrap_or(ai::Source::Assistant));
            if text(p,"page")=="paragraphs" {reader::presentation(m,&item,&access.controls.privacy)}
            else{
                let revise=settings.available(ai::Kind::TranslateMail)&&d.assistant.allows(ai::Kind::TranslateMail);
                let mut version=reader_version(&item,m,revise,None);
                if version["structured"]==true || version["canMap"]==true {
                    let mut layout=reader::presentation(m,&item,&access.controls.privacy);
                    if version["structured"]==true {version["pairs"]=layout["pairs"].take();}
                    version["edits"]=layout["edits"].take();
                }
                version
            }
        }
        "analysis"=>{
            let owned;
            let m=if let Ok((_,mail,_))=api::find(&d,p){mail}else{owned=fetch(&d,p).await?;&owned};
            ensure!(!m.restricted()&&m.folder!=Folder::Spam,"受限内容");
            let result=db.reader_index(store::chats::mail_ref(m)).await??;
            let running=s.conversations.translation(&store::chats::mail_ref(m));
            let stamp=store::results::fingerprint(m);
            let paused=result.iter().filter(|r|r.matches(m,&stamp)).filter_map(|r|{
                let progress = r.progress.as_ref()?;
                let language=ai::Language::parse(&progress.target)?;
                Some(json!({"id":r.id,"target":language.label(),"done":progress.done,"total":progress.total,"model":r.model}))
            }).collect::<Vec<_>>();
            let versions=reader_versions(&result,m,&stamp);
            let source=(p["checkSource"]==true).then(||reader_source(m));
            json!({"running":running,"paused":paused,"versions":versions,"suggested":ai::Language::suggest(&m.body).code(),"source":source})
        }
        "accounts"=>{let templates=ModulePreferences::new(db,"owl.oauth")?.load::<oauth::Applications>().await?.unwrap_or_default();
            json!({"templates":templates.entries(),"managed":oauth::Policy::current()?.managed,"blockDevice":oauth::Policy::current()?.block_device})}
        "history"=>{
            let mut list=db.sessions().await??;
            list.retain(|c|c.mails.iter().all(|(owner,_)|d.profiles.can_process(owner)));
            list.sort_by_key(|c|std::cmp::Reverse((c.pinned,c.updated)));
            json!(list.iter().map(|c|json!({"id":c.id,"title":c.title(),"time":c.updated,"mailCount":c.mails.len(),"hasDraft":!c.draft.is_empty(),"pinned":c.pinned,"pending":s.conversations.contains(c.id)})).collect::<Vec<_>>())
        }
        "turns"=>{
            let id=arg(p,"id")?;
            let session=db.session(id).await??.filter(|c|c.mails.iter().all(|(owner,_)|d.profiles.can_process(owner))).context("对话不可用")?;
            let before=p["before"].as_i64().unwrap_or(i64::MAX);
            let page=db.turn_page(id,before).await??;
            let start=page.first().map_or(0,|r|r.0);
            let rows=page.iter().map(|(i,t)|json!({
                "ask":t.ask,"answer":t.answer,"error":t.error,"keyName":t.key_name,"model":t.model,"time":t.time,
                "sourceCount":t.sources.len(),"replyable":session.mails.len()==1 && session.in_context(*i) && t.used_mail
            })).collect::<Vec<_>>();
            if before!=i64::MAX{return Ok(json!({"start":start,"turns":rows}))}
            let visible=api::visible_keys(&d.profiles);
            let originals=if session.mails.iter().all(|(owner,_)|visible.contains(owner)){
                let rows=db.references(session.mails.clone()).await??;
                rows.iter().all(|m|m["restricted"]==false && !matches!(text(m,"folder"),"Spam"|"Trash"|"Drafts")).then(||rows.iter().map(|m|json!({"owner":m["owner"],"id":m["id"],"title":m["title"]})).collect::<Vec<_>>())
            }else{None};
            json!({"start":start,"contextEmpty":!page.iter().any(|(i,_)|session.in_context(*i)),"mails":session.mails,"originals":originals,"turns":rows,"pending":s.conversations.contains(id)})
        }
        "reportPlan"=>{
            use owl_app::automation::ReportType;
            let ty=if p["week"]==true{ReportType::ThisWeek}else{ReportType::Yesterday};
            json!({"model":settings.current().map(|v|&v.model),"modelId":settings.current().map(|v|&v.id),"accounts":d.profiles.accounts.iter().filter(|a|d.profiles.includes(a)).map(|a|json!({"key":a.key(),"email":a.email,"reason":ty.exclusion(&d.profiles,&settings,a)})).collect::<Vec<_>>()})
        }
        "reportDetail"|"reportSources"=>{
            let id:uuid::Uuid=arg(p,"id")?;
            let record=db.report(api::visible_keys(&d.profiles),id).await??;
            if text(p,"page")=="reportDetail"{json!(record.body)}else{
                json!(db.references(record.sources.into_iter().map(|id|(record.owner.clone(),id)).collect()).await??)
            }
        }
        "approvals"=>json!(db.waiting(settings.clone()).await??.iter().filter(|r|d.profiles.can_process(&r.owner)).map(|r|{
            let account=d.profiles.accounts.iter().find(|a|a.key()==r.owner);
            let origin=r.remote.as_ref().map_or_else(||r.origin().label(),|v|if v.automatic{"自动联动"}else{"手动联动"});
            let details=if let Some(remote)=&r.remote{
                format!("本机已完成 · {} · {} 1 封 · {}",account.map_or("未知服务商",|a|a.imap.as_str()),remote.op.label(),remote.op.impact())
            }else{
                let provider=settings.current().filter(|_|r.uses_model).map_or_else(||"仅本机".to_string(),|c|format!("{} · {}",c.provider,c.model));
                format!("{provider} · 本次请求{}",r.requested)
            };
            json!({"id":r.id,"label":r.label(),"target":r.target,"requested":details,"account":account.map(Account::address),"origin":origin,"run":r.run,"group":jobs::approval_group(r).to_string()})
        }).collect::<Vec<_>>()),
        "storage"=>{
            let snapshot=db.usage();
            drop(d);
            let u=snapshot.await??;
            let cache=if cfg!(debug_assertions) {None} else {tauri::async_runtime::spawn_blocking(owl_app::updates::cache_usage).await?.ok()};
            let categories=[
               ("orphans",u.orphans,u.orphan_bytes),("pictures",u.images,u.image_bytes),
               ("updates",u64::from(cache.as_ref().is_some_and(|v|v.reclaimable>0)),cache.as_ref().map_or(0,|v|v.reclaimable)),
               ("analyses",u.analyses,u.analysis_bytes),("reports",u.reports,u.report_bytes),
               ("chats",u.chats,u.chat_bytes),("calls",u.calls,u.call_bytes),("tasks",u.finished,u.task_bytes),
               ("content",u.events,u.content_bytes),("runtime",u.runtime_count,u.runtime_bytes)
            ];
            json!({"home":u.home,"logHome":u.log_home,"temporary":u.temporary,"lastRun":u.last_run,
            "attachments":u.attachments,"freePages":u.unused_bytes,"packages":cache.as_ref().map(|v|v.packages),"partial":cache.as_ref().map(|v|v.partial),"mailSize":u.message_bytes,"systemSize":u.system_bytes,"workSize":u.work_bytes,"updateSize":cache.as_ref().map_or(0,|v|v.packages+v.partial),"categories":categories,"custom":u.home!=u.root,"separateLog":u.home!=u.log_home,"cached":u.cached,"policy":u.policy,"mailboxes":u.mailboxes.iter().map(|b|json!({"key":b.key,"pictureCount":b.images,"cached":b.cached,"messages":b.messages,"address":b.address().0,"files":b.attachment_bytes,"images":b.image_bytes,"results":b.result_bytes,"bytes":b.message_bytes+b.image_bytes+b.attachment_bytes+b.result_bytes})).collect::<Vec<_>>(),"disk":u.disk,"messages":u.messages,"images":u.image_bytes,"files":u.attachment_bytes,"unused":u.unused_bytes+u.orphan_bytes,"chats":u.chats})}
        "permissions"=>{use ai::Resource::*;json!([Provider,Mail,Attachment,Todo,Model].iter().flat_map(|r|ai::Capability::group(*r)).map(|c|json!({"id":c,"label":c.label(),"detail":c.detail(),"fixed":c.fixed().is_some(),"decision":settings.access.decision(*c)})).collect::<Vec<_>>())}
        "rulePreview"=>{
            let mut draft=settings.clone();
            let levels:RuleLevels=arg(p,"levels")?;
            ensure!(levels.keys().eq(rule_levels(&draft).keys()),"无效权限");
            for (cap,mode) in levels{draft.access.set(cap,mode);}
            draft.automation.scopes=arg(p,"scopes")?;
            rule_feedback(&d.profiles,&draft)
        },
        "rules"=>{
            let mut v=json!(settings.automation);
            v["customers"]=json!(settings.customers);
            v["vision"]=json!(owl_app::skills::vision::AVAILABLE);
            v["running"]=json!(s.backfill.load(Ordering::Acquire));
            v["levels"]=json!(rule_levels(&settings));
            v["feedback"]=rule_feedback(&d.profiles,&settings);
            v
        },
        "ai"=>json!({"autoAnalysis":settings.effective().spam,"presets":ai::PRESETS,"keys":settings.keys.iter().map(|k|json!({"name":k.name,"model":k.model,"provider":k.provider,"id":k.id,"endpoint":k.endpoint})).collect::<Vec<_>>(),"active":settings.active}),
        _=>anyhow::bail!("没有该设置")
    };
    Ok(value)
}

/// 仅在有临时结果时核对此次阅读的原信，防止同一邮箱复用邮件编号后混入旧译文。
fn reader_source(m: &Mail) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    STANDARD.encode(store::results::fingerprint(m))
}

/// 保留最近 20 份结果，额外补齐缺失的摘要及各支持语言的最新译文，避免历史截断触发付费请求。
fn reader_versions(
    items: &[store::results::ReaderEntry],
    m: &Mail,
    stamp: &[u8; 32],
) -> Vec<Value> {
    use store::results::Kind;
    let mut versions = Vec::new();
    let mut seen = std::collections::HashSet::<&str>::new();
    for r in items {
        let group = match r.kind {
            Kind::Summary => Some("summary"),
            Kind::Translation => r
                .translation
                .as_ref()
                .and_then(|v| ai::Language::parse(&v.target))
                .map(ai::Language::code),
            _ => None,
        };
        if r.progress.is_some()
            || (versions.len() >= 20 && group.is_none_or(|k| seen.contains(k)))
            || !r.matches(m, stamp)
        {
            continue;
        }
        seen.extend(group);
        versions.push(json!({"id":r.id,"model":r.model,"kind":r.kind,"title":r.kind.label(),"time":r.created,"target":r.translation.as_ref().map(|v|&v.target),"lazy":true}));
    }
    versions
}

/// 已存版本和只读临时结果共用同一传输格式。临时译文不能从数据库再取段落。
fn reader_version(
    r: &store::results::Artifact,
    m: &Mail,
    revise: bool,
    temporary_privacy: Option<&ai::Privacy>,
) -> Value {
    let temporary = temporary_privacy.is_some();
    let info = r.translation.as_ref();
    let structured = info.is_some_and(|t| !t.blocks.is_empty());
    let mut version = json!({
        "id":r.id,"model":r.model,"kind":r.kind,"title":r.kind.label(),"time":r.created,
        "body":r.body,"summary":r.companion,"partial":info.is_some_and(|v|v.partial),
        "structured":structured && !temporary,"temporary":temporary,
        "canMap":!temporary && info.is_some_and(|v| v.alignment.is_some()),
        "revise":!temporary && structured && revise && info.is_some_and(|t|!t.automatic),
        "pairs":info.and_then(|v|v.pairs(&m.body,&r.body)),"target":info.map(|v|&v.target)
    });
    if temporary {
        version["source"] = json!(reader_source(m));
    }
    if let Some(privacy) = temporary_privacy
        && info.is_some()
    {
        let mut layout = reader::presentation(m, r, privacy);
        if structured {
            version["pairs"] = layout["pairs"].take();
        }
        version["edits"] = layout["edits"].take();
    }
    version
}

/// 模型调用重用历史授权、预算、隐私脱敏和翻译计划。
async fn ask(app: &AppHandle, s: &Session, p: &Value) -> Result<Value> {
    let d = s.data.lock().await;
    let db = d.db.clone();
    let base = db.ai_settings().await??;
    let kind = match text(p, "kind") {
        "summary" => ai::Kind::Summary,
        "translate" => ai::Kind::TranslateMail,
        "reply" => ai::Kind::Reply,
        "tasks" => ai::Kind::Tasks,
        _ => ai::Kind::Chat,
    };
    // 统一从当前可见集合重取原信，严禁从界面传入正文或替换历史来源。
    let keys = if let Some(v) = p["mails"].as_array() {
        v.as_slice()
    } else if p["mail"].is_object() {
        std::slice::from_ref(&p["mail"])
    } else {
        &[]
    };
    ensure!(keys.len() <= ai::MAX_CHAT_MAILS, "一次最多附带 20 封邮件");
    let mut mails = Vec::with_capacity(keys.len());
    for key in keys {
        let m = fetch(&d, key).await?;
        ensure!(
            !m.restricted() && m.folder != Folder::Spam,
            "受限内容不能传递给模型"
        );
        mails.push(m);
    }
    let mail = if mails.len() == 1 {
        mails.first()
    } else {
        None
    };
    let assistant = d.assistant.clone();
    drop(d);
    let prompt = text(p, "prompt").trim();
    let mut session =
        store::chats::Session::with_mails(mails.iter().map(store::chats::mail_ref).collect());
    let resuming = p["session"].is_string();
    let id = if resuming {
        arg(p, "session")?
    } else {
        session.id
    };
    let translating = kind == ai::Kind::TranslateMail;
    let origin = if translating {
        let m = mail.context("请只选择一封邮件翻译")?;
        ensure!(
            !matches!(m.folder, Folder::Trash | Folder::Drafts),
            "当前邮件不能翻译"
        );
        Some(store::chats::mail_ref(m))
    } else {
        None
    };
    // 阅读器只接受单封原信，复用现有授权与预算，不读写聊天或继承会话临时授权。
    let from_reader = p["reader"] == true;
    if from_reader {
        ensure!(
            !resuming
                && p["permit"].is_null()
                && text(p, "topic").is_empty()
                && matches!(kind, ai::Kind::TranslateMail | ai::Kind::Summary)
                && mail.is_some_and(|m| !matches!(m.folder, Folder::Trash | Folder::Drafts)),
            "阅读操作需要一封可用的原信"
        );
    }
    let active = s.conversations.enter(id, origin)?;
    let topic = text(p, "topic");
    if !topic.is_empty() {
        ensure!(
            !resuming && mails.is_empty() && kind == ai::Kind::Chat,
            "设置提问不能带邮件或会话"
        );
        if !p["guideTicket"].is_null() {
            active.guide(arg(p, "guideTicket")?);
        }
    }
    if resuming {
        session = db
            .session(id)
            .await??
            .filter(|v| v.id == id && v.mails == session.mails)
            .context("请重新开始对话")?;
        session.turns = Some(db.turns(id).await??);
    }
    let scoped = base.scoped(
        mails.iter().map(|m| m.owner.as_str()),
        ai::Source::Assistant,
    );
    let stamp = scoped.context_revision();
    let needs = kind.assistant_needs(session.mails.len(), &scoped.access);
    let mut permit = None;
    let approved = match scoped.access.check(needs) {
        ai::Decision::Deny => anyhow::bail!("当前权限不允许此操作"),
        ai::Decision::Ask => {
            if from_reader
                || !text(p, "topic").is_empty()
                || p["resume"].is_string()
                || p["revision"].is_string()
            {
                alerts::require(
                    app,
                    "允许模型访问？",
                    format!(
                        "仅本次允许所选模型访问以下内容？\n{}",
                        scoped.access.requested(needs)
                    ),
                    "仅本次允许",
                )
                .await?;
            } else {
                permit = s
                    .grants
                    .check(app, id, &session.mails, kind, &scoped, p)
                    .await?;
            }
            scoped.for_approved_operation(needs).context("权限已变化")?
        }
        ai::Decision::Allow => scoped,
    };
    if !topic.is_empty() {
        let preset = MailProvider::by_id(text(p, "provider")).map(|v| v.id);
        let mut request = approved.settings_help(topic, preset, prompt)?;
        active.cancel_with(request.cancellation());
        ensure!(!active.stopped(), "设置提问已停止");
        let answer = assistant
            .call(request, None)
            .await
            .result
            .context("设置助手请求失败")?;
        return Ok(json!({"answer":answer}));
    }
    let mut request = approved.conversation_request(
        kind,
        &mails.iter().collect::<Vec<_>>(),
        session.context_turns(),
        prompt,
    )?;
    if kind == ai::Kind::TranslateMail && !text(p, "target").is_empty() {
        request
            .translate_to(ai::Language::parse(text(p, "target")).context("不支持的目标语言")?)?;
    }
    // 局部重译不沿用会话或中途进度。原文、密钥和段落映射均由宿主重新解析。
    if p["revision"].is_string() {
        ensure!(
            translating
                && !resuming
                && p["resume"].is_null()
                && approved.access.allows(ai::Capability::Archive),
            "请检查保存译文权限"
        );
        let m = mail.context("请选择原邮件")?;
        let prior: uuid::Uuid = arg(p, "revision")?;
        let index: usize = arg(p, "paragraph")?;
        let source = store::chats::mail_ref(m);
        let base = db
            .reader_results(Some(source.clone()))
            .await??
            .into_iter()
            .find(|a| a.id == prior && a.progress.is_none() && a.matches(m))
            .context("译文已变化")?;
        let rows = reader::paragraphs(m, &base, &approved.access.controls.privacy)?;
        let info = base.translation.context("缺少译文")?;
        request.translate_to(ai::Language::parse(&info.target).context("未知目标语言")?)?;
        request.focus_paragraph(&rows.get(index).context("段落已变化")?.keys, &info)?;
        active.cancel_with(request.cancellation());
        let plan = request.translation_plan().context("无法重译此段")?;
        let key = approved.current().context("请先启用模型")?;
        let mut item = store::results::Artifact::new(
            store::results::Kind::Translation,
            m,
            String::new(),
            ai::Source::Assistant,
            key,
        );
        let raw = if let Some(mut job) = ai::TranslationJob::begin(&request, None) {
            conversations::translate(s, &mut job, item.clone(), false).await?
        } else {
            assistant.call(request, None).await.result?
        };
        ensure!(!active.stopped(), "重译已停止");
        item.set_translation(plan, &raw);
        item.body = info.revised(
            &base.body,
            item.translation.as_ref().context("重译未能对齐")?,
            &item.body,
        )?;
        item.translation = Some(info);
        item.revises = Some(prior);
        let id = item.id;
        let d = s.data.lock().await;
        let live = &fetch(&d, &keys[0]).await?;
        ensure!(
            item.matches(live)
                && !live.restricted()
                && live.folder != Folder::Spam
                && db
                    .reader_results(Some(source))
                    .await??
                    .iter()
                    .any(|v| v.id == prior),
            "原信或译文已变化"
        );
        db.save_mail_result(item).await??;
        return Ok(json!({"version":id}));
    }
    let resume = if p["resume"].is_string() {
        ensure!(
            translating && approved.access.allows(ai::Capability::Archive),
            "继续翻译需要保存结果权限"
        );
        let resume_id: uuid::Uuid = arg(p, "resume")?;
        let m = mail.context("请选择原邮件")?;
        let saved = db
            .reader_results(Some(store::chats::mail_ref(m)))
            .await??
            .into_iter()
            .find(|a| a.id == resume_id && a.matches(m))
            .and_then(|a| a.progress)
            .context("翻译进度已失效")?;
        request.translate_to(ai::Language::parse(&saved.target).context("不支持的目标语言")?)?;
        Some(saved)
    } else {
        None
    };
    if translating {
        active.cancel_with(request.cancellation());
    }
    let mut batch = ai::TranslationJob::begin(&request, resume);
    if p["resume"].is_string() {
        ensure!(
            batch.as_ref().is_some_and(|b| b.progress().counts().0 > 0),
            "原信、权限或模型已变化，请重新翻译"
        );
    }
    let plan = request.translation_plan();
    let key = approved.current().context("请先启用模型")?;
    if !from_reader {
        session.begin(
            ai::Turn {
                sources: session.mails.clone(),
                action: kind.label().into(),
                context: stamp.clone(),
                proposals: None,
                time: chrono::Local::now().timestamp(),
                key_name: key.name.clone(),
                key_id: key.usage_id().to_owned(),
                model: key.model.clone(),
                used_mail: !mails.is_empty(),
                error: None,
                ask: prompt.into(),
                answer: String::new(),
            },
            prompt,
        );
        db.save_session(&session, true).await??;
    }
    if translating {
        s.changed();
    }
    // 按需读取只允许原会话、原模型与相同邮件范围。取消、锁定或原信变更均拒绝第二步。
    if let Some(check) = request.mail_check() {
        let app = app.clone();
        let expected = key.clone();
        let original = session.mails.clone();
        let ticket = active.ticket;
        let fingerprints = mails
            .iter()
            .map(store::results::fingerprint)
            .collect::<Vec<_>>();

        tauri::async_runtime::spawn(async move {
            if let Ok(reply) = check.await {
                let state = app.state::<Session>();
                let allowed = async {
                    let d = state.data.lock().await;
                    let live = d.db.ai_settings().await??;
                    let scope =
                        live.scoped(original.iter().map(|v| v.0.as_str()), ai::Source::Assistant);
                    ensure!(
                        scope.current() == Some(&expected)
                            && scope.access.on_demand
                            && scope.available(ai::Kind::Summary)
                            && scope.context_revision() == stamp,
                        "权限已变化"
                    );
                    ensure!(
                        d.db.session(id).await??.is_some_and(|v| v.id == id
                            && v.mails == original
                            && state.conversations.matches(id, ticket)),
                        "会话已变化"
                    );
                    for ((owner, mail_id), fingerprint) in original.iter().zip(fingerprints) {
                        let m = &fetch(&d, &json!({"id":mail_id,"owner":owner})).await?;
                        ensure!(
                            !m.restricted()
                                && m.folder != Folder::Spam
                                && store::results::fingerprint(m) == fingerprint,
                            "邮件不可用"
                        );
                    }
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                let _ = reply.send(allowed.is_ok());
            }
        });
    }
    let mut result = if let (Some(job), Some(m)) = (&mut batch, mail) {
        let checkpoint = store::results::Artifact::new(
            store::results::Kind::Translation,
            m,
            String::new(),
            ai::Source::Assistant,
            key,
        );
        conversations::translate(
            s,
            job,
            checkpoint,
            approved.access.allows(ai::Capability::Archive),
        )
        .await
    } else {
        assistant.call(request, None).await.result
    };
    // 只有落库成功后才向阅读区返回具体版本，列表顺序可能已随后台分析改变。
    let mut saved_version = None;
    let mut temporary = None;
    if from_reader {
        ensure!(!active.stopped(), "操作已取消");
    }
    if let (Some(m), Ok(raw)) = (mail, &mut result) {
        let mut artifact = None;
        if let Some(plan) = plan {
            let mut item = store::results::Artifact::new(
                store::results::Kind::Translation,
                m,
                String::new(),
                ai::Source::Assistant,
                key,
            );
            item.set_translation(plan, raw);
            raw.clone_from(&item.body);
            artifact = Some(item);
        } else if kind == ai::Kind::Summary {
            artifact = Some(store::results::Artifact::new(
                store::results::Kind::Summary,
                m,
                raw.clone(),
                ai::Source::Assistant,
                key,
            ));
        } else if kind == ai::Kind::Tasks
            && let Ok(items) = owl_app::todo::proposals(raw, &owl_app::todo::Source::of(m))
            && let Some(turn) = session.turns.as_mut().and_then(|t| t.last_mut())
        {
            turn.proposals = Some(items);
        }
        if let Some(item) = artifact
            && (from_reader || approved.access.allows(ai::Capability::Archive))
        {
            let d = s.data.lock().await;
            if let Some(k) = keys.first()
                && let Ok(live) = fetch(&d, k).await
                && {
                    item.matches(&live)
                        && !live.restricted()
                        && !matches!(live.folder, Folder::Trash | Folder::Spam | Folder::Drafts)
                }
            {
                let version = item.id;
                if from_reader && !approved.access.allows(ai::Capability::Archive) {
                    temporary = Some(reader_version(
                        &item,
                        m,
                        false,
                        Some(&approved.access.controls.privacy),
                    ));
                } else if matches!(db.save_mail_result(item.clone()).await, Ok(Ok(()))) {
                    saved_version = Some(version);
                } else {
                    if from_reader {
                        temporary = Some(reader_version(
                            &item,
                            m,
                            false,
                            Some(&approved.access.controls.privacy),
                        ));
                    }
                    s.status("已生成结果，未能存入原信");
                }
                s.changed();
            }
        }
    }
    let stopped = active.stopped();
    let ok = result.is_ok();
    if from_reader {
        ensure!(ok || !stopped, "操作已取消");
        ensure!(ok, "模型调用失败，请检查连接、预算及权限");
        ensure!(
            saved_version.is_some() || temporary.is_some(),
            "原信已变化，请重新打开"
        );
        return Ok(json!({"version":saved_version,"temporary":temporary}));
    }
    session.finish(result.map_err(|_| anyhow::anyhow!("模型请求失败")));
    db.save_session(&session, true).await??;
    ensure!(ok || !stopped, "操作已取消");
    ensure!(ok, "模型调用失败，请检查连接、预算及权限");
    Ok(
        json!({"version":saved_version,"permit":s.grants.receipt(permit),"session":session.id,"keyName":key.name,"model":key.model,"time":session.turns().last().map(|t|t.time),"proposals":session.turns().last().and_then(|v|v.proposals.as_ref()),"answer":session.turns().last().context("对话不可用")?.answer}),
    )
}
/// 设置写入前限制允许修改的字段；不允许覆盖隐藏的历史配置和组织策略。
async fn settings(
    app: &AppHandle,
    s: &Session,
    p: &Value,
    check: Option<controls::Check<'_>>,
) -> Result<Value> {
    let d = s.data.lock().await;
    let db = d.db.clone();
    let action = text(p, "action");
    match action {
        "accountDelivery" => {
            let key = text(p, "key");
            ensure!(!key.is_empty(), "请选择邮箱");
            s.smart
                .override_mode(&db, &d.profiles, key, arg(p, "value")?)
                .await?;
        }
        "delivery" => {
            s.smart.save(&db, arg(p, "value")?).await?;
        }
        "mailSort" => {
            db.save_mail_sort(arg(p, "value")?).await??;
        }
        "translationFirst" => {
            ModulePreferences::new(&db, api::TRANSLATION_FIRST)?
                .save(arg::<bool>(p, "value")?)
                .await?;
        }
        "appearance" => {
            let appearance = arg(p, "value")?;
            db.save_appearance(appearance).await??;
            alerts::sync(app, s, appearance);
        }
        "dock" => {
            let width = p["width"].as_f64();
            let height = p["height"].as_f64();
            let detached = p["detached"].as_bool();
            db.update_assistant_layout(move |v| {
                if let Some(n) = width {
                    v.dock_width = Some(n.clamp(300., 720.) as f32)
                }
                if let Some(n) = height {
                    v.dock_height = Some(n.clamp(220., 640.) as f32)
                }
                if let Some(b) = detached {
                    v.detached = b
                }
            })
            .await??;
        }
        "layout" => {
            let collapsed = arg(p, "collapsed")?;
            let width = arg::<Option<f32>>(p, "width")?.map(|n| n.clamp(240., 600.));
            db.update_main_layout(move |v| {
                v.sidebar_collapsed = collapsed;
                v.list_width = width;
            })
            .await??;
        }
        "lang" => {
            ensure!(matches!(text(p, "value"), "zh" | "en"), "未知语言");
            ModulePreferences::new(&db, "owl.language")?
                .save(text(p, "value").to_owned())
                .await?;
        }
        "notifications" => {
            let v: DesktopPreferences = arg(p, "value")?;
            let tray = v.close_to_tray && app.tray_by_id("owl").is_some();
            db.save_preference("desktop_preferences", v).await??;
            s.tray.store(tray, Ordering::SeqCst);
            s.badge_changed.notify_one();
        }
        "auto" => {
            db.save_preference("updates_disabled", !arg::<bool>(p, "value")?)
                .await??
        }
        "maintenance" => {
            let v: store::storage::Policy = arg(p, "value")?;
            // 保存策略会立即执行图片淘汰，即使定期维护处于关闭状态。
            let old = db.usage().await??.policy;
            let trim =
                v.image_mib < old.image_mib || (v.image_mib > 0 && v.image_days < old.image_days);
            if v.enabled || trim {
                let mut msg = String::new();
                if v.enabled {
                    msg.push_str("按所选期限清理本地缓存与记录？清理后的记录无法撤销。");
                }
                if trim {
                    msg.push_str(if v.image_mib == 0 {
                        "关闭图片磁盘缓存将清除已保存的远程图片副本。"
                    } else {
                        "保存后立即清理超期或超出容量的远程图片副本。"
                    });
                }
                alerts::require(app, "更改自动清理策略？", msg, "保存并应用").await?;
            }
            db.set_maintenance(v).await??;
        }
        "deleteResult" => {
            let id = arg(p, "result")?;
            let report = p["report"] == true;
            let record = if report {
                db.report(api::visible_keys(&d.profiles), id).await??
            } else {
                let m = fetch(&d, p).await?;
                db.reader_item(store::chats::mail_ref(&m), id).await??
            };
            ensure!(
                record.kind.report() == report
                    && api::visible_keys(&d.profiles).contains(&record.owner),
                "记录已变化"
            );
            alerts::confirm(
                app,
                if report {
                    "删除智能报告"
                } else {
                    "删除分析结果"
                },
                "只删除本机的这个版本，保留来源邮件。删除后无法撤销。".into(),
                "删除",
                true,
            )
            .await?;
            db.delete_result(record.owner, id).await??;
        }
        "exportLogs" => {
            let ids: std::collections::BTreeSet<i64> = arg(p, "ids")?;
            let rows = db
                .runtime_logs(None)
                .await??
                .rows
                .into_iter()
                .filter(|r| ids.contains(&r.id))
                .map(|r| r.summary())
                .collect::<Vec<_>>();
            ensure!(
                !rows.is_empty() && rows.len() == ids.len(),
                "日志已变化，请刷新后重试"
            );
            drop(d);
            let name = chrono::Local::now()
                .format("Owl-logs-%Y%m%d-%H%M%S.txt")
                .to_string();
            let dialog = app.dialog().file().set_file_name(name);
            tauri::async_runtime::spawn_blocking(move || -> Result<()> {
                use std::io::Write;
                let path = dialog
                    .blocking_save_file()
                    .context("操作已取消")?
                    .into_path()?;
                ensure!(
                    path.extension().is_some_and(|v| v == "txt"),
                    "请选择文本文件"
                );
                let mut file = std::fs::File::create_new(path).context("请使用未占用的文件名")?;
                file.write_all(rows.join("\n\n").as_bytes())?;
                file.sync_all()?;
                Ok(())
            })
            .await??;
            return Ok(Value::Null);
        }
        "migrateAll" => {
            use owl_app::credentials::{self, Status};
            let keys = db.ai_settings().await??.keys;
            let items = credentials::items(&d.profiles, &keys);
            let status = credentials::inspect(&items)?;
            let todo = items
                .into_iter()
                .zip(status)
                .filter(|(_, v)| matches!(v, Status::Pending | Status::Cleanup))
                .collect::<Vec<_>>();
            ensure!(!todo.is_empty(), "没有需要迁移的历史凭据");
            alerts::require(
                app,
                "处理历史凭据？",
                format!(
                    "迁移或清理 {} 项已关联的历史凭据？仅在加密保存成功后清理对应旧项。",
                    todo.len()
                ),
                "迁移与清理",
            )
            .await?;
            tauri::async_runtime::spawn_blocking(move || -> Result<()> {
                for (item, _) in todo {
                    item.migrate()?;
                }
                Ok(())
            })
            .await??;
        }
        "migrate" => {
            let keys = db.ai_settings().await??.keys;
            let items = owl_app::credentials::items(&d.profiles, &keys);
            let i: usize = arg(p, "index")?;
            let item = items.get(i).context("凭据已变化")?.clone();
            let name = if item.kind == owl_app::credentials::Kind::ApiKey {
                &keys[item.position].name
            } else {
                &d.profiles.accounts[item.position].email
            };
            ensure!(name == text(p, "name"), "凭据已变化");
            alerts::require(
                app,
                "迁移历史凭据？",
                format!("迁移 {name} 的历史凭据到本机加密存储？"),
                "迁移凭据",
            )
            .await?;
            tauri::async_runtime::spawn_blocking(move || item.migrate()).await??;
        }
        "content" => {
            let rule: owl_app::safety::content::Rule = arg(p, "value")?;
            let old = db
                .content_book()
                .await??
                .rules
                .into_iter()
                .find(|v| v == &rule)
                .context("规则已变化")?;
            let next = if p["remove"] == true {
                None
            } else {
                let mut r = old.clone();
                r.paused = !r.paused;
                Some(r)
            };
            alerts::require(
                app,
                "更改来源访问规则？",
                format!("更改 {} 的{}访问规则？", old.host, old.kind.label()),
                match &next {
                    None => "移除规则",
                    Some(rule) if rule.paused => "暂停规则",
                    Some(_) => "恢复规则",
                },
            )
            .await?;
            db.set_content_rule(Some(old), next).await??;
        }
        "disposable" | "mailboxPictures" | "maintainNow" | "clearCategory" | "compact"
        | "cache" | "relocate" | "defaultLocation" | "migrateLog" | "eraseLocal" => {
            drop(d);
            return storage(app, s, action, p).await;
        }
        "resolveSubmission" => {
            let id: uuid::Uuid = arg(p, "run")?;
            let retry: bool = arg(p, "retry")?;
            let expected = text(p, "state");
            let run = db
                .task_runs()
                .await??
                .into_iter()
                .find(|r| r.id == id.to_string())
                .context("任务已变化，请刷新核对")?;
            controls::validate_resolution(run.remote, &run.state, expected, retry)?;
            let (label, detail) = match (retry, expected) {
                (true, _) => (
                    "重试写回",
                    "仅将本次失败的写回重新排队。下一次同步时将重新核验权限后提交至服务商。",
                ),
                (false, "uncertain") => (
                    "已核对，结束写回",
                    "请先确认服务商的最终结果。若原操作涉及移动，将停止此邮件排队中的后续写回，防止重复移动。",
                ),
                _ => (
                    "停止重试",
                    "此操作不会撤销本机已完成的处理，将停止该任务的服务商写回。",
                ),
            };
            drop(d);
            alerts::confirm(
                app,
                label,
                format!("{} · {}\n{detail}", run.label, run.id),
                label,
                true,
            )
            .await?;
            // 确认期间同步可能更新任务状态，取得同步锁后复核，不允许重放未知提交。
            let _sync = Guard::claim(&s.syncing)?;
            let current = db
                .task_runs()
                .await??
                .into_iter()
                .find(|r| r.id == run.id)
                .context("任务已变化，请刷新核对")?;
            controls::validate_resolution(current.remote, &current.state, expected, retry)?;
            ensure!(
                current.updated == run.updated && current.events.len() == run.events.len(),
                "任务已变化，请刷新核对"
            );
            db.resolve_submission(run.id, retry).await??;
            if retry {
                s.queue_writer(run.account);
            }
        }
        // 仅清除已结束记录。同 v1 使用事务保留未完成任务、邮件、会话与预算账本。
        "clearFinishedLogs" => {
            alerts::confirm(
                app,
                "清理已结束记录",
                "将永久清除本机已结束的执行记录、审批记录和模型调用日志。保留未完成任务、邮件、会话和用量统计。此操作无法撤销。".into(),
                "确认清理",
                true,
            )
            .await?;
            db.clear_history().await??;
        }
        "clearHistory" => {
            let sessions = db.sessions().await??;
            ensure!(
                !sessions.iter().any(|v| s.conversations.contains(v.id)),
                "请等待问题处理完成"
            );
            alerts::confirm(app,"清空全部对话",format!("将删除本机所有邮箱的 {} 个会话及其记录，包括停用的邮箱。保留邮件、调用日志和用量统计。",sessions.len()),"全部清空",true).await?;
            db.delete_sessions(None).await??;
        }
        "bindMail" => {
            let keys: Vec<store::chats::MailRef> = arg(p, "keys")?;
            ensure!(
                keys.len() <= ai::MAX_CHAT_MAILS
                    && keys.iter().collect::<std::collections::HashSet<_>>().len() == keys.len(),
                "请选择最多 20 封不同的邮件"
            );
            for (owner, id) in &keys {
                let m = fetch(&d, &json!({"id":id,"owner":owner})).await?;
                ensure!(
                    !m.restricted() && m.folder != Folder::Spam,
                    "受限邮件无法关联到助手"
                );
            }
            if !p["session"].is_null() {
                let id = arg(p, "session")?;
                let previous: Vec<store::chats::MailRef> = arg(p, "previous")?;
                let mut chat = db
                    .session(id)
                    .await??
                    .filter(|v| {
                        v.id == id
                            && v.mails == previous
                            && !s.conversations.contains(id)
                            && v.mails
                                .iter()
                                .all(|(owner, _)| d.profiles.can_process(owner))
                    })
                    .context("会话已变化，请重新打开")?;
                chat.turns = Some(db.turns(id).await??);
                // 与旧版共用上下文边界。保留历史，变更前的轮次不能用于新提问。
                chat.set_mails(keys)?;
                db.save_session(&chat, false).await??;
            }
        }
        "deleteSession" | "pinSession" | "renameSession" => {
            let id = arg(p, "id")?;
            let mut session = db
                .session(id)
                .await??
                .filter(|v| {
                    v.id == id
                        && !s.conversations.contains(v.id)
                        && v.mails
                            .iter()
                            .all(|(owner, _)| d.profiles.can_process(owner))
                })
                .context("会话正在处理或已删除")?;
            match action {
                "pinSession" => {
                    session.pinned = arg(p, "value")?;
                    db.save_session(&session, false).await??;
                }
                "renameSession" => {
                    let title = text(p, "value").trim();
                    ensure!(
                        !title.is_empty()
                            && title.chars().count() <= 80
                            && !title.chars().any(char::is_control),
                        "请输入 1 到 80 个字符的标题"
                    );
                    session.title = title.into();
                    db.save_session(&session, false).await??;
                }
                _ => {
                    alerts::confirm(
                        app,
                        "删除对话",
                        format!(
                            "删除「{}」及其本机记录？原始邮件和用量统计会保留。",
                            session.title()
                        ),
                        "删除",
                        true,
                    )
                    .await?;
                    db.delete_sessions(Some(id)).await??;
                }
            }
        }
        "template" => {
            let prefs = ModulePreferences::new(&db, "owl.oauth")?;
            let mut list = prefs
                .load::<oauth::Applications>()
                .await?
                .unwrap_or_default();
            let template = oauth::MicrosoftApp::parse(
                text(p, "client"),
                tenant(
                    p,
                    MailProvider::by_id(text(p, "provider")).context("未知邮箱")?,
                )?,
            )?;
            if p["remove"] == true {
                list.forget(template)
            } else {
                list.remember(template)?
            }
            prefs.save(list).await?;
        }
        _ => {
            let before = db.ai_settings().await??;
            let mut next = before.clone();
            match action {
                "budget" | "decisions" | "inheritPrivacy" | "privacy" | "limit" | "demand"
                | "preset" | "retention" => {
                    controls::change(&d.profiles, &mut next, p)?;
                    alerts::require(
                        app,
                        match action {
                            "budget" => "更改用量限制？",
                            "retention" => "更改记录保留期限？",
                            "inheritPrivacy" | "privacy" => "更改数据保护设置？",
                            _ => "更改权限设置？",
                        },
                        "保存后，新设置会应用于后续操作。".into(),
                        "保存设置",
                    )
                    .await?;
                }
                "translation" => {
                    next.translation =
                        arg::<ai::TranslationPreferences>(p, "value")?.validated()?;
                }
                "permission" => {
                    let c: ai::Capability = arg(p, "id")?;
                    ensure!(c.fixed().is_none(), "该权限不可更改");
                    next.access.set(c, arg(p, "value")?);
                }
                "saveRules" => {
                    apply_rules(&d.profiles, &mut next, p)?;
                }
                "customers" => {
                    next.customers = text(p, "value").trim().to_owned();
                    owl_app::skills::flows::validate_customers(&next.customers)?;
                    ensure!(
                        !next.automation.enabled.contains(&ai::RuleId::Client)
                            || owl_app::skills::flows::addresses(&next.customers)
                                .next()
                                .is_some(),
                        "请先关闭重要客户规则或保留至少一个地址"
                    );
                }
                "rule" | "scope" => {
                    use ai::RuleId::*;
                    let id: ai::RuleId = arg(p, "id")?;
                    let enabled = next.automation.enabled.contains(&id);
                    if action == "rule" && !enabled {
                        ensure!(
                            id != ImageSafety || owl_app::skills::vision::AVAILABLE,
                            "当前平台不支持本机图片识别"
                        );
                        ensure!(
                            id != Client
                                || owl_app::skills::flows::addresses(&next.customers)
                                    .next()
                                    .is_some(),
                            "请先保存重要客户名单"
                        );
                    }
                    ensure!(
                        action == "rule" || !matches!(id, Retry | Confirm),
                        "执行策略不支持邮箱范围"
                    );
                    if action == "rule" {
                        next.automation.toggle(id)
                    } else if p["value"].is_null() {
                        next.automation.scopes.remove(&id);
                    } else {
                        let keys: std::collections::BTreeSet<String> = arg(p, "value")?;
                        ensure!(
                            !keys.is_empty()
                                && keys.iter().all(|k| d.profiles.can_process(k)
                                    || next
                                        .automation
                                        .scopes
                                        .get(&id)
                                        .is_some_and(|old| old.contains(k))),
                            "请选择启用的邮箱"
                        );
                        next.automation.scopes.insert(id, keys);
                    }
                }
                "schedule" => {
                    let v: ai::ReportTime = arg(p, "value")?;
                    ensure!(v.minutes < 1440 && v.days.iter().any(|b| *b), "无效计划");
                    if p["week"] == true {
                        next.automation.weekly = v
                    } else {
                        next.automation.daily = v
                    }
                }
                "deactivate" => {
                    ensure!(
                        next.active.as_deref() == Some(text(p, "id")),
                        "当前模型已变化"
                    );
                    next.active = None;
                }
                "model" | "modelStandby" | "modelTest" | "modelCatalog" | "activate"
                | "removeModel" => {
                    let (rt, assistant) = (d.runtime.clone(), d.assistant.clone());
                    drop(d);
                    let mut replace = None;
                    if matches!(
                        action,
                        "model" | "modelStandby" | "modelTest" | "modelCatalog"
                    ) {
                        let i: usize = arg(p, "preset")?;
                        ensure!(i < ai::PRESETS.len(), "未知模型");
                        let mut c = ai::Config::preset(i);
                        c.name = text(p, "name").trim().into();
                        if c.name.is_empty() {
                            c.name = before.suggest_name(&c.provider);
                        }
                        c.model = text(p, "model").trim().into();
                        c.endpoint = text(p, "endpoint").trim().trim_end_matches('/').into();
                        let key = text(p, "key").trim().to_string();
                        ensure!(
                            key.is_empty() || !c.name.contains(&key),
                            "请勿在名称中填写密钥"
                        );
                        let edit = text(p, "id");
                        let mut fresh = true;
                        if !edit.is_empty() {
                            let old = before
                                .keys
                                .iter()
                                .find(|k| k.id == edit)
                                .context("原连接不存在")?;
                            c.id = old.id.clone();
                            if c.endpoint == old.endpoint.trim_end_matches('/')
                                && c.provider == old.provider
                                && key.is_empty()
                            {
                                c.secret = old.secret.clone();
                                c.usage_id = old.usage_id.clone();
                                fresh = false;
                            }
                        }
                        let supplied = (!key.is_empty()).then(|| key.clone());
                        let has_key = supplied.is_some() || c.secret.is_some();
                        if action == "modelCatalog" {
                            c.validate_endpoint(has_key)?;
                            owl_app::retry_ai();
                            return Ok(json!(assistant.models(c, supplied).await?));
                        }
                        c.validate(has_key)?;
                        if fresh {
                            // 由宿主分配计量编号，界面不能指定已有连接的计量编号。
                            let scope = text(p, "editor");
                            ensure!(scope.len() <= 64, "编辑标识无效");
                            let mut pending = s.pending_meter.lock().unwrap();
                            if scope.is_empty() || pending.as_ref().is_none_or(|(k, _)| k != scope)
                            {
                                *pending = Some((scope.into(), uuid::Uuid::new_v4().to_string()));
                            }
                            c.usage_id = pending.as_ref().map(|(_, v)| v.clone());
                        }
                        let id = c.id.clone();
                        let active = before.selected(&c);
                        let mut test = c.test_request()?;
                        next.upsert(c)?;
                        if action != "modelStandby" || active {
                            owl_app::retry_ai();
                            if let Some(task) = &check {
                                task.bind(test.cancellation())?;
                            }
                            let result = assistant.call(test, supplied).await.result;
                            if let Some(task) = check {
                                task.finish()?;
                            }
                            if action == "modelTest" {
                                result?;
                                return Ok(Value::Null);
                            }
                            next.activate_verified(&id, result)?;
                        }
                        if !key.is_empty() {
                            replace = Some((id, key));
                        }
                    } else {
                        let i = next
                            .keys
                            .iter()
                            .position(|k| k.id == text(p, "id"))
                            .context("模型不可用")?;
                        if action == "removeModel" {
                            alerts::destructive(
                                app,
                                "移除模型和密钥？",
                                format!(
                                    "将删除「{}」及其保存在本机的 API Key。",
                                    next.keys[i].name
                                ),
                                "移除密钥",
                            )
                            .await?;
                            next.remove(i);
                        } else {
                            let mut request = next.keys[i].test_request()?;
                            if let Some(task) = &check {
                                task.bind(request.cancellation())?;
                            }
                            let result = assistant.call(request, None).await.result;
                            if let Some(task) = check {
                                task.finish()?;
                            }
                            next.activate_verified(text(p, "id"), result)?;
                        }
                    }
                    owl_app::assistant::save_keys(&db, &rt, &before, &mut next, replace)
                        .await
                        .0?;
                    s.pending_meter.lock().unwrap().take();
                    s.changed();
                    return Ok(Value::Null);
                }
                _ => anyhow::bail!("未知设置"),
            }
            if matches!(action, "saveRules" | "rule" | "scope")
                && let Some((body, danger)) = rule_confirmation(&before, &next)
            {
                let title = if action != "saveRules" || p["security"] == true {
                    "保存安全防护"
                } else {
                    "保存自动化和全局权限"
                };
                alerts::confirm(app, title, body, "确认保存", danger).await?;
                let live = db.ai_settings().await??;
                ensure!(
                    live.access == before.access
                        && live.automation == before.automation
                        && live.customers == before.customers
                        && live.active == before.active,
                    "规则或权限已变化，请重新加载"
                );
            }
            let rule_access = action == "saveRules" && next.access != before.access;
            db.save_preference("ai_config", next).await??;
            if rule_access
                || matches!(
                    action,
                    "permission"
                        | "decisions"
                        | "limit"
                        | "inheritPrivacy"
                        | "privacy"
                        | "demand"
                        | "preset"
                        | "budget"
                        | "retention"
                )
            {
                let mut history = db.permission_history().await??;
                history.insert(
                    0,
                    ai::AuditEntry {
                        time: chrono::Local::now().timestamp(),
                        action: "更新设置".into(),
                        result: match action {
                            "saveRules" if p["security"] == true => "安全防护与全局权限",
                            "saveRules" => "邮件自动化与全局权限",
                            "budget" => "用量限额",
                            "privacy" | "inheritPrivacy" => "数据保护",
                            "retention" => "日志保留",
                            "demand" => "按需读取",
                            _ => "操作权限",
                        }
                        .into(),
                    },
                );
                history.truncate(200);
                db.save_preference("permission_history", history).await??;
            }
        }
    }
    s.changed();
    Ok(Value::Null)
}
/// 取消登录和只读查询不能排在等待浏览器的任务后面。
pub(super) async fn handle(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    match op {
        "stopModel" => {
            s.checks.cancel(arg(p, "ticket")?);
            return Ok(Value::Null);
        }
        "stopGuide" => {
            s.conversations.stop_guide(arg(p, "ticket")?);
            return Ok(Value::Null);
        }
        "stopTranslation" => {
            s.conversations.stop(arg(p, "ticket")?)?;
            return Ok(Value::Null);
        }
        "config" => return config(s, p).await,
        "guide" => {
            return Ok(json!(
                ai::guide::lookup_for_provider(
                    text(p, "topic"),
                    text(p, "query"),
                    p["provider"].as_str()
                )
                .iter()
                .map(|a| json!({"title":a.title,"body":a.answer}))
                .collect::<Vec<_>>()
            ));
        }
        "cancelLogin" => {
            cancel_login(s);
            return Ok(Value::Null);
        }
        "reopenLogin" => {
            let url = s
                .login
                .lock()
                .unwrap()
                .as_ref()
                .context("登录已结束")?
                .destination()?
                .to_owned();
            open::that(url).map_err(|_| anyhow::anyhow!("无法打开登录页面，请检查默认浏览器"))?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    // 各会话可同时执行。写权限、清理记录及自动化仍独占策略锁。
    if op == "ask" {
        let _policy = s.policy.read().await;
        let out = ask(app, s, p).await;
        s.changed();
        return out;
    }
    // 在等待策略锁之前注册，避免用户点取消后才打开浏览器。
    let attempt = if matches!(op, "account" | "verify" | "authorize") {
        let stop = Arc::new(AtomicBool::new(false));
        let mut slot = s.login.lock().unwrap();
        ensure!(slot.is_none(), "请等待当前邮箱操作完成");
        *slot = Some(Login {
            stop: stop.clone(),
            url: None,
        });
        Some(stop)
    } else {
        None
    };
    // 在等待策略锁前登记，取消命令不依赖锁，也不会取消其他模型调用。
    let check =
        if op == "settings" && matches!(text(p, "action"), "model" | "modelTest" | "activate") {
            Some(s.checks.begin(if p.get("ticket").is_some() {
                arg(p, "ticket")?
            } else {
                uuid::Uuid::new_v4()
            })?)
        } else {
            None
        };
    let _policy = s.policy.write().await;
    if matches!(op, "account" | "authorize")
        || (op == "settings"
            && !matches!(
                text(p, "action"),
                "dock"
                    | "mailSort"
                    | "translationFirst"
                    | "delivery"
                    | "accountDelivery"
                    | "appearance"
                    | "pinSession"
                    | "renameSession"
                    | "modelCatalog"
                    | "modelTest"
            ))
    {
        s.grants.revoke();
    }
    match op {
        "account" | "verify" | "authorize" => {
            let stop = attempt.context("登录状态不可用")?;
            let result = if stop.load(Ordering::Acquire) {
                Err(anyhow::anyhow!("已取消登录"))
            } else {
                account(app, s, op, p, stop).await
            };
            s.login.lock().unwrap().take();
            clear_challenge(s);
            result
        }
        "settings" | "template" => settings(app, s, p, check).await,
        _ => anyhow::bail!("未知操作"),
    }
}

/// 与收发、写信和工作流互斥，目录只来自本机选择器或数据库已知位置。
async fn storage(app: &AppHandle, s: &Session, action: &str, p: &Value) -> Result<Value> {
    use store::storage::Cleanup;
    let _busy = Guard::claim(&s.busy)?;
    let _sync = Guard::claim(&s.syncing)?;
    ensure!(
        !s.editing.load(Ordering::SeqCst),
        "请先保存草稿并关闭编辑器"
    );
    // handle 已持有策略锁，不能再次获取同一把非重入锁。
    let mut d = s.data.lock().await;
    let db = d.db.clone();
    let profiles = d.profiles.clone();
    let u = db.usage().await??;
    if action == "maintainNow" {
        ensure!(u.policy.enabled, "请先保存并启用定期维护");
        alerts::confirm(app,"立即维护","将按已保存的期限和容量清理缓存及历史记录。保留原始邮件、关联附件和草稿。清理无法撤销。".into(),"立即维护",true).await?;
        db.maintain_storage(true).await??;
        s.changed();
        return Ok(Value::Null);
    }
    if action == "mailboxPictures" {
        let item = u
            .mailboxes
            .iter()
            .find(|item| item.key == text(p, "key") && item.images > 0)
            .context("该邮箱没有可清除的图片")?;
        alerts::destructive(
            app,
            "清除邮箱图片缓存？",
            format!(
                "仅清除 {} 的远程图片副本？保留邮件、附件与授权。",
                item.address().0
            ),
            "清除图片",
        )
        .await?;
        db.clear_pictures(item.key.clone()).await??;
        s.changed();
        return Ok(Value::Null);
    }
    if action == "disposable" {
        // 仅清理远程图片和已登记且可回收的升级文件。严禁复用清除邮件缓存的命令。
        let images = u.images > 0;
        let updates = !cfg!(debug_assertions) && p["updates"] == true;
        ensure!(images || updates, "暂无可清理缓存");
        let message = format!(
            "清理远程图片副本（{} 张）{}？保留邮件、草稿、附件、会话和授权。图片可能需要重新下载。",
            u.images,
            if updates {
                "及可回收的升级文件"
            } else {
                ""
            }
        );
        alerts::destructive(app, "清理本机缓存？", message, "清理缓存").await?;
        if updates {
            tauri::async_runtime::spawn_blocking(owl_app::updates::clean_cache).await??;
        }
        if images {
            db.clear_category(store::storage::Category::Pictures)
                .await??;
        }
        s.changed();
        return Ok(Value::Null);
    }
    if action == "clearCategory" {
        use store::storage::Category;
        let (cat, label) = match text(p, "category") {
            "orphans" => (Some(Category::Orphans), "未引用附件"),
            "pictures" => (Some(Category::Pictures), "远程图片缓存"),
            "updates" if !cfg!(debug_assertions) => (None, "已可回收的升级缓存"),
            "analyses" => (Some(Category::Analyses(u.result_seq)), "邮件译文和摘要"),
            "reports" => (Some(Category::Reports(u.result_seq)), "智能报告"),
            "chats" => (Some(Category::Chats), "全部 AI 会话"),
            "calls" => (Some(Category::Calls), "模型调用日志"),
            "tasks" => (Some(Category::Tasks), "已结束的自动化任务记录"),
            "content" => (Some(Category::Content(u.event_id)), "内容操作记录"),
            "runtime" => (Some(Category::Runtime(u.runtime_id)), "运行日志"),
            _ => anyhow::bail!("未知清理类型"),
        };
        alerts::destructive(
            app,
            "永久清除所选记录？",
            format!("确认永久清除本机所有邮箱的{label}？此操作无法撤销，保留原信和草稿。"),
            "永久清除",
        )
        .await?;
        if let Some(category) = cat {
            db.clear_category(category).await??;
        } else {
            tauri::async_runtime::spawn_blocking(owl_app::updates::clean_cache).await??;
        }
        s.changed();
        return Ok(Value::Null);
    }
    let result = match action {
        "relocate" | "defaultLocation" | "migrateLog" => {
            let target = match action {
                "defaultLocation" => u.root,
                "migrateLog" => u.home.clone(),
                _ => {
                    let selector = app.dialog().file();
                    tauri::async_runtime::spawn_blocking(move || selector.blocking_pick_folder())
                        .await?
                        .context("已取消")?
                        .into_path()?
                }
            };
            let message = format!(
                "将邮件和日志迁移到所选目录。校验成功后将移除原数据库。请保持磁盘连接。\n邮件：{}\n日志：{}\n目标：{}",
                u.home.display(),
                u.log_home.display(),
                target.display()
            );
            alerts::require(app, "更改存储位置？", message, "迁移数据").await?;
            db.relocate(target, profiles).await??
        }
        _ => {
            let (mode, message) = match action {
                "compact" => (
                    Cleanup::Compact,
                    "仅回收未引用的本地资源及数据库空闲空间？".to_string(),
                ),
                "cache" if p["key"].is_string() => {
                    let b = u
                        .mailboxes
                        .iter()
                        .find(|b| b.key == text(p, "key") && b.cached > 0)
                        .context("无可清理的缓存")?;
                    (
                        Cleanup::Mailbox(b.key.clone()),
                        format!(
                            "清理 {} 的 {} 封服务器缓存和本地标记？保留本机草稿和发件副本。",
                            b.address().0,
                            b.cached
                        ),
                    )
                }
                "cache" if p["all"] == true => (
                    Cleanup::Cache,
                    format!(
                        "清理全部邮箱的 {} 封服务器缓存和本地标记？保留本机草稿和发件副本。",
                        u.cached
                    ),
                ),
                "eraseLocal" if text(p, "confirm") == "DELETE OWL" => (
                    Cleanup::All,
                    format!(
                        "永久删除本机全部 {} 封邮件、附件、草稿、已发送副本及关联审批与运行记录？无法撤销，请先备份。",
                        u.messages
                    ),
                ),
                _ => anyhow::bail!("请核对清理范围"),
            };
            alerts::require(
                app,
                match action {
                    "compact" => "整理数据库空间？",
                    "eraseLocal" => "永久清空本机邮件？",
                    _ => "清理邮箱缓存？",
                },
                message,
                match action {
                    "compact" => "整理空间",
                    "eraseLocal" => "永久清空",
                    _ => "清理缓存",
                },
            )
            .await?;
            db.clean(mode, profiles).await??
        }
    };
    if s.foreground.load(Ordering::Acquire) {
        d.mails = result.mails;
    }
    s.status(result.message);
    Ok(Value::Null)
}

/// 两页共享可选权限快照，保存时按页面校验变更项。不返回密钥、地址或邮箱策略。
type RuleLevels = std::collections::BTreeMap<ai::Capability, ai::Decision>;

/// 会议提醒有 ICS 和正文两条分支。
fn rule_caps(id: ai::RuleId) -> Vec<ai::Capability> {
    let mut caps = id.required().to_vec();
    if id == ai::RuleId::Meeting {
        caps.extend([ai::Capability::Attachments, ai::Capability::Analyze]);
    }
    caps.retain(|c| c.fixed().is_none());
    caps
}

fn rule_levels(settings: &ai::Settings) -> RuleLevels {
    ai::RuleId::ALL
        .into_iter()
        .flat_map(rule_caps)
        .map(|c| (c, settings.access.decision(c)))
        .collect()
}

/// 仅预演，绝不读取邮件或请求模型。定时报告与收件规则各自应用来源限制。
fn rule_feedback(profiles: &Profiles, settings: &ai::Settings) -> Value {
    use ai::{Capability, Decision, RuleId::*, Source};
    let mut result = std::collections::BTreeMap::new();
    for id in ai::RuleId::ALL {
        if matches!(id, Retry | Confirm) {
            continue;
        }
        let source = if matches!(id, Daily | Weekly) {
            Source::Scheduled
        } else {
            Source::Incoming
        };
        let asks = |a: &ai::Access| {
            a.check(id.required()) == Decision::Ask
                || (id == Meeting
                    && [Capability::Attachments, Capability::Analyze]
                        .iter()
                        .any(|&c| a.decision(c) == Decision::Ask))
        };
        let mut denied = 0;
        let mut ask = 0;
        for (_, a) in profiles.enabled() {
            let owner = a.key();
            if !settings.automation.includes(id, &owner) {
                continue;
            }
            let access = settings.access.scoped([owner.as_str()], source);
            if !id.missing(&access).is_empty()
                || (id.uses_model()
                    && settings
                        .current()
                        .is_some_and(|key| !access.controls.privacy.permits(key)))
            {
                denied += 1;
            } else if asks(&access) {
                ask += 1;
            }
        }
        let access = &settings.access;
        let meeting = if id == Meeting {
            match (
                access.can_request(Capability::Attachments),
                settings.current().is_some() && access.can_request(Capability::Analyze),
            ) {
                (true, false) => "local",
                (false, true) => "body",
                (false, false) => "paused",
                _ => "",
            }
        } else {
            ""
        };
        let caps = rule_caps(id)
            .into_iter()
            .map(|c| (c, c.label()))
            .collect::<Vec<_>>();
        result.insert(id,json!({"missing":id.missing(access),"caps":caps,"model":id.uses_model() && settings.current().is_none(),"meeting":meeting,"confirm":asks(access),"denied":denied,"ask":ask}));
    }
    json!(result)
}

/// 仅这三项负责风险拦截。垃圾分类与其同页，但不会产生安全拦截记录。
const PROTECTION: [ai::RuleId; 3] = [
    ai::RuleId::Security,
    ai::RuleId::ImageSafety,
    ai::RuleId::Threat,
];

/// 控制设置页写入边界，保留原有规则标识、邮箱范围和执行顺序。
fn is_security_rule(id: ai::RuleId) -> bool {
    PROTECTION.contains(&id) || id == ai::RuleId::Spam
}

/// 缺省范围跟随所有启用邮箱。交换两个不同范围可能同时增加和减少邮箱。
fn scope_grows(before: &ai::Settings, next: &ai::Settings, id: ai::RuleId) -> bool {
    before.automation.scopes.get(&id).is_some_and(|old| {
        next.automation
            .scopes
            .get(&id)
            .is_none_or(|keys| !keys.is_subset(old))
    })
}

/// 以宿主读取的旧值判定减弱防护的变更。合并展示全局授权，避免只确认其中一部分。
fn rule_confirmation(before: &ai::Settings, next: &ai::Settings) -> Option<(String, bool)> {
    let mut lines = Vec::new();
    for id in PROTECTION {
        if !before.automation.enabled.contains(&id) {
            continue;
        }
        if !next.automation.enabled.contains(&id) {
            lines.push(format!("关闭「{}」", id.label()));
        } else if scope_grows(next, before, id) {
            lines.push(format!(
                "「{}」改为指定范围，未选中的邮箱将跳过检测",
                id.label()
            ));
        }
    }
    let danger = !lines.is_empty();
    if danger {
        lines.push("其他防护与邮件隔离仍会生效。".into());
    }
    // 范围替换可能同时移除和新增邮箱。增加模型处理对象时必须说明其数据影响。
    let threat = ai::RuleId::Threat;
    if before.automation.enabled.contains(&threat)
        && next.automation.enabled.contains(&threat)
        && scope_grows(before, next, threat)
    {
        lines.push("「AI 增强防护」新增了检测邮箱，可能向当前模型提供这些邮箱的邮件数据。".into());
    }
    let spam = ai::RuleId::Spam;
    let was_enabled = before.automation.enabled.contains(&spam);
    let enabled = next.automation.enabled.contains(&spam);
    if was_enabled && !enabled {
        lines.push("关闭「垃圾邮件过滤」。已分类邮件保持原状。".into());
    } else if enabled {
        if was_enabled && scope_grows(next, before, spam) {
            lines.push("移出「垃圾邮件过滤」范围的邮箱将跳过垃圾分类。".into());
        }
        if !was_enabled || scope_grows(before, next, spam) {
            lines.push("「垃圾邮件过滤」会按授权向当前模型提供邮件数据，命中后移入本机垃圾箱。移动服务器原信还需开启联动并单独授权。".into());
        }
    }
    if next.access != before.access {
        for (cap, mode) in rule_levels(next) {
            let old = before.access.decision(cap);
            if old != mode {
                lines.push(format!(
                    "{} · {} → {}",
                    cap.label(),
                    old.label(),
                    mode.label()
                ));
            }
        }
        lines.push("全局权限同时影响助手及其他规则。邮箱和来源限制继续有效。允许模型访问可能向当前服务商提供邮件数据。".into());
    }
    (!lines.is_empty()).then(|| (lines.join("\n"), danger))
}

/// 一次提交整页规则。旧快照、无效日期或越权修改防护规则均不得写入。
fn apply_rules(profiles: &Profiles, next: &mut ai::Settings, p: &Value) -> Result<()> {
    use ai::RuleId::*;
    let before: ai::Automation = arg(p, "before")?;
    let value: ai::Automation = arg(p, "value")?;
    ensure!(
        before == next.automation && p["before"]["customers"] == next.customers,
        "规则已发生变化，请重新加载"
    );
    let customers = p["value"]["customers"]
        .as_str()
        .context("缺少客户名单")?
        .trim();
    let security = p["security"] == true;
    if security {
        // Automation 为旧版持久化兼容提供默认值。来自设置页的缺字段请求不能当成主动清空。
        ensure!(
            ["before", "value"].iter().all(|&field| {
                ["enabled", "scopes", "daily", "weekly"]
                    .iter()
                    .all(|&k| p[field].get(k).is_some())
            }),
            "防护配置不完整，请重新加载"
        );
        ensure!(
            customers == next.customers
                && value.daily == before.daily
                && value.weekly == before.weekly,
            "安全防护不能修改客户名单与定时计划"
        );
        ensure!(
            !value.enabled.contains(&ImageSafety)
                || before.enabled.contains(&ImageSafety)
                || owl_app::skills::vision::AVAILABLE,
            "当前平台不支持本机图片识别"
        );
    }
    owl_app::skills::flows::validate_customers(customers)?;
    ensure!(
        !value.enabled.contains(&Client)
            || owl_app::skills::flows::addresses(customers)
                .next()
                .is_some(),
        "请先关闭重要客户规则或保留至少一个地址"
    );
    for time in [value.daily, value.weekly] {
        ensure!(
            time.minutes < 1440 && time.days.iter().any(|b| *b),
            "无效计划"
        );
    }
    for id in ai::RuleId::ALL {
        let scoped = before.scopes.get(&id) != value.scopes.get(&id);
        if is_security_rule(id) != security {
            ensure!(
                !scoped && before.enabled.contains(&id) == value.enabled.contains(&id),
                "请在对应的规则页面修改"
            );
        }
        if scoped {
            ensure!(!matches!(id, Retry | Confirm), "执行策略不支持邮箱范围");
            if let Some(keys) = value.scopes.get(&id) {
                ensure!(
                    !keys.is_empty()
                        && keys.iter().all(|key| profiles.can_process(key)
                            || before.scopes.get(&id).is_some_and(|old| old.contains(key))),
                    "请选择启用的邮箱"
                );
            }
        }
    }
    // 只接受完整白名单和与数据库一致的旧值，避免覆盖另一个设置页的新授权。
    if security || p["before"].get("levels").is_some() || p["value"].get("levels").is_some() {
        let old: RuleLevels = arg(&p["before"], "levels")?;
        let levels: RuleLevels = arg(&p["value"], "levels")?;
        ensure!(
            old == rule_levels(next) && levels.keys().eq(old.keys()),
            "权限已变化，请重新加载"
        );
        // 先验证整份变更，再统一写入。移动邮件仅用于垃圾分类，不授予服务商联动。
        let editable = ai::RuleId::ALL
            .into_iter()
            .filter(|id| is_security_rule(*id) == security)
            .flat_map(rule_caps)
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(
            levels
                .iter()
                .all(|(cap, mode)| old[cap] == *mode || editable.contains(cap)),
            "不能修改当前页面未使用的权限"
        );
        for (cap, mode) in levels {
            if old[&cap] != mode {
                next.access.set(cap, mode);
            }
        }
    }
    next.automation = value;
    next.customers = customers.to_owned();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 较旧的本地结果仍可直接查看，其他邮箱及内容变化的同编号原信不能占据补齐名额。
    #[test]
    fn reader_history_keeps_each_language_and_summary() {
        use store::results::{Artifact, Kind};
        let mail = Mail {
            owner: "work".into(),
            id: "1".into(),
            body: "Hello".into(),
            ..Default::default()
        };
        let key = ai::Config::preset(0);
        let version = |language: Option<ai::Language>| {
            let mut r = Artifact::new(
                Kind::Summary,
                &mail,
                "摘要".into(),
                ai::Source::Assistant,
                &key,
            );
            if let Some(target) = language {
                r.kind = Kind::Translation;
                r.set_translation(
                    ai::TranslationPlan::new(&mail.body, target, false),
                    "[[1]] 译文",
                );
            }
            r
        };
        let mut items = (0..21)
            .map(|_| version(Some(ai::Language::Chinese)))
            .collect::<Vec<_>>();
        let mut foreign = version(None);
        foreign.owner = "life".into();
        items.push(foreign);
        let mut changed = mail.clone();
        changed.body = "Updated".into();
        assert_ne!(reader_source(&changed), reader_source(&mail));
        items.push(Artifact::new(
            Kind::Summary,
            &changed,
            "旧摘要".into(),
            ai::Source::Assistant,
            &key,
        ));
        items.push(version(None));
        items.push(version(Some(ai::Language::Japanese)));
        items.push(version(None));
        items.push(version(Some(ai::Language::Japanese)));
        let index = items
            .iter()
            .map(|v| serde_json::from_value(serde_json::to_value(v).unwrap()).unwrap())
            .collect::<Vec<_>>();
        let versions = reader_versions(&index, &mail, &store::results::fingerprint(&mail));
        assert!(
            versions
                .iter()
                .all(|v| v.get("body").is_none() && v["lazy"] == true)
        );
        assert_eq!(versions.len(), 22);
        assert_eq!(versions[19]["id"], json!(items[19].id));
        assert_eq!(versions[20]["id"], json!(items[23].id));
        assert_eq!(versions[21]["id"], json!(items[24].id));
    }

    /// 即使 IMAP 缓存键未变，SMTP 或服务商更改也不得复用原来的 OAuth 身份。
    #[test]
    fn saved_application_is_bound_to_original_endpoints() -> Result<()> {
        let preset = MailProvider::by_id("outlook").unwrap();
        let mut a = Account {
            email: "work@outlook.com".into(),
            imap: preset.imap.into(),
            smtp: preset.smtp.into(),
        };
        let mut profiles = Profiles::from_legacy(a.clone());
        profiles.vault.insert(a.key(), "oauth:fixture".into());
        assert_eq!(renewal_id(&profiles, Some(0), &a, preset)?, "oauth:fixture");
        assert!(renewal_id(&profiles, None, &a, preset).is_err());
        assert!(
            renewal_id(
                &profiles,
                Some(0),
                &a,
                MailProvider::by_id("gmail").unwrap()
            )
            .is_err()
        );
        a.smtp = "smtp.example.invalid:465".into();
        assert!(renewal_id(&profiles, Some(0), &a, preset).is_err());
        Ok(())
    }
    /// 已取消或未准备好的登录没有可再次打开的地址。
    #[test]
    fn login_reopen_only_while_waiting() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut attempt = Login {
            stop: stop.clone(),
            url: None,
        };
        assert!(attempt.destination().is_err());
        attempt.url = Some("https://example.invalid/".into());
        assert_eq!(attempt.destination().unwrap(), "https://example.invalid/");
        stop.store(true, Ordering::Release);
        assert!(attempt.destination().is_err());
    }
    /// 回调续期必须保持原账号键，不能变更主机或指向另一条记录。
    #[test]
    fn renewal_requires_matching_address_and_servers() -> Result<()> {
        let old = Account {
            email: "Work@example.invalid".into(),
            imap: "mail.example.invalid:993".into(),
            smtp: "mail.example.invalid:465".into(),
        };
        let profiles = Profiles::from_legacy(old.clone());
        let mut a = old.clone();
        a.email.make_ascii_lowercase();
        assert_eq!(
            renewal_target(&profiles, None, &a)?.unwrap().key(),
            old.key()
        );
        assert!(renewal_target(&profiles, Some(0), &a)?.is_none());
        assert!(renewal_target(&profiles, Some(1), &a).is_err());
        a.smtp.push('0');
        assert!(renewal_target(&profiles, None, &a).is_err());
        a = old;
        a.imap.push('0');
        assert!(renewal_target(&profiles, None, &a).is_err());
        a.email = "other@example.invalid".into();
        assert!(renewal_target(&profiles, None, &a)?.is_none());
        Ok(())
    }
    /// 单独路由保存、恢复、取消和共用路由互不污染，错误输入不写回原件。
    #[test]
    fn mailbox_routes() -> Result<()> {
        use owl_app::network::{ProxyMode, Route};
        let a = Account {
            email: "qa@example.invalid".into(),
            ..Default::default()
        };
        let mut profiles = Profiles::from_legacy(a.clone());
        let key = a.key();
        profiles.network = account_network(
            &profiles.network,
            &a,
            &json!({"route":"Socks5","proxyEndpoint":"127.0.0.1:1080"}),
        )?;
        ensure!(matches!(profiles.network.route(&a)?,Route::Proxy(u) if u.scheme()=="socks5h"));
        ensure!(
            account_network(
                &profiles.network,
                &a,
                &json!({"route":"Http","proxyEndpoint":"unknown"})
            )
            .is_err()
        );
        let saved = shared_network(&profiles, &json!({"mode":"System","selected":[key]}))?;
        assert_eq!(saved.overrides[&key].0, ProxyMode::Socks5);
        ensure!(saved.selected.is_empty());
        let rechecked = shared_network(
            &profiles,
            &json!({"mode":"System","endpoint":"127.0.0.1:1234","selected":[key],"keep":[]}),
        )?;
        ensure!(
            rechecked.endpoint.is_empty()
                && rechecked.overrides.is_empty()
                && matches!(rechecked.route(&a)?, Route::System)
        );
        ensure!(
            shared_network(
                &profiles,
                &json!({"mode":"System","selected":[key],"keep":["other"]})
            )
            .is_err()
        );
        let shared = account_network(&saved, &a, &json!({"route":"Shared"}))?;
        ensure!(shared.overrides.is_empty() && matches!(shared.route(&a)?, Route::System));
        let direct = shared_network(&profiles, &json!({"mode":"System","selected":[]}))?;
        ensure!(direct.overrides.is_empty() && matches!(direct.route(&a)?, Route::Direct));
        ensure!(matches!(
            account_network(&saved, &a, &json!({"route":"Direct"}))?.route(&a)?,
            Route::Direct
        ));
        ensure!(shared_network(&profiles, &json!({"mode":"System","selected":["other"]})).is_err());
        Ok(())
    }
    /// 批量保存只能编辑当前范围。固定动作、陈旧表单和重复项不能部分写入。
    #[test]
    fn grouped_permissions() -> Result<()> {
        let profiles = Profiles::from_legacy(Account::default());
        let mut settings = ai::Settings::default();
        let mut edit = json!({"id":"read","before":null,"next":"deny"});
        let mut p = json!({"action":"decisions","source":"incoming","value":[edit,{"id":"send","before":null,"next":"allow"}]});
        ensure!(controls::change(&profiles, &mut settings, &p).is_err());
        p["value"] = json!([edit, edit]);
        ensure!(controls::change(&profiles, &mut settings, &p).is_err());
        p["value"] = json!([edit]);
        controls::change(&profiles, &mut settings, &p)?;
        ensure!(controls::change(&profiles, &mut settings, &p).is_err());
        let scope = ai::Source::Incoming;
        assert_eq!(
            settings.access.sources[&scope][&ai::Capability::Read],
            ai::Decision::Deny
        );
        edit["before"] = json!("deny");
        edit["next"] = Value::Null;
        p["value"] = json!([edit]);
        controls::change(&profiles, &mut settings, &p)?;
        ensure!(settings.access.sources[&scope].is_empty());
        let before = settings.access.decision(ai::Capability::Read);
        let global =
            json!({"action":"decisions","value":[{"id":"read","before":before,"next":"ask"}]});
        controls::change(&profiles, &mut settings, &global)?;
        assert_eq!(
            settings.access.decision(ai::Capability::Read),
            ai::Decision::Ask
        );
        Ok(())
    }
    /// 规则授权不写入固定权限，拒绝过期快照，按邮箱与来源分别统计。
    #[test]
    fn rule_access_is_scoped_and_atomic() -> Result<()> {
        use ai::{Capability::*, Decision::*};
        let profiles = Profiles::from_legacy(Account {
            email: "qa@example.invalid".into(),
            ..Default::default()
        });
        let mut settings = ai::Settings::default();
        settings.access.set(MailRead, Deny);
        let mut old = json!(settings.automation);
        old["customers"] = json!("");
        old["levels"] = json!(rule_levels(&settings));
        let mut p = json!({"security":true,"before":old,"value":old});
        p["value"]["levels"]["send"] = json!("allow");
        assert!(apply_rules(&profiles, &mut settings, &p).is_err());
        p["value"] = old;
        let mut levels = rule_levels(&settings);
        levels.insert(MailRead, Ask);
        levels.insert(Analyze, Allow);
        levels.insert(Move, Allow);
        p["value"]["levels"] = json!(levels);
        apply_rules(&profiles, &mut settings, &p)?;
        assert_eq!(settings.access.decision(MailRead), Ask);
        assert!(apply_rules(&profiles, &mut settings, &p).is_err());
        assert_eq!(rule_feedback(&profiles, &settings)["spam"]["ask"], 1);
        settings
            .access
            .sources
            .entry(ai::Source::Incoming)
            .or_default()
            .insert(Move, Deny);
        assert_eq!(rule_feedback(&profiles, &settings)["spam"]["denied"], 1);
        Ok(())
    }
    /// 关闭和收窄已启用防护必须确认，启用规则不自动授予读取或分析能力。
    #[test]
    fn protection_rules_require_confirmation_and_respect_scope() -> Result<()> {
        use ai::{Capability::*, Decision::*, RuleId::*};
        let mut profiles = Profiles::from_legacy(Account {
            email: "one@example.invalid".into(),
            ..Default::default()
        });
        profiles.accounts.push(Account {
            email: "two@example.invalid".into(),
            ..Default::default()
        });
        let a = profiles.accounts[0].key();
        let b = profiles.accounts[1].key();
        let mut initial = ai::Settings::default();
        initial.access.set(MailRead, Deny);
        initial.automation.enabled.extend(PROTECTION);
        let mut old = json!(initial.automation);
        old["customers"] = json!("");
        old["levels"] = json!(rule_levels(&initial));
        let mut p = json!({"security":true,"before":old,"value":old});
        p["value"]["enabled"] = json!([Security, Threat]);
        p["value"]["scopes"]["security"] = json!([a]);
        p["value"]["levels"]["mail_read"] = json!("allow");
        p["value"]["levels"]["analyze"] = json!("ask");
        let mut saved = initial.clone();
        apply_rules(&profiles, &mut saved, &p)?;
        let (body, danger) = rule_confirmation(&initial, &saved).unwrap();
        assert!(
            danger
                && body.contains(Security.label())
                && body.contains(ImageSafety.label())
                && body.contains("全局权限")
        );
        assert!(saved.grants_for(&a).security && !saved.grants_for(&b).security);
        assert!(!saved.grants_for(&a).threat && saved.candidates(Some(&a)).threat);
        assert!(apply_rules(&profiles, &mut saved, &p).is_err());
        assert!(rule_confirmation(&saved, &saved).is_none());
        assert_eq!(initial.access.decision(MailRead), Deny);
        // 停用邮箱可留在原名单，不能新增到别的规则。
        profiles.toggle(0)?;
        let mut second = json!({"security":true,"before":p["value"],"value":p["value"]});
        second["value"]["scopes"]["security"] = json!([a, b]);
        second["value"]["scopes"]["threat"] = json!([a]);
        assert!(apply_rules(&profiles, &mut saved, &second).is_err());
        second["value"]["scopes"]["threat"] = json!([]);
        assert!(apply_rules(&profiles, &mut saved, &second).is_err());
        second["value"]["scopes"]
            .as_object_mut()
            .unwrap()
            .remove("threat");
        let mut widened = saved.clone();
        apply_rules(&profiles, &mut widened, &second)?;
        assert!(rule_confirmation(&saved, &widened).is_none());
        let mut limited = widened.clone();
        limited.automation.scopes.insert(Threat, [b.clone()].into());
        let (notice, danger) = rule_confirmation(&limited, &widened).unwrap();
        assert!(notice.contains(Threat.label()) && !danger);
        assert_eq!(rule_feedback(&profiles, &widened)["threat"]["ask"], 1);
        Ok(())
    }
    /// 安全防护表单不能覆盖收件规则、计划、客户名单或其他全局授权。
    #[test]
    fn protection_rules_cannot_grant_unrelated_access() {
        let mut next = ai::Settings::default();
        next.access.set(ai::Capability::Reply, ai::Decision::Deny);
        let profiles = Profiles::from_legacy(Account::default());
        let mut old = json!(next.automation);
        old["customers"] = json!("");
        old["levels"] = json!(rule_levels(&next));
        let mut p = json!({"security":true,"before":old,"value":old});
        for (key, value) in [
            ("enabled", json!(["quadrant"])),
            ("daily", json!({"minutes":1,"days":vec![true;7]})),
            ("customers", json!("client@example.invalid")),
        ] {
            p["value"] = old.clone();
            p["value"][key] = value;
            assert!(apply_rules(&profiles, &mut next, &p).is_err());
        }
        p["value"] = old.clone();
        p["value"].as_object_mut().unwrap().remove("scopes");
        assert!(apply_rules(&profiles, &mut next, &p).is_err());
        p["value"] = old;
        p["value"]["levels"]["reply"] = json!("allow");
        assert!(apply_rules(&profiles, &mut next, &p).is_err());
        assert_eq!(
            next.access.decision(ai::Capability::Reply),
            ai::Decision::Deny
        );
        assert!(next.automation.enabled.is_empty());
    }

    /// 旧版已有垃圾过滤配置不需迁移；自动化页须完整保留开关、范围及专属权限。
    #[test]
    fn spam_uses_one_editor_and_preserves_legacy_scope() -> Result<()> {
        use ai::{Capability::*, Decision::*, RuleId::*};
        let profiles = Profiles::from_legacy(Account {
            email: "qa@example.invalid".into(),
            ..Default::default()
        });
        let key = profiles.accounts[0].key();
        let mut saved = ai::Settings::default();
        saved.access.set(Move, Deny);
        saved.automation.enabled.insert(Spam);
        saved.automation.scopes.insert(Spam, [key.clone()].into());
        let snapshot = |settings: &ai::Settings| {
            let mut v = json!(settings.automation);
            v["customers"] = json!(settings.customers);
            v["levels"] = json!(rule_levels(settings));
            v
        };
        let old = snapshot(&saved);
        for (field, value) in [
            ("enabled", json!([])),
            ("scopes", json!({})),
            ("levels", {
                let mut levels = old["levels"].clone();
                levels["move"] = json!("allow");
                levels
            }),
        ] {
            let mut p = json!({"before":old,"value":old});
            p["value"][field] = value;
            assert!(apply_rules(&profiles, &mut saved, &p).is_err());
            assert_eq!(snapshot(&saved), old);
        }
        let mut automation = json!({"before":old,"value":old});
        automation["value"]["enabled"] = json!([Spam, Quadrant]);
        apply_rules(&profiles, &mut saved, &automation)?;
        assert_eq!(snapshot(&saved), automation["value"]);
        assert_eq!(saved.access.decision(Move), Deny);
        let current = snapshot(&saved);
        let mut form = json!({"security":true,"before":current,"value":current});
        form["value"]["scopes"]["spam"] = json!([]);
        assert!(apply_rules(&profiles, &mut saved, &form).is_err());
        form["value"]["scopes"] = json!({});
        let mut wider = saved.clone();
        apply_rules(&profiles, &mut wider, &form)?;
        assert!(wider.automation.enabled.contains(&Quadrant));
        assert_eq!(wider.access, saved.access);
        assert!(!wider.automation.scopes.contains_key(&Spam));
        assert!(apply_rules(&profiles, &mut wider, &form).is_err());
        let (notice, danger) = rule_confirmation(&saved, &wider).unwrap();
        assert!(!danger && notice.contains("本机垃圾箱") && !notice.contains(Threat.label()));
        let (notice, danger) = rule_confirmation(&wider, &saved).unwrap();
        assert!(!danger && notice.contains("跳过垃圾分类"));
        let mut off = saved.clone();
        form["value"] = current;
        form["value"]["enabled"] = json!([Quadrant]);
        apply_rules(&profiles, &mut off, &form)?;
        assert_eq!(off.automation.scopes, saved.automation.scopes);
        let (notice, danger) = rule_confirmation(&saved, &off).unwrap();
        assert!(!danger && notice.contains("保持原状") && !notice.contains("隔离"));
        let (notice, danger) = rule_confirmation(&off, &saved).unwrap();
        assert!(!danger && notice.contains("模型") && notice.contains("单独授权"));
        Ok(())
    }

    /// 不允许过期表单、非法计划或普通规则表单覆盖安全防护。
    #[test]
    fn rule_save_is_atomic() -> Result<()> {
        let mut settings = ai::Settings::default();
        let profiles = Profiles::from_legacy(Account::default());
        let mut old = json!(settings.automation);
        old["customers"] = json!("");
        let mut p = json!({"before":old,"value":old});
        p["value"]["daily"]["minutes"] = json!(1440);
        assert!(apply_rules(&profiles, &mut settings, &p).is_err());
        p["value"]["daily"]["minutes"] = json!(17);
        p["value"]["enabled"] = json!(["security"]);
        assert!(apply_rules(&profiles, &mut settings, &p).is_err());
        p["value"]["enabled"] = json!(["weekly"]);
        apply_rules(&profiles, &mut settings, &p)?;
        assert_eq!(settings.automation.daily.minutes, 17);
        assert!(apply_rules(&profiles, &mut settings, &p).is_err());
        Ok(())
    }
}
