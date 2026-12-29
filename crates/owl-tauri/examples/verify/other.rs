//! 独立验证读信、写信、风险复核、待办、模型权限和任务确认。@author Andersen
use super::*;
use owl_app::{
    model::{Folder, reading::ImageSource},
    safety::{
        Findings, Risk, Stage,
        content::{Item, Kind},
    },
    store::Store,
};
use serde_json::{Value, json};

/// 只在 --other-ui 的临时库启用离线投递。账户和两台模拟服务器必须全部匹配。
pub(super) fn seed(data: &mut Application) -> Result<()> {
    let account = data.profiles.current().context("缺少验收邮箱")?;
    ensure!(data.profiles.vault.is_empty() && data.profiles.accounts.len() == 1);
    #[cfg(debug_assertions)]
    owl_app::mail::register_offline(owl_app::mail::OfflineMail {
        matches: |addr, imap, smtp| {
            addr == "work@example.com"
                && imap == "imap.example.invalid"
                && smtp == "smtp.example.invalid"
        },
        original: |_, _, _| None,
        image: |_| None,
    });
    ensure!(owl_app::mail::simulated(account));
    let owner = account.key();
    let mut risk = Findings::default();
    risk.risks.insert(Risk::Download);
    risk.record(Stage::Local);
    let mut samples = vec![Mail {
        owner: owner.clone(),
        id: "content".into(),
        folder: Folder::Archive,
        subject: "QA resources".into(),
        from: "reader@example.org".into(),
        body: "https://example.org/news".into(),
        html_signals: Some(Findings {
            remote_images: true,
            resources: vec![Item::new(Kind::Image, "img.example.org")],
            ..Default::default()
        }),
        web: Some(Arc::new(WebDocument {
            version: WebDocument::VERSION,
            markup: "<img>".into(),
            images: vec![(4, ImageSource::Remote("img.example.org".into()), 0)],
        })),
        ..Default::default()
    }];
    for id in ["risk-a", "risk-b"] {
        samples.push(Mail {
            owner: owner.clone(),
            id: id.into(),
            subject: id.into(),
            from: "test@example.org".into(),
            security: Some(risk.clone()),
            ..Default::default()
        });
    }
    data.mails = data
        .db
        .activate(data.profiles.clone(), samples)
        .blocking_recv()??;
    let key = ai::Config::preset(0);
    let mut settings = ai::Settings {
        active: Some(key.id.clone()),
        keys: vec![key],
        ..Default::default()
    };
    use ai::Capability::*;
    settings
        .access
        .allowed
        .extend([MailRead, Read, Reply, Analyze, Archive, Organize]);
    settings.access.set(Tasks, ai::Decision::Ask);
    settings.access.on_demand = true;
    settings.automation.enabled.insert(ai::RuleId::Security);
    data.db
        .save_preference("ai_config", settings)
        .blocking_recv()??;
    Ok(())
}

use super::native::request;

/// 拒绝后检查明确的取消结果，预检失败不能冒充用户取消。
fn cancel(a: &AppHandle, id: &str, op: &str, input: &Value, primary: &'static str) -> Result<()> {
    let button = if op == "ask" { "拒绝" } else { "取消" };
    request(
        a,
        id,
        op,
        input,
        Some((button, primary)),
        "action.cancelled",
    )
}

/// 仅允许操作临时库中可验证的业务和模拟投递。
fn accept(a: &AppHandle, id: &str, op: &str, input: &Value, primary: &'static str) -> Result<()> {
    request(a, id, op, input, Some((primary, primary)), "")
}

