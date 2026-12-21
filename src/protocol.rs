//! 在 Tokio 阻塞线程上执行 IMAP 只读拉取与 SMTP 投递。
use crate::model::{Account, File, Folder, Mail};
use anyhow::{Context, Result, anyhow, ensure};
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Attachment, Mailboxes, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
};
use mail_parser::{MessageParser, MimeHeaders};
use std::{
    collections::HashSet,
    net::{TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(20);
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

fn endpoint(value: &str, default: u16) -> Result<(&str, u16)> {
    let (host, port) = match value.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().context("端口无效")?),
        None => (value, default),
    };
    ensure!(
        !host.is_empty()
            && port != 0
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')),
        "请填写服务器域名，可在域名后加端口号"
    );
    Ok((host, port))
}
pub fn validate(a: &Account) -> Result<()> {
    a.email.parse::<lettre::Address>().context("邮箱地址无效")?;
    endpoint(&a.imap, 993)?;
    endpoint(&a.smtp, 465)?;
    Ok(())
}
fn decode(bytes: &[u8]) -> Result<Mail> {
    let msg = MessageParser::default()
        .parse(bytes)
        .context("无法解析邮件")?;
    let from = msg.from().and_then(|a| a.first());
    let recipients = |a: Option<&mail_parser::Address>| {
        a.map(|a| {
            a.iter()
                .filter_map(|m| m.address())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
    };
    let files = msg
        .attachments()
        .map(|f| {
            File::new(
                f.attachment_name().unwrap_or("附件.bin"),
                f.contents().to_vec(),
            )
        })
        .collect();
    Ok(Mail {
        from: from.and_then(|a| a.address()).unwrap_or("未知地址").into(),
        name: from.and_then(|a| a.name()).unwrap_or("").into(),
        to: recipients(msg.to()),
        cc: recipients(msg.cc()),
        reply_to: recipients(msg.reply_to()),
        subject: msg.subject().unwrap_or_default().into(),
        message_id: msg.message_id().unwrap_or_default().into(),
        time: msg.date().map(|d| d.to_timestamp()).unwrap_or_default(),
        body: msg.body_text(0).unwrap_or_default().replace("\r\n", "\n"),
        files,
        ..Mail::default()
    })
}

pub fn receive(
    a: &Account,
    password: &str,
    known: HashSet<String>,
    stop: &AtomicBool,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    validate(a)?;
    let (host, port) = endpoint(&a.imap, 993)?;
    let tcp = (host, port)
        .to_socket_addrs()?
        .find_map(|ip| TcpStream::connect_timeout(&ip, TIMEOUT).ok())
        .context("无法连接 IMAP 服务器")?;
    tcp.set_read_timeout(Some(TIMEOUT))?;
    tcp.set_write_timeout(Some(TIMEOUT))?;
    let tls = native_tls::TlsConnector::new()?
        .connect(host, tcp)
        .context("IMAP 加密连接失败")?;
    pull(tls, a, password, known, stop)
}

/// 分离加密连接和协议会话，方便在内存里回放服务器响应。
fn pull(
    stream: impl std::io::Read + std::io::Write,
    a: &Account,
    password: &str,
    known: HashSet<String>,
    stop: &AtomicBool,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    let mut client = imap::Client::new(stream);
    client.read_greeting()?;
    let mut session = client
        .login(&a.email, password)
        .map_err(|_| anyhow!("登录失败，请检查邮箱、授权码及 IMAP 服务"))?;
    let mut batch = Batch {
        mails: Vec::new(),
        info: SyncInfo::default(),
        budget: 64 * 1024 * 1024,
    };
    pull_folder(
        &mut session,
        "INBOX",
        Folder::Inbox,
        &known,
        stop,
        &mut batch,
    )?;
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    // 部分服务器没有已发送文件夹或限制访问，保留已成功读取的收件箱。
    batch.info.sent_hint = match session.list(Some(""), Some("*")) {
        Ok(names) => match sent_folder(&names) {
            Some(name) => pull_folder(&mut session, name, Folder::Sent, &known, stop, &mut batch)
                .err()
                .map(|_| "已发送读取失败"),
            None => Some("未找到已发送文件夹"),
        },
        Err(_) => Some("无法获取文件夹列表"),
    };
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    let _ = session.logout();
    Ok((batch.mails, batch.info))
}

#[derive(Default)]
pub struct SyncInfo {
    pub skipped: usize,
    sent_hint: Option<&'static str>,
}

impl SyncInfo {
    pub fn status(&self, added: usize) -> String {
        let mut msg = match self.sent_hint {
            Some(reason) => format!("收件箱已同步 · {reason}"),
            None => "已同步".into(),
        };
        msg.push_str(&format!(" · 新增 {added} 封"));
        if self.skipped > 0 {
            msg.push_str(&format!("，跳过 {} 封", self.skipped));
        }
        msg
    }
}

struct Batch {
    mails: Vec<Mail>,
    info: SyncInfo,
    budget: usize,
}

fn sent_folder(names: &[imap::types::Name]) -> Option<&str> {
    use imap::types::NameAttribute;
    let mut fallback = None;
    for entry in names {
        if entry.attributes().iter().any(|attr| {
            matches!(attr, NameAttribute::NoSelect)
                || matches!(attr, NameAttribute::Custom(v) if v.eq_ignore_ascii_case("\\Noselect"))
        }) {
            continue;
        }
        let name = entry.name();
        if name.eq_ignore_ascii_case("INBOX") || name.chars().any(char::is_control) {
            continue;
        }
        if entry.attributes().iter().any(
            |attr| matches!(attr, NameAttribute::Custom(v) if v.eq_ignore_ascii_case("\\Sent")),
        ) {
            return Some(name);
        }
        // 兼容未声明 SPECIAL-USE 的英文和中文（含 IMAP 修改版 UTF-7）邮箱。
        let leaf = entry
            .delimiter()
            .and_then(|sep| name.rsplit_once(sep))
            .map_or(name, |(_, leaf)| leaf);
        if [
            "Sent",
            "Sent Items",
            "Sent Mail",
            "Sent Messages",
            "已发送",
            "已发送邮件",
            "寄件備份",
            "&XfJT0ZAB-",
            "&XfJT0ZABkK5O9g-",
            "&W8RO9lCZTv0-",
        ]
        .iter()
        .any(|n| leaf.eq_ignore_ascii_case(n))
        {
            fallback.get_or_insert(name);
        }
    }
    fallback
}

// SMTP 生成的 Message-ID 嵌入本地草稿 UUID，避免重复下载服务商保存的副本。
fn is_local_copy(raw: &[u8], known: &HashSet<String>) -> bool {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|v| v.trim().trim_matches(['<', '>']).strip_prefix("owl."))
        .and_then(|v| v.split_once('@'))
        .is_some_and(|(id, _)| uuid::Uuid::parse_str(id).is_ok() && known.contains(id))
}

fn pull_folder(
    session: &mut imap::Session<impl std::io::Read + std::io::Write>,
    name: &str,
    folder: Folder,
    known: &HashSet<String>,
    stop: &AtomicBool,
    batch: &mut Batch,
) -> Result<()> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    let mailbox = session.examine(name)?;
    let sent = folder == Folder::Sent;
    if mailbox.exists > 0 {
        let validity = mailbox.uid_validity.context("服务器未返回 UIDVALIDITY")?;
        let range = format!("{}:*", mailbox.exists.saturating_sub(49).max(1));
        let fields = if sent {
            "(UID RFC822.SIZE FLAGS ENVELOPE)"
        } else {
            "(UID RFC822.SIZE FLAGS)"
        };
        let heads = session.fetch(range, fields)?;
        for item in heads.iter().rev() {
            ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
            let Some(uid) = item.uid else { continue };
            let id = if sent {
                if item
                    .envelope()
                    .and_then(|env| env.message_id)
                    .is_some_and(|raw| is_local_copy(raw, known))
                {
                    continue;
                }
                format!("sent-{name}-{validity}-{uid}")
            } else {
                format!("imap-{validity}-{uid}")
            };
            if known.contains(&id) || item.flags().contains(&imap::types::Flag::Deleted) {
                continue;
            }
            let size = item.size.unwrap_or(u32::MAX) as usize;
            if size > MAX_BYTES || size > batch.budget {
                batch.info.skipped += 1;
                continue;
            }
            let data = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")?;
            let Some(raw) = data
                .iter()
                .find(|d| d.uid == Some(uid))
                .and_then(|m| m.body())
            else {
                batch.info.skipped += 1;
                continue;
            };
            batch.budget = batch.budget.saturating_sub(raw.len());
            let Ok(mut mail) = decode(raw) else {
                batch.info.skipped += 1;
                continue;
            };
            mail.id = id;
            mail.starred = item.flags().contains(&imap::types::Flag::Flagged);
            mail.folder = folder;
            mail.unread = !sent && !item.flags().contains(&imap::types::Flag::Seen);
            batch.mails.push(mail);
        }
    }
    Ok(())
}

