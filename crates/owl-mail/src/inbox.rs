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
pub struct Rejected(String);
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

/// 仅对明确的凭据拒绝熔断。连接失败、过载等仍按网络异常退避。
pub(super) fn login_error(error: imap::Error, bearer: bool) -> anyhow::Error {
    let rejected = matches!(&error,imap::Error::No(msg)|imap::Error::Bad(msg)
        if ["authenticationfailed","invalid credentials","invalid password","app password","application-specific password","授权码错误","imap disabled","imap is disabled","imap access is disabled","未开启","未开通","authentication failed","login failed","invalid token"].iter().any(|v|msg.to_ascii_lowercase().contains(v)));
    let safe = if bearer && rejected {
        anyhow!("授权登录失败，请确认浏览器账号与邮箱地址一致、已允许 IMAP 并重新授权")
    } else if bearer {
        anyhow!("邮箱登录未完成，请检查网络或服务商状态")
    } else {
        password_failure(error)
    };
    if rejected {
        Rejected(safe.to_string()).into()
    } else {
        safe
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
    /// 仅在登录后由服务器声明支持时使用。
    idle: bool,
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
        let mut session = login(client, account, auth)?;
        let idle = smart
            && session
                .capabilities()
                .is_ok_and(|caps| caps.has_str("IDLE"));
        Ok(Self {
            session,
            socket,
            resume,
            stamp: None,
            idle,
        })
    }
    /// 当前服务器支持监听。
    pub fn supports_idle(&self) -> bool {
        self.idle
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
        check_selected(&mut self.session, &mut self.stamp, full, stop, known)
    }
    /// 单封补收不推进增量游标。清除快照，确保恢复监听前会检查新信。
    pub fn recover(
        &mut self,
        selected: &Skipped,
        stop: &AtomicBool,
        known: HashSet<String>,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        self.stamp = None;
        selected.fetch(&mut self.session, known, stop)
    }
    /// 已发送同步和规则处理期间可能有新信。再次选中只读收件箱，补齐监听空窗。
    pub fn wait(&mut self, duration: Duration, ready: impl FnOnce()) -> Result<bool> {
        ensure!(self.idle, "服务器未启用 IDLE");
        listen(&mut self.session, self.stamp, duration, ready)
    }
}

/// 协议工作与 TLS 建连分离，允许在内存中回放多轮相同会话。
fn check_selected(
    session: &mut imap::Session<impl Read + Write>,
    previous: &mut Option<Stamp>,
    full: bool,
    stop: &AtomicBool,
    known: impl FnOnce() -> Result<HashSet<String>>,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Acquire), "同步已取消");
    // 消费前次命令附带的异步提示，下面的 EXAMINE 会重新读取服务器快照。
    session.unsolicited_responses.try_iter().for_each(drop);
    let mailbox = session.examine("INBOX")?;
    let stamp = Stamp::from(&mailbox);
    if !full && stamp.unchanged(*previous) {
        return Ok((Vec::new(), SyncInfo::default()));
    }
    let known = known()?;
    let (incoming, mut info) = receive_selected(session, mailbox, &known, stop, full)?;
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
            "* OK ready\r\na1 OK login\r\n* CAPABILITY IMAP4rev1 IDLE\r\na2 OK caps\r\n{empty}a3 OK inbox\r\n{empty}a4 OK read\r\n+ idling\r\n* 1 EXISTS\r\na5 OK idle\r\n{one}a6 OK read\r\n* 1 FETCH (UID 9 RFC822.SIZE {n} FLAGS ())\r\na7 OK fetch\r\n* 1 FETCH (UID 9 BODY[] {{{n}}}\r\n{mail})\r\na8 OK body\r\n{one}a9 OK read\r\n{empty}a10 OK changed\r\n"
        );
        let wire = std::sync::Arc::<std::sync::Mutex<Vec<u8>>>::default();
        let mut client = imap::Client::new(Replay {
            replies: io::Cursor::new(replies.into_bytes()),
            wire: wire.clone(),
        });
        client.read_greeting()?;
        let mut session = client.login("example", "offline").map_err(|(e, _)| e)?;
        assert!(session.capabilities()?.has_str("IDLE"));
        let stop = AtomicBool::new(false);
        let mut stamp = None;
        let known = || Ok(HashSet::new());
        assert!(
            check_selected(&mut session, &mut stamp, false, &stop, known)?
                .0
                .is_empty()
        );
        let mut ready = false;
        assert!(listen(&mut session, stamp, TIMEOUT, || ready = true)? && ready);
        let (rows, _) = check_selected(&mut session, &mut stamp, false, &stop, known)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "imap-7-9");
        assert!(rows[0].unread);
        assert!(
            check_selected(&mut session, &mut stamp, false, &stop, || panic!(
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
    }
}
