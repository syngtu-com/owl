//! 核对浏览器登录、授权刷新和短期令牌的失效条件。
//! @author Andersen
use super::*;
use std::{
    io::{Read, Write},
    net::TcpStream,
    thread,
};
/// 构造绑定预设主机的测试账号。
fn account(p: Provider) -> Account {
    Account {
        email: "demo@example.com".into(),
        imap: p.preset().imap.into(),
        smtp: p.preset().smtp.into(),
    }
}

/// 验证桌面授权地址与本机回调。
#[test]
fn desktop_authorization_and_loopback() -> Result<()> {
    for provider in [Provider::Google, Provider::Microsoft] {
        let google = provider == Provider::Google;
        let id = if google {
            "demo.apps.googleusercontent.com".to_string()
        } else {
            Uuid::new_v4().to_string()
        };
        let mut a = account(provider);
        let flow = Flow::start(provider, &a, id.clone(), "private-test".into())?;
        let params: HashMap<_, _> = flow.url.query_pairs().collect();
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["code_challenge"], challenge(&flow.verifier));
        assert_eq!(params["state"], flow.state);
        assert_eq!(params["redirect_uri"], flow.redirect);
        assert!(!flow.url.as_str().contains("private-test"));
        assert!(!flow.url.as_str().contains(&flow.verifier));
        if google {
            assert_eq!(params["scope"], "https://mail.google.com/");
            assert_eq!(params["access_type"], "offline");
        } else {
            for scope in ["IMAP.AccessAsUser.All", "SMTP.Send", "offline_access"] {
                assert!(params["scope"].contains(scope));
            }
            assert!(flow.client.secret.is_empty());
        }
        let host = flow
            .redirect
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let mut s = TcpStream::connect(flow.listener.local_addr()?)?;
        write!(
            s,
            "GET /?state={}&code=test%2Bcode HTTP/1.1\r\nHost: {host}\r\n\r\n",
            flow.state
        )?;
        assert_eq!(
            callback::wait(
                &flow.listener,
                &flow.state,
                &flow.redirect,
                &AtomicBool::new(false)
            )?,
            "test+code"
        );
        let mut html = String::new();
        s.read_to_string(&mut html)?;
        assert!(html.starts_with("HTTP/1.1 200") && !html.contains(&flow.state));
        assert!(
            callback::wait(
                &flow.listener,
                &flow.state,
                &flow.redirect,
                &AtomicBool::new(true)
            )
            .is_err()
        );
        a.smtp = "smtp.invalid:465".into();
        assert!(Flow::start(provider, &a, id, String::new()).is_err());
    }
    Ok(())
}
/// 短期令牌与轮换凭据分开处理。
#[test]
fn access_and_rotated_grants_are_separate() -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    for (status, json) in [
        (
            200,
            r#"{"token_type":"Bearer","access_token":"test","refresh_token":"rotated","expires_in":3600}"#,
        ),
        (
            200,
            r#"{"token_type":"bearer","access_token":"test","expires_in":3600}"#,
        ),
        (
            400,
            r#"{"error":"invalid_grant","error_description":"private"}"#,
        ),
    ] {
        let server = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("http://{}/token", server.local_addr()?);
        let worker = thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut buf = [0u8; 4096];
            let mut n = 0;
            while !buf[..n].ends_with(b"grant_type=refresh_token") {
                let size = conn.read(&mut buf[n..]).unwrap();
                assert!(size > 0);
                n += size;
            }
            assert!(buf.starts_with(b"POST /token "));
            write!(
                conn,
                "HTTP/1.1 {status} response\r\nConnection: close\r\n\r\n{json}"
            )
            .unwrap();
        });
        let result = rt.block_on(exchange(
            &endpoint,
            "grant_type=refresh_token".into(),
            &Route::Direct,
        ));
        worker.join().unwrap();
        if status == 200 {
            let (access, refresh, _) = result?;
            assert_eq!(access.token, "test");
            assert!(access.until > Instant::now());
            assert_eq!(refresh.is_some(), json.contains("rotated"));
        } else {
            let msg = result.err().unwrap().to_string();
            assert!(!msg.contains("private") && msg.contains("重新授权"));
        }
    }
    Ok(())
}

