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
        let flow = Flow::start(p, &a, id, String::new())?;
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
