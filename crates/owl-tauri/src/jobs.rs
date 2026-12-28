//! 后台调度独立于 WebView。规则、审批及去重由原工作流执行。
//! @author Andersen
use super::*;
use api::{arg, text};
use owl_app::{automation as wf, updates};
use tauri_plugin_notification::NotificationExt;

/// 后台任务只发送计数，不将发件人和正文写入系统通知。
fn notify(app: &AppHandle, kind: &str, message: String) -> bool {
    app.notification()
        .builder()
        .title(format!("{} · {kind}", Product::CURRENT.name))
        .body(message)
        .show()
        .is_ok()
}
/// 用最新的选择范围读库，防止异步收信覆盖用户的选择。
async fn refresh(s: &Session) -> Result<()> {
    let mut d = s.data.lock().await;
    if s.foreground.load(Ordering::Acquire) {
        d.mails = d.db.visible(d.profiles.clone()).await??;
    }
    s.changed();
    Ok(())
}
/// 运行既有工作流，离开前台后的授权请求进入持久化审批列表。
async fn workflow(s: &Session, op: &str, p: &Value, items: Vec<(String, String)>) -> Result<Value> {
    // 审批对象只能在创建它的线程上使用。
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(run_workflow(s, op, p, items, vec![]))
    })
}
/// 历史技能的候选集合由宿主生成。对话框等待期间不持有数据库和策略锁。
async fn history_batch(app: &AppHandle, s: &Session, p: &Value) -> Result<Value> {
    use owl_app::skills::{Trigger, steps};
    let skill: ai::HistorySkill = arg(p, "skill")?;
    let d = s.data.lock().await;
    let settings = d.db.ai_preferences().await??.0;
    let isolated = skill.isolated(&settings);
    let planner = d.db.planner().await??;
    let waiting = d.db.waiting(settings.clone()).await??;
    let mut batch = vec![];
    if isolated.available(skill.kind()) && d.assistant.allows(skill.kind()) {
        for m in &d.mails {
            if m.restricted()
                || m.folder != Folder::Inbox
                || !d.profiles.owner(m).is_some_and(|a| d.profiles.includes(a))
                || !d.profiles.can_process(&m.owner)
                || !isolated.automation.includes(skill.rule(), &m.owner)
                || waiting
                    .iter()
                    .any(|t| t.report.is_none() && t.owner == m.owner && t.source == m.id)
                || !steps(Trigger::Backfill, isolated.candidates(Some(&m.owner)))
                    .any(|step| step.kind == skill.kind() && step.ready(m, planner.analysis(m)))
            {
                continue;
            }
            let job = store::jobs::JobRef {
                owner: m.owner.clone(),
                id: m.id.clone(),
                spam_only: false,
            };
            batch.push(wf::Ticket::history(&job, &settings, skill));

            if batch.len() == 50 {
                break;
            }
        }
    }
    let scope = api::mailbox_scope(
        &d.profiles,
        batch.iter().map(|ticket| ticket.owner.as_str()),
    );
    drop(d);
    ensure!(
        !batch.is_empty(),
        "没有符合条件的收件，请检查模型、收件规则权限和邮箱范围。"
    );
    let model = settings.current().context("未启用模型")?;
    alerts::confirm(app,skill.label(),format!("本次处理：{scope}，共 {} 封。将按收件规则权限向 {} 提供发件人、主题和正文片段，可能产生费用。安全检查和逐项审批仍生效，不改变自动化开关。",batch.len(),model.model),"确认处理",false).await?;
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(run_workflow(
            s,
            "historyBatch",
            p,
            vec![],
            batch,
        ))
    })
}
/// 只投影同类审批的分组依据，执行时始终用数据库原记录再次核对。
pub(super) fn approval_group(t: &wf::Ticket) -> Value {
    json!([
        t.owner,
        t.remote.as_ref().map(|v| (v.op, v.automatic)),
        t.rule,
        t.uses_model,
        t.requested,
        t.origin(),
        t.history
    ])
}

