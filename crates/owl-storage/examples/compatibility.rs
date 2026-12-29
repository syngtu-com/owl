//! 通过当前版本升级和重开独立的旧版合成库。@author Andersen
#[path = "compatibility/shared.rs"]
mod shared;
use owl_core::model::{Folder, Mail, reading::Node};
use owl_storage::{
    Store,
    layout::{Density, Skin},
    results::Kind,
};
use owl_tasks::Quadrant;
use shared::*;
/// 两次启动均按邮箱和邮件编号检查关联，不能只比较总数。
fn check_links(db: &Store, mail: &Mail) -> anyhow::Result<()> {
    let planner = db.planner().blocking_recv()??;
    assert_eq!(planner.analysis(mail).quadrant, Some(Quadrant::Q1));
    assert!(planner.analysis(mail).extracted);
    assert_eq!(planner.todos.len(), 1);
    let todo = &planner.todos[0];
    assert_eq!(todo.title, "核对原件");
    assert_eq!(todo.quadrant, Quadrant::Q2);
    assert_eq!(todo.due, Some(1_900_000_000));
    assert!(
        !todo.remind
            && todo
                .source
                .as_ref()
                .is_some_and(|source| source.matches(mail))
    );
    assert!(db.content_book().blocking_recv()??.rules == [blocked(mail)]);
    let chats = db.sessions().blocking_recv()??;
    assert_eq!(chats.len(), 1);
    let session = &chats[0];
    assert!(session.pinned && session.title == "旧版会话" && session.linked(mail));
    let turns = db.turns(session.id).blocking_recv()??;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].ask, "查看进度");
    assert_eq!(turns[0].answer, "待审核");
    assert!(turns[0].used_mail && turns[0].sources == session.mails);
    assert_eq!(db.main_layout().blocking_recv()??.list_width, Some(345.));
    assert_eq!(
        db.assistant_layout().blocking_recv()??.dock_width,
        Some(365.)
    );
    Ok(())
}

