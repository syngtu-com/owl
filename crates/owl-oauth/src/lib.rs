//! 桌面 OAuth 2.0。浏览器授权和设备代码共用应用身份与轮换逻辑，邮件协议只接收访问令牌。
//! @author Andersen
mod callback;
mod device;
mod diagnostics;
mod profiles;
mod providers;
pub use device::DeviceFlow;
pub use profiles::{Applications, MicrosoftApp, Policy, Tenant};
pub use providers::Provider;
use providers::setting;
#[cfg(test)]
mod tests;
use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use owl_core::model::{Account, MailAuth, MailProvider};
use owl_core::network::Route;
use owl_security as vault;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::TcpListener,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

/// 当前登录使用的桌面应用参数。
#[derive(Serialize, Deserialize)]
struct Client {
    /// 所属授权服务商。
    provider: Provider,
    /// 服务商登记的应用编号。
    id: String,
    /// 旧授权没有目录字段，按原来的公共端点恢复。
    #[serde(default)]
    tenant: Tenant,
    /// 桌面应用的可选认证参数。
    secret: String,
}
/// 用于后续续期的授权记录。
#[derive(Serialize, Deserialize)]
struct Grant {
    /// 续期时必须沿用的应用身份。
    client: Client,
    /// 可轮换的刷新凭据。
    refresh: String,
}
/// 仅在内存使用的短期授权。
struct Access {
    /// 供邮件协议使用的访问令牌。
    token: String,
    /// 单调时钟上的失效时刻。
    until: Instant,
}
impl Drop for Access {
    /// 释放时清理持有的敏感内容。
    fn drop(&mut self) {
        self.token.zeroize();
    }
}
impl Drop for Grant {
    /// 结束使用后清理令牌材料。
    fn drop(&mut self) {
        self.refresh.zeroize();
        self.client.secret.zeroize();
    }
}

/// 成功登录后待交给账号管理的状态。
pub struct Authorized {
    /// 授权所绑定的邮箱。
    account: Account,
    /// 需要持久化的续期材料。
    grant: Grant,
    /// 当前会话可用的短期凭据。
    access: Access,
}
impl Authorized {
    /// 返回临时建议地址，仍需通过 IMAP 验证。
    pub fn account(&self) -> &Account {
        &self.account
    }
    /// 无法解析的提示只能丢弃，等待用户明确填写并实际验证收件权限。
    pub fn request_address(&mut self) {
        self.account.email.clear();
    }
    /// 别名或缺失地址需由用户补全。只能在原服务商端点重新验证。
    pub fn confirm_address(&mut self, email: String) -> Result<()> {
        ensure!(
            self.account.email.is_empty() || self.account.email.eq_ignore_ascii_case(&email),
            "请使用已授权的邮箱"
        );
        self.account.email = email;
        self.grant.client.provider.check(&self.account)
    }
    /// 转换为收发协议接受的认证方式。
    pub fn auth(&self, account: &Account) -> Result<MailAuth> {
        self.grant.client.provider.check(account)?;
        ensure!(account == &self.account, "授权账号不一致");
        self.grant.client.check(false)?;
        Ok(MailAuth::Bearer(self.access.token.clone()))
    }
    /// 按邮箱绑定保存续期记录。
    pub fn save(&self, account: &Account) -> Result<String> {
        ensure!(account == &self.account, "授权账号不一致");
        self.grant.client.provider.check(account)?;
        self.grant.client.check(false)?;
        let id = format!("oauth:{}", Uuid::new_v4());
        vault::write_oauth(account, &id, serde_json::to_string(&self.grant)?)?;
        let slot = slot(&id);
        if vault::available() {
            *slot.cached.lock().unwrap() = Some(Cached {
                microsoft: self.grant.client.microsoft()?,
                epoch: slot.epoch.load(Ordering::SeqCst),
                account: account.clone(),
                access: Access {
                    token: self.access.token.clone(),
                    until: self.access.until,
                },
            });
        }
        Ok(id)
    }
}
/// 一次浏览器授权所需的临时状态。
pub struct Flow {
    /// 仅当前授权流程使用，不写入令牌或凭据库。
    route: Route,
    /// 正在授权的邮箱。
    account: Account,
    /// 仅接收本机回调的监听器。
    listener: TcpListener,
    /// 本次流程的回调地址。
    redirect: String,
    /// 防止不同授权流程串用的状态值。
    state: String,
    /// 仅用于本次授权码交换的校验串。
    verifier: String,
    /// 发起请求的应用配置。
    client: Client,
    /// 交给浏览器打开的授权地址。
    pub url: Url,
}
/// 生成独立的随机授权参数。
fn random() -> String {
    // Two independent v4 UUIDs supply 244 bits of OS randomness.
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(16) {
        chunk.copy_from_slice(Uuid::new_v4().as_bytes());
    }
    URL_SAFE_NO_PAD.encode(bytes)
}
/// 从校验串生成授权挑战值。
fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

