//! 每个邮箱独立计时；后台监听不占用下载名额、同步锁或 WebView。@author Andersen
mod folders;
mod health;
use super::*;
use health::{Compatibility, Health};
use owl_app::{
    network::Route,
    store::{diagnostics::Event, modules::ModulePreferences},
    sync::{self, Connection, Interrupt},
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant, SystemTime},
};
use tokio::task::JoinHandle;

/// 同时执行的收信批次上限，每批仍受原单信及总字节限制。
const PARALLEL: usize = 3;
/// 含 IDLE 在内保留的连接上限；额外邮箱按需短连。
const RETAIN: usize = 8;
/// 智能模式最长五分钟重新校准收件箱，早于 IDLE 的续期间隔。
const RECONCILE: u64 = 300;
/// 非敏感同步偏好的命名空间。
const MODULE: &str = "owl.delivery";

/// 互斥调度选项。固定间隔单位为分钟，手动模式不建立后台连接。
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq, Clone, Copy, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Mode {
    /// 优先实时监听。
    #[default]
    Smart,
    /// 一分钟。
    #[serde(rename = "1")]
    One,
    /// 三分钟。
    #[serde(rename = "3")]
    Three,
    /// 五分钟。
    #[serde(rename = "5")]
    Five,
    /// 十五分钟。
    #[serde(rename = "15")]
    Fifteen,
    /// 三十分钟。
    #[serde(rename = "30")]
    Thirty,
    /// 仅手动刷新。
    Manual,
}
impl Mode {
    /// 固定模式的最短自动检查间隔（秒）。智能模式自行调节，手动模式不自动检查。
    fn minimum(self) -> u64 {
        match self {
            Self::Smart => 0,
            Self::One => 60,
            Self::Three => 180,
            Self::Five => 300,
            Self::Fifteen => 900,
            Self::Thirty => 1800,
            Self::Manual => u64::MAX,
        }
    }
}
/// 设置同步至原生调度器。后台偏好与是否保留托盘相互独立。
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Preferences {
    /// 收信频率。
    mode: Mode,
    /// 允许在应用退到后台时接收。
    background: bool,
    /// 联网和唤醒补偿。
    reconnect: bool,
    /// 用户手动刷新后的短时加速。
    boost: bool,
    /// 使用电池时减少轮询。
    conserve: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Smart,
            background: true,
            reconnect: true,
            boost: true,
            conserve: true,
        }
    }
}
/// 开发版只使用已注册离线账号展示示例，不加入调度、不写真实诊断和通知。
#[cfg(debug_assertions)]
pub(crate) async fn preview(s: &Session, key: &str, recovered: bool) -> Result<Value> {
    let data = s.data.lock().await;
    ensure!(
        data.product.identifier == Product::DEVELOPMENT.identifier,
        "仅开发版提供示例"
    );
    let (_, a) = data
        .profiles
        .enabled()
        .find(|(_, a)| a.key() == key && owl_app::mail::simulated(a))
        .context("无可用示例")?;
    let mode = s.smart.mode(key).unwrap_or(s.smart.prefs().mode);
    let work = a.email == "work@example.com";
    let now = chrono::Local::now().timestamp();
    let (reception, next, probe) = match mode {
        Mode::Smart if work && !recovered => ("fallback", Some(now + 60), Some(now + 86400)),
        Mode::Smart => ("live", None, None),
        Mode::Manual => ("manual", None, None),
        mode => ("fixed", Some(now + mode.minimum() as i64), None),
    };
    let event = match reception {
        "fallback" => Event::SyncProbe,
        "live" => Event::SyncLive,
        _ => Event::Manual,
    };
    let detail = event.detail();
    Ok(
        json!({"reception":reception,"lastSuccess":now,"nextCheck":next,"nextLive":probe,"liveState":probe.map(|_|"compatible"),
      "logs":[{"id":1,"at":now,"title":detail.title,"code":detail.code,"detail":format!("离线示例 · {} · {}",detail.code,detail.help)}]}),
    )
}

/// 主窗口心跳只提供活动类别，不读取操作内容。
#[derive(Default, Copy, Clone)]
struct Activity {
    /// 窗口可见且有焦点。
    focused: bool,
    /// 当前在查看收件箱。
    inbox: bool,
    /// 上次键盘或指针操作。
    last: Option<Instant>,
    /// 前台切换或账号范围改变。
    focus_event: bool,
}
/// 调度器输入只保存待刷新的邮箱键。合并重复请求，禁止从前端指定服务器。
#[derive(Default)]
struct Input {
    /// 仅账户配置变更时重新复制快照。
    changed: bool,
    /// 生效的策略。
    prefs: Preferences,
    /// 账号级配置只在写入时复制，旧数据默认跟随全局。
    overrides: Arc<HashMap<String, Mode>>,
    /// 附加目录按邮箱和授权版本隔离。
    folders: HashMap<String, sync::FolderSelection>,
    /// 具有当前授权的手动请求。
    requests: HashSet<String>,
    /// 用户请求重新探测的目标及会话号，切换授权后旧请求失效。
    probes: HashMap<String, u64>,
    /// 最近的窗口状态。
    activity: Activity,
}
/// 按邮箱隔离同类操作。表中仅保留弱引用，等待网络时不占用表锁。
#[derive(Default)]
pub(crate) struct MailboxLocks {
    /// 只使用内部邮箱键，后续分配时清理已释放的项。
    active: std::sync::Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
}

impl MailboxLocks {
    /// 后台任务在读取邮箱配置之前排队，避免持有账户锁等待。
    pub(crate) fn for_key(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut active = self.active.lock().unwrap();
        if let Some(lock) = active.get(key).and_then(std::sync::Weak::upgrade) {
            return lock;
        }
        active.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        active.insert(key.to_owned(), Arc::downgrade(&lock));
        lock
    }

    /// 设置命令可能持有账户锁，发生竞争时立即返回，避免反向等待。
    pub(crate) fn try_edit(&self, key: &str) -> Result<tokio::sync::OwnedMutexGuard<()>> {
        self.for_key(key)
            .try_lock_owned()
            .map_err(|_| i18n::Failure::Busy.into())
    }
}

