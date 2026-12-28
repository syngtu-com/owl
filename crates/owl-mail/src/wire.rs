//! MIME 沙箱协议。只传入原信，返回长度受限的元数据、纯文本和原始附件字节。
//! 授权、服务器位置、附件编号、账号和人工处置状态由宿主单独管理。
//! @author Andersen
use super::{
    MAX_BYTES, attachment_parts, html, parse_message,
    remote::{Index, Sources},
    sandbox,
};
use anyhow::{Context, Result, ensure};
use mail_parser::{Message, MimeHeaders};
use owl_core::{
    model::{File, Mail, reading::LAYOUT_VERSION},
    safety::{Findings, Risk, content::Item},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{self, Write},
};

/// 同步收件，需要正文及附件。
const DECODE: u8 = 1;
/// 只接受经宿主核对的单封补同步，不影响普通解析或回读。
const SELECTED: u8 = 5;
/// 按原信回读排版及来源，不传输附件。
const SOURCES: u8 = 2;
/// 受限静态排版、索引和信头合计的字节上限。
const MAX_METADATA: usize = 12 * 1024 * 1024;
/// 单封响应合计字节数，含正文和未编码的附件。
const MAX_REPLY: usize = 48 * 1024 * 1024;

/// 仅限原信中能直接提取的字段，禁止反序列化任意本地 Mail 状态。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    /// 发件人地址。
    from: String,
    /// 显示名称。
    name: String,
    /// 收件人地址列表。
    to: String,
    /// 抄送地址列表。
    cc: String,
    /// 回复目标。
    reply_to: String,
    /// 邮件主题。
    subject: String,
    /// 原信时间，单位秒。
    time: i64,
    /// 原始纯文本字节数，核对尾部是否完整。
    body_len: usize,
    /// 附件按 MIME 原顺序保存名称和字节数。
    files: Vec<(String, usize)>,
    /// HTML 静态检测信号，不含授权及处置状态。
    signals: Option<(BTreeSet<Risk>, bool, Vec<Item>)>,
}

/// 仅供匿名管道使用的内存响应，不能持久化或记录。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    /// 回读时在宿主核对身份，不发送期望值。
    message_id: String,
    /// 仅同步时返回信头。
    header: Option<Header>,
    /// 收件时为附件数，回读时为原信分段数上界。
    parts: usize,
    /// 单独保留临时来源。
    index: Index,
}

/// 在子进程内计算信头和附件长度。附件原文随后直接写入响应，不作 JSON 展开。
fn header(
    msg: &Message<'_>,
    parts: &[(usize, bool)],
    facts: Option<Findings>,
    body_len: usize,
) -> Header {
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
    let files = parts
        .iter()
        .map(|&(i, calendar)| {
            let f = &msg.parts[i];
            let name = f.attachment_name().unwrap_or("附件.bin");
            let name = if calendar && !name.to_ascii_lowercase().ends_with(".ics") {
                "invite.ics"
            } else {
                name
            };
            (name.to_owned(), f.contents().len())
        })
        .collect();
    Header {
        from: from.and_then(|a| a.address()).unwrap_or("未知地址").into(),
        name: from.and_then(|a| a.name()).unwrap_or("").into(),
        to: recipients(msg.to()),
        cc: recipients(msg.cc()),
        reply_to: recipients(msg.reply_to()),
        subject: msg.subject().unwrap_or_default().into(),
        time: msg.date().map(|d| d.to_timestamp()).unwrap_or_default(),
        body_len,
        files,
        signals: facts.map(|f| (f.risks, f.remote_images, f.resources)),
    }
}