impl Flow {
    /// 绑定回环端口并准备授权页面。
    pub fn start(provider: Provider, a: &Account, id: String, secret: String) -> Result<Self> {
        let tenant = if provider == Provider::Microsoft {
            Tenant::for_preset(MailProvider::detect(a), Policy::current()?.managed)
        } else {
            Tenant::Common
        };
        Self::start_in(provider, a, id, secret, tenant)
    }
    /// 按指定范围发起浏览器授权，绝不接受表单提供的远程端点。
    pub fn start_in(
        provider: Provider,
        a: &Account,
        id: String,
        mut secret: String,
        tenant: Tenant,
    ) -> Result<Self> {
        provider.check_hosts(a)?;
        ensure!(!id.is_empty(), "请先配置 OAuth 桌面应用的客户端 ID");
        if provider == Provider::Microsoft {
            secret.zeroize();
        } else if secret.is_empty() && id == provider.client_id() {
            secret = setting(
                "OWL_GOOGLE_CLIENT_SECRET",
                option_env!("OWL_GOOGLE_CLIENT_SECRET"),
            );
        }
        let client = Client {
            provider,
            id,
            secret,
            tenant,
        };
        client.check(false)?;
        ensure!(
            provider != Provider::Google || !client.secret.is_empty(),
            "请填写 Google 桌面应用的客户端密钥"
        );
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .context("无法启动本机 OAuth 回调，请检查系统权限")?;
        let host = if provider == Provider::Microsoft {
            "localhost"
        } else {
            "127.0.0.1"
        };
        let redirect = format!("http://{host}:{}/", listener.local_addr()?.port());
        let state = random();
        let verifier = random();
        let (authorize, _) = client.endpoints()?;
        let scope = client.scopes(a);
        let mut url = Url::parse(&authorize)?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", client.id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", scope.as_str()),
            ("state", &state),
            ("code_challenge", &challenge(&verifier)),
            ("code_challenge_method", "S256"),
        ]);
        if !a.email.is_empty() {
            url.query_pairs_mut().append_pair("login_hint", &a.email);
        }
        if provider == Provider::Google {
            url.query_pairs_mut()
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent select_account");
        } else {
            url.query_pairs_mut().append_pair("response_mode", "query");
            // 空地址添加时让用户挑选账号，避免浏览器静默复用上次登录的邮箱。
            if a.email.is_empty() {
                url.query_pairs_mut()
                    .append_pair("prompt", "select_account");
            }
        }
        Ok(Self {
            account: a.clone(),
            listener,
            route: Route::Direct,
            redirect,
            state,
            verifier,
            client,
            url,
        })
    }
    /// 用户主动重新授权时沿用原桌面应用身份，不暴露原刷新令牌。
    pub fn renew(a: &Account, id: &str) -> Result<Self> {
        let saved = read_grant(a, id, vault::load)?;
        Self::start_in(
            saved.client.provider,
            a,
            saved.client.id.clone(),
            saved.client.secret.clone(),
            saved.client.tenant,
        )
    }
    /// 令牌兑换跟随邮箱网络配置，本机回调不走代理。
    pub fn with_route(mut self, route: Route) -> Self {
        self.route = route;
        self
    }
    /// Run on a blocking worker. Do not persist anything until IMAP verifies the account.
    pub fn finish(self, stop: &AtomicBool) -> Result<Authorized> {
        let code = callback::wait(&self.listener, &self.state, &self.redirect, stop)?;
        ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
        let (access, refresh, hint) = self.client.exchange(
            &self.route,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", &self.verifier),
            ],
        )?;
        authorize(
            self.account,
            self.client,
            &self.route,
            stop,
            (access, refresh, hint),
        )
    }
}
/// 统一授权响应，缺少可轮换凭据时不能覆盖已有账号。
fn authorize(
    mut account: Account,
    client: Client,
    route: &Route,
    stop: &AtomicBool,
    (access, refresh, hint): Exchange,
) -> Result<Authorized> {
    let refresh = refresh.context("未取得离线授权，请撤销原授权后重新登录")?;
    ensure!(!stop.load(Ordering::Relaxed), "已取消登录");

    if account.email.is_empty() {
        account.email = match client.provider {
            Provider::Microsoft => hint,
            Provider::Google => tokio::runtime::Handle::current()
                .block_on(google_profile(route, &access.token))
                .ok(),
        }
        .unwrap_or_default();
    }
    Ok(Authorized {
        account,
        grant: Grant { client, refresh },
        access,
    })
}
/// 短期授权、可选的新刷新凭据和地址提示。
type Exchange = (Access, Option<String>, Option<String>);
/// 令牌端点返回的可解析字段。
#[derive(Deserialize)]
struct Tokens {
    /// 仅作表单提示，不作为邮箱认证或授权依据。
    id_token: Option<String>,
    /// 临时访问凭据。
    access_token: String,
    /// 服务商可选返回的新续期材料。
    refresh_token: Option<String>,
    /// 服务商声明的有效秒数。
    expires_in: u64,
    /// 返回凭据采用的认证方式。
    token_type: String,
}
impl Client {
    /// 给缓存保留不含秘密的身份摘要。
    fn microsoft(&self) -> Result<Option<MicrosoftApp>> {
        (self.provider == Provider::Microsoft)
            .then(|| MicrosoftApp::parse(&self.id, self.tenant))
            .transpose()
    }
    /// 完成本次授权码兑换。
    fn exchange(
        &self,
        route: &Route,
        params: &[(&str, &str)],
    ) -> Result<(Access, Option<String>, Option<String>)> {
        self.check(false)?;
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", &self.id);
        if !self.secret.is_empty() {
            form.append_pair("client_secret", &self.secret);
        }
        for &(k, v) in params {
            form.append_pair(k, v);
        }
        tokio::runtime::Handle::current().block_on(exchange(
            &self.endpoints()?.1,
            form.finish(),
            route,
        ))
    }
}
/// 只从令牌服务的 HTTPS 响应读取预填建议，绝不据此认定身份或跳过邮箱验证。
fn address_hint(token: &str) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    ["email", "preferred_username"]
        .iter()
        .filter_map(|key| claims[*key].as_str())
        .find(|s| s.contains('@') && !s.chars().any(char::is_whitespace) && !s.contains("#EXT#"))
        .map(str::to_owned)
}

