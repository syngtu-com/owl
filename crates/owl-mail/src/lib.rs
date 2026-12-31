//! 在 Tokio 阻塞线程上执行 IMAP 增量拉取、用户选择的联动操作和 SMTP 投递。
//! @author Andersen
mod compose;
mod folders;
use folders::Target;
pub use folders::{FolderResult, FolderSelection, folder_key, folder_label};
use owl_core::link::{Location, Snapshot};
pub mod discovery;
pub mod inbox;
mod proxy;
mod skipped;
pub use compose::preview_html;
use owl_core::network::Route;
pub use skipped::{MAX_SELECTED, SkipReason, Skipped};
mod html;
pub use html::LayoutCache;
pub mod link;
pub mod remote;
pub mod sandbox;
mod wire;
use anyhow::{Context, Result, anyhow, ensure};
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Attachment, Mailboxes, MultiPart, SinglePart},
    transport::smtp::authentication::{Credentials, Mechanism},
};
use mail_parser::{MessageParser, MimeHeaders};
#[cfg(test)]
use owl_core::model::File;
use owl_core::model::{Account, Folder, Mail, MailAuth};
use std::{
    collections::HashSet,
    net::{TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// 邮件连接的超时限制。
const TIMEOUT: Duration = Duration::from_secs(20);
/// 单次处理的邮件字节上限。
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

/// 分离服务器地址和可选端口。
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
/// 核对邮箱与收发主机配置。
pub fn validate(a: &Account) -> Result<()> {
    a.email.parse::<lettre::Address>().context("邮箱地址无效")?;
    endpoint(&a.imap, 993)?;
    endpoint(&a.smtp, 465)?;
    Ok(())
}
/// 遍历原信可用的附件部分。
fn attachment_parts(msg: &mail_parser::Message<'_>) -> Vec<(usize, bool)> {
    let attached: HashSet<_> = msg.attachments.iter().copied().collect();
    let mut entries = vec![];
    for (i, f) in msg.parts.iter().enumerate() {
        let calendar = f.content_type().is_some_and(|ty| {
            ty.ctype().eq_ignore_ascii_case("text")
                && ty
                    .subtype()
                    .is_some_and(|t| t.eq_ignore_ascii_case("calendar"))
        });
        if !calendar && !attached.contains(&(i as u32)) {
            continue;
        }
        entries.push((i, calendar));
    }
    entries
}

/// 从原始字节恢复本地邮件。
#[cfg(test)]
fn decode(bytes: &[u8]) -> Result<Mail> {
    decode_indexed(bytes).map(|pair| pair.0)
}
/// 同步和回读共用边界。按实收字节检查，解码或清洗发生可展开的异常时放弃
/// 本封结果。仅在内存中构造返回值，不在回调中写数据库、发网络请求或提交授权。
fn parse_message<T>(
    bytes: &[u8],
    limit: usize,
    read: impl FnOnce(&mail_parser::Message<'_>) -> Result<T> + std::panic::UnwindSafe,
) -> Result<T> {
    ensure!(bytes.len() <= limit, "原信过大");
    std::panic::catch_unwind(move || {
        let msg = MessageParser::default()
            .parse(bytes)
            .context("无法解析邮件")?;
        ensure!(msg.parts.len() <= 4096, "邮件分段过多");
        read(&msg)
    })
    .map_err(|_| anyhow!("邮件解析异常，已跳过本封邮件"))?
}

/// 保留附件与内嵌资源的对应编号。
fn decode_indexed(bytes: &[u8]) -> Result<(Mail, remote::Sources)> {
    wire::decode(bytes)
}

/// IMAP 认证器依次借用邮箱地址和访问令牌，仅在登录时构造响应。
struct Xoauth<'a>(&'a str, &'a str);
impl imap::Authenticator for Xoauth<'_> {
    /// 按协议返回认证响应。
    type Response = String;
    /// 生成指定账号的令牌认证内容。
    fn process(&self, challenge: &[u8]) -> String {
        if challenge.is_empty() {
            format!("user={}\x01auth=Bearer {}\x01\x01", self.0, self.1)
        } else {
            // Gmail 认证失败后用空行结束 SASL 握手。
            String::new()
        }
    }
}
/// 根据现有凭据种类选择登录方式。
fn login<T: std::io::Read + std::io::Write>(
    client: imap::Client<T>,
    a: &Account,
    auth: &MailAuth,
) -> Result<imap::Session<T>> {
    match auth {
        MailAuth::Password(code) => client
            .login(&a.email, code)
            .map_err(|(error, _)| inbox::login_error(error, false)),
        MailAuth::Bearer(token) => client
            .authenticate("XOAUTH2", &Xoauth(&a.email, token))
            .map_err(|(error, _)| inbox::login_error(error, true)),
    }
}
/// 发起邮箱增量接收。
pub fn receive(
    a: &Account,
    password: &MailAuth,
    route: &Route,
    known: HashSet<String>,
    stop: &AtomicBool,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    pull(connect_imap(a, route)?, a, password, known, stop)
}

/// 建立安全的收件服务器连接。
fn connect_imap(a: &Account, route: &Route) -> Result<native_tls::TlsStream<TcpStream>> {
    validate(a)?;
    let (host, port) = endpoint(&a.imap, 993)?;
    let tcp = proxy::connect(route, host, port)?;
    let tls = native_tls::TlsConnector::new()?
        .connect(host, tcp)
        .context("IMAP 加密连接失败")?;
    Ok(tls)
}

/// 仅验证指定邮箱的 IMAP 隧道与 TLS 证书，不读取凭据或登录。
pub fn test_imap(account: &Account, route: &Route) -> Result<()> {
    // 收件检测独立于发件主机和账号输入，避免一项缺失导致两项都失败。
    let probe = Account {
        email: "probe@example.invalid".into(),
        imap: account.imap.clone(),
        smtp: "unused.invalid:465".into(),
    };
    connect_imap(&probe, route).map(drop)
}

/// 验证收件箱可读取，不下载正文，首次同步由后台调度。
pub fn verify_inbox(a: &Account, auth: &MailAuth, route: &Route) -> Result<()> {
    verify_readable(connect_imap(a, route)?, a, auth)
}

/// 只读认证会话，不在验证期申请邮件正文。
fn verify_readable(
    stream: impl std::io::Read + std::io::Write,
    a: &Account,
    auth: &MailAuth,
) -> Result<()> {
    let mut client = imap::Client::new(stream);
    client.read_greeting()?;
    let mut session = login(client, a, auth)?;
    session
        .examine("INBOX")
        .context("IMAP 登录成功，但无法读取收件箱")?;
    let _ = session.logout();
    Ok(())
}

/// 单独验证发件 TLS 与 SMTP 握手，不发信也不读取凭据。
pub fn test_smtp(a: &Account, route: &Route) -> Result<()> {
    let (host, port) = endpoint(&a.smtp, 465)?;
    proxy::smtp_session(
        proxy::connect(route, host, port)?,
        host,
        port,
        proxy::SmtpAction::Connect,
    )
}

/// 仅通过 TLS 验证 XOAUTH2，绝不构建信件或执行投递。
pub fn verify_smtp(a: &Account, auth: &MailAuth, route: &Route) -> Result<()> {
    validate(a)?;
    ensure!(matches!(auth, MailAuth::Bearer(_)), "仅支持已授权邮箱");
    let (host, port) = endpoint(&a.smtp, 465)?;
    proxy::smtp_session(
        proxy::connect(route, host, port)?,
        host,
        port,
        proxy::SmtpAction::Verify(a, auth),
    )
}

/// 分离加密连接和协议会话，方便在内存里回放服务器响应。
fn pull(
    stream: impl std::io::Read + std::io::Write,
    a: &Account,
    password: &MailAuth,
    known: HashSet<String>,
    stop: &AtomicBool,
) -> Result<(Vec<Mail>, SyncInfo)> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    let mut client = imap::Client::new(stream);
    client.read_greeting()?;
    let mut session = login(client, a, password)?;
    let mailbox = session.examine("INBOX")?;
    let result = receive_selected(
        &mut session,
        mailbox,
        &known,
        stop,
        Some(&FolderSelection::default()),
    );
    if result
        .as_ref()
        .is_ok_and(|(_, info)| info.discard.is_none())
    {
        let _ = session.logout();
    }
    result
}

/// 轻量检查和完整同步复用相同的增量接收、限额及解析路径。
fn receive_selected(
    session: &mut imap::Session<impl std::io::Read + std::io::Write>,
    mailbox: imap::types::Mailbox,
    known: &HashSet<String>,
    stop: &AtomicBool,
    folders: Option<&FolderSelection>,
) -> Result<(Vec<Mail>, SyncInfo)> {
    let mut batch = Batch {
        mails: Vec::new(),
        info: SyncInfo {
            initial: known.is_empty(),
            ..Default::default()
        },
        budget: 64 * 1024 * 1024,
    };
    pull_folder(
        session,
        mailbox,
        "INBOX",
        Target::Inbox,
        known,
        stop,
        &mut batch,
    )?;
    batch
        .info
        .record(Target::Inbox, batch.mails.len(), batch.info.skipped, None);
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    if let Some(folders) = folders
        && !batch.info.sandbox_unavailable
        && batch.info.discard.is_none()
    {
        // 每轮只列举一次，不改变服务器标志，也不让附加目录失败丢弃已收邮件。
        match session.list(Some(""), Some("*")) {
            Ok(names) => {
                batch.info.available = Some(
                    folders::available_names(&names)
                        .map(str::to_owned)
                        .collect(),
                );
                for target in folders.targets() {
                    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
                    if batch.info.sandbox_unavailable || batch.info.discard.is_some() {
                        break;
                    }
                    let before = (batch.mails.len(), batch.info.skipped);
                    let error = match target.resolve(&names) {
                        Ok(Some(name)) => {
                            let result = session
                                .examine(name)
                                .map_err(anyhow::Error::from)
                                .and_then(|mailbox| {
                                    pull_folder(
                                        session, mailbox, name, target, known, stop, &mut batch,
                                    )
                                });
                            let (stage, reason) = match target {
                                Target::Sent => ("已发送读取", "已发送读取失败"),
                                Target::Junk => ("垃圾邮件读取", "垃圾邮件读取失败"),
                                _ => ("附加文件夹读取", "附加文件夹读取失败"),
                            };
                            match result {
                                Ok(true) => None,
                                Ok(false) => Some(reason),
                                Err(e) => {
                                    batch.info.optional_error(stage, &e);
                                    Some(reason)
                                }
                            }
                        }
                        // 并非所有服务商都提供垃圾邮件目录，缺失时沿用旧同步状态。
                        Ok(None) if target == Target::Junk => continue,
                        _ => Some(match target {
                            Target::Sent => "未找到已发送文件夹",
                            Target::Junk => "垃圾邮件文件夹不明确",
                            _ => "附加文件夹不可用",
                        }),
                    };
                    batch.info.record(
                        target,
                        batch.mails.len() - before.0,
                        batch.info.skipped - before.1,
                        error,
                    );
                }
            }
            Err(e) => {
                batch.info.optional_error("文件夹列表", &e.into());
                for target in folders.targets() {
                    batch.info.record(target, 0, 0, Some("无法获取文件夹列表"));
                }
            }
        }
    }
    // 收件箱中断时没有机会列举目录，不能将其误报为服务商未提供垃圾邮件。
    if folders.is_some() && batch.info.available.is_none() && batch.info.junk_hint().is_none() {
        batch
            .info
            .record(Target::Junk, 0, 0, Some("垃圾邮件读取失败"));
    }
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    Ok((batch.mails, batch.info))
}

/// 单次同步的补充状态。
#[derive(Default)]
pub struct SyncInfo {
    /// 可选命令未完整结束，保留收件结果但禁止复用本连接。仅包含固定阶段与原因。
    pub discard: Option<(&'static str, &'static str)>,
    /// 本轮开始时本地没有已知编号，避免把历史导入当成新信。
    pub initial: bool,
    /// 仅在收信到阅读区之间传递，绝不序列化到邮件、日志或模型。
    pub images: Vec<(String, remote::Sources)>,
    /// 未能接收的项目数。
    pub skipped: usize,
    /// 仅在当前邮箱会话内暂存，摘要与通知不携带信头。
    pub pending: Vec<Skipped>,
    /// 只有成功扫描过的目录才能替换此前的跳过列表，按收件箱、已发送排列。
    pub scanned: [bool; 2],
    /// 完整扫描的额外目录。清单只在同一实际目录成功后替换。
    scanned_names: Vec<(Folder, bool, String)>,
    /// 本轮已核实的连续窗口，供存储层判断旧位置是否仍存在。
    pub snapshots: Vec<Snapshot>,
    /// 宿主完成跨目录校准后记录更改，协议层不写入本地库。
    pub reconciled: bool,
    /// 成功列举时可供选择的原始名称，只供账号设置在内存内使用。
    pub available: Option<Vec<String>>,
    /// 分目录汇总，不持有真实名称或服务商原文。
    pub results: Vec<FolderResult>,
    /// 指定原信已移动、大小变化或已由另一次同步处理。
    pub obsolete: bool,
    /// 仅汇总固定原因，避免在状态栏泄露主题、邮件标识或服务器返回的原文。
    skip_reasons: std::collections::BTreeMap<SkipReason, usize>,
    /// 沙箱无法启动时停止本轮下载，保留已成功解析的邮件和未接收的服务器原信。
    sandbox_unavailable: bool,
    /// 已发送目录的同步提示。
    sent_hint: Option<&'static str>,
}

impl SyncInfo {
    /// 兼容已发送单独提示，同时保留新增目录的独立结果。
    fn record(
        &mut self,
        target: Target<'_>,
        added: usize,
        skipped: usize,
        error: Option<&'static str>,
    ) {
        if target == Target::Sent {
            self.sent_hint = error;
        }
        self.results.push(FolderResult {
            folder: target.folder(),
            custom: target.custom(),
            added,
            skipped,
            error,
        });
    }
    /// 仅替换同目录的遗漏项，不因收件箱成功而清空未扫描的目录。
    pub fn scanned_item(&self, item: &Skipped) -> bool {
        if item.sent {
            return self.scanned[1];
        }
        if item.folder == Folder::Inbox {
            return self.scanned[0];
        }
        self.scanned_names.iter().any(|(folder, custom, name)| {
            *folder == item.folder && *custom == item.custom && name == &item.name
        })
    }
    /// 垃圾邮件目录的固定失败原因，不暴露真实名称。
    pub fn junk_hint(&self) -> Option<&'static str> {
        self.results
            .iter()
            .find(|r| r.folder == Folder::Spam)
            .and_then(|r| r.error)
    }
    /// 额外目录的首个失败原因，后续结果仍在独立摘要中保留。
    pub fn extra_hint(&self) -> Option<&'static str> {
        self.results
            .iter()
            .filter(|r| matches!(r.folder, Folder::Archive | Folder::Trash))
            .find_map(|r| r.error)
    }

    /// 仅带当前编号的完整拒绝允许继续。其余错误可能残留响应。
    fn optional_error(&mut self, stage: &'static str, e: &anyhow::Error) {
        if !matches!(
            e.downcast_ref::<imap::Error>(),
            Some(imap::Error::No(_) | imap::Error::Bad(_))
        ) {
            self.discard = Some((stage, inbox::sync_reason(e).unwrap_or("可选命令未完成")));
        }
    }
    /// 每个未接收项目只记一个原因，已知和已删除的邮件不计入。
    fn skip(&mut self, reason: SkipReason) {
        self.skipped += 1;
        *self.skip_reasons.entry(reason).or_default() += 1;
    }
    /// 判断是否仅完成部分同步。
    pub fn partial(&self) -> bool {
        self.sandbox_unavailable
            || self.results.iter().any(|r| r.error.is_some())
            || self.skipped > 0
    }
    /// 仅按单封大小或本轮字节预算跳过属于正常限额，仍保留遗漏列表和部分同步语义。
    pub fn needs_attention(&self) -> bool {
        let limited: usize = self
            .skip_reasons()
            .filter_map(|(reason, total)| reason.is_limit().then_some(total))
            .sum();
        self.sandbox_unavailable
            || self.results.iter().any(|r| r.error.is_some())
            || self.skipped != limited
    }
    /// 只读同步摘要，不包括账号、信封、原信或服务端响应。
    pub fn sandbox_unavailable(&self) -> bool {
        self.sandbox_unavailable
    }
    /// 已发送目录的固定失败原因，用于本地化收件结果。
    pub fn sent_hint(&self) -> Option<&'static str> {
        self.sent_hint
    }
    /// 按既有顺序读取固定的遗漏类别及各类封数。
    pub fn skip_reasons(&self) -> impl Iterator<Item = (SkipReason, usize)> + '_ {
        self.skip_reasons
            .iter()
            .map(|(&reason, &count)| (reason, count))
    }
    /// 汇总新增数量和遗漏原因。
    pub fn status(&self, added: usize) -> String {
        if self.sandbox_unavailable {
            return format!("邮件沙箱暂不可用 · 已新增 {added} 封，剩余邮件下次同步时重试");
        }
        let mut msg = match self.sent_hint.or(self.junk_hint()).or(self.extra_hint()) {
            Some(reason) => format!("收件箱已同步 · {reason}"),
            None => "已同步".into(),
        };
        msg.push_str(&format!(" · 新增 {added} 封"));
        if self.skipped > 0 {
            msg.push_str(&format!("，跳过 {} 封", self.skipped));
            if !self.skip_reasons.is_empty() {
                let reasons = self
                    .skip_reasons
                    .iter()
                    .map(|(reason, count)| {
                        if self.skip_reasons.len() == 1 {
                            reason.to_string()
                        } else {
                            format!("{reason} {count} 封")
                        }
                    })
                    .collect::<Vec<_>>();
                msg.push_str(&format!("（{}）", reasons.join("、")));
            }
        }
        msg
    }
}

