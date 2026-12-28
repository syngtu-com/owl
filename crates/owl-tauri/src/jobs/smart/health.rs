//! 单邮箱的连接保护、调度时间及脱敏故障记录。@author Andersen
use super::*;
use chrono::Local;
use owl_app::store::diagnostics::SyncTrace;

/// 随机关联键仅供本机排错，不复用账号标识。
fn number() -> u64 {
    uuid::Uuid::new_v4().as_u128() as u64
}

/// 同类错误的监听重试窗口。传输故障不累加服务器兼容错误。
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Compatibility {
    /// 只记录预定义的兼容性类别。
    kind: String,
    /// 连续出现次数，最多计到四次。
    pub(super) count: u8,
    /// 下次允许探测的时间，Unix 秒。
    pub(super) until: i64,
}

/// 单邮箱最近一次故障。一次成功收信不能结束另一个监听故障。
struct Incident {
    /// 稳定事件类型。
    event: Event,
    /// 对应的固定分类与计数。
    trace: SyncTrace,
}
/// 频繁轮询不写日志，不把收件内容留在调度器。
pub(super) struct Health {
    /// 当前连接配置的匿名索引。
    pub(super) key: String,
    /// 当前账号会话。
    pub(super) session: u64,
    /// 手动和自动触发共用的本次检查号。
    run: u64,
    /// 触发来源。
    source: &'static str,
    /// 是否复用旧连接。
    reused: bool,
    /// 已成功保存的新增数。
    pub(super) added: Option<usize>,
    /// 最后成功时间，Unix 秒。
    pub(super) success: Option<i64>,
    /// 预计检查时间，Unix 秒。
    pub(super) next: Option<i64>,
    /// 待执行的自动任务。
    pub(super) queued: bool,
    /// 协议类型独立记录，避免轮询成功打断监听故障计数。
    incidents: [Option<Incident>; 3],
    /// 诊断变更序号。
    pub(super) version: u64,
    /// 仅网络故障允许联网补偿。
    transport: bool,
    /// 服务商明确限流。
    pub(super) limited: bool,
    /// 明确未启用 IMAP。
    pub(super) disabled: bool,
    /// 确认离线时，暂缓已经失败的公网连接。
    pub(super) offline: bool,
    /// 有效联网后的一次性补偿请求。
    pub(super) compensate: bool,
    /// 限制重复联网事件的最短间隔。
    last_reconnect: Option<Instant>,
    /// 本轮是否因短时间内收到 IDLE 唤醒开始检查。
    pub(super) fast: bool,
    /// 连续不兼容记录。
    pub(super) memory: Compatibility,
    /// 只在实际变化时保存。
    pub(super) modified: bool,
    /// 用户当前选择的检查方式。
    pub(super) mode: Mode,
    /// 在后台或手动模式中禁用自动请求。
    pub(super) auto: bool,
}
impl Health {
    /// 身份或路由变化时独立计时，旧连接的回退不得套用到新授权。
    pub(super) fn new(a: &Account, id: &str, route: &Option<Route>) -> Self {
        Self {
            key: ModulePreferences::scope(&format!("{:?}", (a.key(), id, route))),
            session: number(),
            run: number(),
            source: "自动检查",
            reused: false,
            added: None,
            success: None,
            next: None,
            queued: false,
            incidents: [None, None, None],
            version: 0,
            transport: false,
            limited: false,
            disabled: false,
            offline: false,
            compensate: false,
            last_reconnect: None,
            fast: false,
            memory: Compatibility::default(),
            modified: false,
            mode: Mode::Smart,
            auto: false,
        }
    }
    /// 提交网络任务后消费联网补偿，不重置实际失败次数。
    pub(super) fn begin(&mut self, manual: bool, selected: bool, reused: bool, dirty: bool) {
        self.run = number();
        self.source = if selected {
            "单封补收"
        } else if manual {
            "手动检查"
        } else if self.compensate {
            "联网补偿"
        } else if dirty {
            "监听唤醒"
        } else {
            "自动检查"
        };
        self.reused = reused;
        self.added = None;
        self.compensate = false;
    }
    /// 登录设置和频率限制分别处理。
    pub(super) fn failure(&mut self, e: &anyhow::Error) {
        self.transport = sync::interrupted(e);
        self.limited = e.is::<sync::Limited>();
        self.disabled = e
            .downcast_ref::<sync::Rejected>()
            .is_some_and(sync::Rejected::disabled);
        self.compensate = false;
    }
    /// 只有确认收件箱成功才改变最近成功时间。
    pub(super) fn success(&mut self) {
        self.transport = false;
        self.limited = false;
        self.disabled = false;
        self.offline = false;
        self.compensate = false;
        self.success = Some(Local::now().timestamp());
        self.incidents[0] = None;
    }
    /// 不对内网、自建地址和代理推断公网可用性。仅已知公网服务商且传输失败后暂停。
    pub(super) fn network(
        &mut self,
        now: Instant,
        online: Option<bool>,
        public: bool,
        recovered: bool,
    ) {
        self.offline = online == Some(false) && public && self.transport;
        if !self.auto || online == Some(false) {
            self.compensate = false;
        }
        if self.auto
            && recovered
            && online == Some(true)
            && self.transport
            && age(now, self.last_reconnect) >= 60
        {
            self.compensate = true;
            self.last_reconnect = Some(now);
        }
    }
    /// 故障账号由 network 单独处理。一次网络切换只补偿一次健康连接。
    pub(super) fn reconnect_due(&mut self, now: Instant) -> bool {
        if self.transport {
            return self.compensate;
        }
        if self.limited || self.disabled || age(now, self.last_reconnect) < 60 {
            return false;
        }
        self.last_reconnect = Some(now);
        true
    }
    /// 完整校准成功后，后续可选命令失败开启新事件。
    pub(super) fn completed_full(&mut self) {
        self.incidents[2] = None;
    }
    /// 一次正常监听后重新从最短间隔开始。
    pub(super) fn restored(&mut self) {
        self.incidents[1] = None;
        if self.memory.count > 0 {
            self.memory = Compatibility::default();
            self.modified = true;
        }
    }
    /// 兼容错误按相同阶段分别计数，服务器临时断线只短暂回退。
    fn delay(&mut self, stage: Event, cause: &'static str) -> u64 {
        if !matches!(
            cause,
            "IMAP 响应格式异常"
                | "服务器不接受此命令（BAD）"
                | "服务器拒绝此次操作（NO）"
                | "服务器连续快速唤醒监听"
                | "监听任务异常退出"
        ) {
            return RECONCILE;
        }
        let kind = format!("{} {cause}", stage.detail().code);
        let c = &mut self.memory;
        c.count = if kind == c.kind {
            (c.count.saturating_add(1)).min(4)
        } else {
            1
        };
        c.kind = kind;
        let secs = match c.count {
            1 => 300,
            2 => 1800,
            3 => 7200,
            _ => 21600,
        };
        c.until = Local::now().timestamp() + secs;
        self.modified = true;
        secs as u64
    }
    /// 合并同类连续故障，恢复或手动成功只记一条。
    fn trace(
        &mut self,
        event: Event,
        phase: &'static str,
        cause: &'static str,
        delay: Option<u64>,
    ) -> SyncTrace {
        self.version += 1;
        let mut trace = SyncTrace {
            session: self.session,
            group: number(),
            run: self.run,
            count: 1,
            first: Local::now().timestamp(),
            source: self.source,
            phase,
            cause,
            added: self.added,
            reused: self.reused,
            delay,
        };
        let index = match event {
            Event::SyncProbe | Event::SyncIdle => 1,
            Event::SyncOptional | Event::Partial => 2,
            Event::SyncLive | Event::SyncRecovered | Event::Manual => return trace,
            _ => 0,
        };
        let item = &mut self.incidents[index];
        if let Some(prev) = item
            && prev.event == event
            && prev.trace.phase == phase
            && prev.trace.cause == cause
        {
            trace.count = prev.trace.count.saturating_add(1);
            trace.first = prev.trace.first;
            trace.group = prev.trace.group;
        }
        *item = Some(Incident { event, trace });
        trace
    }
}
impl Slot {
    /// 只恢复未过期且有上限的冷却记录，不恢复任何连接。
    pub(super) fn restore(&mut self, memory: &HashMap<String, Compatibility>, now: Instant) {
        if let Some(v) = memory.get(&self.health.key) {
            let left = v
                .until
                .saturating_sub(Local::now().timestamp())
                .clamp(0, 21600);
            if left > 0 {
                self.health.memory = v.clone();
                self.fallback = Some(now + Duration::from_secs(left as u64));
                self.awaiting_live = true;
            }
        }
    }
    /// 按触发类型选择退避时间，普通收信沿用独立间隔。
    pub(super) fn fallback_for(&mut self, now: Instant, event: Event, cause: &'static str) {
        self.fall_back(now);
        self.fallback = Some(now + Duration::from_secs(self.health.delay(event, cause)));
    }
    /// 只统计成功检查后没有新增的快速空唤醒。手动、超时和真实来信均打断计数。
    pub(super) fn empty_wake(&mut self, arrived: bool, manual: bool) -> bool {
        self.burst = if !manual && !arrived && self.health.fast {
            self.burst.saturating_add(1)
        } else {
            0
        };
        self.health.fast = false;
        self.burst >= 4
    }
    /// 只有当前仍授权的邮箱可提交脱敏摘要。
    pub(super) async fn record(
        &mut self,
        s: &Session,
        event: Event,
        phase: &'static str,
        cause: &'static str,
    ) {
        let data = s.data.lock().await;
        if data.profiles.vault.get(&self.account.key()) == Some(&self.id)
            && let Some((index, _)) = data.profiles.enabled().find(|(_, a)| *a == &self.account)
        {
            let now = Instant::now();
            let delay = if self.failures > 0 && self.health.auto && !self.rejected {
                Some(self.retry_remaining(now, self.health.mode))
            } else if self.health.mode == Mode::Smart
                && matches!(
                    event,
                    Event::SyncIdle | Event::SyncProbe | Event::SyncOptional
                )
            {
                self.fallback
                    .map(|d| d.saturating_duration_since(now).as_secs().max(1))
            } else {
                None
            };
            let trace = self.health.trace(event, phase, cause, delay);
            data.db.trace_sync(event, index, trace);
        }
    }
    /// 按当前调度周期生成显示时间。排队、手动及离线时不猜测下一次完成时间。
    pub(super) fn schedule(&mut self, now: Instant, period: u64, due: bool) {
        self.health.queued = due;
        self.health.next = None;
        if !self.health.auto
            || self.rejected
            || self.health.offline
            || due
            || self.running.is_some()
            || self.idle.is_some()
        {
            return;
        }
        let seconds = if self.failures > 0 {
            self.retry_remaining(now, self.health.mode)
        } else {
            let period = if self.fallback.is_some() && self.health.mode == Mode::Smart {
                period.max(60)
            } else {
                period
            };
            period.saturating_sub(age(now, self.last))
        };
        self.health.next = Some(
            Local::now()
                .timestamp()
                .saturating_add(seconds.min(86400) as i64),
        );
    }
}