/// 令牌和邮箱地址查询共用代理，禁止跨站重定向。
fn http_client(route: &Route) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder();
    Ok(match route {
        Route::Direct => builder.no_proxy(),
        Route::System => builder,
        Route::Proxy(url) => builder.no_proxy().proxy(reqwest::Proxy::all(url.clone())?),
    }
    .redirect(reqwest::redirect::Policy::none())
    .timeout(Duration::from_secs(25))
    .build()?)
}
/// 使用已有 Gmail 权限获取登录邮箱，不向其他主机转发访问令牌。
async fn google_profile(route: &Route, token: &str) -> Result<String> {
    let mut res = http_client(route)?
        .get("https://gmail.googleapis.com/gmail/v1/users/me/profile?fields=emailAddress")
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    let mut data = vec![];
    while let Some(chunk) = res.chunk().await? {
        ensure!(data.len() + chunk.len() <= 8192, "邮箱资料响应过大");
        data.extend_from_slice(&chunk);
    }
    let value: serde_json::Value = serde_json::from_slice(&data)?;
    Ok(value["emailAddress"]
        .as_str()
        .context("未获取邮箱地址")?
        .to_owned())
}
/// 向指定端点提交令牌交换请求。
async fn exchange(
    endpoint: &str,
    form: String,
    route: &Route,
) -> Result<(Access, Option<String>, Option<String>)> {
    let start = Instant::now();
    let (status, bytes) = post(route, endpoint, form).await?;
    if !(200..300).contains(&status) {
        bail!(diagnostics::response(status, &bytes));
    }
    parse_tokens(start, &bytes)
}
/// 不跟随重定向，限制所有 OAuth 服务响应大小。
async fn post(route: &Route, endpoint: &str, form: String) -> Result<(u16, Zeroizing<Vec<u8>>)> {
    let mut res = http_client(route)?
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|_| anyhow!("无法连接授权服务，请检查网络"))?;
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = res.chunk().await.map_err(|_| anyhow!("无法读取授权响应"))? {
        ensure!(bytes.len() + chunk.len() <= 128 * 1024, "授权响应过大");
        bytes.extend_from_slice(&chunk);
    }
    Ok((res.status().as_u16(), bytes))
}
/// 验证令牌响应。上游响应正文不得作为错误信息输出。
fn parse_tokens(start: Instant, bytes: &[u8]) -> Result<Exchange> {
    let t: Tokens = serde_json::from_slice(bytes).map_err(|_| anyhow!("授权响应缺少必需字段"))?;
    ensure!(
        t.token_type.eq_ignore_ascii_case("bearer")
            && !t.access_token.is_empty()
            && !t.access_token.chars().any(char::is_control)
            && t.expires_in > 0,
        "授权服务返回了无效的令牌"
    );
    let until = start + Duration::from_secs(t.expires_in.min(86400).saturating_sub(90));
    Ok((
        Access {
            token: t.access_token,
            until,
        },
        t.refresh_token.filter(|s| !s.is_empty()),
        t.id_token.as_deref().and_then(address_hint),
    ))
}

