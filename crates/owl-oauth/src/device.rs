//! 微软设备授权。只访问注册表中的租户，忽略服务端返回的链接和可执行文案。
//! @author Andersen
use super::*;

/// 微软公开的固定验证地址，用户可在另一台设备上输入短码。
pub const VERIFY: &str = "https://microsoft.com/devicelogin";

/// 用户可见的临时挑战，设备凭据只留在后台。
#[derive(Deserialize)]
struct Challenge {
    /// 仅用于轮询，绝不交给界面。
    device_code: String,
    /// 用户在微软页面输入的短码。
    user_code: String,
    /// 有效期，单位秒。
    expires_in: u64,
    /// 轮询的最小间隔，单位秒。
    interval: Option<u64>,
}

/// 设备授权的临时上下文。退出或取消时释放，不持久化设备代码。
pub struct DeviceFlow {
    /// 原始邮箱与收发服务器。
    account: Account,
    /// 用于轮询的同一应用。
    client: Client,
    /// 授权期间固定网络路径。
    route: Route,
    /// 仅限 UI 显示的代码。
    user: Zeroizing<String>,
    /// 仅用于服务端的凭据。
    code: Zeroizing<String>,
    /// 本地截止时间。
    expires: Instant,
    /// 最小轮询间隔。
    interval: Duration,
}

impl DeviceFlow {
    /// 仅用户主动请求时才发送设备授权请求；旧账号可复用原加密身份。
    pub fn start(
        a: &Account,
        id: String,
        tenant: Tenant,
        saved: Option<&str>,
        route: Route,
    ) -> Result<Self> {
        let provider = Provider::Microsoft;
        provider.check_hosts(a)?;
        let client = if let Some(key) = saved {
            let old = read_grant(a, key, vault::load)?;
            ensure!(old.client.provider == provider, "仅 Microsoft 支持设备代码");
            Client {
                provider,
                id: old.client.id.clone(),
                tenant: old.client.tenant,
                secret: String::new(),
            }
        } else {
            Client {
                provider,
                id,
                tenant,
                secret: String::new(),
            }
        };
        client.check(true)?;
        let endpoint = client.device_endpoint()?;
        Self::request(a, client, route, &endpoint)
    }
    /// 分离请求以便单元测试使用本机模拟响应，运行时端点不可配置。
    fn request(a: &Account, client: Client, route: Route, endpoint: &str) -> Result<Self> {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", &client.id)
            .append_pair("scope", &client.scopes(a))
            .finish();
        let start = Instant::now();
        let (status, bytes) =
            tokio::runtime::Handle::current().block_on(post(&route, endpoint, form))?;
        if status != 200 {
            bail!(diagnostics::response(status, &bytes))
        }
        let c: Challenge =
            serde_json::from_slice(&bytes).map_err(|_| anyhow!("设备代码响应不完整"))?;
        ensure!(
            (4..=32).contains(&c.user_code.len())
                && c.user_code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !c.device_code.is_empty()
                && c.expires_in > 0,
            "设备代码无效"
        );
        let interval = c.interval.unwrap_or(5).max(1);
        ensure!(
            start.elapsed() + Duration::from_secs(interval.min(1801))
                < Duration::from_secs(c.expires_in.min(1800)),
            "设备代码有效期不足，请重试"
        );
        Ok(Self {
            account: a.clone(),
            client,
            route,
            user: Zeroizing::new(c.user_code),
            code: Zeroizing::new(c.device_code),
            expires: start + Duration::from_secs(c.expires_in.min(1800)),
            interval: Duration::from_secs(interval),
        })
    }
    /// 返回用户短码和剩余秒数，不暴露设备凭据。
    pub fn challenge(&self) -> (&str, u64) {
        (
            &self.user,
            self.expires
                .saturating_duration_since(Instant::now())
                .as_secs(),
        )
    }
    /// 固定验证页，禁止从网络响应取得导航目标。
    pub fn verification_url(&self) -> &'static str {
        VERIFY
    }
    /// 在阻塞工作线程执行，遵循微软返回的间隔及 RFC 8628 降速指令。
    pub fn finish(self, stop: &AtomicBool) -> Result<Authorized> {
        let endpoint = self.client.endpoints()?.1;
        self.poll(stop, &endpoint)
    }
    /// 及时取消轮询，丢弃取消或过期后返回的结果。
    fn poll(mut self, stop: &AtomicBool, endpoint: &str) -> Result<Authorized> {
        let rt = tokio::runtime::Handle::current();
        loop {
            let next = (Instant::now() + self.interval).min(self.expires);
            while Instant::now() < next {
                ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
                std::thread::sleep(
                    next.saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(100)),
                );
            }
            ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
            let start = Instant::now();
            ensure!(start < self.expires, "设备代码已过期，请重新获取");
            self.client.check(true)?;
            let form = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:device_code")
                .append_pair("client_id", &self.client.id)
                .append_pair("device_code", &self.code)
                .finish();
            // 轮询请求未响应时仍按截止时间和用户取消信号退出。
            let (status, bytes) = rt.block_on(async {
                let mut request = std::pin::pin!(post(&self.route, endpoint, form));
                loop {
                    ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
                    let remaining = self.expires.saturating_duration_since(Instant::now());
                    ensure!(!remaining.is_zero(), "设备代码已过期，请重新获取");
                    if let Ok(response) = tokio::time::timeout(
                        remaining.min(Duration::from_millis(100)),
                        &mut request,
                    )
                    .await
                    {
                        return response;
                    }
                }
            })?;
            ensure!(Instant::now() < self.expires, "设备代码已过期，请重新获取");
            if status == 200 {
                return authorize(
                    self.account,
                    self.client,
                    &self.route,
                    stop,
                    parse_tokens(start, &bytes)?,
                );
            }
            poll_error(status, &bytes, &mut self.interval)?;
        }
    }
}