/// 桌面命令的非阻塞入口。
#[derive(Default)]
pub(crate) struct Control {
    /// 同一邮箱的写回与人工结束、重试互斥。
    pub(crate) write_locks: MailboxLocks,
    /// 附加目录的授权只与读取该范围的任务互斥。
    folder_locks: MailboxLocks,
    /// 不跨 await 持有。
    input: std::sync::Mutex<Input>,
    /// 合并状态变化和新请求。
    pub(crate) wake: tokio::sync::Notify,
}
impl Control {
    /// 从旧数据库首次启动时启用智能模式。损坏配置保守停用自动请求。
    pub(crate) async fn load(db: &store::Store) -> Self {
        let prefs = ModulePreferences::new(db, MODULE)
            .unwrap()
            .load::<Preferences>()
            .await;
        let overrides = ModulePreferences::new(db, "owl.delivery.accounts")
            .unwrap()
            .load()
            .await;
        // 任一配置损坏都不能意外启动用户明确设置为手动的邮箱。
        let (prefs, overrides) = match (prefs, overrides) {
            (Ok(p), Ok(m)) => (p.unwrap_or_default(), m.unwrap_or_default()),
            _ => (
                Preferences {
                    mode: Mode::Manual,
                    ..Default::default()
                },
                HashMap::new(),
            ),
        };
        Self {
            input: std::sync::Mutex::new(Input {
                prefs,
                overrides: Arc::new(overrides),
                folders: folders::load(db).await,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    /// 只向界面提供已保存的同步偏好。
    pub(crate) fn prefs(&self) -> Preferences {
        self.input.lock().unwrap().prefs
    }
    /// 只返回当前邮箱的覆盖策略。
    pub(crate) fn mode(&self, key: &str) -> Option<Mode> {
        self.input
            .lock()
            .unwrap()
            .overrides
            .get(&ModulePreferences::scope(key))
            .copied()
    }
    /// 由设置策略锁串行调用。仅接受本机现有邮箱，清除已移除账号的偏好。
    pub(crate) async fn override_mode(
        &self,
        db: &store::Store,
        profiles: &Profiles,
        key: &str,
        mode: Option<Mode>,
    ) -> Result<()> {
        let valid: HashSet<_> = profiles
            .accounts
            .iter()
            .map(|a| ModulePreferences::scope(&a.key()))
            .collect();
        let mut map = (*self.input.lock().unwrap().overrides).clone();
        map.retain(|k, _| valid.contains(k));
        if !key.is_empty() {
            ensure!(
                profiles.enabled().any(|(_, a)| a.key() == key),
                "邮箱已停用或移除"
            );
            let id = ModulePreferences::scope(key);
            if let Some(mode) = mode {
                map.insert(id, mode);
            } else {
                map.remove(&id);
            }
        }
        if map != *self.input.lock().unwrap().overrides {
            ModulePreferences::new(db, "owl.delivery.accounts")?
                .save(map.clone())
                .await?;
            let mut input = self.input.lock().unwrap();
            input.overrides = Arc::new(map);
            input.changed = true;
            self.wake.notify_one();
        }
        Ok(())
    }
    /// 写入成功后才通知各邮箱应用偏好。
    pub(crate) async fn save(&self, db: &store::Store, value: Preferences) -> Result<()> {
        ModulePreferences::new(db, MODULE)?.save(value).await?;
        self.input.lock().unwrap().prefs = value;
        self.wake.notify_one();
        Ok(())
    }
    /// 复用心跳中的交互时间，仅用于低优先级存储维护，不改变收信节奏。
    pub(crate) fn maintenance_idle(&self) -> bool {
        let activity = self.input.lock().unwrap().activity;
        !activity.focused || age(Instant::now(), activity.last) >= 60
    }
    /// 复用现有心跳，不增加前端定时器。
    pub(crate) fn activity(&self, focused: bool, inbox: bool, active: bool) {
        let mut input = self.input.lock().unwrap();
        let a = &mut input.activity;
        a.inbox = inbox;
        if active || (focused && !a.focused) {
            a.last = Some(Instant::now())
        }
        if a.focused != focused {
            a.focused = focused;
            a.focus_event |= focused;
            self.wake.notify_one();
        }
    }
    /// 切换范围时按最新账号快照决定哪些邮箱需要检查。
    pub(crate) fn changed(&self, switched: bool) {
        let mut input = self.input.lock().unwrap();
        input.activity.focus_event |= switched;
        input.changed = true;
        self.wake.notify_one();
    }
    /// 批量刷新在进入队列前已经核过账号权限。
    pub(super) fn request(&self, keys: impl Iterator<Item = String>) {
        self.input.lock().unwrap().requests.extend(keys);
        self.wake.notify_one();
    }
    /// 仅重新检测已启用且处于智能模式的目标，不接收服务器地址。
    pub(crate) async fn recheck(&self, s: &Session, key: &str) -> Result<()> {
        let data = s.data.lock().await;
        sync_targets(&data.profiles, Some(key))?;
        let session = {
            let rows = s.deliveries.lock().unwrap();
            let row = rows.get(key).context("请等待首次收信完成")?;
            ensure!(
                !row.probe_cooldown
                    && row.live_state.is_some()
                    && matches!(row.reception, "fallback" | "poll" | "waiting"),
                "当前无法重新检测"
            );
            row.session
        };
        let mut input = self.input.lock().unwrap();
        ensure!(
            input
                .overrides
                .get(&ModulePreferences::scope(key))
                .copied()
                .unwrap_or(input.prefs.mode)
                == Mode::Smart,
            "请先启用智能同步"
        );
        input.probes.insert(key.into(), session);
        self.wake.notify_one();
        Ok(())
    }
    /// 仅取消等待中的用户请求，执行中的任务沿用共享停止标志。
    pub(crate) fn cancel(&self) {
        let mut input = self.input.lock().unwrap();
        input.probes.clear();
        input.requests.clear();
        self.wake.notify_one();
    }
}

/// 智能模式按用户意图短时加速；电池及后台降低空转。单位秒。
fn interval(
    p: Preferences,
    a: Activity,
    visible: bool,
    boost: Option<u64>,
    power: bool,
    quiet: bool,
) -> u64 {
    match p.mode {
        Mode::Smart => {
            if p.boost
                && let Some(seconds) = boost
                && seconds < 180
            {
                return match seconds {
                    0..30 => 5,
                    30..90 => 10,
                    _ => 15,
                };
            }
            let seconds = if quiet {
                300
            } else if !a.focused || !visible {
                120
            } else if a.inbox {
                20
            } else {
                45
            };
            if power && p.conserve {
                (seconds * 2).min(300)
            } else {
                seconds
            }
        }
        mode => mode.minimum(),
    }
}

/// 每轮仅返回当前连接及非敏感汇总，不积压邮件正文。
struct Done {
    /// 只有无连接错误时才可放回缓存。
    discard: Option<(&'static str, &'static str)>,
    /// 服务器已确认且实际新增的记录数。
    added: usize,
    /// 实际读取失败才产生部分同步告警，限额内的跳过只展示原因。
    sync_warning: bool,
    /// 邮件列表是否变化。
    changed: bool,
    /// 扫描仅接收原入库路径允许的键。
    items: Vec<(String, String)>,
    /// 下载成功后可复用的连接。
    connection: Connection,
    /// 部分邮件未能解析或规则运行失败。
    warning: bool,
    /// 仅实际新增的收件终止短时等待。
    arrived: bool,
}
/// 正在运行的下载。
struct Running {
    /// 本次检查是否沿用了上一次收信的连接。
    reused: bool,
    /// 单封请求完成或失败均释放手动授权。
    recovery: bool,
    /// 仅常驻名额内复用。
    keep: bool,
    /// 断开请求首先禁止回收连接，等待任务结束后才释放名额。
    discard: bool,
    /// 异步处理句柄。
    job: JoinHandle<Result<Done>>,
    /// 是否包含已发送和写回。
    full: bool,
    /// 手动检查需要明确完成反馈。
    manual: bool,
}
/// 只有探测与监听均正常结束才归还连接，失败只上报阶段和固定原因。
type ListenResult = Result<(Connection, bool), (Event, &'static str)>;
/// 已进入等待或正握手的 IDLE。中止时主动关闭套接字，不依赖线程超时。
struct Listener {
    /// 返回连接、是否有服务器消息。
    job: JoinHandle<ListenResult>,
    /// 仅在服务端确认 IDLE 后展示实时状态。
    ready: Arc<AtomicBool>,
    /// 强制结束等待。
    interrupt: Interrupt,
    /// 本机主动中断不计入连接失败。
    stopping: bool,
}
impl Listener {
    /// 只关闭本任务的套接字。
    fn stop(&mut self) {
        self.stopping = true;
        self.interrupt.stop()
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if !self.job.is_finished() {
            self.stop()
        }
    }
}
/// 每个邮箱的独立时钟。仅调度任务持有，收信与监听互斥。
struct Slot {
    /// 当前身份专属的重试、日志与兼容状态。
    health: Health,
    /// 服务器及账号身份。
    account: Account,
    /// 授权引用，不含密码。
    id: String,
    /// 当前路由配置。
    route: Option<Route>,
    /// 等待复用的只读连接。
    cached: Option<Connection>,
    /// 正在监听的连接。
    idle: Option<Listener>,
    /// 正在收信的任务。
    running: Option<Running>,
    /// 合并手动请求。
    manual: bool,
    /// 首次同步及重连需要完整校准。
    force: bool,
    /// 上次收件检查。
    last: Option<Instant>,
    /// 上次收件箱完整校准。
    full: Option<Instant>,
    /// 用户等待收信的起点。
    boost: Option<Instant>,
    /// 当前重试次数。
    failures: usize,
    /// 暂停至用户重新授权。
    rejected: bool,
    /// IDLE 失败或短时高频唤醒后暂时只轮询。
    fallback: Option<Instant>,
    /// 回退后只在服务器重新确认监听时记录一次恢复。
    awaiting_live: bool,
    /// 短时连续唤醒计数。
    burst: u8,
    /// 已收到服务器变更提示。
    dirty: bool,
    /// 账号、凭据或路由已变更，旧任务结果不可用于新配置。
    stale: bool,
}
impl Slot {
    /// 单个邮箱临时使用独立短连接。已成功的收信不重做，其他邮箱仍可保持监听。
    fn fall_back(&mut self, now: Instant) {
        self.cached = None;
        self.fallback = Some(now + Duration::from_secs(RECONCILE));
        self.awaiting_live = true;
        self.boost = None;
        self.dirty = false;
        self.burst = 0;
    }
    /// 只给仍匹配原账号和凭据的邮箱记录脱敏故障，不记录地址、服务器或响应原文。
    async fn report(&mut self, s: &Session, event: Event, cause: &'static str) {
        let phase = match event {
            Event::SyncProbe => "能力探测（CAPABILITY）",
            Event::SyncIdle => "实时监听",
            Event::SyncLive => "恢复实时接收",
            _ => "检查收件箱",
        };
        self.record(s, event, phase, cause).await;
    }
    /// 新账号不继承同名旧授权的连接。
    fn new(a: &Account, id: &str, route: Option<Route>) -> Self {
        Self {
            health: Health::new(a, id, &route),
            account: a.clone(),
            id: id.into(),
            route,
            cached: None,
            idle: None,
            running: None,
            manual: false,
            force: true,
            last: None,
            full: None,
            boost: None,
            failures: 0,
            rejected: false,
            fallback: None,
            awaiting_live: false,
            burst: 0,
            dirty: false,
            stale: false,
        }
    }
    /// 退出旧监听；在后台线程结束前仍计入总量。
    fn disconnect(&mut self) {
        self.cached = None;
        if let Some(listener) = self.idle.as_mut() {
            listener.stop()
        }
        // 暂停后台收信或唤醒时仍需处理在途请求的失败，避免下一次进入前台立即重登。
        if let Some(run) = self.running.as_mut() {
            run.discard = true;
        }
    }
    /// 收信失败即退出验证码加速。明确的登录拒绝只允许重新授权或手动再试。
    fn failed(&mut self, error: &anyhow::Error) {
        self.boost = None;
        self.failures = self.failures.saturating_add(1);
        self.health.failure(error);
        self.rejected = error.is::<sync::Rejected>()
            || error.chain().any(|source| {
                let message = source.to_string();
                message.contains("重新授权") || message.contains("重新登录")
            });
    }
    /// 调度与界面共用上次完成时间计算剩余秒数，联网、唤醒或切换窗口不清空退避。
    fn retry_remaining(&self, now: Instant, mode: Mode) -> u64 {
        let delay = match self.failures {
            0 => return 0,
            1 => 30,
            2 => 60,
            3 => 120,
            _ => 300,
        };
        delay
            .max(if self.health.limited { 300 } else { 0 })
            .max(mode.minimum())
            .saturating_sub(age(now, self.last))
    }
    /// 仅在当前邮箱无任务、未退避时根据上次完成时间判断。
    fn due(&self, now: Instant, mode: Mode, period: u64, focus: bool) -> bool {
        if self.running.is_some() || self.idle.is_some() {
            return false;
        }
        if self.health.limited && self.retry_remaining(now, Mode::Smart) > 0 {
            return false;
        }
        if self.manual {
            return true;
        }
        if self.rejected || self.health.offline || mode == Mode::Manual {
            return false;
        }
        if self.failures > 0 {
            return self.health.compensate || self.retry_remaining(now, mode) == 0;
        }
        let elapsed = age(now, self.last);
        if mode == Mode::Smart && self.fallback.is_some() {
            return (self.dirty && elapsed >= 1)
                || self.health.compensate
                || elapsed >= period.max(60);
        }
        self.force
            || (self.dirty && elapsed >= 1)
            || elapsed >= period
            || (mode == Mode::Smart && focus && elapsed >= 5)
    }
    /// 监听在五分钟校准前退出；任何连接等待都不占用同步锁。
    fn listen(&mut self, now: Instant, app: AppHandle) -> Result<()> {
        let mut c = self.cached.take().context("未连接")?;
        let interrupt = c.interrupt()?;
        let ready = Arc::new(AtomicBool::new(false));
        let flag = ready.clone();
        let timeout = Duration::from_secs(RECONCILE.saturating_sub(age(now, self.full)).max(1));
        let job = tokio::task::spawn_blocking(move || {
            let result = c
                .probe_idle()
                .map_err(|e| {
                    (
                        Event::SyncProbe,
                        sync::sync_reason(&e).unwrap_or("能力探测未完成"),
                    )
                })
                .and_then(|supported| {
                    if !supported {
                        return Ok(false);
                    }
                    c.wait(timeout, || flag.store(true, Ordering::Release))
                        .map_err(|e| {
                            (
                                Event::SyncIdle,
                                sync::sync_reason(&e).unwrap_or("监听未完成"),
                            )
                        })
                });
            app.state::<Session>().smart.wake.notify_one();
            result.map(|changed| (c, changed))
        });
        self.idle = Some(Listener {
            job,
            ready,
            interrupt,
            stopping: false,
        });
        Ok(())
    }
    /// 仅消费已结束的监听。断线后先用短周期轮询，再重新探测。
    async fn collect_idle(&mut self, now: Instant) -> Option<(Event, &'static str)> {
        if !self.idle.as_ref().is_some_and(|v| v.job.is_finished()) {
            return None;
        }
        let mut listener = self.idle.take().unwrap();
        let result = (&mut listener.job).await;
        if listener.stopping {
            return None;
        }
        let failure = match result {
            Ok(Ok((connection, changed))) => {
                let supported = connection.can_listen();
                self.cached = Some(connection);
                if !supported {
                    self.health.polling(now);
                    self.awaiting_live = true;
                    return None;
                }
                self.dirty = changed;
                self.force = !changed;
                self.health.fast = changed && !self.manual && age(now, self.last) < 5;
                return None;
            }
            Ok(Err(issue)) => issue,
            Err(_) => (Event::SyncIdle, "监听任务异常退出"),
        };
        self.fallback_for(now, failure.0, failure.1);
        // DONE 失败时可能已有新信通知，保留一次短连检查，避免丢失最后一次唤醒。
        self.dirty = failure.0 == Event::SyncIdle;
        Some(failure)
    }
}
/// 未执行过的任务立即可用。
fn age(now: Instant, then: Option<Instant>) -> u64 {
    then.map_or(u64::MAX, |v| now.saturating_duration_since(v).as_secs())
}

/// 网络任务按现有收信权限执行；只通知数据库实际新增且允许展示的未读收件。
async fn fetch(
    app: AppHandle,
    index: usize,
    mut request: sync::Check,
    connection: Option<Connection>,
) -> Result<Done> {
    let s = app.state::<Session>();
    let a = request.account.clone();
    let full = request.full;
    let selected = request.selected.as_ref().map(|m| m.token.clone());
    let credential = request.credential.clone();
    // 调度后到取锁前可能已取消勾选，实际下载前再读取授权范围。
    let _folders = if full || selected.is_some() {
        let guard = s.smart.folder_locks.for_key(&a.key()).lock_owned().await;
        request.folders = s.smart.folders(&a.key(), &credential);
        Some(guard)
    } else {
        None
    };
    let (db, rt) = {
        let d = s.data.lock().await;
        ensure!(
            d.profiles.enabled().any(|(_, v)| v == &a)
                && d.profiles.vault.get(&a.key()) == Some(&request.credential),
            "收信配置已更新"
        );
        (d.db.clone(), d.runtime.clone())
    };
    let mut warning = false;
    if full {
        s.writers.lock().unwrap().remove(&a.key());
        warning = flush_account(&s, index, &a).await;
    }
    let (incoming, mut info, connection) =
        sync::check(db.clone(), rt, request, s.stop_sync.clone(), connection).await?;
    let sync_warning = info.needs_attention();
    warning |= sync_warning;
    let enabled = {
        let mut d = s.data.lock().await;
        // 跨夹后立即清除本邮箱旧详情，避免下一次界面刷新之前沿用原分类和远程内容权限。
        if info.reconciled {
            let owner = a.key();
            d.mails.retain(|mail| mail.owner != owner);
        }
        let enabled = d.profiles.enabled().any(|(_, current)| current == &a)
            && d.profiles.vault.get(&a.key()) == Some(&credential);
        if enabled {
            let mut rows = s.deliveries.lock().unwrap();
            let row = rows.entry(a.key()).or_default();
            if full {
                row.record_folders(&mut info);
            }
            row.update_skipped(&mut info, selected.as_deref());
        }
        enabled
    };
    let first = s.imported.lock().unwrap().insert(a.key());
    let count = incoming_count(
        &incoming,
        info.initial && (first || selected.is_some()),
        enabled,
    );
    if count > 0 && matches!(db.desktop_preferences().await,Ok(Ok(p)) if p.mail) {
        let lang = s.language.snapshot().locale;
        notify(&app, lang.notify_mail(), lang.notify_incoming(count as u64));
    }
    if enabled {
        let now = chrono::Local::now().format("%H:%M").to_string();
        let result = if info.obsolete {
            warning = true;
            Receipt::Obsolete(now)
        } else if selected.is_some() && !info.partial() {
            Receipt::Recovered(now)
        } else {
            Receipt::Synced {
                time: now,
                added: incoming.len() as u64,
                sandbox: info.sandbox_unavailable(),
                folder_error: info.junk_hint().or(info.sent_hint()).or(info.extra_hint()),
                skipped: info.skipped as u64,
                reasons: info.skip_reasons().collect(),
            }
        };
        s.receipt(
            &a,
            if sync_warning || info.obsolete {
                "warning"
            } else {
                "ok"
            },
            result,
        );
    }
    let added = incoming.len();
    let arrived = incoming.iter().any(|m| m.folder == Folder::Inbox);
    let changed = info.reconciled || !incoming.is_empty();
    let items = incoming
        .into_iter()
        .filter(|m| m.can_scan())
        .map(|m| (m.owner, m.id))
        .collect();
    Ok(Done {
        discard: info.discard,
        added,
        sync_warning,
        connection,
        warning,
        arrived,
        changed,
        items,
    })
}

/// 同一邮箱仅一个收信任务；规则串行运行，执行模型期间释放下载名额。
#[derive(Default)]
struct Processing {
    /// 既有工作流使用的邮件复合键。
    items: Vec<(String, String)>,
    /// 新邮件、目录或已读状态变化时刷新可见列表。
    changed: bool,
    /// 当前工作流任务。
    task: Option<JoinHandle<Result<()>>>,
}
impl Processing {
    /// 同时返回的增量合并成一批，不因取消或断线丢弃已入库的任务。
    async fn pump(&mut self, app: &AppHandle, s: &Session) {
        if self.changed {
            self.changed = false;
            if refresh(s).await.is_err() {
                s.status(Status::Sync(SyncStatus::ListFailed))
            }
        }
        if self.task.as_ref().is_some_and(|j| j.is_finished())
            && !matches!(self.task.take().unwrap().await, Ok(Ok(())))
        {
            s.status(Status::Sync(SyncStatus::RulesFailed))
        }
        if self.task.is_none() && !self.items.is_empty() {
            let handle = app.clone();
            let items = std::mem::take(&mut self.items);
            self.task = Some(tokio::spawn(async move {
                let session = handle.state::<Session>();
                workflow(&session, "incoming", &Value::Null, items).await?;
                Ok(())
            }));
        }
    }
}

impl Slot {
    /// 完成处理与下一轮调度分开，防止其他邮箱的超时阻塞成功结果。
    async fn collect(&mut self, s: &Session, now: Instant, processing: &mut Processing) {
        if let Some((event, cause)) = self.collect_idle(now).await {
            self.report(s, event, cause).await;
        } else if self.awaiting_live
            && self.idle.as_ref().is_some_and(|listener| {
                !listener.stopping && listener.ready.load(Ordering::Acquire)
            })
        {
            self.awaiting_live = false;
            self.health.restored();
            self.report(s, Event::SyncLive, "服务器已确认 IDLE").await;
        }
        if !self.running.as_ref().is_some_and(|v| v.job.is_finished()) {
            return;
        }
        let run = self.running.take().unwrap();
        if run.recovery
            && let Some(row) = s.deliveries.lock().unwrap().get_mut(&self.account.key())
        {
            row.recovering = None;
        }
        self.last = Some(now);
        let result = run.job.await.map_err(anyhow::Error::from).and_then(|v| v);
        let cancelled = s.stop_sync.load(Ordering::Acquire);
        let stale = std::mem::take(&mut self.stale);
        let mut warning = false;
        match result {
            Ok(done) => {
                processing.changed |= done.changed;
                processing.items.extend(done.items);
                warning = done.warning;
                if !stale && !cancelled {
                    let recovered = self.failures > 0;
                    self.health.added = Some(done.added);
                    if run.full && !done.sync_warning {
                        self.health.completed_full();
                    }
                    self.cached = (run.keep && !run.discard && done.discard.is_none())
                        .then_some(done.connection);
                    if !run.recovery {
                        self.health.success();
                    }

                    self.failures = 0;
                    self.rejected = false;
                    if run.full {
                        self.full = Some(now)
                    }
                    if recovered && !run.recovery {
                        self.report(s, Event::SyncRecovered, "增量检查成功").await;
                    }
                    let empty_burst = self.empty_wake(done.arrived, run.manual);
                    if let Some((phase, cause)) = done.discard {
                        if run.keep && !run.discard {
                            self.fallback_for(now, Event::SyncOptional, cause);
                        }
                        self.record(s, Event::SyncOptional, phase, cause).await;
                    } else if empty_burst && run.keep && !run.discard {
                        let cause = "服务器连续快速唤醒监听";
                        self.fallback_for(now, Event::SyncIdle, cause);
                        self.report(s, Event::SyncIdle, cause).await;
                    } else if done.sync_warning {
                        self.report(s, Event::Partial, "部分邮件或文件夹未完成")
                            .await;
                    } else if run.manual {
                        self.report(
                            s,
                            Event::Manual,
                            if run.recovery {
                                "单封补收完成"
                            } else {
                                "增量检查成功"
                            },
                        )
                        .await;
                    }
                    if done.arrived {
                        self.boost = None
                    }
                }
            }
            Err(e) if !cancelled && !stale => {
                self.failed(&e);
                let cause = sync::sync_reason(&e).unwrap_or({
                    if self.rejected {
                        "需要重新授权"
                    } else {
                        "收件操作未完成"
                    }
                });
                let event = if !self.rejected
                    && !self.health.limited
                    && run.keep
                    && !run.discard
                    && (run.reused || e.is::<tokio::task::JoinError>())
                {
                    let event = if run.reused {
                        Event::SyncReuse
                    } else {
                        Event::SyncWorker
                    };
                    self.fallback_for(now, event, cause);
                    event
                } else {
                    Event::Receive
                };
                let phase = if self.rejected || self.health.limited {
                    "登录"
                } else if run.recovery {
                    "补收邮件"
                } else {
                    "检查收件箱"
                };
                self.record(s, event, phase, cause).await;
                s.receipt(
                    &self.account,
                    "error",
                    if self.health.disabled {
                        Receipt::Disabled
                    } else if self.rejected {
                        Receipt::Rejected
                    } else {
                        Receipt::Failed(chrono::Local::now().format("%H:%M").to_string())
                    },
                );
                warning = true;
            }
            Err(_) => {}
        }
        if cancelled {
            s.receipt(&self.account, "ok", Receipt::Cancelled);
        } else if run.manual && !stale {
            s.status(Status::Sync(if warning {
                SyncStatus::Partial
            } else {
                SyncStatus::Complete
            }));
        }
    }
    /// 发布显示状态，倒计时使用秒，不包含凭据、服务器、网络信息。
    fn status(&self, now: Instant, auto: bool, mode: Mode) -> (&'static str, Option<u64>) {
        if self.running.is_some() {
            return ("checking", None);
        }
        if self.health.limited && self.retry_remaining(now, Mode::Smart) > 0 {
            return ("limited", Some(self.retry_remaining(now, Mode::Smart)));
        }
        if self.manual {
            return ("queued", None);
        }
        if self.rejected {
            return (
                if self.health.disabled {
                    "disabled"
                } else {
                    "login"
                },
                None,
            );
        }
        if mode == Mode::Manual {
            return ("manual", None);
        }
        if !auto {
            return ("paused", None);
        }
        if self.health.offline {
            return ("offline", None);
        }
        if self.health.queued && self.idle.is_none() {
            return ("queued", None);
        }
        if self.failures > 0 {
            return match self.retry_remaining(now, mode) {
                0 => ("queued", None),
                seconds => ("retry", Some(seconds)),
            };
        }
        if let Some(idle) = &self.idle {
            return (
                if idle.ready.load(Ordering::Acquire) && !idle.stopping {
                    "live"
                } else {
                    "connecting"
                },
                None,
            );
        }
        if self.cached.is_some() && age(now, self.boost) < 180 {
            return ("waiting", None);
        }
        if mode == Mode::Smart {
            (
                if self.fallback.is_some() {
                    "fallback"
                } else {
                    "poll"
                },
                None,
            )
        } else {
            ("fixed", None)
        }
    }
}

/// 全部邮箱视图仅加速活跃账号，不让一次窗口聚焦触发全量登录。
fn focused_account(p: &Profiles, index: usize, a: &Account) -> bool {
    if p.all_selected() {
        p.active == index
    } else {
        p.includes(a)
    }
}

/// 常驻名额优先给明确刷新的单邮箱和当前选中的邮箱。其余按原顺序稳定分配，
/// 失败退避期间让位。切换查看范围不会取消已开始的下载或禁用其他账号。
fn priority(
    profiles: &Profiles,
    targets: &[(usize, &Account)],
    slots: &HashMap<String, Slot>,
    now: Instant,
    requests: &HashSet<String>,
) -> HashSet<String> {
    let mut candidates = Vec::with_capacity(targets.len());
    for (index, a) in targets {
        let key = a.key();
        let slot = slots.get(&key);
        let requested = requests.len() == 1 && requests.contains(&key);
        let boosted = slot.is_some_and(|v| age(now, v.boost) < 180);
        if slot.is_some_and(|v| {
            v.health.mode != Mode::Smart
                || v.rejected
                || v.fallback.is_some_and(|until| now < until)
        }) {
            continue;
        }
        let healthy = slot.is_none_or(|v| !v.rejected && v.failures == 0);
        let selected = focused_account(profiles, *index, a);
        candidates.push((!requested, !healthy, !boosted, !selected, *index, key));
    }
    candidates.sort_unstable();
    candidates.into_iter().take(RETAIN).map(|v| v.5).collect()
}

/// 托盘运行时也使用墙钟比较唤醒间隔，定时任务采用单调钟以避免系统校时触发重试风暴。
pub(super) async fn run(app: AppHandle) {
    let s = app.state::<Session>();
    let mut slots: HashMap<String, Slot> = HashMap::new();
    let db = s.data.lock().await.db.clone();
    let cache = ModulePreferences::new(&db, "owl.delivery.compatibility").expect("固定模块名");
    let mut memory = cache
        .load::<HashMap<String, Compatibility>>()
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut modes = HashMap::new();
    let mut initialized = false;
    let mut conditions = owl_platform::Conditions::default();
    let mut checked = None;
    let mut wall = SystemTime::now();
    let mut guard = None;
    let mut processing = Processing::default();
    let mut profiles = s.data.lock().await.profiles.clone();
    let mut unlocked = owl_app::credentials_available();
    loop {
        if s.quit.load(Ordering::Acquire) {
            return;
        }
        let now = Instant::now();
        let resumed = wall.elapsed().is_ok_and(|d| d.as_secs() >= 12);
        wall = SystemTime::now();
        let (global, activity, mut requests, changed, overrides, probes) = {
            let mut input = s.smart.input.lock().unwrap();
            let snapshot = (
                input.prefs,
                input.activity,
                std::mem::take(&mut input.requests),
                std::mem::take(&mut input.changed),
                input.overrides.clone(),
                std::mem::take(&mut input.probes),
            );
            input.activity.focus_event = false;
            snapshot
        };
        if changed {
            profiles = s.data.lock().await.profiles.clone();
        }
        let targets = sync_targets(&profiles, None).unwrap_or_default();
        if changed || !initialized {
            initialized = true;
            modes = profiles
                .accounts
                .iter()
                .filter_map(|a| {
                    let key = a.key();
                    overrides
                        .get(&ModulePreferences::scope(&key))
                        .copied()
                        .map(|m| (key, m))
                })
                .collect::<HashMap<_, _>>();
        }
        let mut recovered = false;
        if !targets.is_empty() && (age(now, checked) >= 5 || resumed) {
            let current = owl_platform::conditions();
            recovered = conditions.online == Some(false) && current.online == Some(true);
            conditions = current;
            checked = Some(now);
        }
        let available = owl_app::credentials_available();
        let compensate = global.reconnect && (resumed || (!unlocked && available));
        unlocked = available;
        let allowed = available && (global.background || activity.focused);
        let mut running = 0;
        for slot in slots.values_mut() {
            slot.collect(&s, now, &mut processing).await;
            running += usize::from(slot.running.is_some());
        }
        processing.pump(&app, &s).await;
        let cancel = guard.is_some() && s.stop_sync.load(Ordering::Acquire);
        if running == 0 && guard.is_some() {
            if cancel {
                s.status(Status::Sync(SyncStatus::Cancelled))
            }
            guard = None;
        }
        let current: HashMap<_, _> = targets.iter().map(|(_, a)| (a.key(), *a)).collect();
        slots.retain(|key, slot| {
            let same = current.get(key) == Some(&&slot.account)
                && profiles.vault.get(key) == Some(&slot.id)
                && profiles.network.route(&slot.account).ok() == slot.route;
            if !same {
                slot.disconnect();
                slot.stale = slot.running.is_some();
                slot.manual = false;
                slot.force = true;
            }
            same || slot.running.is_some() || slot.idle.is_some()
        });
        // 仅当前授权的请求能进入调度。若普通扫描刚完成，先确认选中的原信仍在列表中。
        let recovery = {
            let mut rows = s.deliveries.lock().unwrap();
            rows.iter_mut().find_map(|(key, row)| {
                let token = row.recovering.as_ref()?;
                if cancel
                    || !available
                    || !current.contains_key(key)
                    || !row.skipped.iter().any(|m| &m.token == token)
                {
                    row.recovering = None;
                    return None;
                }
                Some(key.clone())
            })
        };
        if let Some(key) = &recovery {
            requests.insert(key.clone());
        }
        let quiet = age(now, activity.last) >= 600;
        let single = requests.len() == 1;
        // 提前更新模式，固定与手动邮箱不占实时监听名额。
        for (_, a) in &targets {
            let key = a.key();
            let slot = slots.entry(key.clone()).or_insert_with(|| {
                let mut slot = Slot::new(a, &profiles.vault[&key], profiles.network.route(a).ok());
                slot.restore(&memory, now);
                slot
            });
            let mode = modes.get(&key).copied().unwrap_or(global.mode);
            if slot.health.mode != mode {
                slot.disconnect();
                slot.force = true;
                slot.health.mode = mode;
            }
            slot.health.auto = allowed && mode != Mode::Manual;
            let requested = !cancel && probes.get(&key) == Some(&slot.health.session);
            if slot.retry_probe(now, requested) {
                requests.insert(key);
            }
        }
        let priority = priority(&profiles, &targets, &slots, now, &requests);
        let mut queue = Vec::new();
        for (index, a) in &targets {
            let key = a.key();
            let slot = slots.get_mut(&key).expect("已初始化邮箱");
            let prefs = Preferences {
                mode: slot.health.mode,
                ..global
            };
            let auto = slot.health.auto;
            let smart = auto && prefs.mode == Mode::Smart;
            let public = matches!(slot.route, Some(Route::Direct))
                && profiles.provider(a).imap == a.imap
                && !a.imap.is_empty();
            slot.health
                .network(now, conditions.online, public, recovered && prefs.reconnect);
            if slot.account != **a
                || profiles.vault[&key] != slot.id
                || profiles.network.route(a).ok() != slot.route
            {
                continue;
            }
            let visible = profiles.all_selected() || profiles.includes(a);
            let preferred = priority.contains(&key);
            if !preferred && (slot.cached.is_some() || slot.idle.is_some()) {
                slot.disconnect();
            }
            let limited = slot.health.limited && slot.retry_remaining(now, Mode::Smart) > 0;
            let manual = requests.remove(&key) && !cancel && available && !limited;
            if limited
                && recovery.as_ref() == Some(&key)
                && let Some(row) = s.deliveries.lock().unwrap().get_mut(&key)
            {
                row.recovering = None;
            }
            if manual {
                slot.manual |= slot.running.is_none();
                if recovery.as_ref() != Some(&key)
                    && !probes.contains_key(&key)
                    && prefs.boost
                    && smart
                    && slot.fallback.is_none()
                    && single
                {
                    slot.boost = Some(now);
                }
                if let Some(listener) = slot.idle.as_mut() {
                    listener.interrupt.resume()
                }
            }
            if !auto && !slot.manual && !slot.running.as_ref().is_some_and(|r| r.manual) {
                slot.disconnect();
            } else if auto
                && (compensate || (global.reconnect && recovered && slot.health.reconnect_due(now)))
            {
                slot.disconnect();
                slot.force = true;
            }
            if !prefs.boost || !smart || age(now, slot.boost) >= 180 {
                slot.boost = None
            }
            if cancel {
                slot.manual = false;
                slot.force = false;
                slot.boost = None;
                slot.dirty = false;
                slot.health.queued = false;
                continue;
            }
            // 处于短连队列的邮箱没有常驻名额，限制登录开销。
            let cold = !preferred
                && slot.fallback.is_none()
                && slot.cached.is_none()
                && slot.last.is_some();
            let period = interval(
                prefs,
                activity,
                visible,
                slot.boost.map(|v| age(now, Some(v))),
                conditions.conserve,
                quiet,
            );
            let period = if smart && cold {
                period.max(120)
            } else {
                period
            };
            if smart && age(now, slot.full) >= RECONCILE && slot.full.is_some() {
                slot.force = true
            }
            let focus = activity.focus_event
                && smart
                && preferred
                && !cold
                && focused_account(&profiles, *index, a);
            let due = (auto || slot.manual) && slot.due(now, prefs.mode, period, focus);
            slot.schedule(now, period, due);
            if due {
                queue.push((
                    !slot.manual,
                    !slot.dirty,
                    !focus,
                    !preferred,
                    slot.last,
                    *index,
                    key,
                ));
            } else if smart
                && !slot.dirty
                && slot.fallback.is_none()
                && slot.health.poll_until.is_none()
                && slot.cached.as_ref().is_some_and(Connection::can_listen)
                && slot.listen(now, app.clone()).is_err()
            {
                slot.fall_back(now);
                slot.report(&s, Event::SyncIdle, "无法建立监听句柄").await;
            }
        }
        queue.sort_unstable();
        let mut retained = slots
            .values()
            .filter(|v| {
                v.cached.is_some() || v.idle.is_some() || v.running.as_ref().is_some_and(|r| r.keep)
            })
            .count();
        for (_, _, _, _, _, index, key) in queue {
            if running >= PARALLEL {
                break;
            }
            // 被替换的监听必须实际退出后才发放常驻名额，避免短时等待退化成反复登录。
            let mode = slots[&key].health.mode;
            let smart = slots[&key].health.auto && mode == Mode::Smart;
            if smart
                && priority.contains(&key)
                && slots[&key].cached.is_none()
                && retained >= RETAIN
            {
                continue;
            }
            if guard.is_none() {
                let Ok(lock) = Guard::claim(&s.syncing) else {
                    break;
                };
                guard = Some(lock);
                s.stop_sync.store(false, Ordering::Release);
            }
            let slot = slots.get_mut(&key).unwrap();
            let manual = std::mem::take(&mut slot.manual);
            let selected = if manual && recovery.as_ref() == Some(&key) {
                let rows = s.deliveries.lock().unwrap();
                let Some(item) = rows.get(&key).and_then(|row| {
                    row.skipped
                        .iter()
                        .find(|m| row.recovering.as_ref() == Some(&m.token))
                }) else {
                    continue;
                };
                Some(item.clone())
            } else {
                None
            };
            let recovery = selected.is_some();
            let full = !recovery
                && (manual
                    || slot.force
                    || slot.fallback.is_some()
                    || mode != Mode::Smart
                    || age(now, slot.full) >= RECONCILE);
            slot.health
                .begin(manual, recovery, slot.cached.is_some(), slot.dirty);
            slot.force = false;
            slot.dirty = false;
            let keep = smart && slot.fallback.is_none() && priority.contains(&key);
            if slot.cached.is_none() && keep {
                retained += 1
            }
            let request = sync::Check {
                account: slot.account.clone(),
                credential: slot.id.clone(),
                manual,
                full,
                folders: Default::default(), // fetch 在锁内读取最新范围。
                listen: keep,
                selected,
            };
            let handle = app.clone();
            let cached = slot.cached.take();
            let reused = cached.is_some();
            let job = tokio::spawn(async move {
                let result = fetch(handle.clone(), index, request, cached).await;
                handle.state::<Session>().smart.wake.notify_one();
                result
            });
            slot.stale = false;
            slot.running = Some(Running {
                reused,
                discard: false,
                recovery,
                job,
                manual,
                full,
                keep,
            });
            running += 1;
        }
        let mut persist = false;
        {
            let mut deliveries = s.deliveries.lock().unwrap();
            for (key, slot) in &mut slots {
                if !current.contains_key(key)
                    || profiles.vault.get(key) != Some(&slot.id)
                    || slot.stale
                {
                    continue;
                }
                let row = deliveries.entry(key.clone()).or_default();
                let h = &slot.health;
                row.session = h.session;
                row.trace_version = h.version;
                row.last_success = h.success;
                row.next_check = h.next;
                row.live_state = slot.live_state();
                row.probe_cooldown = h.probe_cooling(now);
                row.next_live =
                    if h.auto && h.mode == Mode::Smart && !slot.rejected && slot.failures == 0 {
                        slot.fallback.or(h.poll_until).map(|v| {
                            chrono::Local::now().timestamp()
                                + v.saturating_duration_since(now).as_secs() as i64
                        })
                    } else {
                        None
                    };
                (row.reception, row.retry_seconds) = slot.status(now, h.auto, h.mode);
                if h.modified {
                    if h.memory.until > 0 {
                        memory.insert(h.key.clone(), h.memory.clone());
                    } else {
                        memory.remove(&h.key);
                    }
                    slot.health.modified = false;
                    persist = true;
                }
            }
        }
        if persist {
            let time = chrono::Local::now().timestamp();
            memory.retain(|_, v| v.recent(time));
            // 只在写入超限时淘汰最早到期的旧记录，避免一并清空其他邮箱的退避。
            if memory.len() > 256 {
                let mut deadlines: Vec<_> =
                    memory.iter().map(|(k, v)| (v.until, k.clone())).collect();
                deadlines.sort_unstable();
                for (_, key) in deadlines.into_iter().take(memory.len() - 256) {
                    memory.remove(&key);
                }
            }
            let _ = cache.save(memory.clone()).await;
        }
        let delay = if targets.is_empty() {
            60
        } else if running > 0 {
            1
        } else {
            2
        };
        let _ = tokio::time::timeout(Duration::from_secs(delay), s.smart.wake.notified()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 无授权、无连接的单邮箱调度状态。
    fn slot() -> Slot {
        Slot::new(&Account::default(), "test", Some(Route::Direct))
    }
    /// 仅已授权的手动意图可突破纯手动模式；所有固定分钟设置忽略焦点和电量。
    #[test]
    fn adaptive_intervals_and_manual_mode() {
        let mut p = Preferences::default();
        let a = Activity {
            focused: true,
            inbox: true,
            ..Default::default()
        };
        assert_eq!(interval(p, a, true, None, false, false), 20);
        assert_eq!(interval(p, a, true, None, true, false), 40);
        assert_eq!(interval(p, a, false, None, false, false), 120);
        assert_eq!(interval(p, a, true, None, false, true), 300);
        assert_eq!(
            interval(p, Activity { inbox: false, ..a }, true, None, false, false),
            45
        );
        for (seconds, expected) in [
            (0, 5),
            (29, 5),
            (30, 10),
            (89, 10),
            (90, 15),
            (179, 15),
            (180, 20),
        ] {
            assert_eq!(interval(p, a, true, Some(seconds), false, false), expected);
        }
        p.boost = false;
        p.conserve = false;
        assert_eq!(interval(p, a, true, Some(0), true, false), 20);
        for (mode, seconds) in [
            (Mode::One, 60),
            (Mode::Three, 180),
            (Mode::Five, 300),
            (Mode::Fifteen, 900),
            (Mode::Thirty, 1800),
            (Mode::Manual, u64::MAX),
        ] {
            p.mode = mode;
            assert_eq!(interval(p, a, true, Some(0), true, false), seconds);
        }
        let mut v = slot();
        assert!(!v.due(Instant::now(), Mode::Manual, u64::MAX, true));
        v.manual = true;
        assert!(v.due(Instant::now(), Mode::Manual, u64::MAX, false));
    }
    /// 单个慢邮箱占一个名额，其他邮箱可以在它完成之前收信。失败退避与登录失效互不影响。
    #[test]
    fn slow_mailbox_does_not_block_other_accounts() -> Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        let mut blocked = slot();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        blocked.running = Some(Running {
            reused: false,
            discard: false,
            recovery: false,
            keep: true,
            manual: false,
            full: true,
            job: rt.spawn(async move {
                rx.await?;
                anyhow::bail!("模拟超时")
            }),
        });
        let now = Instant::now();
        let mut other = slot();
        other.force = false;
        other.last = Some(now);
        other.dirty = true;
        let later = now + Duration::from_secs(2);
        assert!(!blocked.due(later, Mode::Smart, 5, true));
        assert!(other.due(later, Mode::Smart, 120, false));
        assert_eq!(other.status(later, true, Mode::Smart), ("poll", None));
        assert!(
            blocked
                .running
                .as_ref()
                .is_some_and(|r| !r.job.is_finished())
        );
        blocked.disconnect();
        assert!(!blocked.stale);
        assert!(blocked.running.as_ref().unwrap().discard);
        tx.send(()).unwrap();
        let Err(error) = rt.block_on(blocked.running.take().unwrap().job)? else {
            panic!("模拟超时未生效")
        };
        blocked.last = Some(now);
        blocked.boost = Some(now);
        for backoff in [30, 60, 120, 300, 300] {
            blocked.failed(&error);
            assert!(blocked.boost.is_none());
            blocked.disconnect();
            blocked.force = true;
            blocked.dirty = true;
            let before = now + Duration::from_secs(backoff - 1);
            let deadline = now + Duration::from_secs(backoff);
            assert_eq!(
                blocked.status(before, true, Mode::Smart),
                ("retry", Some(1))
            );
            assert!(!blocked.due(before, Mode::Smart, 5, true));
            assert!(blocked.due(deadline, Mode::Smart, 5, false));
            assert_eq!(
                blocked.status(deadline, true, Mode::Smart),
                ("queued", None)
            );
        }
        blocked.failed(&anyhow::anyhow!("请重新授权").context("登录失败"));
        assert_eq!(blocked.status(later, true, Mode::Smart), ("login", None));
        assert!(!blocked.due(now + Duration::from_secs(3600), Mode::Smart, 5, true));
        blocked.manual = true;
        assert!(blocked.due(later, Mode::Smart, 5, false));
        assert!(other.due(later, Mode::Smart, 120, false));
        Ok(())
    }
    /// 失败后的最早自动重试遵守固定间隔。用户可立即手动检查，取消排队不缩短等待。
    #[test]
    fn failed_fixed_checks_respect_user_interval() {
        let now = Instant::now();
        let mut v = slot();
        v.last = Some(now);
        v.failed(&anyhow::anyhow!("模拟断线"));
        for (mode, seconds) in [
            (Mode::One, 60),
            (Mode::Three, 180),
            (Mode::Five, 300),
            (Mode::Fifteen, 900),
            (Mode::Thirty, 1800),
        ] {
            assert_eq!(v.status(now, true, mode), ("retry", Some(seconds)));
            let deadline = now + Duration::from_secs(seconds);
            v.manual = true;
            assert!(v.due(now, mode, seconds, false));
            v.manual = false;
            assert!(!v.due(deadline - Duration::from_millis(1), mode, seconds, true));
            assert!(v.due(deadline, mode, seconds, false));
        }
        assert!(!v.due(
            now + Duration::from_secs(3600),
            Mode::Manual,
            u64::MAX,
            false
        ));
    }
    /// 仅异常邮箱退出常驻池。普通短连接不响应焦点加速，用户仍可即时检查。
    #[test]
    fn fallback_is_local_and_leaves_a_slot_for_another_mailbox() {
        let now = Instant::now();
        let mut profiles = Profiles::from_legacy(Account::default());
        profiles.accounts = (0..=RETAIN)
            .map(|index| Account {
                email: format!("mail{index}@example.invalid"),
                ..Default::default()
            })
            .collect();
        let account = &profiles.accounts[0];
        let key = account.key();
        let mut v = Slot::new(account, "test", None);
        v.last = Some(now);
        v.boost = Some(now);
        v.dirty = true;
        v.fall_back(now);
        assert!(v.boost.is_none() && !v.dirty);
        assert_eq!(v.status(now, true, Mode::Smart), ("fallback", None));
        assert!(!v.due(now + Duration::from_secs(59), Mode::Smart, 5, true));
        assert!(v.due(now + Duration::from_secs(60), Mode::Smart, 5, true));
        v.manual = true;
        assert!(v.due(now, Mode::Smart, 60, false));
        let targets: Vec<_> = profiles.enabled().collect();
        let mut slots = HashMap::from([(key.clone(), v)]);
        let requests = HashSet::from([key.clone()]);
        let pool = priority(&profiles, &targets, &slots, now, &requests);
        assert!(!pool.contains(&key));
        assert!(pool.contains(&profiles.accounts[RETAIN].key()));
        let later = now + Duration::from_secs(RECONCILE);
        assert!(priority(&profiles, &targets, &slots, later, &requests).contains(&key));
        let v = slots.get_mut(&key).unwrap();
        v.manual = false;
        v.failed(&anyhow::anyhow!("请重新登录"));
        assert!(!v.due(later, Mode::Smart, 60, true));
    }
    /// 大量账号不扩大连接池。手动等待、网络退避和选中邮箱改变名额优先级。
    #[test]
    fn priority_is_bounded_and_scoped() {
        let mut profiles = Profiles::from_legacy(Account::default());
        profiles.accounts = (0..32)
            .map(|i| Account {
                email: format!("demo{i}@example.invalid"),
                ..Default::default()
            })
            .collect();
        let targets: Vec<_> = profiles.enabled().collect();
        let now = Instant::now();
        let last = profiles.accounts[31].key();
        let initial = priority(&profiles, &targets, &HashMap::new(), now, &HashSet::new());
        assert_eq!(initial.len(), RETAIN);
        assert!(!initial.contains(&last));
        let mut retrying = slot();
        retrying.failures = 3;
        let failed = profiles.accounts[0].key();
        let slots = HashMap::from([(failed.clone(), retrying)]);
        let selected = priority(
            &profiles,
            &targets,
            &slots,
            now,
            &HashSet::from([last.clone()]),
        );
        assert_eq!(selected.len(), RETAIN);
        assert!(selected.contains(&last) && !selected.contains(&failed));
    }
    /// 全部邮箱聚焦不拉起刚完成检查的非常驻账号，固定模式也不随焦点提前。
    #[test]
    fn focus_only_checks_active_mailbox() {
        let mut p = Profiles::from_legacy(Account::default());
        p.accounts = (0..32)
            .map(|i| Account {
                email: format!("mail{i}@example.invalid"),
                ..Default::default()
            })
            .collect();
        p.all();
        let start = Instant::now();
        let now = start + Duration::from_secs(6);
        let targets: Vec<_> = p.enabled().collect();
        let pool = priority(&p, &targets, &HashMap::new(), now, &HashSet::new());
        let mut v = slot();
        v.force = false;
        v.last = Some(start);
        let mut eligible = 0;
        for (i, a) in targets {
            let focus = focused_account(&p, i, a);
            assert!(!v.due(now, Mode::Five, 300, focus));
            if v.due(now, Mode::Smart, 120, focus) {
                assert!(pool.contains(&a.key()));
                eligible += 1;
            }
        }
        assert_eq!(eligible, 1);
    }
    /// 服务商限流和认证错误不能通过联网事件绕开，网络断开只补一次。
    #[test]
    fn reconnect_only_for_network() {
        let mut v = slot();
        let start = Instant::now();
        let now = start + Duration::from_secs(6);
        v.last = Some(start);
        v.health.auto = true;
        let timeout = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::TimedOut));
        for _ in 0..4 {
            v.failed(&timeout);
        }
        v.health.network(now, Some(false), true, false);
        assert_eq!(v.status(now, true, Mode::Smart).0, "offline");
        assert_eq!(v.retry_remaining(now, Mode::Smart), 294);
        v.health.network(now, Some(true), true, true);
        assert!(v.due(now, Mode::Smart, 60, false));
        v.health.begin(false, false, false, false);
        v.failed(&timeout);
        v.health.network(now, Some(true), true, true);
        assert!(!v.due(now, Mode::Smart, 60, false));
        v.failed(&anyhow::Error::new(sync::Limited));
        v.manual = true;
        v.health
            .network(now + Duration::from_secs(70), Some(true), true, true);
        assert!(!v.due(now + Duration::from_secs(70), Mode::Smart, 60, true));
        assert_eq!(v.status(now, true, Mode::Smart).0, "limited");
    }
    /// 真实新增打断连续空通知计数。监听回退期间普通检查独立，稳定恢复后重置。
    #[test]
    fn bursts_and_backoff_are_independent() {
        let mut v = slot();
        let now = Instant::now();
        v.last = Some(now);
        for _ in 0..10 {
            v.health.fast = true;
            assert!(!v.empty_wake(true, false));
        }
        for i in 1..=4 {
            v.health.fast = true;
            assert_eq!(v.empty_wake(false, false), i == 4);
        }
        for seconds in [300, 1800, 86400, 86400, 86400] {
            v.fallback_for(now, Event::SyncProbe, "IMAP 响应格式异常");
            assert_eq!(v.fallback.unwrap() - now, Duration::from_secs(seconds));
            assert!(v.due(now + Duration::from_secs(60), Mode::Smart, 20, false));
        }
        v.health.restored();
        v.fallback_for(now, Event::SyncProbe, "IMAP 响应格式异常");
        assert_eq!(v.fallback.unwrap() - now, Duration::from_secs(300));
    }
    /// 复用同一账号的否定答复，普通定时收信和故障保护仍然生效。
    #[test]
    fn poll_only_survives_restart_and_recheck_obeys_backoff() {
        let now = Instant::now();
        let mut first = slot();
        first.health.polling(now);
        let memory = HashMap::from([(first.health.key.clone(), first.health.memory.clone())]);
        let mut other = Slot::new(&Account::default(), "changed", Some(Route::Direct));
        other.restore(&memory, now);
        assert_eq!(other.live_state(), None);
        let mut v = slot();
        v.restore(&memory, now);
        v.health.auto = true;
        v.last = Some(now);
        assert_eq!(v.live_state(), Some("unsupported"));
        assert!(v.due(now + Duration::from_secs(20), Mode::Smart, 20, false));
        assert!(!v.retry_probe(now, false));
        v.failures = 1;
        assert!(!v.retry_probe(now, true));
        v.failures = 0;
        assert!(v.retry_probe(now, true));
        assert!(v.force && v.live_state().is_none());
        for _ in 0..3 {
            v.fallback_for(now, Event::SyncProbe, "CAPABILITY · 缺少能力列表");
        }
        assert_eq!(v.live_state(), Some("compatible"));
        let mut elapsed = v.health.memory.clone();
        elapsed.until = chrono::Local::now().timestamp() - 60;
        let mut restarted = slot();
        restarted.restore(&HashMap::from([(v.health.key.clone(), elapsed)]), now);
        assert!(restarted.fallback.is_none());
        restarted.fallback_for(now, Event::SyncProbe, "CAPABILITY · 缺少能力列表");
        assert_eq!(
            restarted.fallback.unwrap() - now,
            Duration::from_secs(86400)
        );
        assert!(!v.retry_probe(now, true));
        assert!(v.due(now + Duration::from_secs(60), Mode::Smart, 20, false));
        v.retry_probe(now + Duration::from_secs(86400), false);
        assert!(v.fallback.is_none());
        v.health.restored();
        assert_eq!(v.health.memory.count, 0);
    }
    /// 单邮箱覆盖跨重启保留，不能修改不存在的邮箱。跟随全局时删除覆盖。
    #[test]
    fn override_scope_and_reset() -> Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        let (db, _, _) = store::Store::open(std::path::Path::new(":memory:"))?;
        rt.block_on(async {
            let p = Profiles::from_legacy(Account {
                email: "demo@example.invalid".into(),
                ..Default::default()
            });
            let key = p.accounts[0].key();
            let c = Control::load(&db).await;
            assert!(
                c.override_mode(&db, &p, "unknown", Some(Mode::Smart))
                    .await
                    .is_err()
            );
            c.override_mode(&db, &p, &key, Some(Mode::Manual)).await?;
            let c = Control::load(&db).await;
            assert_eq!(c.mode(&key), Some(Mode::Manual));
            assert_eq!(c.prefs().mode, Mode::Smart);
            c.override_mode(&db, &p, &key, None).await?;
            assert_eq!(Control::load(&db).await.mode(&key), None);
            Ok(())
        })
    }
    /// 固定时钟模拟全天切换窗口、批量刷新与监听退避，验证队列和登录频率有界。
    #[test]
    fn day_of_focus_changes_and_partial_outage() {
        let start = Instant::now();
        let mut p = Profiles::from_legacy(Account::default());
        p.accounts = (0..32)
            .map(|i| Account {
                email: format!("load{i}@example.invalid"),
                ..Default::default()
            })
            .collect();
        p.all();
        let targets: Vec<_> = p.enabled().collect();
        let mut slots = HashMap::new();
        for (i, a) in &targets {
            let mut v = Slot::new(a, "simulated", None);
            if *i == 31 {
                v.health.mode = Mode::Manual;
            }
            if *i == 30 {
                v.failed(&anyhow::anyhow!("需要重新登录"));
            }
            if *i == 29 {
                v.fallback_for(start, Event::SyncProbe, "IMAP 响应格式异常");
            }
            slots.insert(a.key(), v);
        }
        let empty = HashSet::new();
        let mut checks = [0u32; 32];
        for second in (0..86400).step_by(10) {
            let now = start + Duration::from_secs(second);
            let pool = priority(&p, &targets, &slots, now, &empty);
            assert!(pool.len() <= RETAIN);
            let mut queue = Vec::new();
            for (i, a) in &targets {
                let key = a.key();
                let v = &slots[&key];
                let hot = pool.contains(&key);
                if v.due(
                    now,
                    v.health.mode,
                    if hot { 20 } else { 120 },
                    hot && focused_account(&p, *i, a),
                ) {
                    queue.push((v.last, *i, key));
                }
            }
            queue.sort_unstable();
            for (_, i, key) in queue.into_iter().take(PARALLEL) {
                let v = slots.get_mut(&key).unwrap();
                v.force = false;
                v.last = Some(now);
                checks[i] += 1;
            }
        }
        assert_eq!(checks[30..], [0, 0]);
        assert!(checks[8..30].iter().all(|&n| n > 0 && n <= 720));
        assert_eq!(slots.len(), 32);
    }

    /// 同一封邮件在连接废弃后再次取回，只产生一次规则输入和一次可通知计数。
    #[test]
    fn retry_does_not_duplicate_workflow_or_notification() -> Result<()> {
        let (db, _, _) = store::Store::open(std::path::Path::new(":memory:"))?;
        let a = Account {
            email: "delivery@example.invalid".into(),
            imap: "imap.example.invalid".into(),
            smtp: "smtp.example.invalid".into(),
        };
        let mut profiles = Profiles::from_legacy(a.clone());
        profiles.vault.insert(a.key(), "offline".into());
        db.activate(profiles, vec![]).blocking_recv()??;
        let mut notices = 0;
        let mut tasks = 0;
        for _ in 0..2 {
            let mail = Mail {
                id: "imap-7-9".into(),
                folder: Folder::Inbox,
                unread: true,
                ..Default::default()
            };
            let batch = db
                .ingest_checked(
                    a.clone(),
                    vec![mail],
                    Some(("offline".into(), Route::Direct)),
                )
                .blocking_recv()??;
            notices += incoming_count(&batch, false, true);
            tasks += batch.iter().filter(|m| m.can_scan()).count();
        }
        assert_eq!((tasks, notices), (1, 1));
        Ok(())
    }
    /// 空库默认智能，重启后保留各开关，并拒绝私自指定高频间隔。
    #[test]
    fn delivery_preferences_and_request_coalescing() -> Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        let (db, _, _) = store::Store::open(std::path::Path::new(":memory:"))?;
        let control = rt.block_on(Control::load(&db));
        assert_eq!(control.prefs(), Preferences::default());
        let prefs = Preferences {
            mode: Mode::Three,
            boost: false,
            background: false,
            ..Default::default()
        };
        rt.block_on(control.save(&db, prefs))?;
        assert_eq!(rt.block_on(Control::load(&db)).prefs(), prefs);
        let mut invalid = json!(prefs);
        invalid["mode"] = json!("0.1");
        assert!(serde_json::from_value::<Preferences>(invalid).is_err());
        control.request(["one", "one", "two"].into_iter().map(str::to_owned));
        assert_eq!(control.input.lock().unwrap().requests.len(), 2);
        control.cancel();
        assert!(control.input.lock().unwrap().requests.is_empty());
        Ok(())
    }
}
