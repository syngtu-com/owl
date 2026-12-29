//! 本机活动按来源投影。当前筛选、合并排序和显示条数由同一份窗口快照计算。
//! @author Andersen
mod labels;
use super::*;
use store::{
    diagnostics::{Module, Snapshot},
    tracking::TaskRun,
};

/// 保留运行状态原值及按时间写入的各步骤，后续服务商重试仍按原始状态复核。
fn task(lang: i18n::Locale, row: &TaskRun) -> Value {
    json!({
        "run":row.id, "owner":row.account, "parent":row.parent, "remote":row.remote,
        "title":row.title, "category":lang.run_text(&row.label), "state":row.state, "detail":lang.run_text(&row.detail),
        "time":row.updated,
        "events":row.events.iter().map(|e|json!([e.at,e.state,lang.run_text(&e.detail)])).collect::<Vec<_>>()
    })
}

/// 面向界面的标题、等级与详情取自同一事件定义。复制与搜索始终使用完整摘要，避免解析多行文字。
fn journal(lang: i18n::Locale, snapshot: Snapshot) -> Value {
    let logs = snapshot
        .rows
        .iter()
        .map(|row| {
            let event = row.event.detail();
            let (severity, state) = lang.log_level(event.level);
            let (title, help) = lang.log_message(row.event);
            let category = lang.log_module(event.module);
            let context = [
                row.mailbox.map(|n| lang.journal_mailbox(n as u64)),
                (!row.reason.is_empty()).then(|| lang.log_reason(&row.reason)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let detail = format!(
                "{}  {state}  {category}  {}  {title}  {context}\nOwl {} · {} · #{}\n{help}",
                row.time(),
                event.code,
                row.version,
                row.system,
                row.id
            );
            json!({
                "id":row.id,"time":row.at,"localTime":row.time(),
                "title":title,"category":category,"code":event.code,
                "state":state,"severity":severity,
                "context":context,"help":help,"version":row.version,"system":row.system,
                "detail":detail, "original":row.summary()
            })
        })
        .collect::<Vec<_>>();
    json!({
        "temporary":snapshot.temporary,"failed":snapshot.failed,
        "modules":Module::ALL.map(|m|lang.log_module(m)),"logs":logs
    })
}

/// 只读取指定来源。保留存储层的数量上限，不在合并、筛选前额外截断任一类别。
pub(super) async fn snapshot(lang: i18n::Locale, d: &Application, group: &str) -> Result<Value> {
    let db = &d.db;
    let all = group.is_empty() || group == "all";
    let mut data = if all || group == "logs" {
        journal(lang, db.runtime_logs(None).await??)
    } else {
        json!({})
    };
    if all || matches!(group, "runs" | "execution") {
        data["runs"] = Value::Array(
            db.task_history(false)
                .await??
                .iter()
                .map(|r| {
                    let mut v = task(lang, r);
                    v["events"] = Value::Null;
                    v
                })
                .collect(),
        );
    }
    if all || group == "audit" {
        data["audit"] = lang.audit(db.permission_history().await??);
    }
    if all || group == "calls" {
        let (settings, stats) = db.ai_preferences().await??;
        data["calls"] =
            controls::view(lang, d, &settings, &stats, &json!({"page":"calls"})).await?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::diagnostics::{Entry, Event};

    /// 三种等级、独立模块、去标识化上下文和复制文本不随界面颜色或布局发生变化。
    #[test]
    fn journal_exposes_structured_levels_and_full_copy() {
        let rows = [Event::Receive, Event::Partial, Event::Started]
            .into_iter()
            .enumerate()
            .map(|(i, event)| Entry {
                id: 3 - i as i64,
                at: 1760000000,
                event,
                reason: if i == 0 {
                    "网络超时".into()
                } else {
                    String::new()
                },
                mailbox: (i == 0).then_some(2),
                version: "2.0.0".into(),
                system: "test".into(),
            })
            .collect::<Vec<_>>();
        let summary = rows[0].summary();
        let english = journal(
            i18n::Locale::parse("en").unwrap(),
            Snapshot {
                rows: vec![Entry {
                    id: 3,
                    at: 1760000000,
                    event: Event::Receive,
                    reason: "网络超时".into(),
                    mailbox: Some(2),
                    version: "2.0.0".into(),
                    system: "test".into(),
                }],
                temporary: false,
                failed: false,
            },
        );
        let projected = &english["logs"][0];
        assert_eq!(projected["original"], summary);
        assert_eq!(projected["severity"], "error");
        assert_eq!(projected["context"], "Account #2 · Network timed out");
        assert_eq!(projected["title"], "Inbox sync failed");
        let data = journal(
            i18n::Locale::DEFAULT,
            Snapshot {
                rows,
                temporary: true,
                failed: false,
            },
        );
        assert_eq!(data["modules"].as_array().unwrap().len(), Module::ALL.len());
        assert_eq!(data["logs"].as_array().unwrap().len(), 3);
        for (i, state) in ["错误", "警告", "信息"].into_iter().enumerate() {
            assert_eq!(data["logs"][i]["state"], state);
            assert_eq!(data["logs"][i]["severity"], ["error", "warning", "info"][i]);
        }
        let row = &data["logs"][0];
        assert_eq!(row["context"], "邮箱 #2 · 网络超时");
        assert_eq!(row["category"], "邮件同步");
        assert_eq!(row["code"], "SYNC-101");
        assert_eq!(row["help"], Event::Receive.detail().help);
        assert_eq!(row["detail"], summary);
        assert_eq!(summary.lines().count(), 3);
        assert_eq!(data["temporary"], true);
        assert_eq!(data["failed"], false);
    }

    /// 保留同一秒内的步骤次序以及远程失败与结果不确定的区别。
    #[test]
    fn task_keeps_execution_history() {
        let row = TaskRun {
            id: "local-run".into(),
            account: "qa".into(),
            title: "测试任务".into(),
            label: "服务商联动".into(),
            state: "uncertain".into(),
            detail: "等待核对".into(),
            updated: 101,
            remote: true,
            parent: Some("parent".into()),
            events: ["queued", "submitting", "uncertain"]
                .into_iter()
                .map(|s| store::tracking::Event {
                    at: 101,
                    state: s.into(),
                    detail: String::new(),
                })
                .collect(),
        };
        let data = task(i18n::Locale::DEFAULT, &row);
        assert_eq!(data["state"], "uncertain");
        assert_eq!(data["parent"], "parent");
        assert_eq!(data["events"][1][1], "submitting");
        assert_eq!(data["events"][2][1], "uncertain");
        assert_eq!(data["remote"], true);
    }
}