/// 共用接收限额的一批邮件。
struct Batch {
    /// 已完成解析的邮件。
    mails: Vec<Mail>,
    /// 批次的异常和提示。
    info: SyncInfo,
    /// 剩余接收额度。
    budget: usize,
}

/// SMTP 生成的 Message-ID 嵌入本地草稿 UUID，避免重复下载服务商保存的副本。
fn is_local_copy(raw: &[u8], known: &HashSet<String>) -> bool {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|v| v.trim().trim_matches(['<', '>']).strip_prefix("owl."))
        .and_then(|v| v.split_once('@'))
        .is_some_and(|(id, _)| uuid::Uuid::parse_str(id).is_ok() && known.contains(id))
}

/// 在指定目录按编号增量拉取。只有完整检查后才返回 true 并替换此目录的遗漏项。
fn pull_folder(
    session: &mut imap::Session<impl std::io::Read + std::io::Write>,
    mailbox: imap::types::Mailbox,
    name: &str,
    target: Target<'_>,
    known: &HashSet<String>,
    stop: &AtomicBool,
    batch: &mut Batch,
) -> Result<bool> {
    ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
    let folder = target.folder();
    let sent = folder == Folder::Sent;
    let validity = mailbox.uid_validity.filter(|&v| v != 0);
    let mut snapshot = validity.map(|validity| Snapshot {
        folder: name.to_owned(),
        kind: folder,
        validity,
        first_uid: 1,
        uids: HashSet::new(),
        seen: HashSet::new(),
    });
    if mailbox.exists > 0 {
        let validity = validity.context("服务器未返回 UIDVALIDITY")?;
        let range = format!("{}:*", mailbox.exists.saturating_sub(49).max(1));
        // 常规收件只取轻量索引，已发送依靠信封排除本机副本。
        let fields = if sent {
            "(UID RFC822.SIZE FLAGS ENVELOPE INTERNALDATE)"
        } else {
            "(UID RFC822.SIZE FLAGS)"
        };
        let heads = session.fetch(range, fields)?;
        // 缺号、重复、异步响应或顺序异常时，仍接收已知的原信，但禁止推断移动。
        if let Some(window) = &mut snapshot {
            let count = mailbox.exists.min(50);
            let mut last = 0;
            if heads.len() != count as usize
                || !heads.iter().enumerate().all(|(idx, item)| {
                    let Some(uid) = item.uid.filter(|&uid| uid > last) else {
                        return false;
                    };
                    if item.message != mailbox.exists - count + 1 + idx as u32 {
                        return false;
                    }
                    if idx == 0 && mailbox.exists > count {
                        window.first_uid = uid;
                    }
                    if item.flags().contains(&imap::types::Flag::Seen) {
                        window.seen.insert(uid);
                    }
                    last = uid;
                    window.uids.insert(uid)
                })
            {
                snapshot = None;
            }
        }
        let start = batch.info.pending.len();
        let mut visited = HashSet::new();
        for item in heads.iter().rev() {
            ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
            let Some(uid) = item.uid.filter(|&uid| uid != 0 && visited.insert(uid)) else {
                continue;
            };
            if sent
                && item
                    .envelope()
                    .and_then(|env| env.message_id)
                    .is_some_and(|raw| is_local_copy(raw, known))
            {
                continue;
            }
            let id = download_id(name, validity, uid);
            if known.contains(&id) || item.flags().contains(&imap::types::Flag::Deleted) {
                continue;
            }
            let mut skip = |reason| {
                batch.info.skip(reason);
                batch.info.pending.push(Skipped::new(
                    item,
                    target,
                    name,
                    validity,
                    uid,
                    reason,
                    batch.info.initial,
                ));
            };
            let Some(size) = item.size.map(|size| size as usize) else {
                skip(SkipReason::Size);
                continue;
            };
            if size > MAX_BYTES {
                skip(SkipReason::Large);
                continue;
            }
            if size > batch.budget {
                skip(SkipReason::Quota);
                continue;
            }
            let data = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")?;
            let Some(raw) = data
                .iter()
                .find(|d| d.uid == Some(uid))
                .and_then(|m| m.body())
            else {
                skip(SkipReason::Unavailable);
                continue;
            };
            // 不能只依赖服务器预报的大小，超出本批预算时不再解析。
            let Some(remaining) = batch.budget.checked_sub(raw.len()) else {
                skip(SkipReason::Quota);
                batch.budget = 0;
                continue;
            };
            batch.budget = remaining;
            if raw.len() > MAX_BYTES {
                skip(SkipReason::Large);
                continue;
            }
            let (mut mail, sources) = match decode_indexed(raw) {
                Ok(pair) => pair,
                Err(err) if err.is::<owl_sandbox::StartupError>() => {
                    batch.info.sandbox_unavailable = true;
                    return Ok(false);
                }
                Err(_) => {
                    skip(SkipReason::Parse);
                    continue;
                }
            };
            assign(&mut mail, id, folder, item, raw);
            if folder == Folder::Inbox
                && batch.info.images.len() < 12
                && mail.web.is_some()
                && !mail.message_id.is_empty()
                && !mail.restricted()
                && sources
                    .domains(owl_core::safety::content::Kind::Image)
                    .next()
                    .is_some()
            {
                batch.info.images.push((mail.id.clone(), sources));
            }
            batch.mails.push(mail);
        }
        if !sent
            && !stop.load(Ordering::Acquire)
            && let Err(e) = Skipped::enrich(session, &mut batch.info.pending[start..])
        {
            batch.info.optional_error("补取信封", &e.into());
        }
    }
    if let Some(snapshot) = snapshot {
        batch.info.snapshots.push(snapshot);
    } else if mailbox.exists > 0 {
        return Ok(false);
    }
    match target {
        Target::Inbox | Target::Sent => batch.info.scanned[usize::from(sent)] = true,
        _ => batch
            .info
            .scanned_names
            .push((folder, target.custom(), name.to_owned())),
    }
    Ok(true)
}

