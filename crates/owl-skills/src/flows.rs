//! 业务判断和模型结果解释。只返回意图，不直接改邮箱。
//! @author Andersen
use anyhow::{Result, anyhow, ensure};
use chrono::{FixedOffset, Local, NaiveDateTime, TimeZone, Utc};
use owl_core::model::{File, Mail};
/// 分离可用于匹配的邮箱地址。
pub fn addresses(input: &str) -> impl Iterator<Item = &str> {
    input
        .split([',', '，', ';', '；', ' ', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
/// 核验客户列表的地址与域名格式。
pub fn validate_customers(input: &str) -> Result<()> {
    ensure!(input.len() <= 4096, "客户名单过长");
    for address in addresses(input) {
        ensure!(
            address
                .split_once('@')
                .is_some_and(|(name, host)| !name.is_empty()
                    && !host.is_empty()
                    && !host.contains('@'))
                && !address.contains(['*', '<', '>'])
                && !address.chars().any(char::is_control),
            "重要客户请填写完整邮箱地址，用逗号分隔"
        );
    }
    Ok(())
}
/// 检查来信是否匹配客户范围。
pub fn customer(list: &str, m: &Mail) -> bool {
    addresses(list).any(|s| s.eq_ignore_ascii_case(m.from.trim()))
}
/// 按正文中的英文字母比例筛选来信。
pub fn english(m: &Mail) -> bool {
    let mut latin = 0;
    let mut letters = 0;
    for c in m
        .subject
        .chars()
        .chain(m.body.chars().take(3000))
        .filter(|c| c.is_alphabetic())
    {
        letters += 1;
        latin += usize::from(c.is_ascii());
    }
    latin >= 6 && latin * 5 >= letters * 4
}
/// 根据本地线索识别可能的发票。
fn contains_invoice(s: &str) -> bool {
    let text = s.to_lowercase();
    ["发票", "invoice", "数电票", "dzfp_"]
        .iter()
        .any(|w| text.contains(w))
}
/// 形成待核对的发票候选项。
pub fn invoice_candidate(m: &Mail, f: &File) -> bool {
    let name = f.name.to_ascii_lowercase();
    (contains_invoice(&name) || contains_invoice(&m.subject) || contains_invoice(&m.body))
        && [".pdf", ".ofd", ".xml"]
            .iter()
            .any(|ext| name.ends_with(ext))
}
/// 只检查格式特征，既不打开文档，也不把附件传给模型。
pub fn is_invoice(m: &Mail, f: &File, bytes: &[u8]) -> bool {
    if !invoice_candidate(m, f) {
        return false;
    }
    let name = f.name.to_ascii_lowercase();
    if name.ends_with(".pdf") {
        return bytes.starts_with(b"%PDF-");
    }
    if name.ends_with(".ofd") {
        return bytes.starts_with(b"PK\x03\x04")
            && bytes.windows(7).any(|s| s.eq_ignore_ascii_case(b"ofd.xml"));
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]).to_lowercase();
    head.trim_start_matches(['\u{feff}', ' ', '\n', '\t', '\r'])
        .starts_with('<')
        && (head.contains("<invoice")
            || head.contains("<einvoice")
            || head.contains("<fp")
            || head.contains("发票"))
}
/// 从邮件中识别有效会议邀请。
pub fn invitation(m: &Mail) -> bool {
    let text = format!(
        "{} {}",
        m.subject,
        m.body.chars().take(3000).collect::<String>()
    )
    .to_lowercase();
    ![
        "取消会议",
        "会议取消",
        "cancelled:",
        "canceled:",
        "cancellation",
    ]
    .iter()
    .any(|x| text.contains(x))
        && ([
            "会议",
            "邀请",
            "meeting",
            "invitation",
            "calendar invite",
            "zoom.us/",
            "meet.google.com/",
        ]
        .iter()
        .any(|x| text.contains(x))
            || m.files
                .iter()
                .any(|f| f.name.to_lowercase().ends_with(".ics")))
}
/// 只处理单次邀请，拒绝取消和多事件。无时区按本地浮动时间解释。
pub fn calendar_start(bytes: &[u8]) -> Option<i64> {
    if bytes.len() > 1024 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.to_ascii_uppercase();
    if text.contains("METHOD:CANCEL")
        || text.contains("STATUS:CANCELLED")
        || text.contains("RRULE:")
        || text.matches("BEGIN:VEVENT").count() != 1
    {
        return None;
    }
    let event = text
        .split_once("BEGIN:VEVENT")?
        .1
        .split_once("END:VEVENT")?
        .0;
    let (key, value) = event
        .lines()
        .find(|l| l.starts_with("DTSTART:") || l.starts_with("DTSTART;"))?
        .split_once(':')?;
    let dt = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    if value.ends_with('Z') || key.ends_with("TZID=UTC") {
        return Some(Utc.from_utc_datetime(&dt).timestamp());
    }
    if key.ends_with("TZID=ASIA/SHANGHAI") {
        return Some(
            FixedOffset::east_opt(8 * 3600)?
                .from_local_datetime(&dt)
                .single()?
                .timestamp(),
        );
    }
    if key.contains("TZID=") {
        return None;
    }
    Some(Local.from_local_datetime(&dt).single()?.timestamp())
}
/// 提取可用于日程安排的开始时间。
pub fn meeting_start(answer: &str) -> Result<Option<i64>> {
    let v: serde_json::Value =
        serde_json::from_str(answer).map_err(|_| anyhow!("会议时间格式无效"))?;
    match v.get("start") {
        Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(time)) => owl_tasks::parse_time(time),
        _ => Err(anyhow!("会议时间格式无效")),
    }
}