/// 先校验全部编号，防止陈旧选择、重复提交或混合审批触发部分执行。
fn select_approvals(waiting: Vec<wf::Ticket>, ids: Vec<uuid::Uuid>) -> Result<Vec<wf::Ticket>> {
    ensure!(
        !ids.is_empty() && ids.len() <= waiting.len(),
        "请刷新待审批列表"
    );
    let mut by_id: std::collections::HashMap<_, _> =
        waiting.into_iter().map(|t| (t.id, t)).collect();
    let chosen = ids
        .into_iter()
        .map(|id| by_id.remove(&id).context("审批已过期或重复"))
        .collect::<Result<Vec<_>>>()?;
    let group = approval_group(&chosen[0]);
    ensure!(
        chosen.iter().skip(1).all(|t| approval_group(t) == group),
        "只能一起处理同一邮箱的同类请求"
    );
    Ok(chosen)
}
/// 单个执行线程驱动一个规则队列。
async fn run_workflow(
    s: &Session,
    op: &str,
    p: &Value,
    items: Vec<(String, String)>,
    batch: Vec<wf::Ticket>,
) -> Result<Value> {
    let _policy = s.policy.write().await;
    let d = s.data.lock().await;
    let (db, rt, service, profiles) = (
        d.db.clone(),
        d.runtime.clone(),
        d.assistant.clone(),
        d.profiles.clone(),
    );
    let settings = db.ai_preferences().await??.0;
    let mut planner = db.planner().await??;
    let items = if op == "automation" {
        wf::backfill(&db, &settings, &d.mails, &planner).await??
    } else {
        items
    };
    drop(d);
    let approvals = if op == "approve" {
        let ids = if p.get("ids").is_some() {
            arg(p, "ids")?
        } else {
            vec![arg(p, "id")?]
        };
        let selected = select_approvals(db.waiting(settings.clone()).await??, ids)?;
        ensure!(
            selected.iter().all(|t| profiles.can_process(&t.owner)),
            "邮箱不可用"
        );
        selected
    } else {
        Vec::new()
    };
    let history = batch
        .first()
        .or(approvals.first())
        .and_then(|ticket| ticket.history);
    let isolated = history.map(|h| h.isolated(&settings));
    let active = isolated.as_ref().unwrap_or(&settings);
    let mut applied = 0usize;
    // 只回传本次已提交的结果编号，避免把同时到达的定时报告当作手动结果。
    let mut generated = Vec::new();
    let mut pending = 0usize;
    let mut failed = 0usize;
    let mut emit = |event: wf::Event<'_>| -> Result<bool> {
        match event {
            wf::Event::Produced(_, _, wf::Product::Result(item)) if item.kind.report() => {
                generated.push(item.id);
            }
            wf::Event::Waiting(_) => pending += 1,
            wf::Event::Permission(r) => {
                if let Some(reply) = r.reply {
                    reply.defer();
                }
            }
            wf::Event::Access(owner) => return Ok(profiles.can_process(owner)),
            wf::Event::Check(m, skill) => {
                return Ok(
                    history.is_none_or(|h| h.kind() == skill.kind && !m.restricted())
                        && active.available(skill.kind)
                        && active.candidates(Some(&m.owner)).permits(skill.kind)
                        && profiles.can_process(&m.owner)
                        && skill.ready(m, planner.analysis(m)),
                );
            }
            wf::Event::Analysis(m, effect, update) => {
                if let Some(change) = owl_app::skills::change(&planner, m, effect) {
                    applied += 1;
                    planner.apply(change.clone());
                    *update = Some(change)
                }
            }
            _ => {}
        }
        Ok(true)
    };
    let now = chrono::Local::now();
    match op {
        "historyBatch" => {
            ensure!(
                !batch.is_empty()
                    && batch.len() <= 50
                    && batch.iter().all(|t| t.valid(&settings)
                        && profiles
                            .enabled()
                            .any(|(_, a)| a.key() == t.owner && profiles.includes(a))),
                "设置或邮箱范围已变化，请重新选择操作"
            );
            let waiting = db.waiting(settings.clone()).await??;
            for ticket in batch {
                if s.stop_backfill.load(Ordering::Acquire) {
                    break;
                }
                if waiting.iter().any(|t| {
                    t.report.is_none() && t.owner == ticket.owner && t.source == ticket.source
                }) {
                    continue;
                }
                if wf::history(&db, &rt, &service, &settings, ticket, &mut emit)
                    .await
                    .is_err()
                {
                    failed += 1;
                }
            }
            refresh(s).await?;
            return Ok(
                json!({"applied":applied,"pending":pending,"failed":failed,"stopped":s.stop_backfill.load(Ordering::Acquire)}),
            );
        }
        "approve" => {
            let allow = arg(p, "value")?;
            for ticket in &approvals {
                if let Err(e) =
                    wf::resolve(&db, &rt, &service, &settings, ticket, allow, &mut emit).await
                {
                    refresh(s).await?;
                    return Err(e);
                }
            }
        }
        "report" => {
            let ty = if p["week"] == true {
                wf::ReportType::ThisWeek
            } else {
                wf::ReportType::Yesterday
            };
            let (window, confirmed) = ty
                .confirmed(now, &settings)
                .context("请检查模型与报告权限")?;
            let chosen: std::collections::BTreeSet<String> = arg(p, "owners")?;
            ensure!(
                !chosen.is_empty()
                    && p["confirmed"] == true
                    && settings
                        .current()
                        .is_some_and(|v| v.id == text(p, "modelId") && v.model == text(p, "model")),
                "请重新确认报告范围和模型"
            );
            let accounts: Vec<_> = profiles
                .accounts
                .iter()
                .filter(|a| {
                    chosen.contains(&a.key()) && ty.exclusion(&profiles, &settings, a).is_none()
                })
                .collect();
            ensure!(
                accounts.len() == chosen.len(),
                "邮箱或权限已变化，请重新选择"
            );
            // 单个邮箱失败不阻断其余已确认的邮箱。错误详情仅进入本地日志。
            for a in accounts {
                if let Err(e) = window
                    .generate(&db, &rt, &service, &confirmed, a, &mut emit)
                    .await
                {
                    db.error(store::diagnostics::Event::Report, &e);
                    failed += 1;
                }
            }
        }
        "timed" => {
            for window in wf::due(now, &settings) {
                for (_, a) in profiles.enabled() {
                    if let Err(e) = window
                        .generate(&db, &rt, &service, &settings, a, &mut emit)
                        .await
                    {
                        db.error(store::diagnostics::Event::Report, &e);
                    }
                }
            }
            if !generated.is_empty() || pending > 0 {
                s.changed();
            }
            return Ok(Value::Null);
        }
        _ => {
            let mut queue = wf::Schedule::default();
            let run = if op == "restore" {
                queue.restore_async(&db, &settings).await?
            } else {
                queue.enqueue(&db, &settings, items, false)
            };
            if let Some(run) = run {
                loop {
                    if op == "automation" && s.stop_backfill.load(Ordering::Acquire) {
                        queue.cancel(&db).await??;
                        break;
                    }
                    let Some(work) = queue.next(run, &db, &settings) else {
                        break;
                    };
                    work.process(&db, &rt, &service, &settings, &mut emit)
                        .await?;
                }
                queue.finish();
            } else {
                return Ok(Value::Null);
            }
        }
    }
    if op == "report" {
        s.changed();
        return Ok(json!({"generated":generated,"failed":failed,"pending":pending}));
    }
    refresh(s).await?;
    Ok(Value::Null)
}
/// 每个已启用邮箱的短期状态，只展示固定消息和数量，不保留服务器返回。
#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Delivery {
    /// 时间与收信结果。
    sync_status: String,
    /// 供界面同时渲染图标、文字和状态色。
    sync_level: &'static str,
    /// 写回异常由下一次成功的写回清除，收信成功不能覆盖。
    link_error: Option<&'static str>,
}

