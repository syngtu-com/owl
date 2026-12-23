//! Desktop OAuth 2.0. Only a loopback authorization code and a PKCE verifier
//! reach the token endpoint. The IMAP/SMTP adapters receive access tokens only.
mod callback;
#[cfg(test)]
mod tests;
use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use owl_core::model::{Account, MailAuth, MailProvider};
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

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Provider {
    Google,
    Microsoft,
}
impl Provider {
    pub fn from_preset(p: MailProvider) -> Option<Self> {
        match p.id {
            "gmail" => Some(Self::Google),
            "outlook" => Some(Self::Microsoft),
            _ => None,
        }
    }
    pub fn preset(self) -> MailProvider {
        MailProvider::by_id(match self {
            Self::Google => "gmail",
            Self::Microsoft => "outlook",
        })
        .unwrap()
    }
    pub fn client_id(self) -> String {
        match self {
            Self::Google => setting("OWL_GOOGLE_CLIENT_ID", option_env!("OWL_GOOGLE_CLIENT_ID")),
            Self::Microsoft => setting(
                "OWL_MICROSOFT_CLIENT_ID",
                option_env!("OWL_MICROSOFT_CLIENT_ID"),
            ),
        }
    }
    fn check(self, a: &Account) -> Result<()> {
        let preset = self.preset();
        ensure!(
            !a.email.is_empty()
                && a.imap == preset.imap
                && a.smtp == preset.smtp
                && !a.email.chars().any(char::is_control),
            "OAuth 登录仅允许使用服务商预设地址"
        );
        Ok(())
    }
    fn endpoints(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Google => (
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://oauth2.googleapis.com/token",
                "https://mail.google.com/",
            ),
            Self::Microsoft => (
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send",
            ),
        }
    }
}
fn setting(name: &str, baked: Option<&str>) -> String {
    std::env::var(name)
        .ok()
        .or_else(|| baked.map(str::to_owned))
        .unwrap_or_default()
        .trim()
        .to_owned()
}
#[derive(Serialize, Deserialize)]
struct Client {
    provider: Provider,
    id: String,
    secret: String,
}
#[derive(Serialize, Deserialize)]
struct Grant {
    client: Client,
    refresh: String,
}
struct Access {
    token: String,
    until: Instant,
}
impl Drop for Access {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}
impl Drop for Grant {
    fn drop(&mut self) {
        self.refresh.zeroize();
        self.client.secret.zeroize();
    }
}

