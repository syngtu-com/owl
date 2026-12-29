//! 仅复制到固定的历史源码中生成离线样本。@author Andersen
mod shared;
use owl_core::model::{
    File, Mail, Profiles,
    reading::{Node, Run},
};
use owl_storage::{
    Store,
    chats::Session,
    layout::{Appearance, AssistantLayout, Density, DesktopPreferences, MainLayout, Skin},
    results::{Artifact, Kind},
    stationery::Content,
    workflows::{Action, Origin, Product},
};
use owl_tasks::{Analysis, Change, Quadrant, Source, Todo};
use shared::*;
/// 保留旧版关联信息。使用存储接口落库，不启动模型、同步或到期提醒。
fn seed_links(db: &Store, mail: &Mail) -> anyhow::Result<()> {
    let mut todo = Todo::new(Quadrant::Q2, Some(Source::of(mail)));
    todo.title = "核对原件".into();
    todo.due = Some(1_900_000_000);
    todo.remind = false;
    db.save_todos(Change {
        put: vec![todo],
        label: Some((
            mail.owner.clone(),
            mail.id.clone(),
            Analysis {
                quadrant: Some(Quadrant::Q1),
                extracted: true,
            },
        )),
        ..Default::default()
    })
    .blocking_recv()??;
    db.set_content_rule(None, Some(blocked(mail)))
        .blocking_recv()??;
    let mut session = Session::new(Some(mail));
    session.pinned = true;
    session.begin(
        owl_ai::Turn {
            ask: "查看进度".into(),
            used_mail: true,
            sources: session.mails.clone(),
            ..Default::default()
        },
        "旧版会话",
    );
    db.save_session(&session, true).blocking_recv()??;
    session.finish(Ok("待审核".into()));
    db.save_session(&session, true).blocking_recv()??;
    db.save_preference(
        "main_layout",
        MainLayout {
            sidebar_collapsed: Some(false),
            list_width: Some(345.),
            ..Default::default()
        },
    )
    .blocking_recv()??;
    db.save_preference(
        "assistant_layout",
        AssistantLayout {
            dock_width: Some(365.),
            ..Default::default()
        },
    )
    .blocking_recv()??;
    Ok(())
}

/// 编译期版本必须和固定提交的版本一致。只在空目录生成合成数据。
fn main() -> anyhow::Result<()> {
    let (home, a, phase) = context()?;
    anyhow::ensure!(phase == "seed" && !home.exists());
    anyhow::ensure!(std::env::args().nth(3).as_deref() == Some(env!("CARGO_PKG_VERSION")));
    let (db, _, messages) = Store::open_managed(&home)?;
    assert!(messages.is_empty());
    let m = Mail {
        id: "old-test".into(),
        owner: a.key(),
        subject: "旧版".into(),
        unread: true,
        starred: true,
        message_id: "old-test@example.invalid".into(),
        files: vec![File::new("清单.bin", ORIGINAL.to_vec())],
        from: "test@example.invalid".into(),
        body: "测试消息 🦉".into(),
        ..Default::default()
    };
    // 用旧版发布路径落库，覆盖手动与定时的多个版本、缺失来源和自定义星期。
    let mut old = owl_ai::Settings::default();
    old.automation.weekly.days = [false, true, false, true, false, false, false];
    old.automation.weekly.minutes = 21 * 60 + 17;
    old.automation
        .scopes
        .insert(owl_ai::RuleId::Weekly, [a.key()].into());
    // 只写入模拟索引，直接构造调用记录，不读取凭据或发送网络请求。
    old.translation.terms = "工单中心=Support Center".into();
    let mut stats = owl_ai::Stats::default();
    for (i, name) in ["备用", "工作"].into_iter().enumerate() {
        let mut model = owl_ai::Config::preset(i);
        model.name = name.into();
        model.secret = Some(format!("fixture-reference-{i}"));
        old.upsert(model.clone())?;
        if i == 1 {
            old.activate_verified(&model.id, Ok("OK".into()))?;
        }
        let mut log = model.test_request()?.log();
        if i == 0 {
            log.error = Some("连接超时".into());
        } else {
            log.input = Some(123);
            log.output = Some(86);
            log.trace.preparation_ms = Some(513);
            log.trace.reused_segments = Some(2);
        }
        stats.add(log);
    }
    db.save_preference("ai_stats", stats).blocking_recv()??;
    db.log_event(owl_storage::diagnostics::Event::Receive, None, Some(1));
    db.save_preference("ai_config", old).blocking_recv()??;
    db.activate(Profiles::from_legacy(a.clone()), vec![m.clone()])
        .blocking_recv()??;
    seed_links(&db, &m)?;
    for (kind, text) in RESULTS {
        db.save_mail_result(Artifact::new(
            kind,
            &m,
            text.into(),
            owl_ai::Source::Assistant,
            &owl_ai::Config::preset(0),
        ))
        .blocking_recv()??;
    }
    // 仅在已有企业邮箱兼容性存储的版本写入模拟记录。
    if has_delivery(env!("CARGO_PKG_VERSION")) {
        let module =
            owl_storage::modules::ModulePreferences::new(&db, "owl.delivery.compatibility")?;
        tokio::runtime::Runtime::new()?.block_on(module.save(delivery()))?;
    }
    for (kind, action, source) in [
        (Kind::Weekly, Action::Weekly, owl_ai::Source::ManualReport),
        (Kind::Daily, Action::Daily, owl_ai::Source::Scheduled),
    ] {
        let origin = Origin {
            owner: a.key(),
            source: "compat".into(),
            action,
        };
        assert!(db.reserve_report(origin.clone()).blocking_recv()??);
        let mut report = Artifact::new(
            kind,
            &m,
            "## 旧版摘要".into(),
            source,
            &owl_ai::Config::preset(0),
        );
        report.title = kind.label().into();
        report.sources = vec![m.id.clone(), "missing".into()];
        assert!(
            db.publish(origin, Product::Result(Box::new(report)))
                .blocking_recv()??
                .is_some()
        );
    }
    let mut draft = Mail::draft(&a);
    draft.subject = "未完成".into();
    draft.body = "测试草稿".into();
    draft.to = "receiver@example.invalid".into();
    draft.cc = "copy@example.invalid".into();
    draft.in_reply_to = m.message_id.clone();
    draft.files = vec![File::new("清单.bin", ATTACHED.to_vec())];
    db.save_draft(&a, &draft).blocking_recv()??;
    db.save_appearance(Appearance {
        skin: Skin::Amber,
        hide_avatars: true,
        density: Density::Compact,
        ..Default::default()
    })
    .blocking_recv()??;
    db.save_preference(
        "desktop_preferences",
        DesktopPreferences {
            mail: false,
            badge: false,
            ..Default::default()
        },
    )
    .blocking_recv()??;
    db.save_stationery(
        a.key(),
        "旧版模板".into(),
        Content {
            subject: "回复".into(),
            nodes: vec![Node::Line(vec![Run {
                text: "旧版模板正文".into(),
                font: Default::default(),
                anchor: None,
                href: None,
            }])],
            files: vec![],
        },
    )
    .blocking_recv()??;
    db.flush()?;
    println!("PASS {} {phase}", env!("CARGO_PKG_VERSION"));
    Ok(())
}
