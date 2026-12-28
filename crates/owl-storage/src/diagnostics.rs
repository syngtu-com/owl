//! 本机诊断独立于邮件库。只允许固定事件、分类原因和数字编号进入日志。
//! @author Andersen
use super::*;
use chrono::{DateTime, Local};
use std::{io, time::Duration};

/// 最多保留的诊断记录数。
const LIMIT: i64 = 1000;
/// 日志最长保留秒数。
const PERIOD: i64 = 30 * 86400;

/// 诊断事件的严重程度。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// 操作已失败。
    Error,
    /// 需要留意的异常。
    Warning,
    /// 正常运行信息。
    Info,
}
impl Level {
    /// 展示当前事件等级。
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "错误",
            Self::Warning => "警告",
            Self::Info => "信息",
        }
    }
}
/// 记录运行异常的业务来源。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Module {
    /// 应用生命周期。
    System,
    /// 邮箱配置变更。
    Account,
    /// 收信和同步。
    Sync,
    /// 邮件投递。
    Send,
    /// 服务器状态联动。
    Link,
    /// 附件和文件访问。
    File,
    /// 本地存储管理。
    Storage,
    /// 模型调用。
    Ai,
    /// 后台流程执行。
    Workflow,
}
impl Module {
    /// 诊断筛选可用的模块顺序。
    pub const ALL: [Self; 9] = [
        Self::System,
        Self::Account,
        Self::Sync,
        Self::Send,
        Self::Link,
        Self::File,
        Self::Storage,
        Self::Ai,
        Self::Workflow,
    ];
    /// 显示事件所属功能。
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "应用",
            Self::Account => "邮箱登录",
            Self::Sync => "邮件同步",
            Self::Send => "写信与投递",
            Self::Link => "服务商联动",
            Self::File => "附件",
            Self::Storage => "本地存储",
            Self::Ai => "AI 助手",
            Self::Workflow => "邮件自动化",
        }
    }
}
/// 可安全展示的静态事件说明。
pub struct Detail {
    /// 可供排查的固定编号。
    pub code: &'static str,
    /// 诊断严重程度。
    pub level: Level,
    /// 事件的业务来源。
    pub module: Module,
    /// 面向用户的事件名称。
    pub title: &'static str,
    /// 推荐的排查方向。
    pub help: &'static str,
}
/// 让持久化编号、界面说明和解码逻辑共用一份事件定义。
macro_rules! events {
    ($($name:ident, $code:literal, $level:ident, $module:ident, $title:literal, $help:literal;)+)=>{
        /// 只允许登记预先声明的事件，避免写入未处理的外部文本。
        #[derive(Debug,Clone,Copy,PartialEq,Eq)]
        pub enum Event{$($name,)+}
        impl Event{
            /// 查找事件对应的固定标题、等级和处理建议。
            pub fn detail(self)->Detail{
                match self{$(Self::$name=>Detail{code:$code,level:Level::$level,module:Module::$module,title:$title,help:$help},)+}
            }
            /// 从历史事件编号恢复已知类别，未知编号不作推断。
            fn decode(code:&str)->Option<Self>{match code{$($code=>Some(Self::$name),)+ _=>None}}
        }
    }
}
events! {
    Started,"APP-001",Info,System,"应用已启动","本地数据已载入，主窗口已打开。";
    Startup,"APP-101",Error,System,"启动时无法载入本地数据","检查存储设备、目录访问权限和数据库版本。若另一个 Owl 正在运行，请先关闭它。";
    Window,"APP-102",Error,System,"主窗口创建失败","重新启动应用，检查显示器和图形环境。";
    Panic,"APP-103",Error,System,"应用线程发生异常","请保存工作并重启。若反复出现，复制详情并附上复现步骤。";
    Login,"AUTH-101",Error,Account,"邮箱验证或首次同步失败","检查邮箱地址、IMAP 设置和登录凭据，授权账号须与邮箱一致。";
    OAuth,"AUTH-102",Error,Account,"浏览器授权未完成","核对桌面客户端配置和访问权限，重新发起登录。";
    Vault,"AUTH-201",Warning,Account,"旧凭据清理失败","检查系统凭据库权限。如需撤销授权，请在服务商安全设置中操作。";
    Profiles,"AUTH-103",Error,Account,"邮箱设置更新失败","检查本机凭据库和存储权限，重新打开邮箱管理核对配置。";
    Receive,"SYNC-101",Error,Sync,"收件同步失败","请在对应邮箱的同步详情中查看原因与下一步操作。";
    Partial,"SYNC-201",Warning,Sync,"部分邮件未能同步","检查已发送文件夹、邮件大小和同步限制。已成功读取的邮件仍会保留。";
    Manual,"SYNC-001",Info,Sync,"手动同步完成","已完成该邮箱的增量同步。";
    SyncLive,"SYNC-002",Info,Sync,"实时监听已恢复","此邮箱已从定时检查恢复为实时接收。";
    NoAccount,"SYNC-202",Warning,Sync,"没有可同步的邮箱","在邮箱管理中启用邮箱并完成登录后重试。";
    SyncRecovered,"SYNC-003",Info,Sync,"收信已恢复","已成功检查收件箱。";
    SyncOptional,"SYNC-207",Warning,Sync,"附加信息未能完整读取","已保留收件结果，异常连接已释放。";
    SyncProbe,"SYNC-203",Warning,Sync,"实时收信能力探测失败","本轮收信结果已保留。此邮箱暂用普通连接定时收信，稍后自动重试监听，预计时间见同步详情。";
    SyncIdle,"SYNC-204",Warning,Sync,"实时监听中断","此邮箱已退出监听，暂用普通连接定时收信，稍后自动重试监听，预计时间见同步详情。";
    SyncReuse,"SYNC-205",Warning,Sync,"复用连接收信失败","已丢弃旧连接，将按重试间隔用新连接收信。稍后自动重试监听，预计时间见同步详情。";
    SyncWorker,"SYNC-206",Warning,Sync,"智能收信任务异常退出","此邮箱将按重试间隔用普通连接收信，稍后自动重试监听，预计时间见同步详情。";
    Delivery,"SEND-101",Error,Send,"邮件投递未确认","草稿已保留。请检查服务器已发送文件夹，再决定是否重新发送。";
    SentCopy,"SEND-102",Error,Send,"邮件已投递，本地存档失败","请勿重复发送。检查本地可用空间及存储权限。";
    Draft,"SEND-103",Error,Send,"草稿未能保存","请先保留编辑内容，检查本地磁盘空间后重试。";
    Writeback,"LINK-101",Error,Link,"服务商联动未完成","核对服务商中的邮件状态和操作联动设置，重试前先检查执行记录。";
    AddFile,"FILE-101",Error,File,"添加附件失败","检查文件是否存在、是否可读，以及附件总大小是否超出限制。";
    SaveFile,"FILE-102",Error,File,"保存附件失败","检查附件缓存、目标目录权限和剩余空间。";
    Database,"DB-101",Error,Storage,"本地数据库操作失败","检查数据目录和磁盘空间。请保留数据库文件，避免直接删除。";
    Storage,"DB-102",Error,Storage,"存储维护失败","检查目标文件夹权限、剩余空间和设备连接后重试。";
    Usage,"DB-103",Error,Storage,"无法统计存储占用","检查存储位置和文件访问权限。";
    Planner,"DB-104",Error,Storage,"待办事项读取失败","检查本地数据库并重新启动应用。";
    Preferences,"AI-101",Error,Ai,"AI 设置读取或保存失败","检查系统凭据库与本地数据库，核对当前启用的密钥。";
    Models,"AI-102",Error,Ai,"模型列表拉取失败","核对 API 地址和密钥权限。如果服务商没有开放模型列表，可手动填写模型 ID。";
    Inference,"AI-103",Error,Ai,"模型调用失败","检查模型 ID、网络与调用权限，更多调用信息见 AI 助手的调用日志。";
    Test,"AI-104",Error,Ai,"模型连接测试失败","核对供应商地址、密钥和模型是否支持对话接口。";
    Automation,"AUTO-101",Error,Workflow,"邮件自动处理暂停","在邮件自动化和权限管理中检查执行状态与待审批操作。";
    Report,"AUTO-102",Error,Workflow,"邮件报告生成失败","检查报告规则、邮箱范围、模型和执行记录。";
}

