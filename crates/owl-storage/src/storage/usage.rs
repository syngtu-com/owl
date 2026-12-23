//! 总量按两库及各自 SQLite 辅助文件实际字节数统计。分类只认领一次有效内容，差额为结构、索引、配置及运行文件。
use super::*;
use crate::{diagnostics::Journal, meter};
use migration::LOG_FILES;

pub struct Usage {
    pub mailboxes: Vec<MailboxUsage>,
    pub home: PathBuf,
    pub root: PathBuf,
    pub log_home: PathBuf,
    pub disk: u64,
    pub messages: u64,
    pub message_bytes: u64,
    pub image_bytes: u64,
    pub images: u64,
    pub cached: u64,
    pub attachments: u64,
    pub attachment_bytes: u64,
    pub unused_bytes: u64,
    pub orphan_bytes: u64,
    pub orphans: u64,
    pub chat_bytes: u64,
    pub chats: u64,
    pub analyses: u64,
    pub analysis_bytes: u64,
    pub reports: u64,
    pub report_bytes: u64,
    pub result_seq: i64,
    pub call_bytes: u64,
    pub calls: u64,
    pub task_bytes: u64,
    pub finished: u64,
    pub content_bytes: u64,
    pub events: u64,
    pub event_id: i64,
    pub work_bytes: u64,
    pub runtime_bytes: u64,
    pub runtime_count: u64,
    pub runtime_id: i64,
    pub temporary: bool,
    pub system_bytes: u64,
    pub policy: Policy,
    pub last_run: i64,
}
fn bytes(dir: &Path, names: [&str; 4]) -> Result<u64> {
    let mut total = 0;
    for (i, name) in names.iter().enumerate() {
        match fs::symlink_metadata(dir.join(name)) {
            Ok(meta) if meta.is_file() => total += meta.len(),
            Ok(_) => anyhow::bail!("数据库文件路径异常 · {name}"),
            Err(e) if i > 0 && e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(total)
}
fn number(row: &rusqlite::Row, index: usize) -> rusqlite::Result<u64> {
    row.get::<_, i64>(index).map(|n| n as u64)
}
pub(super) fn measure(db: &Connection, loc: &Location, journal: &mut Journal) -> Result<Usage> {
    let mailboxes = mailbox_usage(db)?;
    let messages = mailboxes.iter().map(|m| m.messages).sum();
    let message_bytes = mailboxes.iter().map(|m| m.message_bytes).sum::<u64>();
    let images = mailboxes.iter().map(|m| m.images).sum();
    let image_bytes = mailboxes.iter().map(|m| m.image_bytes).sum::<u64>();
    let cached = mailboxes.iter().map(|m| m.cached).sum();
    let files = |suffix: &str| {
        db.query_row(
            &format!("SELECT count(*),coalesce(sum(length(content)),0) FROM files {suffix}"),
            [],
            |r| Ok((number(r, 0)?, number(r, 1)?)),
        )
    };
    let (attachments, attachment_bytes) = files("")?;
    let (orphans, orphan_bytes) = files(&format!("WHERE {}", maintenance::ORPHANS))?;
    let unused_bytes = db.query_row(
        "SELECT freelist_count*page_size FROM pragma_freelist_count,pragma_page_size",
        [],
        |r| number(r, 0),
    )?;
    // dbstat 只读取指定表的记录负载，不把索引页、空页或共享结构分摊给各类内容。
    let mut query = db.prepare("SELECT coalesce(sum(payload),0) FROM dbstat WHERE name=?")?;
    let mut payload = |table: &str| query.query_row([table], |r| number(r, 0));
    let result_size = |report: bool| {
        db.query_row("SELECT count(*),coalesce(sum(length(CAST(payload AS BLOB))),0) FROM ai_results WHERE (mail_id IS NULL)=?",[report],|r|Ok((number(r,0)?,number(r,1)?)))
    };
    let (analyses, analysis_bytes) = result_size(false)?;
    let (reports, report_bytes) = result_size(true)?;
    let result_seq = db.query_row("SELECT coalesce(max(seq),0) FROM ai_results", [], |r| {
        r.get(0)
    })?;
    let chat_bytes = payload("ai_chats")? + payload("ai_turns")?;
    let chats = db.query_row("SELECT count(*) FROM ai_chats", [], |r| number(r, 0))?;
    let (calls, call_bytes) = db.query_row(
        "SELECT count(*),coalesce(sum(length(CAST(j.value AS BLOB))),0)
        FROM preferences p,json_each(p.value,'$.logs') j WHERE p.key='ai_stats'",
        [],
        |r| Ok((number(r, 0)?, number(r, 1)?)),
    )?;
    let task_bytes = payload("task_events")? + payload("task_runs")?;
    let finished = db.query_row(
        &format!("SELECT count(*) FROM task_runs WHERE {}", meter::FINISHED),
        [i64::MAX],
        |r| number(r, 0),
    )?;
    let work_bytes = payload("stationery")?
        + payload("stationery_images")?
        + payload("todos")?
        + payload("mail_analysis")?;
    let content_bytes = payload("content_events")?;
    let (events, event_id) = db.query_row(
        "SELECT count(*),coalesce(max(id),0) FROM content_events",
        [],
        |r| Ok((number(r, 0)?, r.get(1)?)),
    )?;
    let log_home = loc.journal_dir(db)?.to_path_buf();
    let temporary = journal.temporary;
    let (runtime_count, runtime_id) = journal.connection()?.query_row(
        "SELECT count(*),coalesce(max(id),0) FROM events",
        [],
        |r| Ok((number(r, 0)?, r.get(1)?)),
    )?;
    let runtime_bytes = if temporary {
        0
    } else {
        bytes(&log_home, LOG_FILES)?
    };
    let mail_disk = bytes(&loc.home, DB_FILES)?;
    let system_bytes = mail_disk
        .checked_sub(
            message_bytes
                + image_bytes
                + attachment_bytes
                + analysis_bytes
                + report_bytes
                + chat_bytes
                + call_bytes
                + task_bytes
                + content_bytes
                + work_bytes,
        )
        .context("数据库内容与文件大小不一致，请刷新统计")?;
    Ok(Usage {
        mailboxes,
        home: loc.home.clone(),
        root: loc.root.clone(),
        log_home,
        disk: mail_disk + runtime_bytes,
        messages,
        message_bytes,
        images,
        image_bytes,
        cached,
        attachments,
        attachment_bytes,
        unused_bytes,
        orphans,
        orphan_bytes,
        chat_bytes,
        chats,
        analyses,
        analysis_bytes,
        reports,
        report_bytes,
        result_seq,
        call_bytes,
        calls,
        task_bytes,
        finished,
        content_bytes,
        events,
        event_id,
        work_bytes,
        runtime_bytes,
        runtime_count,
        runtime_id,
        temporary,
        system_bytes,
        policy: Policy::load(db)?,
        last_run: maintenance::last_run(db)?,
    })
}