/// 限制序列化期间的内存增长。写满时整封失败，绝不返回截断 JSON。
struct Metadata(Vec<u8>);
impl Write for Metadata {
    /// 先检查长度再分配。
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > (MAX_METADATA + 4).saturating_sub(self.0.len()) {
            return Err(io::Error::other("信头过大"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    /// 内存输出无需刷新。
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 子进程唯一 MIME 入口。长度前缀 + 元数据 + 顺序附件 + 剩余纯文本。
pub(crate) fn process(kind: u8, bytes: &[u8]) -> Result<Vec<u8>> {
    ensure!(matches!(kind, DECODE | SOURCES | SELECTED), "未知原信请求");
    let limit = if kind == SELECTED {
        super::MAX_SELECTED
    } else {
        MAX_BYTES
    };
    parse_message(bytes, limit, |msg| {
        let mut files = Vec::new();
        let mut body = std::borrow::Cow::Borrowed("");
        let (header, index, parts) = if kind != SOURCES {
            files = attachment_parts(msg);
            body = msg.body_text(0).unwrap_or_default();
            let (facts, sources) = html::parse(msg, &files);
            (
                Some(header(msg, &files, facts, body.len())),
                Index::from(sources),
                files.len(),
            )
        } else {
            (None, Index::from(html::sources(msg)), msg.parts.len())
        };
        let response = Reply {
            message_id: msg.message_id().unwrap_or_default().into(),
            header,
            parts,
            index,
        };
        let mut meta = Metadata(vec![0; 4]);
        serde_json::to_writer(&mut meta, &response)?;
        let mut output = meta.0;
        let len = (output.len() - 4) as u32;
        output[..4].copy_from_slice(&len.to_le_bytes());
        if kind != SOURCES {
            let total = files
                .iter()
                .try_fold(output.len() + body.len(), |n, (i, _)| {
                    n.checked_add(msg.parts[*i].contents().len())
                })
                .context("邮件内容超限")?;
            ensure!(total <= MAX_REPLY, "邮件内容超限");
            output.reserve_exact(total - output.len());
            for (i, _) in files {
                output.extend_from_slice(msg.parts[i].contents());
            }
            output.extend_from_slice(body.as_bytes());
        }
        Ok(output)
    })
}

/// 宿主检查消息边界，不向上抛出携带敏感字段的反序列化错误。
fn unpack(frame: &[u8]) -> Result<(Reply, &[u8])> {
    ensure!(frame.len() <= MAX_REPLY, "响应过大");
    let (prefix, data) = frame.split_first_chunk::<4>().context("响应缺少长度")?;
    let n = u32::from_le_bytes(*prefix) as usize;
    ensure!(n <= MAX_METADATA, "信头过大");
    let (metadata, tail) = data.split_at_checked(n).context("响应截断")?;
    let reply: Reply = serde_json::from_slice(metadata)
        .ok()
        .context("无效的邮件响应")?;
    ensure!(reply.parts <= 4096, "邮件分段超限");
    Ok((reply, tail))
}

/// 不回传宿主持有的服务器 Message-ID。身份不符时不使用临时来源。
pub(super) fn sources(raw: &[u8], expected: &str) -> Result<Sources> {
    ensure!(raw.len() <= MAX_BYTES, "原信过大");
    let frame = sandbox::dispatch(SOURCES, raw)?;
    let (reply, tail) = unpack(&frame)?;
    ensure!(
        tail.is_empty() && reply.header.is_none() && reply.message_id == expected,
        "原信不匹配"
    );
    reply.index.restore(reply.parts)
}

/// 同步只允许使用受限进程的结果，失败时由调用者跳过该封。
pub(super) fn decode(raw: &[u8]) -> Result<(Mail, Sources)> {
    ensure!(raw.len() <= MAX_BYTES, "原信过大");
    receive(&sandbox::dispatch(DECODE, raw)?)
}

/// 只有显式选中的超限原信走扩展请求，仍由同一受限进程解析。
pub(super) fn selected(raw: &[u8]) -> Result<(Mail, Sources)> {
    if raw.len() <= MAX_BYTES {
        return decode(raw);
    }
    ensure!(raw.len() <= super::MAX_SELECTED, "单封超过补同步上限");
    receive(&sandbox::dispatch(SELECTED, raw)?)
}

/// 预留原文长度，按回车分段复制正文。只合并 CRLF，保留独立回车与所有 UTF-8 字符。
#[optimize(speed)]
fn normalize_body(mut rest: &str) -> String {
    let mut out = String::with_capacity(rest.len());
    while let Some(i) = rest.find('\r') {
        let end = if rest.as_bytes().get(i + 1) == Some(&b'\n') {
            i
        } else {
            i + 1
        };
        out.push_str(&rest[..end]);
        rest = &rest[i + 1..];
    }
    out.push_str(rest);
    out
}

/// 核对所有长度和引用后才交给宿主。附件在宿主重新命名和分配唯一标识。
fn receive(frame: &[u8]) -> Result<(Mail, Sources)> {
    let (reply, mut tail) = unpack(frame)?;
    let h = reply.header.context("缺少信头")?;
    ensure!(h.files.len() == reply.parts, "附件数量不匹配");
    let sources = reply.index.restore(reply.parts)?;
    let mut files = Vec::with_capacity(reply.parts);
    for (name, len) in h.files {
        let (data, remainder) = tail.split_at_checked(len).context("附件截断")?;
        files.push(File::new(&name, data.to_vec()));
        tail = remainder;
    }
    ensure!(tail.len() == h.body_len, "正文长度不匹配");
    let body = normalize_body(std::str::from_utf8(tail).context("正文编码无效")?);
    let html_signals = if let Some((risks, remote_images, resources)) = h.signals {
        ensure!(
            resources.len() <= 70
                && resources.iter().all(|item| item.kind.image()
                    && (1..=MAX_BYTES).contains(&item.count)
                    && item.host.len() <= 253
                    && item
                        .host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))),
            "资源统计无效"
        );
        Some(Findings {
            risks,
            remote_images,
            resources,
            ..Findings::default()
        })
    } else {
        None
    };
    let mail = Mail {
        from: h.from,
        name: h.name,
        to: h.to,
        cc: h.cc,
        reply_to: h.reply_to,
        subject: h.subject,
        time: h.time,
        message_id: reply.message_id,
        body,
        files,
        html_signals,
        reading: Some(sources.reading.clone()),
        web: sources.web.clone(),
        layout_version: LAYOUT_VERSION,
        ..Mail::default()
    };
    Ok((mail, sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use owl_core::safety::content::Kind;
    use std::sync::Arc;

    /// 同一来源重复出现时，回读和同步产生相同位置且不把临时地址保存到信件。
    #[test]
    fn sources_match_without_persisting_private_urls() {
        let raw=b"Message-ID: <a@example.invalid>\r\nContent-Type: text/html\r\n\r\n<p>Hi<img src='https://a.example/one.png?t=private'>there<img src='https://a.example/one.png?t=private'></p>";
        let (mail, src) = decode(raw).unwrap();
        assert!(Arc::ptr_eq(mail.reading.as_ref().unwrap(), &src.reading));
        assert!(Arc::ptr_eq(
            mail.web.as_ref().unwrap(),
            src.web.as_ref().unwrap()
        ));
        assert!(!serde_json::to_string(&mail).unwrap().contains("t=private"));
        assert_eq!(
            src.domains(Kind::Image).collect::<Vec<_>>(),
            [("a.example", 1)]
        );
        assert_eq!(src.placements(&mail.body).len(), 2);
        let again = sources(raw, &mail.message_id).unwrap();
        assert_eq!(src.placements(&mail.body), again.placements(&mail.body));
        assert_eq!(src.web, again.web);
        assert!(sources(raw, "other@example.invalid").is_err());
        assert!(receive(&process(SOURCES, raw).unwrap()).is_err());
    }

    /// 同一原信在旧版会生成不同占位和槽位偏移，新版必须精确匹配旧排版才可复用。
    #[test]
    fn verified_v1_images_keep_source_identity() {
        let raw = b"Message-ID: <old@example.invalid>\r\nContent-Type: text/html\r\n\r\n<p>Hi<img width='16px' src='https://a.example/x.png'><img alt='ok' height='18' src='https://b.example/y.png'></p>";
        let (mail, sync) = decode(raw).unwrap();
        assert!(sync.previous.is_none());
        let source = sources(raw, &mail.message_id).unwrap();
        let current = mail.web.unwrap();
        assert!(source.matches_document(&current));
        let mut cached = (*current).clone();
        cached.markup =
            r#"<p>Hi<img width="16px" alt="图片未加载"><img alt="ok" height="18"></p>"#.into();
        cached.images[1].0 = cached.markup.rfind("<img").unwrap() + 4;
        assert_ne!(cached, *current);
        assert!(source.matches_document(&cached), "{current:?}");
        let mut changed = cached.clone();
        changed.markup.push('!');
        assert!(!source.matches_document(&changed));
        cached.images[1].1 = cached.images[0].1.clone();
        assert!(!source.matches_document(&cached));
        assert!(sources(raw, "another@example.invalid").is_err());
    }

    /// 混合换行、孤立回车与多字节字符的还原必须与原规则一致。
    #[test]
    fn body_line_endings_match_original() {
        for value in ["", "\r", "\r\r\n", "中文\r\n\r\n📬\rX\n", "\r\n\n\r"] {
            assert_eq!(normalize_body(value), value.replace("\r\n", "\n"));
        }
    }

    /// 附件走二进制帧，在宿主生成独立编号。拒绝截断、尾随字节和非法长度。
    #[test]
    fn binary_files_are_framed_and_identified_on_the_host() {
        let raw=b"Subject: Mail\r\nContent-Type: multipart/mixed; boundary=owl\r\n\r\n--owl\r\nContent-Type: text/plain\r\n\r\nBody\r\n--owl\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=example.bin\r\nContent-Transfer-Encoding: base64\r\n\r\nAAH/\r\n--owl--\r\n";
        let mut frame = process(DECODE, raw).unwrap();
        let (mail, _) = receive(&frame).unwrap();
        let (another, _) = receive(&frame).unwrap();
        assert_eq!(mail.files.len(), 1);
        assert_ne!(mail.files[0].id, another.files[0].id);
        assert_eq!(
            mail.files[0].bytes.as_deref().unwrap().as_slice(),
            [0, 1, 255]
        );
        assert_eq!(mail.body.trim(), "Body");
        assert!(receive(&frame[..frame.len() - 1]).is_err());
        frame.push(0);
        assert!(receive(&frame).is_err());
        frame[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(receive(&frame).is_err());
        assert!(receive(&frame[..3]).is_err());
    }
}
