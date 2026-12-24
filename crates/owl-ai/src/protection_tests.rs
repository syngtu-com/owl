use super::*;
use Capability::*;
fn config() -> Settings {
    let c = Config::preset(0);
    let mut s = Settings {
        active: Some(c.id.clone()),
        keys: vec![c],
        ..Default::default()
    };
    s.access.allowed.extend([Read, MailRead, Analyze, Archive]);
    s.automation.enabled.insert(RuleId::Daily);
    s
}
fn message(owner: &str) -> Mail {
    Mail {
        owner: owner.into(),
        id: "same-id".into(),
        subject: "private-title".into(),
        from: "person@example.com".into(),
        body: "public 验证码 289412\n> quote-text\n-- \nsignature-text".into(),
        ..Default::default()
    }
}
#[test]
fn mailbox_intersection_applies_to_tools_prompts_and_history() -> Result<()> {
    let mut s = config();
    let a = message("a");
    let b = message("b");
    let mut privacy = Privacy {
        mask_email: true,
        ..Default::default()
    };
    privacy
        .hidden
        .extend([Field::Subject, Field::Quotes, Field::Signature]);
    s.access.controls.owners.insert("b".into(), privacy);
    let old = Turn {
        ask: "previous".into(),
        answer: "private-title".into(),
        context: config().context_revision(),
        key_id: s.keys[0].id.clone(),
        model: s.keys[0].model.clone(),
        used_mail: true,
        ..Default::default()
    };
    for tool in [false, true] {
        s.access.on_demand = tool;
        let req = s.conversation_request(
            Kind::Chat,
            &[&a, &b],
            std::slice::from_ref(&old),
            "person@example.com",
        )?;
        let data = format!("{}{}", req.body, req.tool_mail.unwrap_or_default());
        for needle in [
            "previous",
            "private-title",
            "person@example",
            "289412",
            "quote-text",
            "signature-text",
        ] {
            assert!(!data.contains(needle), "{needle}");
        }
        assert!(data.contains("public"));
    }
    s.access.controls.owners.get_mut("b").unwrap().blocked = true;
    assert!(
        s.conversation_request(Kind::Summary, &[&a, &b], &[], "")
            .is_err()
    );
    assert!(s.request(Kind::Summary, Some(&a), &[], "").is_ok());
    assert!(s.request(Kind::Chat, None, &[], "问题").is_ok());
    Ok(())
}
#[test]
fn endpoint_is_bound_to_config_path_model_and_owner() {
    let mut s = config();
    let mut p = Privacy {
        targets: Some([s.keys[0].target()].into()),
        ..Default::default()
    };
    let c = &mut s.keys[0];
    assert!(p.permits(c));
    c.endpoint.push_str("/chat/completions");
    assert!(p.permits(c));
    c.model.push('x');
    assert!(!p.permits(c));
    c.model.pop();
    c.endpoint = "https://api.openai.com/v2".into();
    assert!(!p.permits(c));
    p.targets = None;
    p.local = true;
    for host in [
        "localhost",
        "127.0.0.1",
        "[::1]",
        "localhost.example.com",
        "127.0.0.1.example.com",
    ] {
        c.endpoint = format!("https://{host}/v1");
        assert_eq!(p.permits(c), !host.ends_with("example.com"));
    }
}
#[test]
fn report_is_filtered_before_composition() -> Result<()> {
    let mut s = config();
    let row = message("a");
    let p = s.access.controls.owners.entry("a".into()).or_default();
    p.hidden.extend([Field::Body, Field::From]);
    let body = s
        .report_request(Kind::Daily, Source::Scheduled, std::slice::from_ref(&row))?
        .body
        .to_string();
    assert!(
        body.contains("private-title")
            && !body.contains("person@example.com")
            && !body.contains("public")
    );
    assert!(
        s.report_request(Kind::Daily, Source::Scheduled, &[row, message("b")])
            .is_err()
    );
    Ok(())
}
#[test]
fn default_masking_and_optional_contact_fields() {
    let p = Privacy {
        mask_phone: true,
        mask_email: true,
        ..Default::default()
    };
    for secret in [
        "验证码：123456",
        "https://mail.example/reset?token=secret",
        "sk-test_0123456789",
        "11010519491231002X",
        "4111 1111 1111 1111",
        "13812345678",
        "user@example.com",
        "OTP 654321",
        "Bearer abcdefghij",
    ] {
        assert!(p.clean(secret).starts_with('['), "{secret}");
    }
    assert_eq!(p.clean("会议 09:30"), "会议 09:30");
}
#[test]
fn registry_refuses_unknown_fixed_and_unconfirmed_tools() {
    let mut s = config();
    assert!(
        s.execute_versioned("mail.read", TOOL_VERSION + 1, || panic!())
            .is_err()
    );
    assert!(
        s.execute_versioned("mail.unknown", TOOL_VERSION, || panic!())
            .is_err()
    );
    for cap in [Send, Delete, Purge, ProviderJunk, ProviderStar] {
        assert!(s.execute(cap, || panic!()).is_err());
    }
    s.access.set(MailRead, Decision::Ask);
    assert!(s.execute(MailRead, || panic!()).is_err());
    let temp = s.for_approved_operation(&[MailRead]).unwrap();
    assert_eq!(temp.execute(MailRead, || 7).unwrap(), 7);
    let mut ids = std::collections::HashSet::new();
    for tool in Tool::ALL {
        let (id, version, _, _) = tool.descriptor();
        assert!(ids.insert(id));
        assert!(resolve_tool(id, version).is_some());
    }
    for rule in RuleId::ALL {
        for m in rule.declarations(false).chain(rule.declarations(true)) {
            assert_eq!(
                resolve_tool(m.id, m.version).unwrap().permission,
                m.permission
            );
        }
    }
}
#[test]
fn daily_and_monthly_limits_use_the_strictest_applicable_scope() {
    let date = day(chrono::Local::now().timestamp());
    let mut ledger = Ledger::default();
    let mut c = Controls::default();
    c.budget.limits[0] = 2;
    c.budget.warning = 50;
    ledger.record("k".into(), date.clone(), None);
    assert!(!ledger.status(&c, "k", false, &date).message.is_empty());
    ledger.record("other".into(), date.clone(), None);
    assert!(ledger.status(&c, "k", true, &date).paused);
    assert!(!ledger.status(&c, "k", false, &date).paused);
    c.keys.insert(
        "k".into(),
        Budget {
            limits: [0, 0, 0, 40],
            overflow: Overflow::All,
            ..Default::default()
        },
    );
    ledger.record("k".into(), date.clone(), Some(40));
    assert!(ledger.status(&c, "k", false, &date).paused);
    assert!(!ledger.status(&c, "other", false, &date).paused);
    assert!(!ledger.status(&c, "k", true, "2999-01-01").paused);
}