/// 从异常提取允许记录的原因类别。
pub(super) fn reason(err: &anyhow::Error) -> String {
    if let Some(rusqlite::Error::SqliteFailure(sql, _)) = err.downcast_ref::<rusqlite::Error>() {
        return format!("SQLite {:?} ({})", sql.code, sql.extended_code);
    }
    if let Some(e) = err.downcast_ref::<io::Error>() {
        let kind = match e.kind() {
            io::ErrorKind::TimedOut => "连接或读写超时",
            io::ErrorKind::PermissionDenied => "访问被拒绝",
            io::ErrorKind::NotFound => "文件或目录不存在",
            io::ErrorKind::ConnectionRefused => "连接被拒绝",
            io::ErrorKind::ConnectionReset => "连接被重置",
            io::ErrorKind::StorageFull => "磁盘空间不足",
            _ => "系统读写异常",
        };
        return format!("{kind} · {:?}", e.kind());
    }
    // 上游异常可能含有邮件正文、认证 URL、密钥和路径。只提取状态码或已知类别。
    for source in err.chain() {
        let s = source.to_string();
        if let Some((_, tail)) = s.split_once("HTTP ")
            && let Some(code) = tail.get(..3).and_then(|n| n.parse::<u16>().ok())
            && (400..600).contains(&code)
        {
            return format!("HTTP {code}");
        }
        for (needle, label) in [
            ("客户端 ID", "OAuth 客户端配置缺失或无效"),
            ("应用程序 ID", "Microsoft 应用配置无效"),
            ("授权服务", "无法完成授权服务请求"),
            ("未授予", "授权未获批准"),
            ("登录已失效", "登录已失效"),
            ("凭据库", "系统凭据库不可用"),
            ("登录失败", "身份验证失败"),
            ("重新授权", "需重新授权"),
            ("未能清除", "凭据清理失败"),
            ("授权码", "登录凭据或服务配置异常"),
            ("拒绝访问", "服务商拒绝访问"),
            ("不支持模型列表", "接口未开放模型列表"),
            ("频率", "服务商限流"),
            ("邮箱服务暂不可用", "邮箱服务暂不可用"),
            ("收件连接已中断", "收件连接已中断"),
            ("预算", "预算限制"),
            ("超时", "请求超时"),
            ("timeout", "请求超时"),
            ("加密连接", "TLS 连接失败"),
            ("无法连接", "无法建立连接"),
            ("连接失败", "网络连接失败"),
            ("16 MiB", "附件超过 16 MiB"),
            ("权限", "权限不足"),
            ("数据库版本", "数据库版本不兼容"),
            ("存储设备", "存储设备不可用"),
            ("其他 Owl", "数据目录正在使用"),
            ("目录已有", "目标目录已有数据"),
        ] {
            if s.contains(needle) {
                return label.into();
            }
        }
    }
    String::new()
}
/// 一条去除敏感信息的本机诊断。
pub struct Entry {
    /// 日志递增序号。
    pub id: i64,
    /// 事件发生时间戳。
    pub at: i64,
    /// 对应的静态事件类型。
    pub event: Event,
    /// 归类后的失败原因。
    pub reason: String,
    /// 去标识化的邮箱序号。
    pub mailbox: Option<usize>,
    /// 事件发生时的软件版本。
    pub version: String,
    /// 运行平台信息。
    pub system: String,
}
impl Entry {
    /// 格式化本地事件时间。
    pub fn time(&self) -> String {
        DateTime::from_timestamp(self.at, 0)
            .map(|t| {
                t.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default()
    }
    /// 汇集不含敏感数据的运行上下文。
    pub fn context(&self) -> String {
        let mut fields = vec![];
        if let Some(n) = self.mailbox {
            fields.push(format!("邮箱 #{n}"));
        }
        if !self.reason.is_empty() {
            fields.push(self.reason.clone());
        }
        fields.join(" · ")
    }
    /// 生成可供用户复制的排错摘要。
    pub fn summary(&self) -> String {
        let d = self.event.detail();
        format!(
            "{}  {}  {}  {}  {}  {}\nOwl {} · {} · #{}\n{}",
            self.time(),
            d.level.label(),
            d.module.label(),
            d.code,
            d.title,
            self.context(),
            self.version,
            self.system,
            self.id,
            d.help
        )
    }
}
/// 一次查询的诊断结果。
pub struct Snapshot {
    /// 返回的事件列表。
    pub rows: Vec<Entry>,
    /// 是否正在使用内存日志。
    pub temporary: bool,
    /// 是否存在记录失败。
    pub failed: bool,
}
/// 独立于邮件正文库的诊断存储。
pub(super) struct Journal {
    /// 当前日志数据库连接。
    db: Option<Connection>,
    /// 当前日志是否仅在内存保留。
    pub(super) temporary: bool,
    /// 最近一次写入失败状态。
    failed: bool,
}
/// 建立磁盘或内存日志数据库。
fn init(path: Option<&Path>) -> Result<Connection> {
    let db = match path {
        Some(p) => {
            let path = p.join("runtime.sqlite");
            anyhow::ensure!(!path.is_symlink(), "日志路径不可用");
            Connection::open(path)?
        }
        None => Connection::open_in_memory()?,
    };
    configure(&db)?;
    Ok(db)
}
/// 配置诊断表和连接行为。
pub(super) fn configure(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_millis(150))?;
    db.execute_batch("PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, code TEXT NOT NULL, reason TEXT NOT NULL, mailbox INTEGER, version TEXT NOT NULL, system TEXT NOT NULL);")?;
    Ok(())
}
impl Journal {
    /// 磁盘日志不可用时降级为临时记录。
    pub(super) fn open(root: Option<&Path>) -> Self {
        let db = init(root).ok();
        let temporary = db.is_none() || root.is_none();
        Self {
            db: db.or_else(|| init(None).ok()),
            temporary,
            failed: false,
        }
    }
    /// 提供当前可写的诊断连接。
    pub(super) fn connection(&mut self) -> Result<&mut Connection> {
        self.db.as_mut().context("运行日志不可用")
    }
    /// 记录事件并控制保留上限。
    pub(super) fn write(&mut self, event: Event, reason: String, mailbox: Option<usize>, at: i64) {
        let result: Result<()> = (|| {
            let tx = self.connection()?.transaction()?;
            // 同一故障的重复记录使用新序号，用户清空旧快照时不会一并删除后到的更新。
            if reason.starts_with("会话 ")
                && let Some((group, _)) = reason.split_once(" · 首次 ")
            {
                tx.execute(
                    "DELETE FROM events WHERE code=? AND mailbox=? AND reason LIKE ?",
                    params![
                        event.detail().code,
                        mailbox.map(|v| v as i64),
                        format!("{group} · 首次 %")
                    ],
                )?;
            }
            tx.execute(
                "INSERT INTO events(at,code,reason,mailbox,version,system) VALUES(?,?,?,?,?,?)",
                params![
                    at,
                    event.detail().code,
                    reason,
                    mailbox.map(|i| i as i64),
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS
                ],
            )?;
            tx.execute(
                "DELETE FROM events WHERE at < ? OR id <= (SELECT max(id) FROM events) - ?",
                params![at - PERIOD, LIMIT],
            )?;
            tx.commit()?;
            Ok(())
        })();
        self.failed |= result.is_err();
    }
    /// 按显示顺序返回诊断快照。
    fn read(&mut self, clear: Option<i64>) -> Result<Snapshot> {
        self.query(clear, None)
    }
    /// 会话筛选和条数限制在 SQLite 内完成，不为单个邮箱构造整个活动记录。
    fn query(&mut self, clear: Option<i64>, session: Option<u64>) -> Result<Snapshot> {
        let temporary = self.temporary;
        let db = self.connection()?;
        if let Some(id) = clear {
            db.execute("DELETE FROM events WHERE id<=?", [id])?;
        }
        let mut q=db.prepare("SELECT id,at,code,reason,mailbox,version,system FROM events WHERE at>=? AND (?2 IS NULL OR reason LIKE ?2) ORDER BY id DESC LIMIT ?3")?;
        let rows = q
            .query_map(
                params![
                    Local::now().timestamp() - PERIOD,
                    session.map(|id| format!("会话 {id:016x} · %")),
                    if session.is_some() { 10 } else { LIMIT }
                ],
                |r| {
                    let code: String = r.get(2)?;
                    let Some(event) = Event::decode(&code) else {
                        return Ok(None);
                    };
                    Ok(Some(Entry {
                        id: r.get(0)?,
                        at: r.get(1)?,
                        event,
                        reason: r.get(3)?,
                        mailbox: r
                            .get::<_, Option<i64>>(4)?
                            .and_then(|i| usize::try_from(i).ok()),
                        version: r.get(5)?,
                        system: r.get(6)?,
                    }))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        drop(q);
        Ok(Snapshot {
            rows,
            temporary,
            failed: self.failed,
        })
    }
}
/// 主存储初始化失败时尝试记录固定事件。
pub fn emergency(root: &Path, event: Event, err: Option<&anyhow::Error>) {
    let home = storage::migration::emergency_dir(root);
    let mut log = Journal::open(Some(home.as_deref().unwrap_or(root)));
    log.write(
        event,
        err.map(reason).unwrap_or_default(),
        None,
        Local::now().timestamp(),
    );
}
/// 调度器只提交固定文案和计数。会话与事件编号随机生成，不从账号推导。
#[derive(Clone, Copy)]
pub struct SyncTrace {
    /// 当前账号会话随机编号。
    pub session: u64,
    /// 单次故障的随机编号，连续重复时保持不变。
    pub group: u64,
    /// 最近一次检查的随机编号。
    pub run: u64,
    /// 本次连续出现次数。
    pub count: u32,
    /// 首次发生的 Unix 秒数。
    pub first: i64,
    /// 触发来源。
    pub source: &'static str,
    /// 协议阶段。
    pub phase: &'static str,
    /// 分类后的固定原因。
    pub cause: &'static str,
    /// 已保留的收件数，失败时没有本轮统计。
    pub added: Option<usize>,
    /// 连接方式。
    pub reused: bool,
    /// 下次检查或尝试监听的等待秒数。
    pub delay: Option<u64>,
}
impl Store {
    /// 同一会话的重复异常合并保存，仅在实际发生或恢复时写入。
    pub fn trace_sync(&self, event: Event, mailbox: usize, t: SyncTrace) {
        let mut reason = format!(
            "会话 {:016x} · 事件 {:016x} · 首次 {} · 共 {} 次 · 检查 {:016x} · {} · {} · {} · {}",
            t.session,
            t.group,
            DateTime::from_timestamp(t.first, 0)
                .unwrap_or_default()
                .with_timezone(&Local)
                .format("%m-%d %H:%M:%S"),
            t.count,
            t.run,
            t.source,
            t.phase,
            t.cause,
            if t.reused {
                "复用连接"
            } else {
                "新连接"
            }
        );
        if let Some(n) = t.added {
            reason.push_str(&format!(" · 已保留新增 {n} 封"));
        }
        if let Some(delay) = t.delay {
            let task = if matches!(
                event,
                Event::SyncProbe | Event::SyncIdle | Event::SyncOptional
            ) {
                "重新检测实时监听"
            } else {
                "重试收信"
            };
            let at = Local::now() + chrono::Duration::seconds(delay.min(86400) as i64);
            reason.push_str(&format!(" · 预计 {} {task}", at.format("%m-%d %H:%M:%S")));
        }
        self.enqueue_event(event, reason, Some(mailbox));
    }
    /// 记录无需异常对象的运行事件。
    pub fn note(&self, event: Event) {
        self.log_event(event, None, None);
    }
    /// 记录经过分类的错误信息。
    pub fn error(&self, event: Event, e: &anyhow::Error) {
        self.log_event(event, Some(e), None);
    }
    /// 将应用事件转交串行日志队列。
    pub fn log_event(&self, event: Event, error: Option<&anyhow::Error>, mailbox: Option<usize>) {
        let reason = error.map(reason).unwrap_or_default();
        self.enqueue_event(event, reason, mailbox);
    }
    /// 仅接受收信层预定义的静态原因，其他错误沿用本机诊断的脱敏分类。
    pub fn log_sync_issue(&self, event: Event, cause: &'static str, mailbox: usize) {
        self.enqueue_event(event, cause.into(), Some(mailbox));
    }
    /// 仅向串行日志队列传递已脱敏内容，避免持有原始异常。
    fn enqueue_event(&self, event: Event, reason: String, mailbox: Option<usize>) {
        let at = Local::now().timestamp();
        let _ = self.jobs.send(Box::new(move |_, _, journal| {
            journal.write(event, reason, mailbox, at)
        }));
    }
    /// 仅为当前账号会话提取最近十条脱敏记录，不支持清理。
    pub fn sync_logs(&self, session: u64) -> oneshot::Receiver<Result<Snapshot>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.jobs.send(Box::new(move |_, _, journal| {
            let _ = tx.send(journal.query(None, Some(session)));
        }));
        rx
    }
    /// 只清理用户确认时已经存在的条目，保留新到的错误。
    pub fn runtime_logs(&self, clear_through: Option<i64>) -> oneshot::Receiver<Result<Snapshot>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.jobs.send(Box::new(move |_, _, journal| {
            let _ = tx.send(journal.read(clear_through));
        }));
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 启动后仍可排查且不保存凭据。
    #[test]
    fn diagnostics_survive_restart_without_storing_credentials() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (db, _, _) = Store::open_managed(tmp.path())?;
        let sensitive =
            anyhow!("HTTP 403  user@example.invalid   Bearer secret-987 /private/mail?code=abc");
        db.log_event(Event::Receive, Some(&sensitive), Some(2));
        db.error(
            Event::Models,
            &anyhow!("sk-private-456 邮件正文 /directory"),
        );
        db.note(Event::Started);
        db.flush()?;
        let mut log = Journal::open(Some(tmp.path()));
        let snap = log.read(None)?;
        assert_eq!(snap.rows.len(), 3);
        assert!(!snap.temporary && !snap.failed);
        assert_eq!(snap.rows[0].event, Event::Started);
        assert_eq!(snap.rows[2].mailbox, Some(2));
        assert_eq!(snap.rows[2].reason, "HTTP 403");
        let raw = std::fs::read(tmp.path().join("runtime.sqlite"))?;
        let out = snap.rows.iter().map(Entry::summary).collect::<String>();
        for secret in [
            "example.invalid",
            "secret-987",
            "sk-private-456",
            "邮件正文",
            "/private",
            "/directory",
        ] {
            assert!(!String::from_utf8_lossy(&raw).contains(secret) && !out.contains(secret));
        }
        db.note(Event::OAuth);
        let snapshot = db.runtime_logs(Some(snap.rows[0].id)).blocking_recv()??;
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].event, Event::OAuth);
        assert!(!db.runtime_logs(None).blocking_recv()??.rows.is_empty());
        Ok(())
    }

    /// 监听回退事件可按阶段定位，并明确普通收信和重新探测的时机。
    #[test]
    fn sync_issue_contains_phase_and_recovery() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        for event in [
            Event::SyncProbe,
            Event::SyncIdle,
            Event::SyncReuse,
            Event::SyncWorker,
        ] {
            db.log_sync_issue(event, "IMAP 响应格式异常", 3);
        }
        let snapshot = db.runtime_logs(None).blocking_recv()??;
        assert_eq!(snapshot.rows.len(), 4);
        for row in snapshot.rows {
            assert_eq!(row.context(), "邮箱 #3 · IMAP 响应格式异常");
            assert!(row.summary().contains("同步详情"));
        }
        Ok(())
    }

    /// 重复事件只保留最近一次，清除旧快照不能删除新故障或其他邮箱的事件。
    #[test]
    fn merged_sync_trace_keeps_new_sequence() -> Result<()> {
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        let mut t = SyncTrace {
            session: 1,
            group: 2,
            run: 3,
            count: 1,
            first: Local::now().timestamp(),
            source: "自动检查",
            phase: "能力探测",
            cause: "协议异常",
            added: Some(1),
            reused: true,
            delay: Some(300),
        };
        db.trace_sync(Event::SyncProbe, 0, t);
        let first = db.runtime_logs(None).blocking_recv()??.rows[0].id;
        t.count += 1;
        db.trace_sync(Event::SyncProbe, 0, t);
        db.trace_sync(Event::SyncProbe, 1, t);
        let rows = db.runtime_logs(None).blocking_recv()??.rows;
        assert_eq!(rows.len(), 2);
        assert!(rows[1].reason.contains("重新检测实时监听"));
        assert_eq!(db.sync_logs(1).blocking_recv()??.rows.len(), 2);
        assert!(db.sync_logs(3).blocking_recv()??.rows.is_empty());
        assert!(rows[1].id > first && rows[1].reason.contains("共 2 次"));
        assert_eq!(db.runtime_logs(Some(first)).blocking_recv()??.rows.len(), 2);
        Ok(())
    }
    /// 日志数量有界且清理不波及邮件。
    #[test]
    fn retention_is_bounded_and_clear_is_isolated() -> Result<()> {
        let mut log = Journal::open(None);
        let at = Local::now().timestamp();
        for _ in 0..LIMIT + 4 {
            log.write(Event::Started, String::new(), None, at);
        }
        log.write(Event::Partial, String::new(), None, at - PERIOD - 10);
        log.write(Event::Manual, String::new(), None, at);
        let snapshot = log.read(None)?;
        assert_eq!(snapshot.rows.len(), LIMIT as usize - 1);
        assert!(!snapshot.rows.iter().any(|e| e.event == Event::Partial));
        assert_eq!(
            log.connection()?
                .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))?,
            LIMIT - 1
        );
        let (db, _, _) = Store::open(Path::new(":memory:"))?;
        db.note(Event::Started);
        let before = db.runtime_logs(None).blocking_recv()??;
        db.clear_history().blocking_recv()??;
        assert_eq!(db.runtime_logs(None).blocking_recv()??.rows.len(), 1);
        assert!(
            db.runtime_logs(Some(before.rows[0].id))
                .blocking_recv()??
                .rows
                .is_empty()
        );
        Ok(())
    }
    /// 文件不可用时采用内存记录并保留故障提示。
    #[test]
    fn unavailable_file_uses_memory_and_failed_start_is_visible() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        std::fs::create_dir(tmp.path().join("runtime.sqlite"))?;
        let (db, _, _) = Store::open_managed(tmp.path())?;
        db.note(Event::Database);
        let data = db.runtime_logs(None).blocking_recv()??;
        assert!(data.temporary && data.rows.len() == 1);
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("storage.json"), "invalid")?;
        assert!(Store::open_managed(root.path()).is_err());
        let mut journal = Journal::open(Some(root.path()));
        assert_eq!(journal.read(None)?.rows[0].event, Event::Startup);
        Ok(())
    }
}