/// 账号、代次或有效期不符时禁止复用。
#[test]
fn token_requires_matching_account_epoch_and_expiration() -> Result<()> {
    let mut cached = Cached {
        microsoft: None,
        account: account(Provider::Google),
        epoch: 10,
        access: Access {
            token: "fixture".into(),
            until: Instant::now() + Duration::from_secs(300),
        },
    };
    assert!(cached.valid(&cached.account, 10)?.is_some());
    assert!(cached.valid(&cached.account, 11)?.is_none());
    let mut other = cached.account.clone();
    other.email = "else@example.invalid".into();
    assert!(cached.valid(&other, 10).is_err());
    other = cached.account.clone();
    other.smtp = "else.invalid".into();
    assert!(cached.valid(&other, 10).is_err());
    cached.access.until = Instant::now();
    assert!(cached.valid(&cached.account, 10)?.is_none());
    let s = slot("test-session");
    *s.cached.lock().unwrap() = Some(cached);
    invalidate("test-session");
    assert!(s.cached.lock().unwrap().is_none());
    Ok(())
}

/// 令牌请求不能绕过指定代理，代理拒绝隧道时没有表单或明文凭据。
#[test]
fn exchange_uses_selected_proxy() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let route = Route::Proxy(format!("http://{}", listener.local_addr()?).parse()?);
    let worker = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            bytes.push(byte[0]);
        }
        assert!(bytes.starts_with(b"CONNECT token.invalid:443 "));
        assert!(!String::from_utf8_lossy(&bytes).contains("dummy-secret"));
        stream
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    let rt = tokio::runtime::Runtime::new()?;
    assert!(
        rt.block_on(exchange(
            "https://token.invalid/token",
            "refresh_token=dummy-secret".into(),
            &route
        ))
        .is_err()
    );
    worker.join().unwrap();
    Ok(())
}