/// 切换持久化状态后从数据库读回，检查取消分支未越权。
fn safety(a: &AppHandle, db: &Store, profiles: &Profiles, owner: &str) -> Result<()> {
    let sender = json!({"action":"senders","key":"test@example.org","rule":"Block"});
    cancel(a, "security95", "security", &sender, "加入黑名单")?;
    ensure!(db.sender_rules().blocking_recv()??.0.is_empty());
    accept(a, "security95-apply", "security", &sender, "加入黑名单")?;
    ensure!(
        db.sender_rules()
            .blocking_recv()??
            .0
            .contains_key("test@example.org")
    );
    let risk = |name: &str| -> Result<Mail> {
        db.visible(profiles.clone())
            .blocking_recv()??
            .into_iter()
            .find(|m| m.id == name)
            .context("找不到风险样本")
    };
    let first = json!({"owner":owner,"id":"risk-a"});
    let ack = json!({"action":"review","mode":"ack","keys":[first,{"owner":owner,"id":"risk-b"}],"batch":true,"total":2});
    cancel(a, "security181", "security", &ack, "标记已知晓")?;
    ensure!(risk("risk-a")?.needs_security_review() && risk("risk-b")?.needs_security_review());
    accept(a, "security181-apply", "security", &ack, "标记已知晓")?;
    for name in ["risk-a", "risk-b"] {
        let m = risk(name)?;
        ensure!(m.restricted() && !m.needs_security_review());
    }
    let release = json!({"action":"review","mode":"release","keys":[first]});
    cancel(a, "security134", "security", &release, "解除限制")?;
    ensure!(risk("risk-a")?.restricted());
    accept(a, "security134-apply", "security", &release, "解除限制")?;
    ensure!(!risk("risk-a")?.restricted() && risk("risk-b")?.restricted());
    let restore = json!({"action":"review","mode":"restore","keys":[first]});
    accept(a, "security134-restore", "security", &restore, "重新拦截")?;
    ensure!(risk("risk-a")?.restricted());
    Ok(())
}

/// 外链始终取消，不启动外部浏览器。再次验证拒绝后无授权记录，封禁后无图片访问。
fn content(a: &AppHandle, db: &Store, owner: &str) -> Result<()> {
    let key = json!({"owner":owner,"id":"content","index":0,"domain":"img.example.org"});
    request(a, "content-open", "read", &key, None, "")?;
    let before = db.content_book().blocking_recv()??;
    cancel(a, "reader362", "link", &key, "打开链接")?;
    cancel(a, "reader443", "images", &key, "仅本次加载")?;
    let deny = json!({"owner":owner,"id":"content","action":"rule","scope":"message","host":"img.example.org","block":true});
    cancel(a, "security269", "security", &deny, "阻止访问")?;
    let after = db.content_book().blocking_recv()??;
    ensure!(before.rules == after.rules && before.events == after.events);
    accept(a, "security269-apply", "security", &deny, "阻止访问")?;
    let rules = db.content_book().blocking_recv()??.rules;
    ensure!(
        rules
            .iter()
            .any(|r| r.block && r.owner.as_deref() == Some(owner) && r.host == "img.example.org")
    );
    request(
        a,
        "reader443-blocked",
        "images",
        &key,
        None,
        "error.restricted",
    )
}

/// 由真实建议保存产生待办编号，不使用伪造编号测试删除。
fn tasks(a: &AppHandle, db: &Store, owner: &str) -> Result<()> {
    let add = json!({"action":"proposal","mail":{"owner":owner,"id":"probe"},"quadrant":"Q2","title":"QA proposal","due":null});
    cancel(a, "api434", "tasks", &add, "添加待办")?;
    ensure!(db.planner().blocking_recv()??.todos.is_empty());
    accept(a, "api434-apply", "tasks", &add, "添加待办")?;
    let tasks = db.planner().blocking_recv()??.todos;
    ensure!(tasks.len() == 1 && tasks[0].title == "QA proposal");
    let del = json!({"action":"delete","id":tasks[0].id});
    cancel(a, "api525", "tasks", &del, "删除待办")?;
    ensure!(
        db.planner()
            .blocking_recv()??
            .todos
            .first()
            .is_some_and(|t| t.id == tasks[0].id)
    );
    accept(a, "api525-apply", "tasks", &del, "删除待办")?;
    ensure!(db.planner().blocking_recv()??.todos.is_empty());
    Ok(())
}