pub fn build(m: &Mail) -> Result<Message> {
    ensure!(!m.to.trim().is_empty(), "请填写收件人");
    ensure!(!m.subject.contains(['\r', '\n']), "主题不能换行");
    let mut builder = Message::builder()
        .from(m.from.parse()?)
        .subject(m.subject.clone());
    if let (Ok(id), Some((_, domain))) = (uuid::Uuid::parse_str(&m.id), m.from.rsplit_once('@')) {
        builder = builder.message_id(Some(format!("<owl.{id}@{domain}>")));
    }
    for recipient in
        m.to.parse::<Mailboxes>()
            .context("收件人地址无效，请用英文逗号分隔")?
    {
        builder = builder.to(recipient)
    }
    if !m.cc.trim().is_empty() {
        for cc in m.cc.parse::<Mailboxes>().context("抄送地址无效")? {
            builder = builder.cc(cc)
        }
    }
    if !m.in_reply_to.is_empty() && !m.in_reply_to.contains(['\r', '\n', '<', '>']) {
        builder = builder.in_reply_to(format!("<{}>", m.in_reply_to));
    }
    let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(m.body.clone()));
    for f in &m.files {
        let data = f.bytes.as_ref().context("附件不可用")?;
        parts = parts.singlepart(
            Attachment::new(f.name.clone())
                .body((**data).clone(), "application/octet-stream".parse()?),
        );
    }
    Ok(builder.multipart(parts)?)
}
pub fn send(a: &Account, password: &str, m: &Mail) -> Result<()> {
    ensure!(m.from == a.address(), "发件人与投递账号不一致");
    let message = build(m)?;
    if a.demo() {
        return Ok(());
    }
    let (host, port) = endpoint(&a.smtp, 465)?;
    let client = if port == 587 {
        SmtpTransport::starttls_relay(host)?
    } else {
        SmtpTransport::relay(host)?
    }
    .port(port)
    .timeout(Some(TIMEOUT))
    .credentials(Credentials::new(a.email.clone(), password.into()))
    .build();
    client
        .send(&message)
        .context("SMTP 投递失败，请检查服务器和授权码")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Write};
    #[test]
    fn mime_round_trip_and_recipients() {
        let mut m = Mail::draft(&Account::default());
        m.to = "a@example.com, b@example.com".into();
        m.cc = "c@example.com".into();
        m.subject = "样书寄送".into();
        m.body = "你好！\n附上本周清单。".into();
        m.files.push(File::new("清单.csv", vec![1, 2, 0, 255]));
        let message = build(&m).unwrap();
        assert_eq!(message.envelope().to().len(), 3);
        let parsed = decode(&message.formatted()).unwrap();
        assert_eq!(parsed.subject, m.subject);
        assert!(is_local_copy(
            parsed.message_id.as_bytes(),
            &HashSet::from([m.id.clone()])
        ));
        assert_eq!(parsed.body.trim(), m.body);
        assert_eq!(parsed.cc, m.cc);
        assert_eq!(parsed.files[0].name, "清单.csv");
        assert_eq!(parsed.files[0].bytes, m.files[0].bytes);
    }
    #[test]
    fn rejects_invalid_addresses_and_hosts() {
        let mut m = Mail::draft(&Account::default());
        assert!(build(&m).is_err());
        m.to = "a@example.com".into();
        m.subject = "a\nBcc: hidden@example.com".into();
        assert!(build(&m).is_err());
        assert!(endpoint("https://a", 993).is_err());
        assert!(endpoint("a:0", 993).is_err());
        assert_eq!(
            endpoint("smtp.example.com:587", 465).unwrap(),
            ("smtp.example.com", 587)
        );
    }
    #[test]
    fn html_only_is_read_as_text() {
        let m = decode(b"Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>Owl</b></p>")
            .unwrap();
        assert!(m.body.contains("Owl"));
        assert!(!m.body.contains("<b>"));
    }
    struct Script<'a>(Cursor<Vec<u8>>, &'a mut Vec<u8>);
    impl Read for Script<'_> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Script<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.1.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn server_sent_is_separate_and_skips_owl_copies() {
        let id = uuid::Uuid::new_v4().to_string();
        let raw = "From: owl@example.com\r\nTo: friend@example.com\r\nSubject: Sent\r\n\r\nHi";
        let n = raw.len();
        let response = format!(
            "* OK ready\r\na1 OK login\r\n* 0 EXISTS\r\na2 OK inbox\r\n\
             * LIST () \"/\" \"Sent\"\r\n* LIST (\\Sent) \"/\" \"Outbox-copy\"\r\na3 OK list\r\n\
             * 2 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na4 OK read\r\n\
             * 1 FETCH (UID 10 RFC822.SIZE 42 FLAGS () ENVELOPE (NIL NIL NIL NIL NIL NIL NIL NIL NIL \"<owl.{id}@example.com>\"))\r\n\
             * 2 FETCH (UID 11 RFC822.SIZE {n} FLAGS ())\r\na5 OK fetch\r\n\
             * 2 FETCH (UID 11 BODY[] {{{n}}}\r\n{raw})\r\na6 OK body\r\n\
             * BYE logout\r\na7 OK logout\r\n"
        );
        let mut writes = vec![];
        let (mails, info) = pull(
            Script(Cursor::new(response.into_bytes()), &mut writes),
            &Account {
                email: "owl@example.com".into(),
                ..Default::default()
            },
            "test",
            HashSet::from([id, "imap-12-11".into()]),
            &AtomicBool::new(false),
        )
        .unwrap();
        let commands = String::from_utf8(writes).unwrap();
        assert!(info.sent_hint.is_none(), "{commands}");
        assert!(commands.contains("EXAMINE \"Outbox-copy\""), "{commands}");
        assert!(!commands.contains("UID FETCH 10 "));
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].folder, Folder::Sent);
        assert!(!mails[0].unread);
        assert_eq!(mails[0].to, "friend@example.com");
    }

    /// 不访问外网，验证只读命令、UID 去重、读取上限和未读标记。
    #[test]
    fn imap_read_only_session() {
        let raw = "From: Example <a@example.com>\r\nSubject: Test\r\n\r\nHello";
        let n = raw.len();
        let response = format!(
            "* OK test\r\na1 OK login\r\n* 53 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na2 OK [READ-ONLY] ok\r\n* 51 FETCH (UID 101 RFC822.SIZE 11 FLAGS ())\r\n* 52 FETCH (UID 102 RFC822.SIZE 20000000 FLAGS ())\r\n* 53 FETCH (UID 103 RFC822.SIZE {n} FLAGS (\\Flagged))\r\na3 OK fetch\r\n* 53 FETCH (UID 103 BODY[] {{{n}}}\r\n{raw})\r\na4 OK fetch\r\na5 NO list unavailable\r\n* BYE logout\r\na6 OK logout\r\n"
        );
        let mut writes = vec![];
        let (mails, info) = pull(
            Script(Cursor::new(response.into_bytes()), &mut writes),
            &Account {
                email: "owl@example.com".into(),
                ..Account::default()
            },
            "demo",
            HashSet::from(["imap-12-101".into()]),
            &AtomicBool::new(false),
        )
        .unwrap();
        let commands = String::from_utf8(writes).unwrap();
        assert!(commands.contains("EXAMINE") && commands.contains("FETCH 4:*"));
        assert!(commands.contains("UID FETCH 103 (UID BODY.PEEK[])"));
        assert_eq!(info.skipped, 1);
        assert!(info.sent_hint.is_some());
        assert_eq!(mails.len(), 1);
        assert!(mails[0].starred && mails[0].unread);
        assert_eq!(mails[0].id, "imap-12-103");
        assert_eq!(mails[0].body, "Hello");
    }
}