/// 空地址只允许发起授权，不能直接保存，企业与个人端点不得混用。
#[test]
fn quick_login_requires_verified_address() -> Result<()> {
    for p in [Provider::Google, Provider::Microsoft] {
        let mut a = account(p);
        a.email.clear();
        let id = if p == Provider::Google {
            "demo.apps.googleusercontent.com".into()
        } else {
            Uuid::new_v4().to_string()
        };
        let flow = Flow::start(p, &a, id, "test-desktop".into())?;
        assert!(!flow.url.query_pairs().any(|(key, _)| key == "login_hint"));
        assert!(p.check(&a).is_err());
        if p == Provider::Microsoft {
            assert!(
                flow.url
                    .query_pairs()
                    .any(|(k, v)| k == "scope" && v.contains("openid email"))
            );
            a.email = "employee@example.org".into();
            a.smtp = "smtp.office365.com:587".into();
            p.check(&a)?;
            a.imap = "imap.attacker.example:993".into();
            assert!(p.check(&a).is_err());
        }
    }
    let token = |json: &str| format!("header.{}.sig", URL_SAFE_NO_PAD.encode(json));
    assert_eq!(
        address_hint(&token(r#"{"email":"demo@example.org"}"#)).as_deref(),
        Some("demo@example.org")
    );
    assert_eq!(
        address_hint(&token(r#"{"preferred_username":"123456"}"#)),
        None
    );
    assert_eq!(address_hint("invalid"), None);
    Ok(())
}
/// 不同账户范围使用相同的授权与续期目录，旧版凭据保留公共端点。
#[test]
fn tenant_routes_and_legacy_records() -> Result<()> {
    let a = account(Provider::Microsoft);
    let id = Uuid::new_v4().to_string();
    let directory = Uuid::new_v4();
    for (tenant, segment) in [
        (Tenant::Common, "common"),
        (Tenant::Personal, "consumers"),
        (Tenant::Organizations, "organizations"),
        (Tenant::Directory(directory), &directory.to_string()),
    ] {
        let flow = Flow::start_in(Provider::Microsoft, &a, id.clone(), String::new(), tenant)?;
        let prefix = format!("https://login.microsoftonline.com/{segment}/oauth2/v2.0/");
        assert!(
            flow.url
                .as_str()
                .starts_with(&format!("{prefix}authorize?"))
        );
        assert_eq!(flow.client.endpoints()?.1, format!("{prefix}token"));
        assert_eq!(
            flow.client.device_endpoint()?,
            format!("{prefix}devicecode")
        );
        assert!(!flow.client.scopes(&a).contains("openid"));
        let copy: Client = serde_json::from_slice(&serde_json::to_vec(&flow.client)?)?;
        assert_eq!(copy.tenant, tenant);
    }
    let grant: Grant = serde_json::from_value(
        serde_json::json!({"client":{"provider":"Microsoft","id":id,"secret":""},"refresh":"example"}),
    )?;
    assert_eq!(grant.client.tenant, Tenant::Common);
    assert!(Tenant::directory("organizations/../../host").is_err());
    assert!(MicrosoftApp::parse(&id, Tenant::Directory(Uuid::nil())).is_err());
    assert!(Flow::start(Provider::Microsoft, &a, String::new(), String::new()).is_err());
    assert!(
        Flow::start(
            Provider::Google,
            &account(Provider::Google),
            "example.apps.googleusercontent.com".into(),
            String::new()
        )
        .is_err()
    );
    Ok(())
}

/// 模板只保留可公开的配置组合，删除一项不影响其它目录。
#[test]
fn application_templates_are_bounded_and_public() -> Result<()> {
    let mut apps = Applications::default();
    let app = MicrosoftApp {
        id: Uuid::new_v4(),
        tenant: Tenant::Personal,
    };
    apps.remember(app)?;
    assert!(apps.remember(app).is_err());
    apps.remember(MicrosoftApp {
        tenant: Tenant::Organizations,
        ..app
    })?;
    let data = serde_json::to_value(&apps)?;
    assert_eq!(data[0].as_object().unwrap().len(), 2);
    assert!(serde_json::from_value::<Applications>(serde_json::json!([app, app])).is_err());
    let mut copy: Applications = serde_json::from_value(data)?;
    copy.forget(app);
    assert_eq!(copy.entries().len(), 1);
    for _ in 1..12 {
        copy.remember(MicrosoftApp {
            id: Uuid::new_v4(),
            ..app
        })?;
    }
    assert!(copy.remember(app).is_err());
    assert!(
        serde_json::from_value::<Applications>(
            serde_json::json!([{"id":app.id,"tenant":"Personal","secret":"example"}])
        )
        .is_err()
    );
    Ok(())
}

/// 微软只显示本机诊断，不输出错误描述、令牌和未知字段。
#[test]
fn microsoft_errors_are_actionable_and_redacted() {
    for (code, expected) in [
        (50020, "目录"),
        (50011, "localhost"),
        (7000218, "公共客户端"),
        (65001, "审批"),
        (53003, "策略"),
        (0, "检查"),
    ] {
        let data = serde_json::json!({"error_codes":[code],"error_description":"sensitive","error":"sensitive"});
        let message = diagnostics::response(400, data.to_string().as_bytes());
        assert!(message.contains(expected) && !message.contains("sensitive"));
    }
}

/// 预置桌面应用时，两张入口卡片必须分别绑定个人和工作目录，且不索取额外邮件权限。
#[test]
fn microsoft_quick_login_by_preset() -> Result<()> {
    let configured = Provider::Microsoft.client_id();
    let id = if configured.is_empty() {
        Uuid::new_v4().to_string()
    } else {
        configured
    };
    let managed = MicrosoftApp::parse(&id, Tenant::Directory(Uuid::new_v4()))?;
    for (preset, tenant, segment) in [
        ("outlook", Tenant::Personal, "consumers"),
        ("m365", Tenant::Organizations, "organizations"),
    ] {
        let p = MailProvider::by_id(preset).unwrap();
        assert_eq!(Tenant::for_preset(p, None), tenant);
        assert_eq!(Tenant::for_preset(p, Some(managed)), managed.tenant);
        for email in ["", "demo@example.org"] {
            let a = Account {
                email: email.into(),
                imap: p.imap.into(),
                smtp: p.smtp.into(),
            };
            let f = Flow::start(Provider::Microsoft, &a, id.clone(), String::new())?;
            let params: HashMap<_, _> = f.url.query_pairs().collect();
            let prefix = format!("https://login.microsoftonline.com/{segment}/oauth2/v2.0/");
            assert!(f.url.as_str().starts_with(&format!("{prefix}authorize?")));
            assert_eq!(f.client.endpoints()?.1, format!("{prefix}token"));
            assert_eq!(f.client.device_endpoint()?, format!("{prefix}devicecode"));
            assert_eq!(params["client_id"], id);
            assert!(!params.contains_key("client_secret"));
            assert!(params["redirect_uri"].starts_with("http://localhost:"));
            assert_eq!(params["code_challenge_method"], "S256");
            let mail = "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send";
            if email.is_empty() {
                assert_eq!(params["prompt"], "select_account");
                assert!(!params.contains_key("login_hint"));
                assert_eq!(params["scope"], format!("openid email profile {mail}"));
            } else {
                assert!(!params.contains_key("prompt"));
                assert_eq!(params["login_hint"], email);
                assert_eq!(params["scope"], mail);
            }
        }
    }
    Ok(())
}
