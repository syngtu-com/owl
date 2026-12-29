//! 内存邮件库和计数替身，不访问网络或凭据。@author Andersen
use super::*;
use owl_ai::{Config, Outcome, RuleId, Source};
use owl_core::{link::Snapshot, model::Folder};
use std::cell::Cell;

/// 仅计数实际派发的模型请求。
#[derive(Default)]
struct Probe(Cell<usize>);

impl Dispatcher for Probe {
    /// 测试只开放增强防护。
    fn allows(&self, kind: Kind) -> bool {
        kind == Kind::Threat
    }
    /// 不检查邮件正文或连接配置，立即返回虚构结果。
    fn dispatch(&self, _: Request) -> ResponseFuture {
        self.0.set(self.0.get() + 1);
        Box::pin(async {
            Outcome {
                logs: vec![],
                result: Ok("ok".into()),
            }
        })
    }
}

/// 模拟可以确认原信位置的完整窗口。
fn snapshot(kind: Folder, ids: &[u32]) -> Snapshot {
    Snapshot {
        kind,
        folder: if kind == Folder::Inbox {
            "INBOX"
        } else {
            "Junk"
        }
        .into(),
        validity: 7,
        first_uid: 1,
        uids: ids.iter().copied().collect(),
        seen: Default::default(),
    }
}

/// 调用前移出则禁止派发，等待回复期间移出则记录用量后丢弃；再移回须重开任务。
#[test]
fn recheck_inbox_before_dispatch_and_after_usage() -> Result<()> {
    let (db, _, _) = Store::open(std::path::Path::new(":memory:"))?;
    let account = Account {
        email: "qa@example.invalid".into(),
        ..Default::default()
    };
    let mail = Mail {
        id: "imap-7-1".into(),
        owner: account.key(),
        message_id: "<qa@example.invalid>".into(),
        wire_digest: Some([1; 32]),
        body: "test".into(),
        ..Default::default()
    };
    db.ingest(account.clone(), vec![mail.clone()])
        .blocking_recv()??;
    let config = Config::preset(0);
    let mut settings = Settings {
        active: Some(config.id.clone()),
        keys: vec![config],
        ..Default::default()
    };
    settings.automation.enabled.insert(RuleId::Threat);
    settings.access.allowed.extend(RuleId::Threat.required());
    let service = Probe::default();
    let rt = tokio::runtime::Builder::new_current_thread().build()?;
    let run = |sample: &Mail, mut usage: Option<&mut dyn FnMut()>| {
        let runner = Runner {
            db: &db,
            settings: &settings,
            service: &service,
            rt: &rt,
            report: None,
            run: "test",
            source: Source::Incoming,
            cancelled: Default::default(),
        };
        rt.block_on(runner.model(sample, Kind::Threat, None, &mut |event| {
            if let Event::Usage(_) = event
                && let Some(hook) = usage.take()
            {
                hook();
            }
            Ok(true)
        }))
    };
    let mut moved = None;
    let mut on_usage = || {
        let junk = Mail {
            id: "sent-Junk-7-3".into(),
            folder: Folder::Spam,
            server_read_only: true,
            server_spam: true,
            spam_checked: true,
            ..mail.clone()
        };
        moved = Some(db.ingest_snapshot(
            account.clone(),
            vec![junk],
            None,
            vec![snapshot(Folder::Inbox, &[]), snapshot(Folder::Spam, &[3])],
        ));
    };
    assert!(run(&mail, Some(&mut on_usage))?.is_none());
    assert!(moved.unwrap().blocking_recv()??.1);
    assert!(run(&mail, None)?.is_none());
    let restored = Mail {
        id: "imap-7-9".into(),
        ..mail.clone()
    };
    assert!(
        db.ingest_snapshot(
            account,
            vec![restored],
            None,
            vec![snapshot(Folder::Spam, &[]), snapshot(Folder::Inbox, &[9])],
        )
        .blocking_recv()??
        .1
    );
    assert!(run(&mail, None)?.is_none());
    assert_eq!(service.0.get(), 1);
    let fresh = db
        .inbox_mail(false, mail.owner, mail.id)
        .blocking_recv()??
        .unwrap();
    assert_eq!(run(&fresh, None)?.as_deref(), Some("ok"));
    assert_eq!(service.0.get(), 2);
    Ok(())
}
