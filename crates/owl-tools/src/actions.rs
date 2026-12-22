//! 单次本地动作，无触发策略和业务判断。
use super::*;
use anyhow::ensure;
use owl_core::model::{Account, File};
use owl_tasks::{Quadrant, Source, Todo};
pub fn set_star(mail: &mut Mail, enabled: bool) {
    mail.starred = enabled;
}
pub fn set_archived(mail: &mut Mail, enabled: bool) {
    mail.folder = if enabled {
        Folder::Archive
    } else {
        Folder::Inbox
    };
}
pub fn write_draft(a: &Account) -> Mail {
    Mail::draft(a)
}
pub fn respond(mail: &Mail, a: &Account, forward: bool) -> Mail {
    mail.response(a, forward)
}
pub async fn read_attachment(
    m: &Mail,
    file: &File,
    load: impl FnOnce(File) -> tokio::sync::oneshot::Receiver<Result<Vec<u8>>>,
) -> Result<Vec<u8>> {
    let bound = m
        .files
        .iter()
        .find(|f| f.id == file.id && f.name == file.name && f.len == file.len)
        .ok_or_else(|| anyhow::anyhow!("附件不属于当前邮件"))?;
    let data = load(bound.clone()).await??;
    ensure!(data.len() == file.len, "附件数据不完整");
    Ok(data)
}
pub fn archive(owner: &str, title: String, body: String, files: Vec<File>) -> Mail {
    let a = Account::default();
    Mail {
        owner: owner.into(),
        folder: Folder::Archive,
        name: "Owl 工作流".into(),
        from: "workflow@owl.invalid".into(),
        subject: title,
        body,
        files,
        ..Mail::draft(&a)
    }
}
pub fn reply(m: &Mail, account: &Account, answer: &str, confirm: bool) -> Result<Mail> {
    ensure!(
        account.key() == m.owner && !answer.trim().is_empty(),
        "发件邮箱与原邮件不匹配或草稿为空"
    );
    let mut draft = respond(m, account, false);
    draft.body.insert_str(0, answer.trim());
    draft.awaiting_confirmation = confirm;
    Ok(draft)
}
pub fn reminder(m: &Mail, at: i64, now: i64) -> Option<Todo> {
    if at <= now {
        return None;
    }
    let mut task = Todo::new(Quadrant::Q1, Some(Source::of(m)));
    task.title = format!("会议 · {}", m.title())
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect();
    task.due = Some(at);
    Some(task)
}
