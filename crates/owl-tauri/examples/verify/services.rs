//! 隔离设置验收。仅启动验证程序的 WebView 业务命令，不使用任何真实账号。@author Andersen
use super::*;
use owl_app::{
    link::{LinkSettings, Operation},
    safety::content::{Item, Kind, Rule},
    store::{Store, pictures::Document},
};
use serde_json::{Value, json};

/// 在启动前经本地队列模拟一次服务器回执丢失，不启动网络写回或同步。
fn seed_submission(db: &Store, profiles: &Profiles) -> Result<()> {
    let account = &profiles.accounts[0];
    let mut linked = profiles.clone();
    linked.vault.insert(account.key(), "offline-only".into());
    linked.links.insert(
        account.key(),
        LinkSettings {
            enabled: true,
            ..Default::default()
        },
    );
    db.activate(linked, vec![]).blocking_recv()??;
    let m = Mail {
        owner: account.key(),
        id: "imap-2-1".into(),
        subject: "QA queue".into(),
        ..Default::default()
    };
    ensure!(
        db.save_action(account, &m, Operation::Archive(true))
            .blocking_recv()??
    );
    let pending = db
        .next_action(account.clone(), 0)
        .blocking_recv()??
        .context("联动样本未排队")?;
    ensure!(db.begin_submission(&pending).blocking_recv()??);
    db.fail_action(pending.seq).blocking_recv()??;
    db.activate(profiles.clone(), vec![]).blocking_recv()??;
    Ok(())
}

/// 创建独立的已获授权图片缓存，避免对真实域名发起任何请求。
fn seed_picture(db: &Store, account: &Account) -> Result<()> {
    let m = Mail {
        owner: account.key(),
        id: "qa-picture".into(),
        message_id: "qa-content".into(),
        subject: "QA cache".into(),
        from: "news@example.org".into(),
        web: Some(Arc::new(WebDocument::default())),
        ..Default::default()
    };
    db.put(account, &m).blocking_recv()??;
    let item = Item::new(Kind::Image, "cdn.example.org");
    let rule = Rule::sender(&m, &item).context("无法生成测试来源")?;
    db.set_content_rule(None, Some(rule)).blocking_recv()??;
    let document = Document::new(&m).context("缺少原信图片槽位")?;
    let pixels = include_bytes!("../../../../assets/owl.png").to_vec();
    db.put_pictures(document, item, vec![], vec![(0, pixels)])
        .blocking_recv()??;
    Ok(())
}

/// 启动前绑定验证专用空凭据索引。虚构的 UUID 无对应密钥，迁移测试只允许取消。
pub(super) fn seed(data: &mut Application) -> Result<()> {
    ensure!(
        data.product.identifier == "com.owl.desktop.verification" && data.profiles.vault.is_empty()
    );
    let db = &data.db;
    let root = db.usage().blocking_recv()??.root;
    ensure!(!root.join("credentials.sqlite").exists());
    owl_security::configure(data.product.identifier, &root)?;
    seed_submission(db, &data.profiles)?;
    seed_picture(db, &data.profiles.accounts[0])?;
    let mut cfg = db.ai_preferences().blocking_recv()??.0;
    cfg.access.set(ai::Capability::MailRead, ai::Decision::Ask);
    cfg.access.set(ai::Capability::Read, ai::Decision::Allow);
    let mut local = ai::Config::preset(0);
    local.name = "QA local".into();
    local.endpoint = "http://127.0.0.1:1/v1".into();
    cfg.active = Some(local.id.clone());
    cfg.upsert(local)?;
    let mut pending = ai::Config::preset(0);
    pending.name = "QA missing".into();
    pending.endpoint = "http://127.0.0.1:1/v1".into();
    pending.secret = Some(uuid::Uuid::new_v4().to_string());
    cfg.upsert(pending)?;
    db.save_preference("ai_config", cfg).blocking_recv()??;
    Ok(())
}

