//! 总量按两库及各自 SQLite 辅助文件实际字节数统计。分类只认领一次有效内容，差额为结构、索引、配置及运行文件。
//! @author Andersen
use super::*;
use crate::{diagnostics::Journal, meter};
use migration::LOG_FILES;

/// 存储设置页的一致性统计快照。
pub struct Usage {
    /// 各邮箱的独立使用量。
    pub mailboxes: Vec<MailboxUsage>,
    /// 邮件数据的实际存放目录。
    pub home: PathBuf,
    /// 初次定位配置的根目录。
    pub root: PathBuf,
    /// 当前运行日志所在目录。
    pub log_home: PathBuf,
    /// 文件实际占用字节数。
    pub disk: u64,
    /// 本机邮件总数。
    pub messages: u64,
    /// 邮件记录字节数。
    pub message_bytes: u64,
    /// 图片缓存字节数。
    pub image_bytes: u64,
    /// 图片缓存数量。
    pub images: u64,
    /// 可删除的服务器缓存数。
    pub cached: u64,
    /// 邮件关联的附件数。
    pub attachments: u64,
    /// 附件内容总字节数。
    pub attachment_bytes: u64,
    /// 数据库空闲页的字节数。
    pub unused_bytes: u64,
    /// 无引用附件占用的字节数。
    pub orphan_bytes: u64,
    /// 可回收的无引用附件数。
    pub orphans: u64,
    /// 会话记录占用的字节数。
    pub chat_bytes: u64,
    /// 存储的会话数量。
    pub chats: u64,
    /// 邮件分析结果数量。
    pub analyses: u64,
    /// 邮件分析占用字节数。
    pub analysis_bytes: u64,
    /// 已保存的报告份数。
    pub reports: u64,
    /// 报告占用字节数。
    pub report_bytes: u64,
    /// 快照对应的最新结果序号。
    pub result_seq: i64,
    /// 调用记录占用字节数。
    pub call_bytes: u64,
    /// 模型调用明细数量。
    pub calls: u64,
    /// 后台任务记录字节数。
    pub task_bytes: u64,
    /// 已结束的任务数量。
    pub finished: u64,
    /// 内容访问记录字节数。
    pub content_bytes: u64,
    /// 内容访问事件数。
    pub events: u64,
    /// 当前快照可清理的事件上界。
    pub event_id: i64,
    /// 其他业务记录占用的字节数。
    pub work_bytes: u64,
    /// 运行日志占用字节数。
    pub runtime_bytes: u64,
    /// 日志事件总数。
    pub runtime_count: u64,
    /// 统计时最后一条日志的序号。
    pub runtime_id: i64,
    /// 是否使用临时日志存储。
    pub temporary: bool,
    /// 系统记录占用字节数。
    pub system_bytes: u64,
    /// 当前生效的维护规则。
    pub policy: Policy,
    /// 最近维护时间戳。
    pub last_run: i64,
}
/// 统计文件占用的字节数。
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
/// 读取单值统计结果。
fn number(row: &rusqlite::Row, index: usize) -> rusqlite::Result<u64> {
    row.get::<_, i64>(index).map(|n| n as u64)
}
/// 按相同存储位置汇集数据库和磁盘用量。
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
