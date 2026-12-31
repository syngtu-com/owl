//! 后台调度独立于 WebView。规则、审批及去重由原工作流执行。
//! @author Andersen
pub(crate) mod smart;
use super::*;
use api::{arg, text};
use owl_app::sync::SkipReason;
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
/// 收信只使详情失效，由前台按最新可见范围刷新摘要。
async fn refresh(s: &Session) -> Result<()> {
    let mut d = s.data.lock().await;
    if s.foreground.load(Ordering::Acquire) {
        d.mails.clear();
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
    let lang = s.language.snapshot().locale;
    let skill: ai::HistorySkill = arg(p, "skill")?;
    let d = s.data.lock().await;
    let settings = d.db.ai_settings().await??.with_output(lang.output());
    let isolated = skill.isolated(&settings);
    let planner = d.db.planner().await??;
    let waiting = d.db.waiting(settings.clone()).await??;
    let mut batch = vec![];
    if isolated.available(skill.kind()) && d.assistant.allows(skill.kind()) {
        let mut pages = d.db.mail_batches(&d.profiles, true).await?;
        while batch.len() < 50 {
            let rows = pages.next_batch().await?;
            if rows.is_empty() {
                break;
            }
            for m in &rows {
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
    }
    let scope = api::mailbox_scope(
        lang,
        &d.profiles,
        batch.iter().map(|ticket| ticket.owner.as_str()),
    );
    drop(d);
    ensure!(
        !batch.is_empty(),
        "没有符合条件的收件，请检查模型、收件规则权限和邮箱范围。"
    );
    let model = settings.current().context("未启用模型")?;
    alerts::confirm(
        app,
        lang,
        lang.history(skill),
        lang.workflow_history(&scope, batch.len() as u64, &model.model),
        lang.workflow_process(),
        false,
    )
    .await?;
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
        t.history,
        t.generation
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
    let output = s.language.snapshot().locale.output();
    let _policy = s.policy.write().await;
    let d = s.data.lock().await;
    let (db, rt, service, profiles) = (
        d.db.clone(),
        d.runtime.clone(),
        d.assistant.clone(),
        d.profiles.clone(),
    );
    let settings = db.ai_settings().await??.with_output(output);
    let mut planner = db.planner().await??;
    let items = if op == "automation" {
        let mut pending = vec![];
        let mut pages = db.mail_batches(&profiles, true).await?;
        while pending.len() < 50 {
            let rows = pages.next_batch().await?;
            if rows.is_empty() {
                break;
            }
            let items = wf::backfill(&db, &settings, &rows, &planner).await??;
            pending.extend(items.into_iter().take(50 - pending.len()));
        }
        pending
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
    /// 随机会话关联日志，前端不能传入编号选择其他邮箱。
    #[serde(skip)]
    session: u64,
    /// 只有展开时才根据版本获取日志。
    trace_version: u64,
    /// 上次成功检查收件箱的 Unix 秒数，不受补收单封影响。
    last_success: Option<i64>,
    /// 预计自动检查时间，Unix 秒。
    next_check: Option<i64>,
    /// 实时监听最早恢复时间，Unix 秒。
    next_live: Option<i64>,
    /// 本机确认的监听兼容状态，和收信结果分开。
    live_state: Option<&'static str>,
    /// 仅暂停手动探测，不阻止手动收信。
    probe_cooldown: bool,
    /// 当前收信方式，独立于上一次同步的结果。
    reception: &'static str,
    /// 本邮箱发生连接错误时距离重试的秒数。
    retry_seconds: Option<u64>,
    /// 时间与收信结果。按窗口读取时的语言呈现，避免序列化内部原因。
    #[serde(skip)]
    sync_status: Option<Receipt>,
    /// 供界面同时渲染图标、文字和状态色。
    sync_level: &'static str,
    /// 只向心跳提供数量及变更序号，邮件信封按需取回。
    skipped_count: usize,
    /// 列表变化时触发已展开的邮箱刷新。
    skipped_version: u64,
    /// 当前用户请求，仅传递随机引用。
    recovering: Option<String>,
    /// 不向全局状态、活动记录和通知传递信封内容。
    #[serde(skip)]
    skipped: Vec<owl_app::sync::Skipped>,
    /// 仅心跳传递本轮完整检查的状态编码和计数。
    folder_status: Option<Value>,
    /// 目录清单实际变化时通知已展开的选择器，心跳不携带目录名。
    folder_version: u64,
    /// 最近一次成功发现的自定义目录，原始名称不发送给窗口。
    #[serde(skip)]
    available: Vec<String>,
    /// 待核对或失败的持久任务与本轮取队错误分别记录，普通收信不会覆盖。
    #[serde(skip)]
    queue_error: bool,
    /// 当前邮箱仍有待核对或失败的写回。
    #[serde(skip)]
    link_error: bool,
}

/// 只在当前会话保留脱敏的计数和既有固定分类，不缓存翻译后的文案。
#[derive(Clone)]
enum Receipt {
    /// 服务器上的原信已变化。
    Obsolete(String),
    /// 用户主动补同步成功。
    Recovered(String),
    /// 收信结束，不保存信封、路径或连接对象。
    Synced {
        /// 按原有时区记录结束时间，精确到分钟。
        time: String,
        /// 成功写入的封数。
        added: u64,
        /// 沙箱不可用时剩余邮件留待下次同步。
        sandbox: bool,
        /// 目录检查的固定提示，不使用服务商返回的任意文本。
        folder_error: Option<&'static str>,
        /// 跳过的封数。
        skipped: u64,
        /// 本轮遗漏原因和各自的封数。
        reasons: Vec<(SkipReason, usize)>,
    },
    /// 需在服务商处开启 IMAP。
    Disabled,
    /// 登录凭据被拒绝。
    Rejected,
    /// 其他同步失败，参数为本地时间。
    Failed(String),
    /// 同步已取消。
    Cancelled,
}
impl Receipt {
    /// 只识别邮件模块提供的固定原因。未知原因不向窗口转发。
    fn render(&self, lang: i18n::Locale) -> String {
        match self {
            Self::Obsolete(time) => format!("{time} {}", lang.receive_obsolete()),
            Self::Recovered(time) => format!("{time} {}", lang.receive_recovered()),
            Self::Failed(time) => format!("{time} {}", lang.receive_failed()),
            Self::Rejected => lang.receive_login().into(),
            Self::Disabled => lang.receive_enable().into(),
            Self::Cancelled => lang.receive_cancelled().into(),
            Self::Synced {
                time,
                added,
                sandbox,
                folder_error,
                skipped,
                reasons,
            } => {
                if *sandbox {
                    return format!("{time} {}", lang.receive_sandbox(*added));
                }
                let mut result = match folder_error {
                    None => lang.receive_added(*added),
                    Some(reason) => lang.receive_inbox(
                        match *reason {
                            "未找到已发送文件夹" => lang.receive_sent_missing(),
                            "无法获取文件夹列表" => lang.receive_folders(),
                            "垃圾邮件文件夹不明确" | "垃圾邮件读取失败" => {
                                lang.receive_junk_read()
                            }
                            "附加文件夹读取失败" | "附加文件夹不可用" => {
                                lang.receive_extra_read()
                            }
                            _ => lang.receive_sent_read(),
                        },
                        *added,
                    ),
                };
                if *skipped > 0 {
                    let items = reasons
                        .iter()
                        .map(|&(reason, n)| {
                            let label = match reason {
                                SkipReason::Size => lang.receive_size(),
                                SkipReason::Large => lang.receive_large(),
                                SkipReason::Quota => lang.receive_quota(),
                                SkipReason::Unavailable => lang.receive_unavailable(),
                                SkipReason::Incomplete => lang.receive_incomplete(),
                                SkipReason::Parse => lang.receive_parse(),
                            };
                            if reasons.len() == 1 {
                                label.to_owned()
                            } else {
                                lang.receive_reason(label, n as u64)
                            }
                        })
                        .collect::<Vec<_>>();
                    let omitted = lang.receive_skipped(*skipped);
                    result = if items.is_empty() {
                        format!("{result} · {omitted}")
                    } else {
                        lang.receive_details(
                            &result,
                            &omitted,
                            &items.join(lang.access_separator()),
                        )
                    };
                }
                format!("{time} {result}")
            }
        }
    }
}
impl Delivery {
    /// 沿用原有心跳字段，语言切换不会重新收信、重试写回或展开遗漏信封。
    pub(super) fn view(&self, lang: i18n::Locale) -> Value {
        let mut value = json!(self);
        value["syncStatus"] = json!(
            self.sync_status
                .as_ref()
                .map(|s| s.render(lang))
                .unwrap_or_default()
        );
        value["linkError"] =
            json!((self.link_error || self.queue_error).then(|| lang.receive_link()));
        value
    }

    /// 空闲检查和只读收件箱检查均保留未扫描目录中的遗漏。
    fn update_skipped(&mut self, info: &mut owl_app::sync::SyncInfo, selected: Option<&str>) {
        let previous = self.skipped.len();
        if let Some(token) = selected {
            if info.partial() {
                return;
            }
            self.skipped.retain(|m| m.token != token);
            if previous == self.skipped.len() {
                return;
            }
        } else if info.scanned.iter().any(|&v| v) || !info.results.is_empty() {
            for mail in &mut info.pending {
                if let Some(old) = self.skipped.iter().find(|old| old.matches(mail)) {
                    mail.token.clone_from(&old.token);
                    mail.historical = old.historical;
                }
            }
            // 复用引用后比较完整信封和跳过原因，无变化时保持列表顺序和版本。
            if info
                .pending
                .iter()
                .eq(self.skipped.iter().filter(|mail| info.scanned_item(mail)))
            {
                info.pending.clear();
                return;
            }
            self.skipped.retain(|mail| !info.scanned_item(mail));
            // 目录返回不完整时保留原遗漏，同时展示这次已确认的新遗漏。上限覆盖 13 个目录各 50 封。
            for mail in std::mem::take(&mut info.pending) {
                if !self.skipped.iter().any(|old| old.matches(&mail)) {
                    self.skipped.push(mail);
                }
            }
            if self.skipped.len() > 13 * 50 {
                self.skipped.drain(..self.skipped.len() - 13 * 50);
            }
        } else {
            return;
        }
        self.skipped_count = self.skipped.len();
        if previous > 0 || self.skipped_count > 0 {
            self.skipped_version += 1;
        }
    }
}

/// 只在用户展开时投影当前邮箱会话的脱敏日志，不通过心跳发送历史记录。
pub(super) async fn sync_logs(s: &Session, key: &str) -> Result<Value> {
    let d = s.data.lock().await;
    sync_targets(&d.profiles, Some(key))?;
    let Some(session) = s
        .deliveries
        .lock()
        .unwrap()
        .get(key)
        .map(|v| v.session)
        .filter(|v| *v != 0)
    else {
        return Ok(json!([]));
    };
    let rows=d.db.sync_logs(session).await??.rows.into_iter()
        .map(|r|json!({"id":r.id,"at":r.at,"code":r.event.detail().code,"title":r.event.detail().title,"detail":r.summary()}))
        .collect::<Vec<_>>();
    Ok(json!(rows))
}
/// 仅开发身份和已注册的离线工作邮箱可体验，不接管真实邮箱或原生验收账号。
#[cfg(debug_assertions)]
pub(super) fn skipped_samples(
    data: &Application,
) -> Result<std::collections::HashMap<String, Delivery>> {
    use owl_app::sync::Skipped;
    let mut rows = std::collections::HashMap::new();
    if data.product.identifier == Product::DEVELOPMENT.identifier {
        for (_, a) in data.profiles.enabled() {
            if owl_app::mail::simulated(a)
                && a.email == "work@example.com"
                && !data
                    .db
                    .known(a)
                    .blocking_recv()??
                    .contains(Skipped::SAMPLE_ID)
            {
                rows.insert(
                    a.key(),
                    Delivery {
                        skipped: vec![Skipped::sample()],
                        skipped_count: 1,
                        skipped_version: 1,
                        ..Default::default()
                    },
                );
            }
        }
    }
    Ok(rows)
}

/// 只允许对已登录且启用的真实邮箱进行操作。一次只授权一封，拒绝任意 UID、重复请求及跨邮箱引用。
pub(super) async fn skipped(s: &Session, key: &str, token: Option<&str>) -> Result<Value> {
    let d = s.data.lock().await;
    #[cfg(debug_assertions)]
    let offline = d
        .profiles
        .enabled()
        .find(|(_, a)| a.key() == key && owl_app::mail::simulated(a))
        .map(|(_, a)| a.clone());
    #[cfg(debug_assertions)]
    if d.product.identifier == Product::DEVELOPMENT.identifier
        && let Some(a) = offline
    {
        // 模拟通道只写当前开发邮箱，绝不入网、读取凭据、触发外部自动化或发信。
        let Some(token) = token else {
            return Ok(json!(
                s.deliveries
                    .lock()
                    .unwrap()
                    .get(key)
                    .map(|v| v.skipped.as_slice())
                    .unwrap_or_default()
            ));
        };
        {
            let mut rows = s.deliveries.lock().unwrap();
            let row = rows.get_mut(key).context("样本已同步")?;
            ensure!(
                row.recovering.is_none() && row.skipped.iter().any(|m| m.token == token),
                "样本已更新"
            );
            row.recovering = Some(token.to_owned());
        }
        drop(d);
        let result = async {
            let mut mail =
                tauri::async_runtime::spawn_blocking(owl_app::sync::Skipped::decode_sample)
                    .await??;
            mail.time = chrono::Local::now().timestamp();
            let d = s.data.lock().await;
            ensure!(d.profiles.enabled().any(|(_, v)| v == &a), "模拟邮箱已停用");
            d.db.ingest(a, vec![mail]).await??;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Some(row) = s.deliveries.lock().unwrap().get_mut(key) {
            row.recovering = None;
            if result.is_ok() {
                row.update_skipped(&mut Default::default(), Some(token));
            }
        }
        result?;
        refresh(s).await?;
        s.status(Status::Recovered);
        return Ok(Value::Null);
    }
    sync_targets(&d.profiles, Some(key))?;
    let mut deliveries = s.deliveries.lock().unwrap();
    if let Some(token) = token {
        ensure!(owl_app::credentials_available(), "请先解锁邮箱凭据");
        ensure!(
            !deliveries.values().any(|v| v.recovering.is_some()),
            "已有邮件正在补同步，请稍后再试"
        );
        let row = deliveries.get_mut(key).context("请刷新邮箱后重试")?;
        let mail = row
            .skipped
            .iter()
            .find(|m| m.token == token)
            .context("邮件列表已更新，请重新选择")?;
        ensure!(mail.allowed(), "邮件超过 32 MiB，请在邮箱网页版查看");
        row.recovering = Some(token.to_owned());
        s.smart.wake.notify_one();
        Ok(Value::Null)
    } else {
        Ok(json!(
            deliveries
                .get(key)
                .map(|v| v.skipped.as_slice())
                .unwrap_or_default()
        ))
    }
}

/// 取消尚未开始的单封请求，下载中的任务继续由共享停止标志中断。
pub(super) fn cancel_skipped(s: &Session) {
    for row in s.deliveries.lock().unwrap().values_mut() {
        row.recovering = None;
    }
}

impl Session {
    /// 只有已持久化的写回或明确批准的重试能触发，后台还会重新检查权限。
    pub(super) fn queue_writer(&self, owner: String) {
        self.writers.lock().unwrap().insert(owner);
        self.writeback.notify_one();
    }
    /// 账号摘要随状态轮询更新，避免每轮触发列表和编辑表单重建。
    fn receipt(&self, a: &Account, level: &'static str, status: Receipt) {
        let mut all = self.deliveries.lock().unwrap();
        let row = all.entry(a.key()).or_default();
        row.sync_status = Some(status);
        row.sync_level = level;
    }
}

/// 调用方持有邮箱数据锁。只刷新指定邮箱的写回提示，保留收信结果与未核对的其他任务。
pub(super) async fn refresh_link(
    s: &Session,
    db: &store::Store,
    key: String,
    queue_error: Option<bool>,
) {
    let attention = db.link_attention(key.clone()).await;
    let mut rows = s.deliveries.lock().unwrap();
    let row = rows.entry(key).or_default();
    if let Ok(Ok(pending)) = attention {
        row.link_error = pending;
        if let Some(failed) = queue_error {
            row.queue_error = failed;
        }
    } else {
        row.queue_error = true;
    }
}

/// 按现有持久队列逐项联动。取队失败和远端未确认均记录诊断，绝不自动重复本轮提交。
async fn flush_account(s: &Session, index: usize, a: &Account) -> bool {
    let _write = s.smart.write_locks.for_key(&a.key()).lock_owned().await;
    let (db, rt) = {
        let d = s.data.lock().await;
        (d.db.clone(), d.runtime.clone())
    };
    let mut after = 0;
    let mut failed = false;
    let mut queue_error = false;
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
                queue_error = true;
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
    if !s.stop_sync.load(Ordering::Acquire) {
        let d = s.data.lock().await;
        if d.profiles.enabled().any(|(_, current)| current == a)
            && d.profiles.vault.contains_key(&a.key())
        {
            refresh_link(s, &db, a.key(), Some(queue_error)).await;
            if failed || after > 0 {
                s.changed();
            }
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

/// 托盘及工具栏共用全部启用邮箱的刷新入口。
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

/// 所有手动入口在宿主校验范围，实际网络工作由同一个邮箱调度器合并。
pub(super) async fn sync_scoped(
    _app: &AppHandle,
    s: &Session,
    manual: bool,
    key: Option<&str>,
) -> Result<()> {
    let d = s.data.lock().await;
    let targets = sync_targets(&d.profiles, key)?;
    if manual {
        s.smart.request(targets.into_iter().map(|(_, a)| a.key()));
    } else {
        s.smart.changed(false);
    }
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
    /// 已绘制的语言版本，切换语言时即使数量不变也要刷新。
    revision: Option<u64>,
}

impl Badge {
    /// 语言与计数分开缓存，变更时让下一次查询忽略旧数据库版本。
    fn language_changed(&mut self, revision: u64) -> bool {
        let changed = self.revision != Some(revision);
        if changed {
            self.version = None;
        }
        changed
    }
}
/// 非 WebView 的单一角标刷新任务。即使窗口销毁，菜单栏和 Dock 也能继续更新。
async fn badge(app: &AppHandle, cache: &mut Badge) -> Result<()> {
    let s = app.state::<Session>();
    let d = s.data.lock().await;
    let db = d.db.clone();
    let keys: Vec<_> = d.profiles.enabled().map(|(_, a)| a.key()).collect();
    drop(d);
    let prefs = db.desktop_preferences().await??;
    let language = s.language.snapshot();
    let changed = cache.language_changed(language.revision);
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
    if !changed && cache.shown == Some(count) {
        return Ok(());
    }
    cache.shown = Some(count);
    cache.revision = Some(language.revision);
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
            format!(
                "{} · {}",
                Product::CURRENT.name,
                language.locale.tray_unread(count as u64)
            )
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
        let lang = i18n::locale(app);
        if prefs.tasks && !notify(app, lang.notify_tasks(), lang.notify_due(due.len() as u64)) {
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
    let lang = i18n::locale(app);
    alerts::require(
        app,
        lang,
        lang.upgrade_title(),
        lang.upgrade_body(version),
        lang.upgrade_action(),
    )
    .await
}
/// 仅在更新页展示阻塞原因，状态读取不占用锁，也不启动安装。
pub(super) fn update_block(s: &Session) -> Option<i18n::Failure> {
    edit_block(&s.editing, &s.rules_dirty).or_else(|| {
        if s.syncing.load(Ordering::SeqCst) {
            Some(i18n::Failure::UpdateSync)
        } else if s.busy.load(Ordering::SeqCst) {
            Some(i18n::Failure::Busy)
        } else {
            None
        }
    })
}

/// 安装会退出应用，优先提示需用户手动保存的内容。
fn edit_block(editing: &AtomicBool, rules_dirty: &AtomicBool) -> Option<i18n::Failure> {
    if editing.load(Ordering::SeqCst) {
        Some(i18n::Failure::Draft)
    } else if rules_dirty.load(Ordering::SeqCst) {
        Some(i18n::Failure::UpdateSettings)
    } else {
        None
    }
}

/// 版本检查期间状态可能变化。按原有顺序独占写操作和收发同步，失败自动释放已取得的锁。
fn claim_install<'a>(
    busy: &'a AtomicBool,
    syncing: &'a AtomicBool,
    editing: &AtomicBool,
    rules_dirty: &AtomicBool,
) -> Result<(Guard<'a>, Guard<'a>)> {
    let guard = Guard::claim(busy).map_err(|_| i18n::Failure::Busy)?;
    if let Some(reason) = edit_block(editing, rules_dirty) {
        return Err(reason.into());
    }
    let sync = Guard::claim(syncing).map_err(|_| i18n::Failure::UpdateSync)?;
    Ok((guard, sync))
}

/// 检查不自动安装，下载后仍由原升级器校验来源及摘要。
async fn upgrade(app: &AppHandle, s: &Session, install: bool) -> Result<Value> {
    ensure!(!cfg!(debug_assertions) || !install, "开发版不安装正式更新");
    if install && let Some(reason) = update_block(s) {
        return Err(reason.into());
    }
    let update = updates::check().await.map_err(|e| {
        use updates::CheckFailure::*;
        let code = match updates::check_failure(&e) {
            Timeout => i18n::Failure::UpdateTimeout,
            Connect => i18n::Failure::UpdateConnect,
            Request => i18n::Failure::UpdateRequest,
            Unavailable => i18n::Failure::UpdateUnavailable,
            Invalid => i18n::Failure::UpdateInvalid,
        };
        *s.update.lock().unwrap() = Some(Err(code));
        anyhow::Error::new(code)
    })?;
    let version = update.as_ref().map(|u| u.version()).unwrap_or_default();
    *s.update.lock().unwrap() = Some(Ok(version.clone()));
    if let Some(u) = update.filter(|_| install) {
        let (_guard, _sync) = claim_install(&s.busy, &s.syncing, &s.editing, &s.rules_dirty)?;
        confirm_upgrade(app, &version).await?;
        let package = u.download(|_| {}).await?;
        let prepared = tauri::async_runtime::spawn_blocking(move || package.prepare()).await??;
        let _policy = s.policy.write().await;
        // 下载期间仍可浏览设置。若产生未保存的修改，保留编辑现场，不退出应用。
        if let Some(reason) = edit_block(&s.editing, &s.rules_dirty) {
            return Err(reason.into());
        }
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
        let lang = i18n::locale(app);
        ensure!(
            notify(app, lang.notify_test(), lang.notify_received().into()),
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
        let settings = d.db.ai_settings().await??;
        let keys = d
            .profiles
            .enabled()
            .filter(|(_, a)| d.profiles.includes(a))
            .map(|(_, a)| a.key())
            .collect::<Vec<_>>();
        ensure!(!keys.is_empty(), "请先选择已启用的邮箱");
        let lang = i18n::locale(app);
        let scope = api::mailbox_scope(lang, &d.profiles, keys.iter().map(String::as_str));
        ensure!(
            settings.automation.enabled.iter().any(|id| !matches!(
                id,
                ai::RuleId::Daily | ai::RuleId::Weekly | ai::RuleId::Retry | ai::RuleId::Confirm
            )),
            "请先启用收件规则"
        );
        drop(d);
        alerts::confirm(
            app,
            lang,
            lang.workflow_backfill(),
            lang.workflow_backfill_body(&scope),
            lang.workflow_start(),
            false,
        )
        .await?;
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
                smart::run(app).await;
                return;
            }
            if job == "update" && !cfg!(debug_assertions) {
                updates::maintain_installation();
            }
            if job == "update" {
                tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            }
            // 启动与持续操作期间让路，空闲再检查维护策略。定时任务和提醒独立调度。
            if job == "storage" {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
            loop {
                let seconds = match job {
                    "storage" => {
                        if s.smart.maintenance_idle()
                            && !s.preferences.load(Ordering::Acquire)
                            && !s.protected()
                            && !s.syncing.load(Ordering::SeqCst)
                        {
                            let db = s.data.lock().await.db.clone();
                            if matches!(db.maintain_storage(false).await, Ok(Ok(true))) {
                                s.changed();
                            }
                            3600
                        } else {
                            60
                        }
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
    /// 不访问系统托盘。验证语言变化使计数缓存失效，角标开关与上次计数不变。
    #[test]
    fn language_invalidates_badge_without_new_mail() {
        let mut cache = Badge {
            revision: Some(1),
            version: Some(9),
            shown: Some(7),
            ..Default::default()
        };
        assert!(!cache.language_changed(1));
        assert_eq!(cache.version, Some(9));
        assert!(cache.language_changed(2));
        assert_eq!(cache.version, None);
        assert_eq!(cache.shown, Some(7));
        assert_eq!(i18n::Locale::DEFAULT.tray_unread(7), "7 封未读");
        assert_eq!(
            i18n::Locale::parse("en").unwrap().tray_unread(7),
            "7 unread"
        );
    }
    /// 不启动安装器。检查草稿、设置和并发同步分别阻止安装，失败或取消不遗留锁。
    #[test]
    fn install_guards_release_without_dismissing_feedback() -> Result<()> {
        let busy = AtomicBool::new(false);
        let syncing = AtomicBool::new(false);
        let draft = AtomicBool::new(false);
        let dirty = AtomicBool::new(false);
        let claim = || claim_install(&busy, &syncing, &draft, &dirty);
        for (flag, expected) in [
            (&draft, "error.draft"),
            (&dirty, "error.updateSettings"),
            (&syncing, "error.updateSync"),
            (&busy, "error.busy"),
        ] {
            let in_progress = Guard::claim(flag)?;
            let reason = claim().err().expect("应拒绝并发安装");
            assert_eq!(
                json!(reason.downcast_ref::<i18n::Failure>().unwrap()),
                expected
            );
            assert!(flag.load(Ordering::SeqCst));
            drop(in_progress);
            let held = claim()?;
            assert!(Guard::claim(&syncing).is_err());
            assert!(claim().is_err());
            drop(held);
            assert!(!busy.load(Ordering::SeqCst) && !syncing.load(Ordering::SeqCst));
        }
        Ok(())
    }

    /// 心跳不发送信封。空闲、失败或其他目录刷新不能使用户选中的遗漏消失。
    #[cfg(debug_assertions)]
    #[test]
    fn skipped_visibility_and_recovery() {
        use owl_app::sync::{Skipped, SyncInfo};
        let mut row = Delivery::default();
        let mail = Skipped::sample();
        let mut sent = Skipped::sample();
        sent.sent = true;
        sent.folder = Folder::Sent;
        let mut info = SyncInfo::default();
        info.scanned = [true, true];
        info.pending = vec![mail.clone(), sent.clone()];
        row.update_skipped(&mut info, None);
        row.sync_status = Some(Receipt::Synced {
            time: "11:12".into(),
            added: 3,
            skipped: 2,
            sandbox: false,
            folder_error: Some("未找到已发送文件夹"),
            reasons: vec![(SkipReason::Large, 1), (SkipReason::Parse, 1)],
        });
        row.link_error = true;
        let pulse = row.view(i18n::Locale::parse("en").unwrap());
        let zh = row.view(i18n::Locale::DEFAULT);
        assert!(zh["syncStatus"].as_str().unwrap().contains("跳过 2 封"));
        assert!(
            pulse["syncStatus"]
                .as_str()
                .unwrap()
                .contains("Sent folder not found")
        );
        assert!(pulse["linkError"].as_str().unwrap().contains("Execution"));
        assert!(!pulse.to_string().contains("private-address"));
        assert_eq!(pulse["skippedCount"], 2);
        assert!(pulse.get("skipped").is_none() && !pulse.to_string().contains("example.invalid"));
        let version = row.skipped_version;
        row.update_skipped(&mut SyncInfo::default(), None);
        info.scanned = [true, false];
        info.pending = vec![Skipped::sample()];
        row.update_skipped(&mut info, None);
        assert_eq!(row.skipped_count, 2);
        info.skipped = 1;
        row.update_skipped(&mut info, Some(&mail.token));
        assert_eq!(row.skipped_count, 2);
        assert_eq!(row.skipped_version, version);
        row.update_skipped(&mut SyncInfo::default(), Some(&mail.token));
        assert_eq!(row.skipped_version, version + 1);
        assert_eq!(row.skipped_count, 1);
        assert_eq!(row.skipped[0].token, sent.token);
        info.scanned = [false, true];
        row.update_skipped(&mut info, None);
        assert_eq!(row.skipped_count, 0);
    }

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
        // 禁止单次批准跨越不同语言版本的请求。
        second.generation = Some(ai::Output::parse("en").unwrap().generation());
        assert!(pick(second.clone()).is_err());
        second.generation = ticket.generation;
        second.owner = "other".into();
        assert!(pick(second.clone()).is_err());
        second.owner = ticket.owner.clone();
        second.uses_model = !ticket.uses_model;
        assert!(pick(second).is_err());
    }
}
