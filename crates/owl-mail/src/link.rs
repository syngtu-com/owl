//! 手动操作写回。只修改指定 UID 的单个标志，或用原子 MOVE 移动，不使用永久删除。
//! @author Andersen
use super::*;
use imap::types::{Flag, Name, NameAttribute};
use owl_core::link::{Location, Operation, Pending};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
    rc::Rc,
};

/// 按明确的联动操作更新服务器状态。
pub fn apply(
    job: &Pending,
    password: &MailAuth,
    route: &Route,
    stop: &AtomicBool,
    before: impl FnOnce() -> Result<()>,
) -> Result<Option<Location>> {
    ensure!(
        !job.account.email.is_empty() && !stop.load(Ordering::Relaxed),
        "联动已取消"
    );
    execute(
        connect_imap(&job.account, route)?,
        job,
        password,
        stop,
        before,
    )
}

/// 确定移动操作对应的目标目录。
fn destination(names: &[Name], op: Operation) -> Result<String> {
    let (role, aliases): (&str, &[&str]) = match op {
        Operation::Archive(true) => (
            "\\Archive",
            &[
                "Archive", "Archives", "归档", "封存", "&X1JoYw-", "&XAFbWA-",
            ],
        ),
        Operation::Trash(true) => (
            "\\Trash",
            &[
                "Trash",
                "Deleted Items",
                "Deleted Messages",
                "Bin",
                "已删除",
                "已删除邮件",
                "废纸篓",
                "&XfJSIJZk-",
                "&XfJSIJZkkK5O9g-",
                "&Xp9+uHvT-",
                "&XfJSKpZkkPVO9g-",
            ],
        ),
        Operation::Junk(true) => (
            "\\Junk",
            &[
                "Junk",
                "Junk E-mail",
                "Spam",
                "Junk Email",
                "垃圾邮件",
                "&V4NXPpCuTvY-",
                "&V4NXPpD1TvY-",
            ],
        ),
        _ => anyhow::bail!("未知的移动目标"),
    };
    let mut special = vec![];
    let mut fallback = vec![];
    for entry in names {
        let name = entry.name();
        if name.is_empty()
            || name.chars().any(char::is_control)
            || name.eq_ignore_ascii_case("INBOX")
            || entry
                .attributes()
                .iter()
                .any(|a| matches!(a, NameAttribute::NoSelect))
        {
            continue;
        }
        let has = |role: &str| {
            entry
                .attributes()
                .iter()
                .any(|a| matches!(a,NameAttribute::Custom(s) if s.eq_ignore_ascii_case(role)))
        };
        if has(role) {
            special.push(name);
            continue;
        }
        // 不把服务商标为其他用途的目录，或同名私人子目录，当作系统目录。
        if [
            "\\Trash",
            "\\Junk",
            "\\Archive",
            "\\Sent",
            "\\Drafts",
            "\\All",
            "\\Noselect",
        ]
        .iter()
        .any(|v| has(v))
        {
            continue;
        }
        let leaf = entry
            .delimiter()
            .and_then(|sep| name.split_once(sep))
            .filter(|(parent, _)| parent.eq_ignore_ascii_case("INBOX"))
            .map_or(name, |(_, leaf)| leaf);
        if aliases.iter().any(|v| v.eq_ignore_ascii_case(leaf)) {
            fallback.push(name)
        }
    }
    match if special.is_empty() {
        &fallback[..]
    } else {
        &special[..]
    } {
        [one] => Ok(one.to_string()),
        [] => anyhow::bail!("服务商未提供可识别的 {role} 文件夹"),
        _ => anyhow::bail!("服务商存在多个 {role} 文件夹，已停止移动"),
    }
}