/// 在模拟邮箱中编辑真实草稿，测试取消翻译、模板删除、取消和模拟投递。
fn compose(a: &AppHandle, db: &Store, profiles: &Profiles, owner: &str) -> Result<()> {
    let id = "qa-review";
    request(
        a,
        "compose-open",
        "compose",
        &json!({"mode":"edit","owner":owner,"id":id}),
        None,
        "",
    )?;
    let audits = db.permission_history().blocking_recv()??.len();
    cancel(
        a,
        "compose359",
        "draftTranslation",
        &json!({"id":id,"body":"Please translate this offline test."}),
        "仅本次允许",
    )?;
    ensure!(db.permission_history().blocking_recv()??.len() == audits);
    for signature in [false, true] {
        let save = json!({"id":id,"sender":owner,"signature":signature,"action":"save","name":"QA local","blocks":[[{"text":"QA template"}]]});
        request(a, "compose-template-save", "stationery", &save, None, "")?;
        let items = db.stationery(owner.into()).blocking_recv()??;
        ensure!(items.len() == 1);
        let remove = json!({"id":id,"sender":owner,"signature":signature,"action":"remove","entry":items[0].id});
        let name = if signature {
            "compose724-signature"
        } else {
            "compose724"
        };
        cancel(
            a,
            name,
            "stationery",
            &remove,
            if signature {
                "移除签名"
            } else {
                "移除模板"
            },
        )?;
        ensure!(db.stationery(owner.into()).blocking_recv()??.len() == 1);
        accept(
            a,
            &format!("{name}-apply"),
            "stationery",
            &remove,
            if signature {
                "移除签名"
            } else {
                "移除模板"
            },
        )?;
        ensure!(db.stationery(owner.into()).blocking_recv()??.is_empty());
    }
    let send = json!({"id":id,"sender":owner,"to":"qa@example.invalid","subject":"QA local send","markdown":"offline message"});
    cancel(a, "compose854", "send", &send, "模拟发送")?;
    let saved = db.visible(profiles.clone()).blocking_recv()??;
    ensure!(
        saved
            .iter()
            .any(|m| m.id == id && m.folder == Folder::Drafts && m.subject == "QA review")
    );
    ensure!(saved.iter().all(|m| m.folder != Folder::Sent));
    ensure!(profiles.vault.is_empty() && profiles.current().is_some_and(owl_app::mail::simulated));
    accept(a, "compose854-apply", "send", &send, "模拟发送")?;
    let saved = db.visible(profiles.clone()).blocking_recv()??;
    ensure!(
        saved
            .iter()
            .filter(|m| m.folder == Folder::Sent && m.subject == "QA local send")
            .count()
            == 1
    );
    Ok(())
}

/// 以原生按钮驱动隔离运行的整套读写、权限、风险和任务操作。
pub(super) fn run(a: &AppHandle, db: Store, profiles: Profiles) -> Result<()> {
    let owner = profiles.current().context("缺少验收账号")?.key();
    cancel(a, "api616", "discardRules", &json!({}), "放弃更改")?;
    accept(a, "api616-apply", "discardRules", &json!({}), "放弃更改")?;
    request(
        a,
        "jobs647-development-guard",
        "upgrade",
        &json!({"install":true}),
        None,
        "error.development",
    )?;
    cancel(a, "jobs716", "automation", &json!({}), "开始处理")?;
    cancel(
        a,
        "jobs77",
        "historyBatch",
        &json!({"skill":"Quadrant"}),
        "确认处理",
    )?;
    ensure!(db.planner().blocking_recv()??.labels.is_empty());
    content(a, &db, &owner)?;
    safety(a, &db, &profiles, &owner)?;
    tasks(a, &db, &owner)?;
    compose(a, &db, &profiles, &owner)?;
    let mut settings = db.ai_preferences().blocking_recv()??.0;
    settings
        .access
        .set(ai::Capability::MailRead, ai::Decision::Ask);
    db.save_preference("ai_config", settings)
        .blocking_recv()??;
    let count = db.sessions().blocking_recv()??.len();
    let ask = json!({"kind":"chat","mail":{"owner":owner,"id":"probe"},"prompt":"offline"});
    cancel(a, "conversations245", "ask", &ask, "仅本次允许")?;
    ensure!(db.sessions().blocking_recv()??.len() == count);
    println!("PASS other-ui complete");
    Ok(())
}
