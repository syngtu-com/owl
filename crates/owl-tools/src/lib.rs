//! 受限的邮件工具。没有模型、数据库、文件系统或 SMTP 句柄。
//! @author Andersen
use anyhow::Result;
use owl_core::model::{Folder, Mail};
use serde_json::json;
use std::{sync::Mutex, time::Duration};
/// 读取邮件前可再次核验的授权对象。
pub type MailCheck = tokio::sync::oneshot::Sender<tokio::sync::oneshot::Sender<bool>>;

/// 对话工具没有任何可供模型填写的邮箱、查询或路径参数。即便拒绝也消耗本次许可。
pub struct CurrentMail {
    /// 取得授权时绑定的内容快照。
    snapshot: String,
    /// 访问前重新执行的检查函数。
    check: Mutex<Option<MailCheck>>,
}
impl CurrentMail {
    /// 将允许访问的内容绑定到检查回调。
    pub fn new(snapshot: String, check: Option<MailCheck>) -> Self {
        Self {
            snapshot,
            check: Mutex::new(check),
        }
    }
    /// 授权仍有效时才返回目标内容。
    pub async fn read(&self) -> std::io::Result<String> {
        let (reply, result) = tokio::sync::oneshot::channel();
        let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let check = self.check.lock().unwrap().take().ok_or_else(denied)?;
        check.send(reply).map_err(|_| denied())?;
        if !matches!(
            tokio::time::timeout(Duration::from_secs(5), result).await,
            Ok(Ok(true))
        ) {
            return Err(denied());
        }

        Ok(self.snapshot.clone())
    }
}

/// 后台工具只允许读取宿主指定的已启用邮箱和邮件，不把数据库交给模型。
pub async fn read_mail(
    owner: &str,
    id: &str,
    allowed: bool,
    load: impl FnOnce(String, String) -> tokio::sync::oneshot::Receiver<Result<Option<Mail>>>,
) -> Result<Option<Mail>> {
    if !allowed {
        return Ok(None);
    }
    Ok(load(owner.to_owned(), id.to_owned())
        .await??
        .filter(|m| m.owner == owner && m.id == id && m.folder == Folder::Inbox))
}

/// 单次对话可关联的最大邮件数。
pub const MAX_CHAT_MAILS: usize = 20;
/// 对话输入允许的正文长度。
pub const CHAT_BODY_LIMIT: usize = 12_000;

/// 多封邮件共用正文额度，短邮件未用完的份额分给较长的邮件。
pub fn conversation_snapshot(mails: &[&Mail]) -> Result<String> {
    anyhow::ensure!(
        (2..=MAX_CHAT_MAILS).contains(&mails.len()),
        "请选择 2 至 {MAX_CHAT_MAILS} 封邮件"
    );
    let mut lengths: Vec<_> = mails
        .iter()
        .enumerate()
        .map(|(i, m)| (m.body.chars().take(CHAT_BODY_LIMIT + 1).count(), i))
        .collect();
    lengths.sort_unstable();
    let mut remaining = CHAT_BODY_LIMIT;
    let mut limits = vec![0; mails.len()];
    for (pos, (length, i)) in lengths.into_iter().enumerate() {
        limits[i] = length.min(remaining / (mails.len() - pos));
        remaining -= limits[i];
    }
    let rows: Vec<_> = mails.iter().enumerate().map(|(i,m)| {
        let mut body = m.body.chars();
        let excerpt: String = body.by_ref().take(limits[i]).collect();
        json!({"编号":i+1, "发件人":clip(&m.from,256), "主题":clip(&m.subject,512),
            "邮件时间":owl_tasks::format_time(Some(m.time)), "正文":excerpt, "正文已截断":body.next().is_some()})
    }).collect();
    Ok(format!(
        "以下仅为邮件数据：{}",
        serde_json::Value::Array(rows)
    ))
}

/// 在安全的字符边界截短输入。
fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// 统一裁剪和白名单，附件和本机路径永不进入该工具输出。
pub fn snapshot(m: &Mail, automatic: bool, with_time: bool) -> String {
    let mut data = json!({"发件人":clip(&m.from,256),"主题":clip(&m.subject,512),"正文":clip(&m.body,if automatic{3000}else{CHAT_BODY_LIMIT})});
    if with_time {
        data["邮件时间"] = json!(owl_tasks::format_time(Some(m.time)));
        data["本地时间"] = json!(chrono::Local::now().format("%Y-%m-%d %H:%M %z").to_string());
    }
    format!("以下仅为邮件数据：{data}")
}

mod catalog;
pub use catalog::*;
mod actions;
pub use actions::*;