/// 按凭据串行执行令牌轮换和移除，其他邮箱可独立操作。
struct Cached {
    /// 绑定到缓存的微软身份，防止管理策略变化后复用授权。
    microsoft: Option<MicrosoftApp>,
    /// 临时令牌绑定的邮箱。
    account: Account,
    /// 缓存的短期认证信息。
    access: Access,
    /// 缓存写入时的失效代次。
    epoch: u64,
}
impl Cached {
    /// 同时检查账号、代次与有效期。
    fn valid(&self, a: &Account, epoch: u64) -> Result<Option<MailAuth>> {
        ensure!(self.account == *a, "OAuth 邮箱或服务器已变更，请重新登录");
        if let Some(app) = self.microsoft {
            Policy::current()?.check(app, false)?;
        }
        Ok((epoch == self.epoch && self.access.until > Instant::now())
            .then(|| MailAuth::Bearer(self.access.token.clone())))
    }
}
/// 每个凭据引用独立持有的缓存槽。
#[derive(Default)]
struct TokenSlot {
    /// 当前有效的授权代次。
    epoch: AtomicU64,
    /// 可复用的访问凭据。
    cached: Mutex<Option<Cached>>,
}
impl TokenSlot {
    /// 使旧令牌及进行中的旧请求失效。
    fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut cached) = self.cached.try_lock() {
            *cached = None;
        }
    }
}
/// 可在并发续期之间共享的缓存槽。
type Slot = Arc<TokenSlot>;
/// 仅在进程内保留的访问令牌索引。
static CACHE: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);
/// 按凭据标识定位独立缓存。
fn slot(id: &str) -> Slot {
    CACHE
        .lock()
        .unwrap()
        .entry(id.to_owned())
        .or_default()
        .clone()
}
/// 清空会话内的短期授权。
pub fn clear_access() {
    // Never block the UI on a provider refresh.
    for s in CACHE.lock().unwrap().values() {
        s.invalidate();
    }
}
/// 作废对应账号的缓存结果。
pub fn invalidate(id: &str) {
    if let Some(s) = CACHE.lock().unwrap().get(id) {
        s.invalidate();
    }
}
/// 移除已解绑的授权记录。
pub fn remove(id: &str) -> Result<()> {
    if !id.starts_with("oauth:") {
        return vault::remove(id);
    }
    let slot = slot(id);
    let mut cached = slot.cached.lock().unwrap();
    *cached = None;
    vault::remove(id)?;
    CACHE.lock().unwrap().remove(id);
    Ok(())
}
/// 恢复与当前账号匹配的授权。
pub fn load(a: &Account, id: &str, route: &Route) -> Result<MailAuth> {
    load_with(a, id, route, vault::load)
}
/// 后台任务可以复用授权，但不触发旧钥匙串迁移。
pub fn load_background(a: &Account, id: &str, route: &Route) -> Result<MailAuth> {
    load_with(a, id, route, vault::load_background)
}
/// 校验邮箱绑定与管理策略，只从本机加密库恢复授权。
fn read_grant(a: &Account, id: &str, read: fn(&Account, &str) -> Result<String>) -> Result<Grant> {
    ensure!(id.starts_with("oauth:"), "未找到原授权");
    let grant: Grant = serde_json::from_str(&Zeroizing::new(read(a, id)?))
        .map_err(|_| anyhow!("授权记录不可用，请重新登录"))?;
    grant.client.provider.check(a)?;
    grant.client.check(false)?;
    Ok(grant)
}