/// 各目录 UID 独立，沿用已发送及历史手动移动的位置编码。
fn download_id(name: &str, validity: u32, uid: u32) -> String {
    Location {
        folder: name.to_owned(),
        validity,
        uid,
        before_trash: None,
    }
    .download_id()
}

/// 普通同步和单封补同步保留同一服务器身份、星标和未读状态。
fn assign(mail: &mut Mail, id: String, folder: Folder, item: &imap::types::Fetch, raw: &[u8]) {
    use sha2::{Digest, Sha256};
    mail.wire_digest = Some(Sha256::digest(raw).into());
    mail.server_read_only = !matches!(folder, Folder::Inbox | Folder::Sent);
    mail.server_spam = folder == Folder::Spam;
    if mail.server_spam {
        mail.spam_checked = true;
    }
    let sent = folder == Folder::Sent;
    mail.id = id;
    mail.starred = item.flags().contains(&imap::types::Flag::Flagged);
    mail.folder = folder;
    mail.unread = !sent && !item.flags().contains(&imap::types::Flag::Seen);
}

/// 按草稿内容构建可投递的多部分邮件。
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
    Ok(builder.multipart(compose::parts(m)?)?)
}
/// 经认证的发件服务器投递已确认邮件。
pub fn send(a: &Account, password: &MailAuth, m: &Mail, route: &Route) -> Result<()> {
    ensure!(m.from == a.address(), "发件人与投递账号不一致");
    let message = build(m)?;
    ensure!(!a.email.is_empty(), "缺少发件邮箱");
    let (host, port) = endpoint(&a.smtp, 465)?;
    if proxy::send(route, host, port, a, password, &message)? {
        return Ok(());
    }
    let client = if port == 587 {
        SmtpTransport::starttls_relay(host)?
    } else {
        SmtpTransport::relay(host)?
    }
    .port(port)
    .timeout(Some(TIMEOUT));
    let client = match password {
        MailAuth::Password(code) => {
            client.credentials(Credentials::new(a.email.clone(), code.clone()))
        }
        MailAuth::Bearer(token) => client
            .authentication(vec![Mechanism::Xoauth2])
            .credentials(Credentials::new(a.email.clone(), token.clone())),
    }
    .build();
    client.send(&message).map_err(|e| match password {
        MailAuth::Bearer(_) => anyhow!("SMTP 投递失败，请确认已允许 SMTP AUTH、发信权限及登录状态"),
        MailAuth::Password(_) => {
            anyhow::Error::new(e).context("SMTP 投递失败，请检查服务器和授权码")
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Write};
    /// 过大原信不进入解析，单封清洗中止后下一封仍可读取。
    #[test]
    fn isolated_message_failure() {
        let raw = b"Subject: Example\r\n\r\nText";
        let oversized = vec![0; MAX_BYTES + 1];
        assert_eq!(
            parse_message(&oversized, MAX_BYTES, |_| Ok(()))
                .unwrap_err()
                .to_string(),
            "原信过大"
        );
        let mut parts = String::from("Content-Type: multipart/mixed; boundary=owl\r\n\r\n");
        parts.push_str(&"--owl\r\nContent-Type: text/plain\r\n\r\nText\r\n".repeat(4097));
        parts.push_str("--owl--\r\n");
        assert_eq!(
            parse_message(parts.as_bytes(), MAX_BYTES, |_| Ok(()))
                .unwrap_err()
                .to_string(),
            "邮件分段过多"
        );
        let error = parse_message::<()>(raw, MAX_BYTES, |_| panic!("模拟清洗中止")).unwrap_err();
        assert_eq!(error.to_string(), "邮件解析异常，已跳过本封邮件");
        assert_eq!(decode(raw).unwrap().subject, "Example");
    }

    /// 验证编码往返和收件人解析。
    #[test]
    fn mime_round_trip_and_recipients() {
        let mut m = Mail::draft(&Account {
            email: "sender@example.invalid".into(),
            ..Default::default()
        });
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
    /// 预设邮箱使用支持的安全传输方式。
    #[test]
    fn presets_use_supported_secure_transports() {
        use owl_core::model::{CUSTOM, MailProvider, PROVIDERS};
        for p in PROVIDERS {
            if p == CUSTOM {
                continue;
            }
            let a = Account {
                email: "test@example.com".into(),
                imap: p.imap.into(),
                smtp: p.smtp.into(),
            };
            validate(&a).unwrap();
            assert_eq!(endpoint(&a.imap, 993).unwrap().1, 993);
            assert!(matches!(endpoint(&a.smtp, 465).unwrap().1, 465 | 587));
            assert_eq!(MailProvider::detect(&a), p);
        }
    }
    /// 拒绝不合法地址和服务器。
    #[test]
    fn rejects_invalid_addresses_and_hosts() {
        let mut m = Mail::draft(&Account {
            email: "sender@example.invalid".into(),
            ..Default::default()
        });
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
    /// 本地日历解析器可读取行内邀请。
    #[test]
    fn inline_calendar_is_available_to_local_reader() {
        let m=decode(b"From: a@example.com\r\nSubject: meeting\r\nContent-Type: text/calendar; charset=utf-8\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR").unwrap();
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.files[0].name, "invite.ics");
    }

    /// 仅含网页部分时仍可提取可读正文。
    #[test]
    fn html_only_is_read_as_text() {
        let m = decode(b"Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>Owl</b></p>")
            .unwrap();
        assert!(m.body.contains("Owl"));
        assert!(!m.body.contains("<b>"));
    }
    /// 模拟 IMAP 会话，依次保存预设响应的读取位置和客户端命令缓冲区。
    struct Script<'a>(Cursor<Vec<u8>>, &'a mut Vec<u8>);
    impl Read for Script<'_> {
        /// 向客户端提供预设回复。
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Script<'_> {
        /// 记录待断言的客户端命令。
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.1.write(b)
        }
        /// 完成模拟写入而不访问网络。
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 错误分流不回显服务端的敏感数据。
    #[test]
    fn login_errors_are_actionable_and_redacted() {
        for (raw, hint) in [
            ("IMAP is disabled", "未开启"),
            ("[AUTHENTICATIONFAILED]", "凭据被拒绝"),
            ("NO", "登录失败"),
        ] {
            let text = inbox::login_error(imap::Error::No(format!("{raw} secret-data")), false)
                .to_string();
            assert!(text.contains(hint) && !text.contains("secret-data"));
        }
    }
    /// 阻止登录阶段下载历史邮件，并确保无权限时不会保存成已连接账号。
    #[test]
    fn initial_check_only_opens_inbox_read_only() {
        for (ok, reply) in [
            (true, "* 100 EXISTS\r\na2 OK inbox"),
            (false, "a2 NO denied"),
        ] {
            let mut sent = vec![];
            let response =
                format!("* OK ready\r\na1 OK login\r\n{reply}\r\n* BYE logout\r\na3 OK logout\r\n");
            let account = Account {
                email: "demo@example.invalid".into(),
                ..Default::default()
            };
            let result = verify_readable(
                Script(Cursor::new(response.into_bytes()), &mut sent),
                &account,
                &MailAuth::Password("test".into()),
            );
            assert_eq!(result.is_ok(), ok);
            let commands = String::from_utf8(sent).unwrap();
            assert!(commands.contains("EXAMINE \"INBOX\"") && !commands.contains("FETCH"));
        }
    }
    /// 令牌登录失败不得回退密码认证。
    #[test]
    fn imap_oauth_does_not_fall_back_to_login() {
        for succeed in [true, false] {
            let reply = if succeed {
                "a1 OK login\r\n"
            } else {
                "+ e30=\r\na1 NO failed\r\n"
            };
            let response = format!("* OK ready\r\n+ \r\n{reply}");
            let mut writes = vec![];
            let mut client =
                imap::Client::new(Script(Cursor::new(response.into_bytes()), &mut writes));
            client.read_greeting().unwrap();
            let a = Account {
                email: "user@example.com".into(),
                ..Default::default()
            };
            assert_eq!(
                login(client, &a, &MailAuth::Bearer("token".into())).is_ok(),
                succeed
            );
            let wire = String::from_utf8(writes).unwrap();
            assert!(wire.starts_with("a1 AUTHENTICATE XOAUTH2\r\ndXNlcj11c2VyQGV4YW1wbGUuY29tAWF1dGg9QmVhcmVyIHRva2VuAQE=\r\n"),"{wire}");
            assert!(!wire.contains("LOGIN"));
            if !succeed {
                assert!(wire.ends_with("\r\n\r\n"));
            }
        }
    }
    /// 已发送目录独立同步并排除本机副本。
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
            &MailAuth::Password("test".into()),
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
    fn remote_sources_require_matching_original_and_do_not_mark_read() {
        let raw = "Message-ID: <test@example.com>\r\nContent-Type: text/html\r\n\r\n<img src='//cdn.example.com/a?tracking=123'><img srcset='https://photo.example.com/b 1x, //cdn.example.com/c 2x'><img src='http://other.example/img'>";
        let msg = MessageParser::default().parse(raw.as_bytes()).unwrap();
        let facts = html::parse(&msg, &attachment_parts(&msg)).0.unwrap();
        for (host, count) in [("cdn.example.com", 2), ("photo.example.com", 1)] {
            assert!(
                facts
                    .resources
                    .iter()
                    .any(|i| i.host == host && i.count == count)
            );
        }
        let n = raw.len();
        let response = format!(
            "* OK test\r\na1 OK login\r\n* 1 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na2 OK [READ-ONLY] ok\r\n* 1 FETCH (UID 103 RFC822.SIZE {n})\r\na3 OK fetch\r\n* 1 FETCH (UID 103 BODY[] {{{n}}}\r\n{raw})\r\na4 OK fetch\r\n* BYE logout\r\na5 OK logout\r\n"
        );
        for (id, mid, success) in [
            ("imap-12-103", "test@example.com", true),
            ("imap-53-103", "test@example.com", false),
            ("imap-12-103", "other@example.com", false),
        ] {
            let mut writes = vec![];
            let result = remote::read(
                Script(Cursor::new(response.as_bytes().to_vec()), &mut writes),
                &Account {
                    email: "owl@example.com".into(),
                    ..Default::default()
                },
                &MailAuth::Password("demo".into()),
                &owl_core::link::Location::original(id).unwrap(),
                mid,
            );
            let commands = String::from_utf8(writes).unwrap();
            assert!(commands.contains("EXAMINE") && !commands.contains("STORE"));
            assert_eq!(result.is_ok(), success);
            if let Ok(sources) = result {
                assert!(commands.contains("UID FETCH 103 (UID BODY.PEEK[])"));
                assert_eq!(
                    sources
                        .domains(owl_core::safety::content::Kind::Image)
                        .collect::<Vec<_>>(),
                    // 同一个图片位置只请求最佳候选，其他域名仍在原信风险清单中。
                    [("cdn.example.com", 2)]
                );
                assert!(sources.omitted);
            }
        }
    }

    /// 限额只提示，混有读取异常、文件夹异常或沙箱不可用时仍需警告。
    #[test]
    fn expected_skips_are_informational() {
        let mut info = SyncInfo::default();
        assert!(!info.needs_attention());
        info.skip(SkipReason::Large);
        info.skip(SkipReason::Quota);
        assert!(info.partial() && !info.needs_attention());
        assert!(info.status(0).contains("跳过 2 封"));
        info.record(Target::Archive, 0, 0, Some("附加文件夹不可用"));
        assert!(info.needs_attention());
        info.results.clear();
        info.skip(SkipReason::Parse);
        assert!(info.needs_attention());
        let sandbox = SyncInfo {
            sandbox_unavailable: true,
            ..Default::default()
        };
        assert!(sandbox.needs_attention());
    }

    /// 混合原因分别计数，不展示服务器提供的敏感文本。
    #[test]
    fn partial_counts_by_reason() {
        let mut info = SyncInfo::default();
        assert_eq!(info.status(0), "已同步 · 新增 0 封");
        info.skip(SkipReason::Unavailable);
        info.skip(SkipReason::Parse);
        info.skip(SkipReason::Parse);
        let status = info.status(0);
        assert!(info.partial() && status.contains("跳过 3 封"));
        assert!(status.contains("服务器未返回原信 1 封") && status.contains("邮件解析失败 2 封"));
    }

    /// 模拟用户补收一封已跳过的邮件，重查编号、长度、删除标志及旧目录边界。
    #[test]
    fn recover_selected_only() -> Result<()> {
        let raw = "Subject: Winter\r\nFrom: editor@example.invalid\r\n\r\nHello";
        let n = raw.len();
        for (validity, size, deleted) in [
            (12, n, false),
            (13, n, false),
            (12, n + 1, false),
            (12, n, true),
        ] {
            let flags = if deleted { "\\Deleted" } else { "\\Flagged" };
            let response = format!(
                "* OK test\r\na1 OK login\r\n* 1 FETCH (UID 87 RFC822.SIZE {n} FLAGS () ENVELOPE (NIL \"Winter\" ((NIL NIL \"editor\" \"example.invalid\")) NIL NIL NIL NIL NIL NIL NIL))\r\na2 OK fetch\r\n* 1 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\na3 OK examine\r\n* 1 FETCH (UID 87 RFC822.SIZE {size} FLAGS ({flags}))\r\na4 OK fetch\r\n* 1 FETCH (UID 87 BODY[]<0> {{{n}}}\r\n{raw})\r\na5 OK fetch\r\n"
            );
            let mut writes = vec![];
            let mut client =
                imap::Client::new(Script(Cursor::new(response.into_bytes()), &mut writes));
            client.read_greeting()?;
            let mut session = login(
                client,
                &Account::default(),
                &MailAuth::Password("demo".into()),
            )?;
            let heads = session.fetch("1", "(UID RFC822.SIZE FLAGS ENVELOPE)")?;
            let mut selected = Skipped::new(
                &heads[0],
                Target::Inbox,
                "INBOX",
                12,
                87,
                SkipReason::Quota,
                false,
            );
            let detail = serde_json::to_value(&selected)?;
            assert_eq!(detail["reason"], "quota");
            assert_eq!(detail["subject"], "Winter");
            assert_eq!(detail["address"], "editor@example.invalid");
            assert!(detail.get("uid").is_none() && detail.get("validity").is_none());
            let stop = AtomicBool::new(false);
            assert!(
                selected
                    .fetch(&mut session, HashSet::from(["imap-12-87".into()]), &stop)?
                    .1
                    .obsolete
            );
            let (mails, info) = selected.fetch(&mut session, HashSet::new(), &stop)?;
            selected.size = Some(MAX_SELECTED as u32 + 1);
            assert!(selected.fetch(&mut session, HashSet::new(), &stop).is_err());
            drop(session);
            let commands = String::from_utf8(writes)?;
            let valid = validity == 12 && size == n && !deleted;
            assert_eq!(info.obsolete, !valid);
            assert_eq!(commands.contains("UID FETCH 87 (UID BODY.PEEK[]<0."), valid);
            assert!(!commands.contains("STORE") && !commands.contains("SELECT "));
            if valid {
                assert_eq!(mails[0].id, "imap-12-87");
                assert!(mails[0].unread && mails[0].starred);
            } else {
                assert!(mails.is_empty());
            }
        }
        Ok(())
    }

    /// 验证收信过程不改动服务器状态。
    #[test]
    fn imap_read_only_session() {
        let raw = "From: Example <a@example.com>\r\nSubject: Test\r\n\r\nHello";
        let n = raw.len();
        let response = format!(
            "* OK test\r\na1 OK login\r\n* 53 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na2 OK [READ-ONLY] ok\r\n* 51 FETCH (UID 101 RFC822.SIZE 11 FLAGS ())\r\n* 52 FETCH (UID 102 RFC822.SIZE 20000000 FLAGS ())\r\n* 53 FETCH (UID 103 RFC822.SIZE {n} FLAGS (\\Flagged))\r\na3 OK fetch\r\n* 53 FETCH (UID 103 BODY[] {{{n}}}\r\n{raw})\r\na4 OK fetch\r\n* 52 FETCH (UID 102 ENVELOPE (NIL \"Skipped\" NIL NIL NIL NIL NIL NIL NIL NIL))\r\na5 OK header\r\na6 NO list unavailable\r\n* BYE logout\r\na7 OK logout\r\n"
        );
        let mut writes = vec![];
        let (mails, info) = pull(
            Script(Cursor::new(response.into_bytes()), &mut writes),
            &Account {
                email: "owl@example.com".into(),
                ..Account::default()
            },
            &MailAuth::Password("demo".into()),
            HashSet::from(["imap-12-101".into()]),
            &AtomicBool::new(false),
        )
        .unwrap();
        let commands = String::from_utf8(writes).unwrap();
        assert!(commands.contains("EXAMINE") && commands.contains("FETCH 4:*"));
        assert!(commands.contains("UID FETCH 103 (UID BODY.PEEK[])"));
        assert_eq!(info.skipped, 1);
        assert_eq!(info.pending.len(), 1);
        assert_eq!(info.pending[0].size, Some(20_000_000));
        assert!(info.pending[0].allowed());
        assert!(info.status(1).contains("跳过 1 封（单封超过 16 MiB）"));
        assert!(commands.contains("UID FETCH 102 (UID ENVELOPE INTERNALDATE)"));
        assert!(!commands.contains("UID FETCH 102 (UID BODY"));
        assert_eq!(
            serde_json::to_value(&info.pending[0]).unwrap()["subject"],
            "Skipped"
        );
        assert!(info.sent_hint.is_some());
        assert_eq!(mails.len(), 1);
        assert!(mails[0].starred && mails[0].unread);
        assert_eq!(mails[0].id, "imap-12-103");
        assert_eq!(mails[0].body, "Hello");
    }
}