impl Session {
    /// 只有已持久化的写回或明确批准的重试能触发，后台还会重新检查权限。
    pub(super) fn queue_writer(&self, owner: String) {
        self.writers.lock().unwrap().insert(owner);
        self.writeback.notify_one();
    }
    /// 账号摘要随状态轮询更新，避免每轮触发列表和编辑表单重建。
    fn receipt(&self, a: &Account, level: &'static str, status: String) {
        let mut all = self.deliveries.lock().unwrap();
        let row = all.entry(a.key()).or_default();
        row.sync_status = status;
        row.sync_level = level;
    }
}

/// 按现有持久队列逐项联动。取队失败和远端未确认均记录诊断，绝不自动重复本轮提交。
async fn flush_account(s: &Session, index: usize, a: &Account) -> bool {
    let (db, rt) = {
        let d = s.data.lock().await;
        (d.db.clone(), d.runtime.clone())
    };
    let mut after = 0;
    let mut failed = false;
    while !s.stop_sync.load(Ordering::Acquire) {
        let result = match owl_app::sync::write_one(&db, &rt, a, after, s.stop_sync.clone()).await {
            Ok(Some((seq, result))) if seq > after => {
                after = seq;
                result
            }
            Ok(_) => break,
            Err(e) => {
                db.log_event(store::diagnostics::Event::Writeback, Some(&e), Some(index));
                failed = true;
                break;
            }
        };
        if s.stop_sync.load(Ordering::Acquire) {
            break;
        }
        if let Err(e) = result {
            db.log_event(store::diagnostics::Event::Writeback, Some(&e), Some(index));
            failed = true;
        }
    }
    if failed || (after > 0 && !s.stop_sync.load(Ordering::Acquire)) {
        let d = s.data.lock().await;
        if d.profiles.enabled().any(|(_, current)| current == a) {
            s.deliveries
                .lock()
                .unwrap()
                .entry(a.key())
                .or_default()
                .link_error = failed.then_some("请在活动记录核对服务商结果");
            s.changed();
        }
    }
    failed
}