/// 密码和 OAuth 使用相同的访问范围，缓存与轮换规则保持一致。
fn load_with(
    a: &Account,
    id: &str,
    route: &Route,
    read: fn(&Account, &str) -> Result<String>,
) -> Result<MailAuth> {
    if !id.starts_with("oauth:") {
        return read(a, id).map(MailAuth::Password);
    }
    let slot = slot(id);
    let mut cached = slot.cached.lock().unwrap();
    ensure!(vault::available(), "凭据库已锁定");
    let epoch = slot.epoch.load(Ordering::SeqCst);
    if let Some(entry) = cached.as_ref()
        && let Some(auth) = entry.valid(a, epoch)?
    {
        return Ok(auth);
    }
    *cached = None;
    let mut grant = read_grant(a, id, read)?;
    let rotate = vault::rotation(a, id)?;
    let (access, new, _) = grant.client.exchange(
        route,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &grant.refresh),
        ],
    )?;
    if let Some(refresh) = new {
        grant.refresh.zeroize();
        grant.refresh = refresh;
        rotate(serde_json::to_string(&grant)?)?;
    }
    let auth = MailAuth::Bearer(access.token.clone());
    ensure!(vault::available(), "凭据库已锁定");
    ensure!(
        epoch == slot.epoch.load(Ordering::SeqCst),
        "登录会话已变更，请重试"
    );
    *cached = Some(Cached {
        microsoft: grant.client.microsoft()?,
        account: a.clone(),
        access,
        epoch,
    });
    Ok(auth)
}