pub struct Authorized {
    account: Account,
    grant: Grant,
    access: Access,
}
impl Authorized {
    pub fn auth(&self, account: &Account) -> Result<MailAuth> {
        ensure!(account == &self.account, "授权账号不一致");
        Ok(MailAuth::Bearer(self.access.token.clone()))
    }
    pub fn save(&self, account: &Account) -> Result<String> {
        ensure!(account == &self.account, "授权账号不一致");
        self.grant.client.provider.check(account)?;
        let id = format!("oauth:{}", Uuid::new_v4());
        vault::write_oauth(account, &id, serde_json::to_string(&self.grant)?)?;
        let slot = slot(&id);
        if vault::available() {
            *slot.cached.lock().unwrap() = Some(Cached {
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
pub struct Flow {
    account: Account,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    client: Client,
    pub url: Url,
}
fn random() -> String {
    // Two independent v4 UUIDs supply 244 bits of OS randomness.
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(16) {
        chunk.copy_from_slice(Uuid::new_v4().as_bytes());
    }
    URL_SAFE_NO_PAD.encode(bytes)
}
fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

impl Flow {
    pub fn start(provider: Provider, a: &Account, id: String, mut secret: String) -> Result<Self> {
        provider.check(a)?;
        ensure!(!id.is_empty(), "请先配置 OAuth 桌面应用的客户端 ID");
        match provider {
            Provider::Google => {
                ensure!(
                    id.ends_with(".apps.googleusercontent.com")
                        && !id.contains(char::is_whitespace),
                    "请使用 Google 桌面应用的客户端 ID"
                );
                if secret.is_empty() && id == provider.client_id() {
                    secret = setting(
                        "OWL_GOOGLE_CLIENT_SECRET",
                        option_env!("OWL_GOOGLE_CLIENT_SECRET"),
                    );
                }
            }
            Provider::Microsoft => {
                ensure!(
                    Uuid::parse_str(&id).is_ok(),
                    "请使用微软应用注册中的应用程序 ID"
                );
                secret.clear();
            }
        }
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
        let (authorize, _, scope) = provider.endpoints();
        let mut url = Url::parse(authorize)?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", scope),
            ("state", &state),
            ("code_challenge", &challenge(&verifier)),
            ("code_challenge_method", "S256"),
            ("login_hint", &a.email),
        ]);
        if provider == Provider::Google {
            url.query_pairs_mut()
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent select_account");
        } else {
            url.query_pairs_mut().append_pair("response_mode", "query");
        }
        Ok(Self {
            account: a.clone(),
            listener,
            redirect,
            state,
            verifier,
            client: Client {
                provider,
                id,
                secret,
            },
            url,
        })
    }
    /// Run on a blocking worker. Do not persist anything until IMAP verifies the account.
    pub fn finish(self, stop: &AtomicBool) -> Result<Authorized> {
        let code = callback::wait(&self.listener, &self.state, &self.redirect, stop)?;
        ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
        let (access, refresh) = self.client.exchange(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &self.redirect),
            ("code_verifier", &self.verifier),
        ])?;
        let refresh = refresh.context("未取得离线授权，请撤销原授权后重新登录")?;
        Ok(Authorized {
            account: self.account,
            grant: Grant {
                client: self.client,
                refresh,
            },
            access,
        })
    }
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    token_type: String,
}
impl Client {
    fn exchange(&self, params: &[(&str, &str)]) -> Result<(Access, Option<String>)> {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", &self.id);
        if !self.secret.is_empty() {
            form.append_pair("client_secret", &self.secret);
        }
        for &(k, v) in params {
            form.append_pair(k, v);
        }
        tokio::runtime::Handle::current()
            .block_on(exchange(self.provider.endpoints().1, form.finish()))
    }
}
async fn exchange(endpoint: &str, form: String) -> Result<(Access, Option<String>)> {
    let start = Instant::now();
    let mut res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(25))
        .build()?
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|_| anyhow!("无法连接授权服务，请检查网络"))?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| anyhow!("无法读取授权响应"))? {
        ensure!(bytes.len() + chunk.len() <= 128 * 1024, "授权响应过大");
        bytes.extend_from_slice(&chunk);
    }
    if !res.status().is_success() {
        let data = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        match data["error"].as_str() {
            Some("invalid_grant" | "interaction_required") => {
                bail!("登录已失效，请在邮箱管理中重新授权")
            }
            Some("invalid_client" | "unauthorized_client") => {
                bail!("应用注册信息无效，请核对桌面客户端 ID、回调地址和客户端密钥")
            }
            _ => bail!(
                "授权服务返回 HTTP {}，请检查应用配置、账号权限或稍后重试",
                res.status().as_u16()
            ),
        }
    }
    let t: Tokens = serde_json::from_slice(&bytes).map_err(|_| anyhow!("授权响应缺少必需字段"))?;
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
    ))
}

// Serialize rotation and removal per credential, never across different mailboxes.
struct Cached {
    account: Account,
    access: Access,
    epoch: u64,
}
impl Cached {
    fn valid(&self, a: &Account, epoch: u64) -> Result<Option<MailAuth>> {
        ensure!(self.account == *a, "OAuth 邮箱或服务器已变更，请重新登录");
        Ok((epoch == self.epoch && self.access.until > Instant::now())
            .then(|| MailAuth::Bearer(self.access.token.clone())))
    }
}
#[derive(Default)]
struct TokenSlot {
    epoch: AtomicU64,
    cached: Mutex<Option<Cached>>,
}
impl TokenSlot {
    fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut cached) = self.cached.try_lock() {
            *cached = None;
        }
    }
}
type Slot = Arc<TokenSlot>;
static CACHE: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);
fn slot(id: &str) -> Slot {
    CACHE
        .lock()
        .unwrap()
        .entry(id.to_owned())
        .or_default()
        .clone()
}
pub fn clear_access() {
    // Never block the UI on a provider refresh.
    for s in CACHE.lock().unwrap().values() {
        s.invalidate();
    }
}
pub fn invalidate(id: &str) {
    if let Some(s) = CACHE.lock().unwrap().get(id) {
        s.invalidate();
    }
}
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
pub fn load(a: &Account, id: &str) -> Result<MailAuth> {
    if !id.starts_with("oauth:") {
        return vault::load(a, id).map(MailAuth::Password);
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
    let mut grant: Grant = serde_json::from_str(&Zeroizing::new(vault::load(a, id)?))
        .map_err(|_| anyhow!("授权记录不可用，请重新登录"))?;
    grant.client.provider.check(a)?;
    let rotate = vault::rotation(a, id)?;
    let (access, new) = grant.client.exchange(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &grant.refresh),
    ])?;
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
        account: a.clone(),
        access,
        epoch,
    });
    Ok(auth)
}