/// 统一限流处理。拒绝、过期和未知错误立即终止，绝不自动切换授权方式。
fn poll_error(status: u16, bytes: &[u8], interval: &mut Duration) -> Result<()> {
    let data = serde_json::from_slice::<serde_json::Value>(bytes).unwrap_or_default();
    match (status, data["error"].as_str()) {
        (400, Some("authorization_pending")) => Ok(()),
        (400, Some("slow_down")) | (429, _) => {
            *interval += Duration::from_secs(5);
            Ok(())
        }
        _ => bail!(diagnostics::response(status, bytes)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// 本机模拟服务依次签发设备代码、等待用户确认、签发授权。客户端只展示固定链接。
    #[test]
    fn device_grant_on_loopback() -> Result<()> {
        let server = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("http://{}/oauth", server.local_addr()?);
        let worker = std::thread::spawn(move || {
            for (idx,(status,body)) in [
                (200,r#"{"device_code":"device-only","user_code":"ABCD-1234","expires_in":120,"interval":1,"verification_uri":"https://untrusted.invalid/"}"#),
                (400,r#"{"error":"authorization_pending"}"#),
                (200,r#"{"token_type":"Bearer","access_token":"test-access","refresh_token":"test-refresh","expires_in":3600}"#),
            ].into_iter().enumerate(){
                let (mut sock,_)=server.accept().unwrap();
                sock.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
                let mut header=Vec::new();
                while !header.ends_with(b"\r\n\r\n"){
                    let mut byte=[0];sock.read_exact(&mut byte).unwrap();header.push(byte[0]);
                }
                let header=String::from_utf8(header).unwrap().to_ascii_lowercase();
                let n=header.lines().find_map(|l|l.strip_prefix("content-length: ")).unwrap().parse::<usize>().unwrap();
                let mut data=vec![0;n];sock.read_exact(&mut data).unwrap();
                let params:HashMap<_,_>=url::form_urlencoded::parse(&data).collect();
                assert!(!params.contains_key("client_secret")&&!params.contains_key("user_code"));
                if idx==0{
                    assert!(params["scope"].contains("IMAP.AccessAsUser.All"));
                }else{
                    assert_eq!(params["device_code"],"device-only");
                    assert_eq!(params["grant_type"],"urn:ietf:params:oauth:grant-type:device_code");
                }
                write!(sock,"HTTP/1.1 {status} response\r\nConnection: close\r\n\r\n{body}").unwrap();
            }
        });
        let rt = tokio::runtime::Runtime::new()?;
        let _entered = rt.enter();
        let mut flow = DeviceFlow::request(
            &Account {
                email: "test@example.invalid".into(),
                ..Default::default()
            },
            Client {
                provider: Provider::Microsoft,
                id: Uuid::new_v4().to_string(),
                secret: String::new(),
                tenant: Tenant::Personal,
            },
            Route::Direct,
            &endpoint,
        )?;
        assert_eq!(flow.challenge().0, "ABCD-1234");
        assert_eq!(flow.verification_url(), VERIFY);
        assert_eq!(flow.interval, Duration::from_secs(1));
        flow.interval = Duration::from_millis(1);
        let outcome = flow.poll(&AtomicBool::new(false), &endpoint)?;
        worker.join().unwrap();
        assert_eq!(outcome.grant.refresh, "test-refresh");
        assert_eq!(outcome.grant.client.tenant, Tenant::Personal);
        Ok(())
    }
    /// 降速后不得提前重试，取消和到期均不能向令牌端点发出请求。
    #[test]
    fn stop_expiry_and_throttling() -> Result<()> {
        let mut delay = Duration::from_secs(5);
        poll_error(400, br#"{"error":"slow_down"}"#, &mut delay)?;
        poll_error(429, b"", &mut delay)?;
        assert_eq!(delay, Duration::from_secs(15));
        for reason in [
            "authorization_declined",
            "expired_token",
            "bad_verification_code",
            "unknown",
        ] {
            assert!(
                poll_error(
                    400,
                    serde_json::json!({"error":reason}).to_string().as_bytes(),
                    &mut delay
                )
                .is_err()
            );
        }
        let rt = tokio::runtime::Runtime::new()?;
        let _entered = rt.enter();
        for stop in [true, false] {
            let flow = DeviceFlow {
                account: Account::default(),
                client: Client {
                    provider: Provider::Microsoft,
                    id: Uuid::new_v4().to_string(),
                    secret: String::new(),
                    tenant: Tenant::Common,
                },
                route: Route::Direct,
                user: Zeroizing::default(),
                code: Zeroizing::default(),
                expires: Instant::now(),
                interval: delay,
            };
            let err = flow.poll(&AtomicBool::new(stop), "invalid").err().unwrap();
            assert!(err.to_string().contains(if stop { "取消" } else { "过期" }));
        }
        Ok(())
    }
}
