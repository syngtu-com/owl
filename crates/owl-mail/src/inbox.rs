//! 可复用的只读收件会话。所有阻塞调用仅在后台线程执行。@author Andersen
use super::*;
use imap::extensions::idle::{SetReadTimeout, WaitOutcome};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    sync::Arc,
    time::Instant,
};

/// 显式拒绝认证时停止自动重试，不保留服务端原始回显。
#[derive(Debug)]
pub struct Rejected(String, bool);
impl Rejected {
    /// 服务器明确禁止 IMAP 时应提示开启，避免反复请求凭据。
    pub fn disabled(&self) -> bool {
        self.1
    }
}
/// 服务端限流时手动检查和联网补偿均须遵守冷却时间。
#[derive(Debug)]
pub struct Limited;
impl std::fmt::Display for Limited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("服务商限制登录频率，请稍后重试")
    }
}
impl std::error::Error for Limited {}
/// 仅传输错误允许在明确联网时提前检查。
pub fn interrupted(error: &anyhow::Error) -> bool {
    error.chain().any(|e| e.to_string() == "无法连接服务器")
        || matches!(
            error.downcast_ref::<imap::Error>(),
            Some(imap::Error::Io(_) | imap::Error::ConnectionLost)
        )
        || error.downcast_ref::<io::Error>().is_some_and(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::TimedOut
                    | io::ErrorKind::WouldBlock
                    | io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionRefused
                    | io::ErrorKind::NotConnected
                    | io::ErrorKind::NetworkUnreachable
                    | io::ErrorKind::HostUnreachable
                    | io::ErrorKind::NetworkDown
                    | io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::BrokenPipe
            )
        })
}
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

/// 只保留协议错误类别，禁止把 IMAP 原始响应、认证材料及线程异常载荷送入日志。
pub fn sync_reason(error: &anyhow::Error) -> Option<&'static str> {
    if let Some(e) = error.downcast_ref::<Rejected>() {
        return Some(if e.disabled() {
            "未启用 IMAP"
        } else {
            "登录凭据被拒绝"
        });
    }
    if error.is::<Limited>() {
        return Some("服务商限制登录频率");
    }
    if !error.is::<imap::Error>() && !error.is::<tokio::task::JoinError>() {
        let message = error.to_string();
        for (needle, reason) in [
            ("邮箱服务暂不可用", "邮箱服务暂不可用"),
            ("登录失败", "身份验证失败"),
            ("登录未完成", "登录未完成"),
            ("加密连接", "TLS 连接失败"),
            ("凭据库", "本机凭据不可用"),
            ("授权或网络已变化", "收信配置已更新"),
        ] {
            if message.contains(needle) {
                return Some(reason);
            }
        }
    }
    if interrupted(error) && !error.is::<imap::Error>() {
        return Some("网络连接中断");
    }
    if let Some(join) = error.downcast_ref::<tokio::task::JoinError>() {
        return Some(if join.is_panic() {
            "同步线程异常退出"
        } else {
            "同步任务被中止"
        });
    }
    Some(match error.downcast_ref::<imap::Error>()? {
        // 仅映射本机固定代号。未知响应、扩展名及服务端原文一律不进入日志。
        imap::Error::Parse(imap::error::ParseError::Unexpected(kind)) => match kind.as_str() {
            "cap.tag" => "CAPABILITY · 结束响应编号不匹配",
            "cap.missing" => "CAPABILITY · 缺少能力列表",
            "cap.limit" => "CAPABILITY · 响应超过限制",
            "cap.atom" => "CAPABILITY · 能力名称格式异常",
            "cap.frame" => "CAPABILITY · 响应行不完整",
            "cap.status" => "CAPABILITY · 结束状态异常",
            "cap.extension" => "CAPABILITY · 无法识别的响应或扩展",
            _ => "IMAP 响应格式异常",
        },
        imap::Error::Parse(_) => "IMAP 响应格式异常",
        imap::Error::ConnectionLost => "IMAP 连接已关闭",
        imap::Error::Bad(_) => "服务器不接受此命令（BAD）",
        imap::Error::No(_) => "服务器拒绝此次操作（NO）",
        imap::Error::Io(e) => match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "IMAP 读写超时",
            io::ErrorKind::ConnectionReset => "IMAP 连接被重置",
            _ => "IMAP 连接读写失败",
        },
        _ => "IMAP 命令执行失败",
    })
}