/// 核对身份和能力后执行单个联动动作。
fn execute(
    stream: impl Read + Write,
    job: &Pending,
    password: &MailAuth,
    stop: &AtomicBool,
    before: impl FnOnce() -> Result<()>,
) -> Result<Option<Location>> {
    let live = || -> Result<()> {
        ensure!(!stop.load(Ordering::Relaxed), "联动已取消");
        Ok(())
    };
    let loc = &job.location;
    ensure!(
        !job.account.email.is_empty()
            && loc.uid != 0
            && loc.validity != 0
            && !loc.folder.chars().any(char::is_control),
        "服务器邮件位置不可用"
    );
    let receipt = Rc::new(RefCell::new(Receipt::default()));
    let mut client = imap::Client::new(Observe(stream, receipt.clone()));
    client.read_greeting()?;
    let mut session = login(client, &job.account, password)?;
    let mailbox = session.select(&loc.folder)?;
    ensure!(!receipt.borrow().read_only, "服务商只允许读取此文件夹");
    ensure!(
        mailbox.uid_validity == Some(loc.validity),
        "服务商文件夹标识已改变，已停止联动"
    );
    let uid = loc.uid.to_string();
    let messages = session.uid_fetch(&uid, "(UID FLAGS)")?;
    let original = messages
        .iter()
        .find(|m| m.uid == Some(loc.uid))
        .context("服务商未找到对应邮件")?;
    ensure!(
        !original.flags().contains(&Flag::Deleted),
        "服务商已将邮件标记为删除"
    );
    let moved = match job.operation {
        Operation::Star(on) | Operation::Seen(on) => {
            let (flag, name) = if matches!(job.operation, Operation::Star(_)) {
                (Flag::Flagged, "\\Flagged")
            } else {
                (Flag::Seen, "\\Seen")
            };
            if original.flags().contains(&flag) != on {
                live()?;
                before()?;
                let result = session.uid_store(
                    &uid,
                    format!("{}FLAGS ({name})", if on { "+" } else { "-" }),
                )?;
                ensure!(
                    result
                        .iter()
                        .any(|m| m.uid == Some(loc.uid) && m.flags().contains(&flag) == on),
                    "服务商未确认标记变更"
                );
            }
            None
        }
        op => {
            let target = match op {
                Operation::Archive(false) | Operation::Junk(false) => "INBOX".to_owned(),
                Operation::Trash(false) => {
                    let Some(folder) = loc.before_trash.clone() else {
                        return Ok(None);
                    };
                    folder
                }
                _ => destination(&session.list(Some(""), Some("*"))?, op)?,
            };
            if loc.folder == target {
                return Ok(None);
            }
            ensure!(
                !target.is_empty() && !target.chars().any(char::is_control),
                "无效的目标文件夹"
            );
            let caps = session.capabilities()?;
            ensure!(
                caps.has_str("IMAP4rev2") || (caps.has_str("MOVE") && caps.has_str("UIDPLUS")),
                "服务商不支持 MOVE 和 UIDPLUS，邮件只在本地移动"
            );
            live()?;
            before()?;
            receipt.borrow_mut().moving = Some(loc.uid);
            session.uid_mv(&uid, &target)?;
            // 若服务商未返回新定位，禁止猜测新 UID 或重放移动。
            let (validity, uid) = receipt.borrow().new_id.unwrap_or_default();
            Some(Location {
                folder: target,
                validity,
                uid,
                before_trash: matches!(op, Operation::Trash(true)).then(|| loc.folder.clone()),
            })
        }
    };
    let _ = session.logout();
    Ok(moved)
}