/// 同版维护提交也要验证已发行数据，不能用当前版本重新生成旧库。
fn main() -> anyhow::Result<()> {
    let (home, a, phase) = context()?;
    anyhow::ensure!(
        matches!(phase.as_str(), "upgrade" | "reopen") && home.join("mail.sqlite").is_file()
    );
    let baseline = std::env::args()
        .nth(3)
        .ok_or_else(|| anyhow::anyhow!("缺少基线"))?;
    let (db, profiles, messages) = Store::open_managed(&home)?;
    let rt = tokio::runtime::Runtime::new()?;
    let page = rt.block_on(db.mail_page(
        &profiles,
        serde_json::json!({"folder":"Inbox","query":"旧版"}),
    ))?;
    assert_eq!(page["total"], 1);
    assert_eq!(page["rows"][0]["id"], "old-test");
    assert_eq!(page["rows"][0]["owner"], a.key());
    let key = (a.key(), String::from("old-test"));
    let index = db.reader_index(key.clone()).blocking_recv()??;
    assert_eq!(index.len(), 2);
    let original = messages.iter().find(|m| m.id == "old-test").unwrap();
    for (kind, text) in RESULTS {
        let entry = index.iter().find(|v| v.kind == kind).unwrap();
        let item = db.reader_item(key.clone(), entry.id).blocking_recv()??;
        assert!(item.matches(original));
        assert_eq!(item.body, text);
    }
    let module = owl_storage::modules::ModulePreferences::new(&db, "owl.delivery.compatibility")?;
    assert_eq!(
        rt.block_on(module.load::<serde_json::Value>())?,
        has_delivery(&baseline).then(delivery)
    );
    assert_eq!(profiles.sender(0).unwrap().key(), a.key());
    assert!(profiles.vault.is_empty());
    let entries = db.stationery(a.key()).blocking_recv()??;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "旧版模板");
    let content = db
        .load_stationery(entries[0].id, a.key())
        .blocking_recv()??;
    assert_eq!(content.subject, "回复");
    assert!(
        matches!(content.nodes.as_slice(), [Node::Line(runs)] if runs.len()==1 && runs[0].text=="旧版模板正文")
    );
    let pref = db.desktop_preferences().blocking_recv()??;
    assert!(!pref.mail && !pref.badge && pref.tasks);

    let list = db.results(None).blocking_recv()??;
    assert_eq!(list.len(), 2);
    for (kind, source) in [
        (Kind::Weekly, owl_ai::Source::ManualReport),
        (Kind::Daily, owl_ai::Source::Scheduled),
    ] {
        let report = list.iter().find(|r| r.kind == kind).unwrap();
        assert_eq!(report.origin, Some(source));
        assert_eq!(report.owner, a.key());
        assert_eq!(report.sources, ["old-test", "missing"]);
        assert_eq!(report.body, "## 旧版摘要");
    }
    let (settings, stats) = db.ai_preferences().blocking_recv()??;
    assert_eq!(settings.keys.len(), 2);
    assert_eq!(settings.current().unwrap().name, "工作");
    assert_eq!(settings.current().unwrap().provider, "DeepSeek");
    assert_eq!(
        settings.keys[0].secret.as_deref(),
        Some("fixture-reference-0")
    );
    assert_eq!(settings.translation.terms, "工单中心=Support Center");
    assert_eq!(stats.tokens(), 209);
    assert_eq!(stats.logs.len(), 2);
    assert_eq!(stats.logs[0].trace.preparation_ms, Some(513));
    assert_eq!(stats.logs[0].trace.reused_segments, Some(2));
    assert_eq!(stats.logs[1].error.as_deref(), Some("连接超时"));
    assert_eq!(stats.keys[settings.keys[0].usage_id()].totals.errors, 1);
    let diag = db.runtime_logs(None).blocking_recv()??;
    assert!(
        diag.rows
            .iter()
            .any(|r| r.event == owl_storage::diagnostics::Event::Receive && r.mailbox == Some(1))
    );
    let rules = settings.automation;
    assert_eq!(rules.weekly.minutes, 1277);
    assert_eq!(
        rules.weekly.days,
        [false, true, false, true, false, false, false]
    );
    assert!(rules.includes(owl_ai::RuleId::Weekly, &a.key()));
    assert!(!rules.includes(owl_ai::RuleId::Weekly, "other"));
    assert_eq!(messages.len(), 2);
    assert!(original.folder == Folder::Inbox && original.starred && original.unread);
    assert_eq!(original.body, "测试消息 🦉");
    check_links(&db, original)?;
    let draft = messages
        .iter()
        .find(|m| m.folder == Folder::Drafts)
        .unwrap();
    assert_eq!(draft.body, "测试草稿");
    assert_eq!(draft.to, "receiver@example.invalid");
    assert_eq!(draft.cc, "copy@example.invalid");
    assert_eq!(draft.in_reply_to, "old-test@example.invalid");
    assert_eq!(draft.in_reply_to, original.message_id);
    for (mail, expected) in [(original, ORIGINAL), (draft, ATTACHED)] {
        assert_eq!(mail.files.len(), 1);
        let file = &mail.files[0];
        assert_eq!(file.name, "清单.bin");
        assert_eq!(file.len, expected.len());
        assert_eq!(db.data(file.clone()).blocking_recv()??, expected);
    }
    assert_ne!(original.files[0].id, draft.files[0].id);
    let ap = db.appearance().blocking_recv()??;
    assert!(ap.skin == Skin::Amber && ap.hide_avatars && ap.density == Density::Compact);
    if phase == "upgrade" {
        assert_eq!(draft.subject, "未完成");
        let mut edited = draft.clone();
        edited.subject = "升级后续写".into();
        db.save_draft(&a, &edited).blocking_recv()??;
    } else {
        assert_eq!(draft.subject, "升级后续写");
    }
    db.flush()?;
    println!("PASS {} {phase}", env!("CARGO_PKG_VERSION"));
    Ok(())
}