/// 同一次分类决定脱敏提示和是否暂停收信。临时过载或连接中断保留自动退避。
pub(super) fn login_error(error: imap::Error, bearer: bool) -> anyhow::Error {
    let reason = match &error {
        imap::Error::No(message) | imap::Error::Bad(message) => message.to_ascii_lowercase(),
        _ => String::new(),
    };
    let contains = |terms: &[&str]| terms.iter().any(|term| reason.contains(term));
    if contains(&[
        "too many",
        "rate limit",
        "login frequency",
        "频率过高",
        "过于频繁",
    ]) {
        return Limited.into();
    }
    if contains(&["[unavailable]", "temporarily unavailable"]) {
        return anyhow!("邮箱服务暂不可用，请稍后重试");
    }
    let disabled = contains(&[
        "imap disabled",
        "imap is disabled",
        "imap access is disabled",
        "imap not enabled",
        "imap is not enabled",
        "未开启",
        "未开通",
    ]);
    if disabled
        || contains(&[
            "authenticationfailed",
            "authentication failed",
            "invalid credentials",
            "invalid password",
            "app password",
            "application-specific password",
            "login failed",
            "invalid token",
            "incorrect password",
            "wrong password",
            "授权码错误",
            "密码错误",
            "用户名或密码不正确",
        ])
    {
        let hint = if bearer {
            "授权登录失败，请确认浏览器账号与邮箱地址一致、已允许 IMAP 并重新授权"
        } else if disabled {
            "邮箱未开启 IMAP，请先在服务商设置中启用客户端访问"
        } else {
            "登录凭据被拒绝，请核对地址并重新生成授权码或应用专用密码"
        };
        return Rejected(hint.into(), disabled).into();
    }
    if matches!(error, imap::Error::Io(_) | imap::Error::ConnectionLost) {
        return anyhow::Error::new(error).context("收件连接已中断，请检查网络或代理");
    }
    if bearer {
        return anyhow!("邮箱登录未完成，请检查网络或服务商状态");
    }
    match error {
        imap::Error::No(_) | imap::Error::Bad(_) => {
            anyhow!("登录失败，请检查邮箱、授权码及 IMAP 服务")
        }
        _ => anyhow!("收件登录未完成，请检查服务器配置"),
    }
}

/// 库在 IDLE 返回后会清空读超时。恢复普通命令的上限，避免 DONE 永久占用线程。
struct Transport {
    /// 使用原有代理、端口及证书验证。
    tls: native_tls::TlsStream<TcpStream>,
    /// IDLE 期间的绝对截止时间，服务器保活行不能延后补偿检查。
    deadline: Option<Instant>,
    /// 手动检查仅提前结束 IDLE，不断开已授权连接。
    resume: Arc<AtomicBool>,
}
impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(end) = self.deadline else {
            return self.tls.read(buf);
        };
        // 仅使用本地读超时观察唤醒信号，不向服务器发送额外命令。
        loop {
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() || self.resume.swap(false, Ordering::AcqRel) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.tls
                .get_ref()
                .set_read_timeout(Some(remaining.min(Duration::from_secs(2))))?;
            match self.tls.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                result => return result,
            }
        }
    }
}
impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tls.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tls.flush()
    }
}
impl SetReadTimeout for Transport {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> imap::error::Result<()> {
        self.deadline = timeout.map(|t| Instant::now() + t);
        self.tls
            .get_ref()
            .set_read_timeout(Some(timeout.unwrap_or(TIMEOUT)))?;
        Ok(())
    }
}