/// 写回与收信、清理、安装互斥。等待中出现新请求时由 Notify 合并唤醒。
async fn writeback_loop(app: AppHandle) {
    let s = app.state::<Session>();
    loop {
        s.writeback.notified().await;
        while !s.writers.lock().unwrap().is_empty() {
            let Ok(_guard) = Guard::claim(&s.syncing) else {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                continue;
            };
            s.stop_sync.store(false, Ordering::Release);
            let pending = std::mem::take(&mut *s.writers.lock().unwrap());
            let profiles = s.data.lock().await.profiles.clone();
            for (i, a) in profiles.enabled() {
                if pending.contains(&a.key())
                    && profiles.vault.contains_key(&a.key())
                    && !owl_app::mail::simulated(a)
                    && !s.stop_sync.load(Ordering::Acquire)
                {
                    flush_account(&s, i, a).await;
                }
            }
        }
    }
}

/// 与旧版一致按启用状态同步，不把首次索引当作新信。
pub(super) async fn sync(app: &AppHandle, manual: bool) {
    let s = app.state::<Session>();
    let _ = sync_scoped(app, &s, manual, None).await;
}

/// 只有全局任务允许省略目标。指定的邮箱失效时不扩大到其他账号。
fn sync_targets<'a>(
    profiles: &'a Profiles,
    key: Option<&str>,
) -> Result<Vec<(usize, &'a Account)>> {
    let targets = profiles
        .enabled()
        .filter(|(_, a)| {
            key.is_none_or(|k| a.key() == k)
                && !owl_app::mail::simulated(a)
                && profiles.vault.contains_key(&a.key())
        })
        .collect::<Vec<_>>();
    if key.is_some() {
        ensure!(targets.len() == 1, "邮箱不可用，请检查启用状态和登录信息");
    }
    Ok(targets)
}

