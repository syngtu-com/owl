//! 跨版本合成库验证。@author Andersen
use owl_core::{
    model::{
        Account, File, Folder, Mail, Profiles,
        reading::{Node, Run},
    },
    safety::content::{Item, Kind as Resource, Rule},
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
/// 两份同名但内容不同的附件，可检测引用错位以及非文本字节丢失。
const ORIGINAL: &[u8] = &[0, 1, 128, 255];
const ATTACHED: &[u8] = &[255, 10, 0, 1, 128];

/// 仅在一封模拟来信内阻止图片，不创建任何放行授权。
fn blocked(mail: &Mail) -> Rule {
    let mut rule = Rule::message(mail, &Item::new(Resource::Image, "cdn.example.org"));
    rule.block = true;
    rule
}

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

/// 仅接收验收脚本生成的临时目录名，不允许指向邮箱目录或传入路径。
fn main() -> anyhow::Result<()> {
    let name = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("请通过 scripts/compatibility.py 运行"))?;
    anyhow::ensure!(
        name.starts_with("owl-compat-")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    );
    let dir = std::env::current_dir()?.join("target").join(name);
    anyhow::ensure!(!dir.is_symlink() && dir.join("fixture").is_file());
    let home = dir.join("database");
    anyhow::ensure!(!home.is_symlink());
    let a = Account {
        email: "work@example.com".into(),
        imap: "imap.example.invalid".into(),
        smtp: "smtp.example.invalid".into(),
    };
    let phase = std::env::args().nth(2).unwrap_or_default();
    // 仅选定版本的二进制可以创建样本，禁止以当前版本冒充旧库。
    let baseline = std::env::args().nth(3).unwrap_or_else(|| "1.0.6".into());
    anyhow::ensure!(matches!(baseline.as_str(), "1.0.6" | "2.0.0"));
    let seed = env!("CARGO_PKG_VERSION") == baseline;
    anyhow::ensure!(if seed {
        phase == "seed"
    } else {
        matches!(phase.as_str(), "upgrade" | "reopen")
    });
    let (db, profiles, messages) = Store::open_managed(&home)?;
    if seed {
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
    } else {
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
            diag.rows.iter().any(
                |r| r.event == owl_storage::diagnostics::Event::Receive && r.mailbox == Some(1)
            )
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
        let original = messages.iter().find(|m| m.id == "old-test").unwrap();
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
    }
    db.flush()?;
    println!("PASS {} {phase}", env!("CARGO_PKG_VERSION"));
    Ok(())
}