/// 只可用来中止当前连接，没有读写接口。
pub struct Interrupt {
    /// 用于撤权、关窗和断线恢复的底层套接字。
    socket: TcpStream,
    /// 在复用连接的前提下退出监听。
    resume: Arc<AtomicBool>,
}
impl Interrupt {
    /// 手动刷新优先复用连接，由监听线程正常发送 DONE。
    pub fn resume(&self) {
        self.resume.store(true, Ordering::Release)
    }
    /// 唤醒阻塞在 IDLE 的连接。套接字被关闭后禁止复用。
    pub fn stop(&self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

/// UID 命名空间、下一编号及服务器邮件数，缺少可靠编号时禁止跳过下载检查。
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
struct Stamp(Option<u32>, Option<u32>, u32);
impl From<&imap::types::Mailbox> for Stamp {
    fn from(m: &imap::types::Mailbox) -> Self {
        Self(m.uid_validity, m.uid_next, m.exists)
    }
}
impl Stamp {
    /// 只有服务器明确给出两个 UID 参数时才允许快速返回。
    fn unchanged(self, previous: Option<Self>) -> bool {
        self.0.is_some() && self.1.is_some() && previous == Some(self)
    }
}

/// 账号绑定由应用层核对，不保存密码或令牌。
pub struct Inbox {
    /// 每个连接同一时刻只执行一个命令。
    session: imap::Session<Transport>,
    /// 用于取消当前套接字。
    socket: TcpStream,
    /// 仍在当前账号内使用的手动唤醒信号。
    resume: Arc<AtomicBool>,
    /// 上一次成功扫描的收件箱位置。
    stamp: Option<Stamp>,
    /// 未探测、支持、禁用或不支持。只有智能模式的常驻连接才需要探测。
    idle: Option<bool>,
}
impl Inbox {
    /// 建立已授权会话。只有智能同步需要探测 IDLE。
    pub fn open(account: &Account, auth: &MailAuth, route: &Route, smart: bool) -> Result<Self> {
        let tls = connect_imap(account, route)?;
        let socket = tls.get_ref().try_clone()?;
        let resume = Arc::new(AtomicBool::new(false));
        let mut client = imap::Client::new(Transport {
            resume: resume.clone(),
            tls,
            deadline: None,
        });
        client.read_greeting()?;
        let session = login(client, account, auth)?;
        Ok(Self {
            session,
            socket,
            resume,
            stamp: None,
            idle: (!smart).then_some(false),
        })
    }
    /// 是否允许在收信完成后探测或继续监听。
    pub fn can_listen(&self) -> bool {
        self.idle != Some(false)
    }
    /// 失败的能力探测可能留下未消费的响应，调用方必须丢弃连接。
    pub fn probe_idle(&mut self) -> Result<bool> {
        probe_idle(&mut self.session, &mut self.idle)
    }
    /// 为调度器保留独立的取消能力。
    pub fn interrupt(&self) -> Result<Interrupt> {
        Ok(Interrupt {
            socket: self.socket.try_clone()?,
            resume: self.resume.clone(),
        })
    }
    /// 先检查编号，只有发生变化或定期校准时才读取本地索引和拉取新邮件。
    pub fn check(
        &mut self,
        full: bool,
        stop: &AtomicBool,
        known: impl FnOnce() -> Result<HashSet<String>>,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        self.check_with_folders(full, &FolderSelection::default(), stop, known)
    }
    /// 使用当前邮箱授权的附加目录，仅完整同步读取；轻量检查仍只访问收件箱。
    pub fn check_with_folders(
        &mut self,
        full: bool,
        folders: &FolderSelection,
        stop: &AtomicBool,
        known: impl FnOnce() -> Result<HashSet<String>>,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        check_selected(
            &mut self.session,
            &mut self.stamp,
            full.then_some(folders),
            stop,
            known,
        )
    }
    /// 单封补收不推进增量游标。清除快照，确保恢复监听前会检查新信。
    pub fn recover(
        &mut self,
        selected: &Skipped,
        stop: &AtomicBool,
        known: HashSet<String>,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        self.recover_with_folders(selected, &FolderSelection::default(), stop, known)
    }
    /// 补收之前重新核对当前邮箱的目录授权，禁止使用已停用目录的旧选择。
    pub fn recover_with_folders(
        &mut self,
        selected: &Skipped,
        folders: &FolderSelection,
        stop: &AtomicBool,
        known: HashSet<String>,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        ensure!(selected.enabled(folders), "无法补同步");
        self.stamp = None;
        selected.fetch(&mut self.session, known, stop)
    }
    /// 已发送同步和规则处理期间可能有新信。再次选中只读收件箱，补齐监听空窗。
    pub fn wait(&mut self, duration: Duration, ready: impl FnOnce()) -> Result<bool> {
        ensure!(self.idle == Some(true), "服务器未启用 IDLE");
        listen(&mut self.session, self.stamp, duration, ready)
    }
}

/// 可选命令只在已完成增量收信之后执行。正常缺少 IDLE 时复用连接轮询，不重复探测。
fn probe_idle(
    session: &mut imap::Session<impl Read + Write>,
    idle: &mut Option<bool>,
) -> Result<bool> {
    if let Some(supported) = *idle {
        return Ok(supported);
    }
    let supported = session.idle_supported()?;
    *idle = Some(supported);
    Ok(supported)
}

/// 协议工作与 TLS 建连分离，允许在内存中回放多轮相同会话。
fn check_selected(
    session: &mut imap::Session<impl Read + Write>,
    previous: &mut Option<Stamp>,
    folders: Option<&FolderSelection>,
    stop: &AtomicBool,
    known: impl FnOnce() -> Result<HashSet<String>>,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Acquire), "同步已取消");
    // 消费前次命令附带的异步提示，下面的 EXAMINE 会重新读取服务器快照。
    session.unsolicited_responses.try_iter().for_each(drop);
    let mailbox = session.examine("INBOX")?;
    let stamp = Stamp::from(&mailbox);
    if folders.is_none() && stamp.unchanged(*previous) {
        return Ok((Vec::new(), SyncInfo::default()));
    }
    let known = known()?;
    let (incoming, mut info) = receive_selected(session, mailbox, &known, stop, folders)?;
    info.initial = known.is_empty();
    *previous = Some(stamp);
    Ok((incoming, info))
}