#[test]
fn translation_uses_only_the_authorized_body_and_explicit_target() -> Result<()> {
    let mut s = config();
    let m = message("a");
    let mut policy = Privacy {
        mask_email: true,
        ..Default::default()
    };
    policy
        .hidden
        .extend([Field::Subject, Field::Quotes, Field::Signature]);
    s.access.controls.owners.insert("a".into(), policy);
    let mut req = s.conversation_request(Kind::TranslateMail, &[&m], &[], "secret-prompt")?;
    req.translate_to(Language::English)?;
    let data = req.body.to_string();
    assert!(data.contains("目标语言为英文") && data.contains("public"));
    for secret in [
        "289412",
        "private-title",
        "person@example",
        "quote-text",
        "signature-text",
        "secret-prompt",
    ] {
        assert!(!data.contains(secret), "{secret}");
    }
    let plan = req.translation_plan().unwrap();
    assert_eq!(plan.info.target, "en");
    assert!(!plan.info.automatic);
    assert!(
        s.request(
            Kind::TranslateMail,
            Some(&Mail {
                body: String::new(),
                ..m.clone()
            }),
            &[],
            ""
        )
        .is_err()
    );
    s.access.controls.owners.get_mut("a").unwrap().blocked = true;
    assert!(s.request(Kind::TranslateMail, Some(&m), &[], "").is_err());
    Ok(())
}