/// 手动刷新与定时同步共用互斥锁、写回确认、收信规则及取消通道。
pub(super) async fn sync_scoped(
    app: &AppHandle,
    s: &Session,
    manual: bool,
    key: Option<&str>,
) -> Result<()> {
    let _guard = Guard::claim(&s.syncing)?;
    let stop = s.stop_sync.clone();
    stop.store(false, Ordering::Release);
    let d = s.data.lock().await;
    let (db, rt, profiles) = (d.db.clone(), d.runtime.clone(), d.profiles.clone());
    drop(d);
    let mut items = vec![];
    let mut errors = 0;
    for (i, a) in sync_targets(&profiles, key)? {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Some(id) = profiles.vault.get(&a.key()).cloned() else {
            continue;
        };
        s.writers.lock().unwrap().remove(&a.key());
        if flush_account(s, i, a).await {
            errors += 1;
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        s.receipt(a, "syncing", "正在同步…".into());
        let now = || chrono::Local::now().format("%H:%M").to_string();
        match owl_app::sync::receive(db.clone(), rt.clone(), a.clone(), stop.clone(), id, manual)
            .await
        {
            _ if stop.load(Ordering::Acquire) => {
                s.receipt(a, "warning", "已取消同步".into());
                break;
            }
            Ok((incoming, info)) => {
                let level = if info.partial() {
                    db.log_event(store::diagnostics::Event::Partial, None, Some(i));
                    errors += 1;
                    "warning"
                } else {
                    if manual {
                        db.log_event(store::diagnostics::Event::Manual, None, Some(i));
                    }
                    "ok"
                };
                s.receipt(
                    a,
                    level,
                    format!("{} {}", now(), info.status(incoming.len())),
                );
                // 初次同步为空时，下次真正收到的新邮件不再被当作历史导入。
                let first = s.imported.lock().unwrap().insert(a.key());
                let enabled = s
                    .data
                    .lock()
                    .await
                    .profiles
                    .enabled()
                    .any(|(_, current)| current == a);
                let count = incoming_count(&incoming, info.initial && first, enabled);
                if count > 0 && matches!(db.desktop_preferences().await,Ok(Ok(p)) if p.mail) {
                    notify(app, "新邮件", format!("收到 {count} 封新邮件"));
                }
                items.extend(
                    incoming
                        .into_iter()
                        .filter(|m| m.can_scan())
                        .map(|m| (m.owner, m.id)),
                );
            }
            Err(e) => {
                errors += 1;
                s.receipt(a, "error", format!("{} 同步失败 · 请查看活动记录", now()));
                db.log_event(store::diagnostics::Event::Receive, Some(&e), Some(i));
            }
        }
    }
    if refresh(s).await.is_err() {
        errors += 1
    }
    if !items.is_empty() && workflow(s, "incoming", &Value::Null, items).await.is_err() {
        errors += 1
    }
    s.status(if stop.load(Ordering::Acquire) {
        "已取消同步"
    } else if errors == 0 {
        "同步完成"
    } else {
        "部分任务未完成，请查看活动记录"
    });
    Ok(())
}
/// 只汇总已入库的新到未读收件，受限内容不触发系统提醒。
fn incoming_count(incoming: &[Mail], historical: bool, enabled: bool) -> usize {
    if historical || !enabled {
        return 0;
    }
    incoming
        .iter()
        .filter(|m| m.unread && m.folder == Folder::Inbox && !m.restricted())
        .count()
}

/// 记录上一次启用的账号和数据库更改计数。无修改时跳过扫描所有邮件正文。
#[derive(Default)]
struct Badge {
    /// 前一次启用的邮箱标识，改变后不能沿用旧数量。
    scope: Vec<String>,
    /// 关闭数字或重建窗口后强制刷新一次。
    version: Option<u64>,
    /// 已绘制的计数。其他数据库写入不应重建同一个图标。
    shown: Option<usize>,
}

/// 非 WebView 的单一角标刷新任务。即使窗口销毁，菜单栏和 Dock 也能继续更新。
async fn badge(app: &AppHandle, cache: &mut Badge) -> Result<()> {
    let s = app.state::<Session>();
    let d = s.data.lock().await;
    let db = d.db.clone();
    let keys: Vec<_> = d.profiles.enabled().map(|(_, a)| a.key()).collect();
    drop(d);
    let prefs = db.desktop_preferences().await??;
    let count = if prefs.badge {
        if cache.scope != keys {
            cache.version = None;
            cache.scope = keys;
        }
        let Some((version, n)) = db
            .desktop_unread(cache.scope.clone(), cache.version)
            .await??
        else {
            return Ok(());
        };
        cache.version = Some(version);
        n
    } else {
        cache.version = None;
        cache.scope.clear();
        0
    };
    if cache.shown == Some(count) {
        return Ok(());
    }
    cache.shown = Some(count);
    if let Some(tray) = app.tray_by_id("owl") {
        #[cfg(target_os = "macos")]
        let _ = tray.set_title((count > 0).then(|| {
            if count > 999 {
                "999+".into()
            } else {
                count.to_string()
            }
        }));
        let _ = tray.set_tooltip(Some(if count == 0 {
            Product::CURRENT.name.to_owned()
        } else {
            format!("{} · {count} 封未读", Product::CURRENT.name)
        }));
    }
    #[cfg(target_os = "macos")]
    app.run_on_main_thread(move || owl_platform::dock_unread(count))?;
    #[cfg(windows)]
    if let Some(w) = app.get_webview_window("main") {
        let icon = (count > 0).then(|| {
            tauri::image::Image::new_owned(owl_platform::unread_badge(count).to_vec(), 32, 32)
        });
        let _ = w.set_overlay_icon(icon);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_badge_count((count > 0).then_some(count as i64));
    }
    Ok(())
}
/// 提醒检测独立于角标，后台也要处理到期任务。
async fn tick(app: &AppHandle) -> Result<()> {
    let s = app.state::<Session>();
    // 与设置更改、用户编辑串行，避免刚关闭提醒仍按上次的开关发送。
    let d = s.data.lock().await;
    let db = &d.db;
    let prefs = db.desktop_preferences().await??;
    let due = db.claim_due(chrono::Local::now().timestamp()).await??;
    if !due.is_empty() {
        // 关闭系统提醒时仅保留应用内的到期提示，重新开启后不补发过期通知。
        if prefs.tasks && !notify(app, "待办到期", format!("有 {} 项待办到期", due.len()))
        {
            db.retry_due(due).await??;
        }
        s.changed();
        s.due_batch
            .store(s.revision.load(Ordering::SeqCst), Ordering::Release);
    }
    Ok(())
}
/// 只展示待安装版本，调用者须先核对发行渠道并在确认后验证安装包。
pub(super) async fn confirm_upgrade(app: &AppHandle, version: &str) -> Result<()> {
    alerts::require(
        app,
        "更新 Owl？",
        format!("下载并安装 Owl {version}？"),
        "下载并安装",
    )
    .await
}
/// 检查不自动安装，下载后仍由原升级器校验来源及摘要。
async fn upgrade(app: &AppHandle, s: &Session, install: bool) -> Result<Value> {
    ensure!(!cfg!(debug_assertions) || !install, "开发版不安装正式更新");
    let update = updates::check().await.map_err(|e| {
        let message = updates::check_message(&e).to_string();
        *s.update.lock().unwrap() = Some(Err(message.clone()));
        anyhow::anyhow!("{message}")
    })?;
    let version = update.as_ref().map(|u| u.version()).unwrap_or_default();
    *s.update.lock().unwrap() = Some(Ok(version.clone()));
    if let Some(u) = update.filter(|_| install) {
        let _guard = Guard::claim(&s.busy)?;
        ensure!(
            !s.editing.load(Ordering::SeqCst) && !s.syncing.load(Ordering::SeqCst),
            "请先完成编辑和同步"
        );
        let _sync = Guard::claim(&s.syncing)?;
        confirm_upgrade(app, &version).await?;
        let package = u.download(|_| {}).await?;
        let prepared = tauri::async_runtime::spawn_blocking(move || package.prepare()).await??;
        let _policy = s.policy.write().await;
        match prepared.install()? {
            updates::Finish::Quit => {
                s.quit.store(true, Ordering::SeqCst);
                drop(_guard);
                app.exit(0)
            }
            updates::Finish::Restart(_) => {
                s.quit.store(true, Ordering::SeqCst);
                drop(_guard);
                app.request_restart()
            }
            updates::Finish::Manual(package) => {
                app.manage(package);
            }
        }
    }
    Ok(json!(version))
}
/// 所有手动任务保持原有规则和单次授权。
pub(super) async fn handle(app: &AppHandle, s: &Session, op: &str, p: &Value) -> Result<Value> {
    if op == "testNotification" {
        ensure!(
            notify(app, "测试通知", "系统提醒已送达".into()),
            "请检查系统通知权限"
        );
        return Ok(Value::Null);
    }
    if op == "upgrade" {
        return upgrade(app, s, p["install"] == true).await;
    }
    let _running = if matches!(op, "automation" | "historyBatch") {
        let guard = Guard::claim(&s.backfill)?;
        s.stop_backfill.store(false, Ordering::Release);
        Some(guard)
    } else if op == "report" {
        Some(Guard::claim(&s.reporting)?)
    } else {
        None
    };
    if op == "historyBatch" {
        return history_batch(app, s, p).await;
    }
    if op == "automation" {
        let d = s.data.lock().await;
        let settings = d.db.ai_preferences().await??.0;
        let keys = d
            .profiles
            .enabled()
            .filter(|(_, a)| d.profiles.includes(a))
            .map(|(_, a)| a.key())
            .collect::<Vec<_>>();
        ensure!(!keys.is_empty(), "请先选择已启用的邮箱");
        let scope = api::mailbox_scope(&d.profiles, keys.iter().map(String::as_str));
        ensure!(
            settings.automation.enabled.iter().any(|id| !matches!(
                id,
                ai::RuleId::Daily | ai::RuleId::Weekly | ai::RuleId::Retry | ai::RuleId::Confirm
            )),
            "请先启用收件规则"
        );
        drop(d);
        alerts::confirm(app,"处理已有收件",format!("处理范围：{scope}。按各邮箱的规则，依次执行已启用的风险检测、垃圾邮件过滤和邮件整理，每次最多 50 封。已拦截或移入垃圾箱的邮件将停止后续处理。模型调用可能产生费用。"),"开始处理",false).await?;
    }
    workflow(s, op, p, vec![]).await
}
/// 各计时器相互独立，网络延迟不阻塞到期提醒。
pub(super) fn start(app: AppHandle) {
    tauri::async_runtime::spawn(writeback_loop(app.clone()));
    // 在原生线程恢复主窗口。只唤醒现有应用，不覆盖正在编辑的表单或草稿。
    let handle = app.clone();
    let _ = app.notification().on_action(move |event| {
        if event.action_id() == "tap" {
            let a = handle.clone();
            let _ = handle.run_on_main_thread(move || request(&a, "open"));
        }
    });
    let desktop = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = desktop.state::<Session>();
        let mut cache = Badge::default();
        loop {
            let _ = badge(&desktop, &mut cache).await;
            if tokio::time::timeout(
                std::time::Duration::from_secs(3),
                state.badge_changed.notified(),
            )
            .await
            .is_ok()
            {
                // 新窗口没有旧任务栏图标，即使总数未变也要重新绘制。
                cache = Badge::default();
            }
        }
    });
    for job in ["sync", "tick", "timed", "update", "storage"] {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let s = app.state::<Session>();
            if job == "sync" {
                let _ = workflow(&s, "restore", &Value::Null, vec![]).await;
            }
            if job == "update" && !cfg!(debug_assertions) {
                updates::maintain_installation();
            }
            if job == "update" {
                tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            }
            loop {
                let seconds = match job {
                    "sync" => {
                        sync(&app, false).await;
                        300
                    }
                    "storage" => {
                        if !s.preferences.load(Ordering::Acquire)
                            && !s.protected()
                            && !s.syncing.load(Ordering::SeqCst)
                        {
                            let db = s.data.lock().await.db.clone();
                            if matches!(db.maintain_storage(false).await, Ok(Ok(true))) {
                                s.changed();
                            }
                        }
                        3600
                    }
                    "tick" => {
                        let _ = tick(&app).await;
                        15
                    }
                    "timed" => {
                        let _ = workflow(&s, "timed", &Value::Null, vec![]).await;
                        45
                    }
                    _ => {
                        let db = s.data.lock().await.db.clone();
                        if !cfg!(debug_assertions)
                            && matches!(db.updates_disabled().await, Ok(Ok(false)))
                        {
                            let _ = upgrade(&app, &s, false).await;
                        }
                        43200
                    }
                };
                tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
            }
        });
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;
    /// 单邮箱同步与视图选择独立，失效键、停用或缺少凭据时不回退到全量。
    #[test]
    fn single_account_sync_scope() {
        let [a, b] = ["work", "life"].map(|name| Account {
            email: format!("{name}@example.invalid"),
            imap: "imap.example.invalid".into(),
            ..Default::default()
        });
        let key = b.key();
        let mut p = Profiles::from_legacy(a.clone());
        p.accounts = vec![a.clone(), b];
        p.vault.insert(a.key(), "a".into());
        assert!(sync_targets(&p, Some(&key)).is_err());
        p.vault.insert(key.clone(), "b".into());
        assert_eq!(sync_targets(&p, None).unwrap().len(), 2);
        assert_eq!(sync_targets(&p, Some(&key)).unwrap()[0].0, 1);
        assert!(sync_targets(&p, Some("")).is_err());
        p.toggle(1).unwrap();
        assert!(sync_targets(&p, Some(&key)).is_err());
        assert_eq!(sync_targets(&p, None).unwrap().len(), 1);
    }

    /// 仅新收件发出汇总，历史导入、禁用账号及已读或垃圾邮件不触发通知。
    #[test]
    fn incoming_limits() {
        let mail = Mail {
            folder: Folder::Inbox,
            unread: true,
            ..Default::default()
        };
        let rows = [
            mail.clone(),
            Mail {
                folder: Folder::Spam,
                ..mail.clone()
            },
            Mail {
                unread: false,
                ..mail
            },
        ];
        assert_eq!(incoming_count(&rows, true, true), 0);
        assert_eq!(incoming_count(&rows, false, false), 0);
        assert_eq!(incoming_count(&rows, false, true), 1);
    }
    /// 重复编号、跨账号及不同请求不得共享用户的一次批准。
    #[test]
    fn approval_scope() {
        let ticket = wf::Ticket::mail(
            &store::jobs::JobRef {
                owner: "qa".into(),
                id: "1".into(),
                spam_only: false,
            },
            &Default::default(),
        );
        let mut second = ticket.clone();
        second.renew();
        let ids = vec![ticket.id, second.id];
        let pick = |other| select_approvals(vec![ticket.clone(), other], ids.clone());
        assert!(pick(second.clone()).is_ok());
        assert!(
            select_approvals(
                vec![ticket.clone(), second.clone()],
                vec![ticket.id, ticket.id]
            )
            .is_err()
        );
        second.owner = "other".into();
        assert!(pick(second.clone()).is_err());
        second.owner = ticket.owner.clone();
        second.uses_model = !ticket.uses_model;
        assert!(pick(second).is_err());
    }
}