/// 实际发送一次 WebView 请求，核对主按钮和取消回执，禁止用 JS 传入确认结果。
fn respond(
    a: &AppHandle,
    stage: &str,
    op: &str,
    input: Value,
    accept: &'static str,
    proceed: bool,
) -> Result<()> {
    let label = format!("{stage}-{}", if proceed { "accept" } else { "cancel" });
    native::request(
        a,
        &label,
        op,
        &input,
        Some((if proceed { accept } else { "取消" }, accept)),
        if proceed { "" } else { "action.cancelled" },
    )
}

/// 依照 services.rs 源码顺序编号。真实 OAuth 续期需要外部回调，由专用测试单独核验。
pub(super) fn run(a: &AppHandle, db: Store, profiles: Profiles) -> Result<()> {
    let key = profiles.accounts[0].key();
    let owner = Some((key.clone(), "probe".to_string()));
    let result = db.results(owner.clone()).blocking_recv()??.remove(0).id;
    let chat = db.sessions().blocking_recv()??.remove(0).id;
    let task = db
        .task_runs()
        .blocking_recv()??
        .into_iter()
        .find(|r| r.remote && r.state == "uncertain")
        .context("缺少待核对的联动记录")?;
    let rule = db.content_book().blocking_recv()??.rules.remove(0);
    let cfg = db.ai_preferences().blocking_recv()??.0;
    let model = cfg
        .keys
        .iter()
        .find(|k| k.secret.is_none())
        .context("缺少无密钥连接")?;
    let usage = db.usage().blocking_recv()??;
    ensure!(usage.images == 1 && !usage.policy.enabled);
    let cancel = |stage, op, input, accept| respond(a, stage, op, input, accept, false);
    let reject = |stage, input, accept| respond(a, stage, "settings", input, accept, false);
    let apply = |stage, input, accept| respond(a, stage, "settings", input, accept, true);
    cancel(
        "svc01",
        "account",
        json!({"action":"forget","index":0,"key":key}),
        "移除邮箱",
    )?;
    cancel(
        "svc02",
        "account",
        json!({"action":"clear","index":0,"key":key}),
        "清除凭据",
    )?;
    cancel(
        "svc03",
        "account",
        json!({"action":"link","index":0,"key":key,"value":{"enabled":true}}),
        "启用联动",
    )?;
    cancel(
        "svc04",
        "account",
        json!({"action":"discover","email":"qa@example.org","route":"Direct"}),
        "查询配置",
    )?;
    cancel(
        "svc06",
        "ask",
        json!({"kind":"translate","revision":result,"paragraph":0,"mail":{"owner":key,"id":"probe"}}),
        "仅本次允许",
    )?;
    let mut policy = usage.policy;
    policy.enabled = true;
    let maintenance = json!({"action":"maintenance","value":policy});
    reject("svc07", maintenance.clone(), "保存并应用")?;
    ensure!(db.usage().blocking_recv()??.policy == usage.policy);
    apply("svc07", maintenance, "保存并应用")?;
    ensure!(db.usage().blocking_recv()??.policy == policy);
    let delete = json!({"action":"deleteResult","result":result,"owner":key,"id":"probe"});
    reject("svc08", delete.clone(), "删除分析结果")?;
    reject("svc09", json!({"action":"migrateAll"}), "迁移与清理")?;
    reject(
        "svc10",
        json!({"action":"migrate","index":0,"name":"QA missing"}),
        "迁移凭据",
    )?;
    ensure!(!usage.root.join("credentials.sqlite").exists());
    let change = json!({"action":"content","value":rule});
    reject("svc11", change.clone(), "暂停规则")?;
    let resolve =
        json!({"action":"resolveSubmission","state":"uncertain","run":task.id,"retry":false});
    reject("svc12", resolve.clone(), "已核对，结束写回")?;
    let logs = json!({"action":"clearFinishedLogs"});
    reject("svc13", logs.clone(), "确认清理")?;
    let all = json!({"action":"clearHistory"});
    reject("svc14", all.clone(), "全部清空")?;
    let one = json!({"action":"deleteSession","id":chat});
    reject("svc15", one.clone(), "删除对话")?;
    let days = json!({"action":"retention","value":42});
    reject("svc16", days.clone(), "保存设置")?;
    let remove = json!({"action":"removeModel","id":model.id});
    reject("svc17", remove.clone(), "移除密钥")?;
    reject(
        "svc18",
        json!({"action":"rule","id":ai::RuleId::Spam}),
        "确认保存",
    )?;
    let now = json!({"action":"maintainNow"});
    reject("svc19", now.clone(), "立即维护")?;
    let pictures = json!({"action":"mailboxPictures","key":key});
    reject("svc20", pictures.clone(), "清除图片")?;
    let disposable = json!({"action":"disposable"});
    reject("svc21", disposable.clone(), "清理缓存")?;
    let clear = json!({"action":"clearCategory","category":"analyses"});
    reject("svc22", clear.clone(), "永久清除")?;
    reject("svc23", json!({"action":"defaultLocation"}), "迁移数据")?;
    reject(
        "svc24",
        json!({"action":"eraseLocal","confirm":"DELETE OWL"}),
        "永久清空",
    )?;

    // 逐项取消后，先查持久化数据，再允许在临时库里执行安全的肯定分支。
    let after = db.usage().blocking_recv()??;
    ensure!(
        after.home == usage.home
            && after.images == 1
            && after.chats == usage.chats
            && after.calls == usage.calls
            && after.messages == usage.messages
    );
    ensure!(
        db.results(owner.clone())
            .blocking_recv()??
            .iter()
            .any(|v| v.id == result)
    );
    ensure!(db.sessions().blocking_recv()??.iter().any(|v| v.id == chat));
    ensure!(
        db.task_runs()
            .blocking_recv()??
            .iter()
            .any(|r| r.id == task.id && r.state == "uncertain")
    );
    ensure!(db.content_book().blocking_recv()??.rules == [rule]);
    ensure!(json!(db.ai_preferences().blocking_recv()??.0) == json!(cfg));
    println!("PASS services-cancel-preserves-data");
    apply("svc08", delete, "删除分析结果")?;
    ensure!(db.results(owner.clone()).blocking_recv()??.is_empty());
    apply("svc12", resolve, "已核对，结束写回")?;
    ensure!(
        db.task_runs()
            .blocking_recv()??
            .iter()
            .any(|r| r.id == task.id && r.state == "cancelled")
    );
    apply("svc13", logs, "确认清理")?;
    ensure!(
        !db.task_runs()
            .blocking_recv()??
            .iter()
            .any(|r| r.id == task.id)
    );
    apply("svc15", one, "删除对话")?;
    ensure!(db.sessions().blocking_recv()??.is_empty());
    let extra = owl_app::store::chats::Session::new(None);
    db.save_session(&extra, false).blocking_recv()??;
    ensure!(!db.sessions().blocking_recv()??.is_empty());
    apply("svc14", all, "全部清空")?;
    ensure!(db.sessions().blocking_recv()??.is_empty());
    apply("svc16", days, "保存设置")?;
    ensure!(db.ai_preferences().blocking_recv()??.0.access.controls.days == 42);
    apply("svc17", remove, "移除密钥")?;
    ensure!(
        !db.ai_preferences()
            .blocking_recv()??
            .0
            .keys
            .iter()
            .any(|c| c.id == model.id)
    );
    apply("svc19", now, "立即维护")?;
    apply("svc20", pictures, "清除图片")?;
    ensure!(db.usage().blocking_recv()??.images == 0);
    apply("svc11", change, "暂停规则")?;
    ensure!(db.content_book().blocking_recv()??.rules[0].paused);
    apply("svc24", json!({"action":"compact"}), "整理空间")?;
    let mails = db.visible(profiles).blocking_recv()??;
    ensure!(
        mails.iter().any(|m| m.id == "probe")
            && mails
                .iter()
                .any(|m| m.id == "qa-review" && m.awaiting_confirmation)
    );
    println!("PASS services-accept-preserves-mail-and-draft");
    Ok(())
}