/// imap 2.x 的 uid_mv 丢弃了完成行。RFC 6851 §4.3 允许 COPYUID 在带标签或不带标签的 OK 中返回。
/// 只检查有限长度的响应行；不记录发往服务器的登录信息，也不读取邮件正文。
#[derive(Default)]
struct Receipt {
    /// 尚未解析完的服务器响应行。
    line: Vec<u8>,
    /// 是否正在等待移动结果。
    moving: Option<u32>,
    /// 会话是否只允许读取。
    read_only: bool,
    /// 服务器返回的新邮件编号。
    new_id: Option<(u32, u32)>,
}
impl Receipt {
    /// 逐段收集并解析操作回执。
    fn read(&mut self, data: &[u8]) {
        for &byte in data {
            if byte == b'\n' {
                if let Ok(line) = std::str::from_utf8(&self.line) {
                    let mut parts = line.split_ascii_whitespace();
                    let _tag = parts.next();
                    if parts.next().is_some_and(|s| s.eq_ignore_ascii_case("OK")) {
                        match parts.next() {
                            Some(code) if code.eq_ignore_ascii_case("[READ-ONLY]") => {
                                self.read_only = true
                            }
                            Some(code) if code.eq_ignore_ascii_case("[COPYUID") => {
                                if let Some(expected) = self.moving
                                    && let Some(validity) =
                                        parts.next().and_then(|s| s.parse::<u32>().ok())
                                    && parts.next().and_then(|s| s.parse::<u32>().ok())
                                        == Some(expected)
                                    && let Some(uid) = parts
                                        .next()
                                        .and_then(|s| s.strip_suffix(']'))
                                        .and_then(|s| s.parse::<u32>().ok())
                                    && validity > 0
                                    && uid > 0
                                {
                                    self.new_id = Some((validity, uid));
                                }
                            }
                            _ => (),
                        }
                    }
                }
                self.line.clear();
            } else if self.line.len() < 256 {
                self.line.push(byte)
            }
        }
    }
}
/// 首项转发协议读写，第二项与调用方共享服务器回执。
struct Observe<S>(S, Rc<RefCell<Receipt>>);
impl<S: Read> Read for Observe<S> {
    /// 封装读取并同步记录响应。
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.borrow_mut().read(&buf[..n]);
        Ok(n)
    }
}
impl<S: Write> Write for Observe<S> {
    /// 转发客户端写入操作。
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }
    /// 确保待发送的命令写入底层流。
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 联动测试按顺序读取预设响应，将发出的命令写入第二个缓冲区。
    struct Script<'a>(&'a [u8], &'a mut Vec<u8>);
    impl Read for Script<'_> {
        /// 依次返回预设服务器数据。
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let len = buf.len().min(
                self.0
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(self.0.len(), |n| n + 1),
            );
            self.0.read(&mut buf[..len])
        }
    }
    impl Write for Script<'_> {
        /// 捕获客户端发出的命令。
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.1.write(buf)
        }
        /// 模拟客户端提交命令。
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    /// 在模拟会话中执行联动请求。
    fn run(
        op: Operation,
        loc: Location,
        responses: &str,
        stop: bool,
    ) -> (Result<Option<Location>>, String) {
        let job = Pending {
            seq: 1,
            account: Account {
                email: "test@example.com".into(),
                ..Default::default()
            },
            credential: String::new(),
            location: loc,
            mail_id: "imap-12-34".into(),
            operation: op,
        };
        let response = format!("* OK ready\r\na1 OK login\r\n{responses}");
        let mut commands = vec![];
        let outcome = execute(
            Script(response.as_bytes(), &mut commands),
            &job,
            &MailAuth::Password("test".into()),
            &AtomicBool::new(stop),
            || Ok(()),
        );
        (outcome, String::from_utf8(commands).unwrap())
    }
    /// 构造具备原始服务器位置的测试邮件。
    fn original() -> Location {
        Location::original("imap-12-34").unwrap()
    }
    /// 模拟会话的初始服务器响应。
    const PRE: &str = "* 1 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na2 OK [READ-WRITE] select\r\n* 1 FETCH (UID 34 FLAGS ())\r\na3 OK fetch\r\n";
    /// 仅写入请求中的标志并检查回执。
    #[test]
    fn writes_only_requested_flags_and_checks_reply() {
        for (op, flag, add) in [
            (Operation::Star(true), "\\Flagged", true),
            (Operation::Seen(false), "\\Seen", false),
        ] {
            let before = if add {
                PRE.into()
            } else {
                PRE.replace("FLAGS ()", "FLAGS (\\Seen \\Flagged)")
            };
            let responses = format!(
                "{before}* 1 FETCH (UID 34 FLAGS (\\Flagged))\r\na4 OK stored\r\n* BYE done\r\na5 OK logout\r\n"
            );
            let (out, cmd) = run(op, original(), &responses, false);
            assert!(out.unwrap().is_none());
            assert!(
                cmd.contains(&format!(
                    "UID STORE 34 {}FLAGS ({flag})",
                    if add { "+" } else { "-" }
                )),
                "{cmd}"
            );
            assert!(!cmd.contains("EXPUNGE"));
        }
        let responses = format!("{PRE}a4 OK nothing\r\n");
        assert!(
            run(Operation::Star(true), original(), &responses, false)
                .0
                .is_err()
        );
    }
    /// 移动和还原跟随新编号且不清空目录。
    #[test]
    fn move_and_restore_follow_new_uids_without_expunge() {
        for (op, role) in [
            (Operation::Archive(true), "Archive"),
            (Operation::Trash(true), "Trash"),
            (Operation::Junk(true), "Junk"),
        ] {
            let response = format!(
                "{PRE}* LIST (\\{role}) \"/\" \"Server Folder\"\r\na4 OK list\r\n* CAPABILITY IMAP4rev1 UIDPLUS MOVE\r\na5 OK cap\r\n* OK [COPYUID 21 34 76] moved\r\n* 1 EXPUNGE\r\na6 OK moved\r\n* BYE done\r\na7 OK logout\r\n"
            );
            let (out, cmd) = run(op, original(), &response, false);
            let moved = out.unwrap().unwrap();
            assert_eq!((moved.validity, moved.uid), (21, 76));
            assert!(cmd.contains("UID MOVE 34 \"Server Folder\""), "{cmd}");
            assert!(!cmd.contains("EXPUNGE") && !cmd.contains("DELETE") && !cmd.contains("COPY "));
            let restore = match op {
                Operation::Trash(_) => Operation::Trash(false),
                Operation::Archive(_) => Operation::Archive(false),
                _ => Operation::Junk(false),
            };
            let pre = PRE
                .replace("UIDVALIDITY 12", "UIDVALIDITY 21")
                .replace("UID 34", "UID 76");
            let response = format!(
                "{pre}* CAPABILITY IMAP4rev1 UIDPLUS MOVE\r\na4 OK cap\r\na5 OK [COPYUID 12 76 67] moved\r\n* BYE done\r\na6 OK logout\r\n"
            );
            let (out, cmd) = run(restore, moved, &response, false);
            assert_eq!(out.unwrap().unwrap().download_id(), "imap-12-67");
            assert!(
                cmd.contains("SELECT \"Server Folder\"") && cmd.contains("UID MOVE 76 \"INBOX\""),
                "{cmd}"
            );
        }
    }
    /// 过期、只读、取消或不支持时禁止移动。
    #[test]
    fn refuses_stale_identity_read_only_cancelled_and_unsupported_moves() {
        let op = Operation::Trash(true);
        for (response, stop) in [
            (PRE.replace("UIDVALIDITY 12", "UIDVALIDITY 99"), false),
            (PRE.replace("UID 34", "UID 11"), false),
            (PRE.replace("READ-WRITE", "READ-ONLY"), false),
            (
                format!(
                    "{PRE}* LIST () \"/\" \"Trash\"\r\na4 OK list\r\n* CAPABILITY IMAP4rev1 UIDPLUS\r\na5 OK cap\r\n"
                ),
                false,
            ),
            (
                format!("{PRE}* LIST () \"/\" \"Private/Trash\"\r\na4 OK list\r\n"),
                false,
            ),
            (
                format!(
                    "{PRE}* LIST () \"/\" \"Trash\"\r\na4 OK list\r\n* CAPABILITY IMAP4rev1 UIDPLUS MOVE\r\na5 OK cap\r\n"
                ),
                true,
            ),
        ] {
            let (result, commands) = run(op, original(), &response, stop);
            assert!(result.is_err());
            assert!(
                !commands.contains("UID MOVE")
                    && !commands.contains("STORE")
                    && !commands.contains("EXPUNGE")
            );
        }
    }
}
