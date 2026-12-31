//! 临时记录同步遗漏，只有宿主选中的原信可以单独补收。@author Andersen
use super::*;

/// 明确选择单封邮件时的原始字节上限，仍受沙箱进出及内存上限约束。
pub const MAX_SELECTED: usize = 32 * 1024 * 1024;

/// 只发送固定原因码，避免把服务器原文传入窗口或按中文说明决定操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// 单封超过 16 MiB。
    Large,
    /// 本轮 64 MiB 额度不足。
    Quota,
    /// 服务器未返回完整原信。
    Incomplete,
    /// 服务器未返回原信。
    Unavailable,
    /// 服务器未返回邮件大小。
    Size,
    /// 邮件解析失败。
    Parse,
}
impl SkipReason {
    /// 限额跳过仍可在列表中查看，无需提示服务故障。
    pub fn is_limit(self) -> bool {
        matches!(self, Self::Large | Self::Quota)
    }
}
impl std::fmt::Display for SkipReason {
    /// 保留旧版同步摘要的日志格式。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Large => "单封超过 16 MiB",
            Self::Quota => "本轮 64 MiB 额度不足",
            Self::Incomplete => "服务器未返回完整原信",
            Self::Unavailable => "服务器未返回原信",
            Self::Size => "服务器未返回邮件大小",
            Self::Parse => "邮件解析失败",
        })
    }
}

/// 单次扫描的遗漏项。界面只收到显示信息和随机引用，不能提供服务器定位参数。
#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub struct Skipped {
    /// 会话内不可预测的选择标识。
    pub token: String,
    /// 是否为已发送目录。
    pub sent: bool,
    /// 导入所用的本地目录，不能由界面提供定位参数。
    pub folder: Folder,
    /// 区分用户选择的目录和服务商系统归档。
    pub custom: bool,
    /// 当前服务器报告的原始字节数。
    pub size: Option<u32>,
    /// 展示原因，来源是固定文案。
    reason: SkipReason,
    /// 仅用于用户在列表辨别邮件，截断并排除控制符。
    subject: String,
    /// 取信封中的首个发件地址，已发送取首个收件地址。
    address: String,
    /// 服务器内部时间，Unix 秒。
    time: Option<i64>,
    /// 原目录只留在宿主内存。
    #[serde(skip)]
    pub(super) name: String,
    /// 服务器重建目录后旧编号无效。
    #[serde(skip)]
    validity: u32,
    /// 只在原目录和原编号空间内有效。
    #[serde(skip)]
    uid: u32,
    /// 初次导入遗漏的历史邮件不触发新信提醒。
    #[serde(skip)]
    pub historical: bool,
}

/// 限制不可信信封的展示长度和方向控制符。
fn label(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(160)
        .collect()
}

/// 离线体验与原生自检共用一封动态生成的原信，不携带本机数据或静态大附件。
#[cfg(debug_assertions)]
impl Skipped {
    /// 模拟邮件的稳定本机编号，供开发数据库去重。
    pub const SAMPLE_ID: &'static str = "offline-selected-mail-v1";
    /// 启动时只创建信封，用户执行补同步时才生成原信。
    pub fn sample() -> Self {
        Self {
            token: uuid::Uuid::new_v4().to_string(),
            sent: false,
            folder: Folder::Inbox,
            custom: false,
            size: Some(17 * 1024 * 1024),
            reason: SkipReason::Large,
            subject: "Winter issue · Print proof".into(),
            address: "studio@example.invalid".into(),
            time: None,
            name: String::new(),
            validity: 0,
            uid: 0,
            historical: true,
        }
    }
    /// 验证普通通道拒绝大邮件，补同步在真实受限进程中解析后才允许展示。
    pub fn decode_sample() -> Result<Mail> {
        let sample = Self::sample();
        let mut bytes=format!("Subject: {}\r\nFrom: Owl Studio <{}>\r\nContent-Type: multipart/mixed; boundary=owl\r\n\r\n--owl\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n这封离线测试邮件已补同步。自动同步仍保留 16 MiB 的单封上限。\r\n--owl\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=proof.bin\r\n\r\n",sample.subject,sample.address).into_bytes();
        let tail = b"\r\n--owl--\r\n";
        bytes.resize(sample.size.unwrap() as usize - tail.len(), b'A');
        bytes.extend_from_slice(tail);
        ensure!(wire::decode(&bytes).is_err(), "普通收件限额异常");
        let (mut mail, _) = wire::selected(&bytes)?;
        ensure!(
            mail.subject == sample.subject
                && mail.files.len() == 1
                && mail.files[0]
                    .bytes
                    .as_ref()
                    .is_some_and(|b| b.len() > MAX_BYTES),
            "测试邮件不完整"
        );
        mail.id = Self::SAMPLE_ID.into();
        mail.folder = Folder::Inbox;
        Ok(mail)
    }
}