/// IDLE 的握手、通知和 DONE 都在同一会话上完成。
fn listen(
    session: &mut imap::Session<impl Read + Write + SetReadTimeout>,
    previous: Option<Stamp>,
    duration: Duration,
    ready: impl FnOnce(),
) -> Result<bool> {
    let selected = session.examine("INBOX")?;
    if Some(Stamp::from(&selected)) != previous {
        return Ok(true);
    }
    let handle = session.idle()?;
    ready();
    Ok(handle.wait_with_timeout(duration)? == WaitOutcome::MailboxChanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    mod folders;
    /// 合成服务器只回应预定脚本，所有 IMAP 命令写到内存。
    struct Replay {
        /// 服务端响应。
        replies: io::Cursor<Vec<u8>>,
        /// 客户端写入的命令。
        wire: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    }
    impl Read for Replay {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            self.replies.read(bytes)
        }
    }
    impl Write for Replay {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.wire.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl SetReadTimeout for Replay {
        fn set_read_timeout(&mut self, _: Option<Duration>) -> imap::error::Result<()> {
            Ok(())
        }
    }
    /// 验证只登录一次，IDLE 收到新信后只读拉取；相同快照不再读取本地 UID 集合。
    #[test]
    fn live_session_keeps_one_login_and_skips_unchanged_inbox() -> Result<()> {
        let empty = "* 0 EXISTS\r\n* OK [UIDVALIDITY 7] validity\r\n* OK [UIDNEXT 9] next\r\n";
        let one = "* 1 EXISTS\r\n* OK [UIDVALIDITY 7] validity\r\n* OK [UIDNEXT 10] next\r\n";
        let mail = "From: test@example.invalid\r\nSubject: Code\r\n\r\nTest";
        let n = mail.len();
        let replies = format!(
            "* OK ready\r\na1 OK login\r\n{empty}a2 OK inbox\r\n* OK [ALERT] hello\r\n*  cApAbIlItY  IMAP4rev1\tidle X-PRIVATE   \r\na3 OK caps\r\n{empty}a4 OK read\r\n+ idling\r\n* 1 EXISTS\r\na5 OK idle\r\n{one}a6 OK read\r\n* 1 FETCH (UID 9 RFC822.SIZE {n} FLAGS ())\r\na7 OK fetch\r\n* 1 FETCH (UID 9 BODY[] {{{n}}}\r\n{mail})\r\na8 OK body\r\n{one}a9 OK read\r\n{empty}a10 OK changed\r\n"
        );
        let wire = std::sync::Arc::<std::sync::Mutex<Vec<u8>>>::default();
        let mut client = imap::Client::new(Replay {
            replies: io::Cursor::new(replies.into_bytes()),
            wire: wire.clone(),
        });
        client.read_greeting()?;
        let mut session = client.login("example", "offline").map_err(|(e, _)| e)?;
        let stop = AtomicBool::new(false);
        let mut stamp = None;
        let known = || Ok(HashSet::new());
        assert!(
            check_selected(&mut session, &mut stamp, None, &stop, known)?
                .0
                .is_empty()
        );
        let mut idle = None;
        assert!(probe_idle(&mut session, &mut idle)?);
        assert!(probe_idle(&mut session, &mut idle)?);
        let mut ready = false;
        assert!(listen(&mut session, stamp, TIMEOUT, || ready = true)? && ready);
        let (rows, _) = check_selected(&mut session, &mut stamp, None, &stop, known)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "imap-7-9");
        assert!(rows[0].unread);
        assert!(
            check_selected(&mut session, &mut stamp, None, &stop, || panic!(
                "不应扫描数据库"
            ))?
            .0
            .is_empty()
        );
        assert!(listen(&mut session, stamp, TIMEOUT, || panic!(
            "切换期间有更新"
        ))?);
        let commands = String::from_utf8(wire.lock().unwrap().clone())?;
        assert_eq!(commands.matches("LOGIN").count(), 1);
        assert!(commands.contains("IDLE\r\nDONE\r\n") && commands.contains("BODY.PEEK[]"));
        assert!(!commands.contains("LIST ") && !commands.contains("STORE "));
        Ok(())
    }
    /// 企业网关可能在命令结束前返回无法解析的扩展。探测失败后不再发送 EXAMINE 消费残留标签。
    #[test]
    fn optional_probe_does_not_break_ordinary_mail() -> Result<()> {
        for (reply, reason) in [
            (
                "* UNKNOWN private\r\na3 OK caps",
                Some("CAPABILITY · 无法识别的响应或扩展"),
            ),
            (
                "* CAPABILITY IDLE\r\na4 OK caps",
                Some("CAPABILITY · 结束响应编号不匹配"),
            ),
            ("a3 OK caps", Some("CAPABILITY · 缺少能力列表")),
            (
                "* CAPABILITY IDLE{3}\r\na3 OK caps",
                Some("CAPABILITY · 能力名称格式异常"),
            ),
            ("* CAPABILITY IMAP4rev1 X-IDLE IDLE2\r\na3 OK caps", None),
            (
                "* CAPABILITY IMAP4rev1 IDLE\r\na3 NO private",
                Some("服务器拒绝此次操作（NO）"),
            ),
            ("a3 BAD private", Some("服务器不接受此命令（BAD）")),
            ("a3 NO private", Some("服务器拒绝此次操作（NO）")),
            ("* CAPABILITY IMAP4rev1\r\na3 OK caps", None),
        ] {
            let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
            let replies =
                format!("* OK ready\r\na1 OK login\r\n* 0 EXISTS\r\na2 OK inbox\r\n{reply}\r\n");
            let mut client = imap::Client::new(Replay {
                replies: io::Cursor::new(replies.into_bytes()),
                wire: wire.clone(),
            });
            client.read_greeting()?;
            let mut session = client.login("example", "offline").map_err(|(e, _)| e)?;
            let mut stamp = None;
            check_selected(
                &mut session,
                &mut stamp,
                None,
                &AtomicBool::new(false),
                || Ok(HashSet::new()),
            )?;
            assert!(stamp.is_some());
            let mut idle = None;
            let result = probe_idle(&mut session, &mut idle);
            if reason.is_some() {
                assert_eq!(sync_reason(&result.unwrap_err()), reason);
            } else {
                assert!(!result? && !probe_idle(&mut session, &mut idle)?);
            }
            let commands = String::from_utf8(wire.lock().unwrap().clone())?;
            assert_eq!(commands.matches("EXAMINE").count(), 1);
            assert_eq!(commands.matches("CAPABILITY").count(), 1);
            assert!(commands.ends_with("a3 CAPABILITY\r\n"));
        }
        Ok(())
    }
    /// 真实协议流程回放。可选命令失败保留已接收的邮件，不能继续消费残留编号。
    #[test]
    fn optional_commands_preserve_mail_and_invalidate_incomplete_sessions() -> Result<()> {
        let raw = "From: sender@example.invalid\r\nSubject: Test\r\n\r\nOffline";
        let n = raw.len();
        for (extra, reply, stage) in [
            (false, "a5 BAD unsupported\r\n", None),
            (
                false,
                "* UNKNOWN extension\r\na5 OK list\r\n",
                Some("文件夹列表"),
            ),
            (
                true,
                "* UNKNOWN extension\r\na5 OK envelope\r\n",
                Some("补取信封"),
            ),
        ] {
            let big = if extra {
                "* 2 FETCH (UID 2 RFC822.SIZE 20000000 FLAGS ())\r\n"
            } else {
                ""
            };
            let count = if extra { 2 } else { 1 };
            let data = format!(
                "* OK ready\r\na1 OK login\r\n* {count} EXISTS\r\n* NO [ALERT] Storage\r\n* OK [UIDVALIDITY 7] valid\r\na2 OK inbox\r\n* 1 FETCH (UID 1 RFC822.SIZE {n} FLAGS ())\r\n{big}a3 OK heads\r\n* 1 FETCH (UID 1 BODY[] {{{n}}}\r\n{raw})\r\na4 OK body\r\n{reply}"
            );
            let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
            let mut c = imap::Client::new(Replay {
                replies: io::Cursor::new(data.into_bytes()),
                wire: wire.clone(),
            });
            c.read_greeting()?;
            let mut session = c.login("example", "offline").map_err(|(e, _)| e)?;
            let (mail, info) = check_selected(
                &mut session,
                &mut None,
                Some(&FolderSelection::default()),
                &AtomicBool::new(false),
                || Ok(HashSet::new()),
            )?;
            assert_eq!(mail.len(), 1);
            assert_eq!(info.discard.map(|v| v.0), stage);
            assert_eq!(info.pending.len(), usize::from(extra));
            let commands = String::from_utf8(wire.lock().unwrap().clone())?;
            assert!(!commands.contains("a6 ") && (!extra || !commands.contains("LIST ")));
        }
        Ok(())
    }
    /// 监听握手失败禁止写 DONE。退出后必须收到匹配编号的成功标记。
    #[test]
    fn idle_requires_confirmed_completion() -> Result<()> {
        for (reply, done) in [
            ("a3 BAD disabled", false),
            ("a3 OK unexpected", false),
            (
                "+ idling\r\n* 1 EXISTS\r\n* UNKNOWN extra\r\na3 OK idle",
                true,
            ),
            ("+ idling\r\n* 1 EXISTS\r\na3 BAD idle", true),
            ("+ idling\r\n* 1 EXISTS\r\na2 OK stale", true),
        ] {
            let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
            let data =
                format!("* OK ready\r\na1 OK login\r\n* 0 EXISTS\r\na2 OK inbox\r\n{reply}\r\n");
            let mut c = imap::Client::new(Replay {
                replies: io::Cursor::new(data.into_bytes()),
                wire: wire.clone(),
            });
            c.read_greeting()?;
            let mut session = c.login("example", "offline").map_err(|(e, _)| e)?;
            assert!(listen(&mut session, Some(Stamp(None, None, 0)), TIMEOUT, || {}).is_err());
            assert_eq!(
                String::from_utf8(wire.lock().unwrap().clone())?
                    .matches("DONE")
                    .count(),
                usize::from(done)
            );
        }
        Ok(())
    }
    /// 相同数量下发生新增和删除、服务器重建邮箱、缺省 UIDNEXT 都不能误跳过。
    #[test]
    fn verify_stamp() {
        let old = Stamp(Some(1), Some(8), 7);
        assert!(old.unchanged(Some(old)));
        for new in [
            Stamp(Some(2), Some(8), 7),
            Stamp(Some(1), Some(9), 7),
            Stamp(Some(1), Some(8), 6),
            Stamp(Some(1), None, 7),
        ] {
            assert!(!new.unchanged(Some(old)));
        }
        assert!(!Stamp(None, None, 1).unchanged(Some(Stamp(None, None, 1))));
    }
    /// 退避和授权失败分开，服务商原文不得进入日志。
    #[test]
    fn authentication_failure() {
        let e = login_error(
            imap::Error::No("[AUTHENTICATIONFAILED] private".into()),
            false,
        );
        assert!(e.is::<Rejected>() && !e.to_string().contains("private"));
        assert!(!login_error(imap::Error::No("[UNAVAILABLE] retry".into()), true).is::<Rejected>());
        for reason in ["IMAP not enabled", "密码错误", "incorrect password"] {
            let error = login_error(imap::Error::No(format!("{reason} private")), false);
            assert!(error.is::<Rejected>() && !error.to_string().contains("private"));
        }
        let limited = login_error(
            imap::Error::No("Login failed: too many attempts private".into()),
            false,
        );
        assert!(!limited.is::<Rejected>() && !limited.to_string().contains("private"));
    }
}