impl Skipped {
    /// 从列表信封组装简要信息，不解码附件、正文或加载图片。
    pub(super) fn new(
        item: &imap::types::Fetch,
        target: Target<'_>,
        name: &str,
        validity: u32,
        uid: u32,
        reason: SkipReason,
        historical: bool,
    ) -> Self {
        let sent = target == Target::Sent;
        let envelope = item.envelope();
        let subject = envelope
            .and_then(|v| v.subject)
            .map(|bytes| {
                // ENVELOPE 提供的是字段值，补上行尾供编码词解析器收束最后一段。
                let mut line = bytes[..bytes.len().min(1024)].to_vec();
                line.extend_from_slice(b"\r\n");
                let mut stream = mail_parser::parsers::MessageStream::new(&line);
                label(&stream.parse_unstructured().into_text().unwrap_or_default())
            })
            .unwrap_or_default();
        let address = envelope
            .and_then(|v| if sent { v.to.as_ref() } else { v.from.as_ref() })
            .and_then(|v| v.first())
            .and_then(|a| Some((a.mailbox?, a.host?)))
            .map(|(user, host)| {
                format!(
                    "{}@{}",
                    label(&String::from_utf8_lossy(&user[..user.len().min(256)])),
                    label(&String::from_utf8_lossy(&host[..host.len().min(256)]))
                )
            })
            .unwrap_or_default();
        Self {
            token: uuid::Uuid::new_v4().to_string(),
            sent,
            folder: target.folder(),
            custom: target.custom(),
            size: item.size,
            reason,
            subject,
            address,
            time: item.internal_date().map(|v| v.timestamp()),
            name: name.to_owned(),
            validity,
            uid,
            historical,
        }
    }

    /// 仅对本次跳过的收件批量查询一次信封。服务器不支持时保留大小和原因，不能丢掉正常邮件。
    pub(super) fn enrich(
        session: &mut imap::Session<impl std::io::Read + std::io::Write>,
        pending: &mut [Self],
    ) -> imap::error::Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        let ids = pending
            .iter()
            .map(|m| m.uid.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let headers = session.uid_fetch(ids, "(UID ENVELOPE INTERNALDATE)")?;
        for item in pending {
            if let Some(header) = headers.iter().find(|h| h.uid == Some(item.uid)) {
                let details = Self::new(
                    header,
                    item.target(&folder_key(&item.name)),
                    &item.name,
                    item.validity,
                    item.uid,
                    item.reason,
                    item.historical,
                );
                item.subject = details.subject;
                item.address = details.address;
                item.time = details.time;
            }
        }
        Ok(())
    }

    /// 只允许在初次扫描确定的角色下补收，目录已重新归类时必须重新选择。
    fn target<'a>(&self, custom_key: &'a str) -> Target<'a> {
        match self.folder {
            Folder::Sent => Target::Sent,
            Folder::Spam => Target::Junk,
            Folder::Archive if self.custom => Target::Custom(custom_key),
            Folder::Archive => Target::Archive,
            Folder::Trash => Target::Trash,
            _ => Target::Inbox,
        }
    }

    /// 停用的目录即使仍有旧令牌也不得继续补收。
    pub fn enabled(&self, folders: &FolderSelection) -> bool {
        let key = folder_key(&self.name);
        let target = self.target(&key);
        target.folder() == self.folder
            && target.custom() == self.custom
            && (target == Target::Inbox || folders.targets().any(|t| t == target))
    }

    /// 只认同一目录中大小未变的原信。
    pub fn matches(&self, other: &Self) -> bool {
        self.name == other.name
            && self.sent == other.sent
            && self.folder == other.folder
            && self.custom == other.custom
            && self.uid == other.uid
            && self.validity == other.validity
            && self.size == other.size
    }

    /// 客户端禁用按钮之外的宿主限额校验。
    pub fn allowed(&self) -> bool {
        self.size.is_none_or(|n| n as usize <= MAX_SELECTED)
    }

    /// 在已授权的只读会话中重查原信。结果过期时禁止以同号新信替代。
    pub(super) fn fetch(
        &self,
        session: &mut imap::Session<impl std::io::Read + std::io::Write>,
        known: HashSet<String>,
        stop: &AtomicBool,
    ) -> Result<(Vec<Mail>, SyncInfo)> {
        ensure!(
            self.allowed() && !stop.load(Ordering::Acquire),
            "无法补同步"
        );
        let mut info = SyncInfo {
            initial: self.historical,
            ..Default::default()
        };
        let obsolete = || {
            Ok((
                Vec::new(),
                SyncInfo {
                    obsolete: true,
                    ..Default::default()
                },
            ))
        };
        let id = download_id(&self.name, self.validity, self.uid);
        if known.contains(&id) {
            return obsolete();
        }
        if self.folder != Folder::Inbox {
            let names = session.list(Some(""), Some("*"))?;
            let key = folder_key(&self.name);
            let target = self.target(&key);
            if target.resolve(&names) != Ok(Some(self.name.as_str())) {
                return obsolete();
            }
        }
        let mailbox = session.examine(&self.name)?;
        if mailbox.uid_validity != Some(self.validity) {
            return obsolete();
        }
        let uid = self.uid.to_string();
        let heads = session.uid_fetch(&uid, "(UID RFC822.SIZE FLAGS ENVELOPE)")?;
        let Some(head) = heads.iter().find(|v| v.uid == Some(self.uid)) else {
            return obsolete();
        };
        if head.flags().contains(&imap::types::Flag::Deleted)
            || self.sent
                && head
                    .envelope()
                    .and_then(|v| v.message_id)
                    .is_some_and(|raw| is_local_copy(raw, &known))
        {
            return obsolete();
        }
        let Some(size) = head.size else {
            info.skip(SkipReason::Size);
            return Ok((vec![], info));
        };
        if self.size.is_some_and(|n| n != size)
            || size as usize > MAX_SELECTED
            || self.size.is_none() && size as usize > MAX_BYTES
        {
            return obsolete();
        }
        let size = size as usize;
        // 分段读取，限制同时存活的网络缓冲，段间响应取消。BODY.PEEK 不置为已读。
        let mut raw = Vec::with_capacity(size);
        while raw.len() < size {
            ensure!(!stop.load(Ordering::Acquire), "同步已取消");
            let length = (size - raw.len()).min(2 * 1024 * 1024);
            let data =
                session.uid_fetch(&uid, format!("(UID BODY.PEEK[]<{}.{length}>)", raw.len()))?;
            let Some(part) = data
                .iter()
                .find(|v| v.uid == Some(self.uid))
                .and_then(|v| v.body())
                .filter(|v| v.len() == length)
            else {
                info.skip(SkipReason::Incomplete);
                return Ok((vec![], info));
            };
            raw.extend_from_slice(part);
        }
        ensure!(!stop.load(Ordering::Acquire), "同步已取消");
        match wire::selected(&raw) {
            Ok((mut mail, _)) => {
                assign(&mut mail, id, self.folder, head, &raw);
                Ok((vec![mail], info))
            }
            Err(e) => {
                if e.is::<owl_sandbox::StartupError>() {
                    info.sandbox_unavailable = true;
                } else {
                    info.skip(SkipReason::Parse);
                }
                Ok((vec![], info))
            }
        }
    }
}
