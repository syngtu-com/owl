//! OpenAI 兼容模型适配器。只有交互式请求使用 Rig，固定 Skills 每步仅一次 HTTP 调用。
mod agent;
mod models;
use anyhow::{Result, anyhow, ensure};
use owl_ai::*;
use reqwest::Url;
use serde_json::Value;
use std::time::{Duration, Instant};

pub struct RigBackend;
impl Backend for RigBackend {
    fn models(&self, config: Config, key: Option<String>) -> ModelsFuture {
        Box::pin(models::list(config, key))
    }
    fn execute(&self, request: Input, override_key: Option<String>) -> ResponseFuture {
        Box::pin(call(request, override_key))
    }
}
#[derive(Clone)]
struct Api {
    meter: Option<std::sync::Arc<dyn Meter>>,
    url: Url,
    key: Option<String>,
    client: reqwest::Client,
}

impl Drop for Api {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.key.zeroize();
    }
}
impl Api {
    async fn new(config: &Config, override_key: Option<String>) -> Result<Self> {
        let url = config.validate(override_key.is_some() || config.secret.is_some())?;
        Self::connect(config, override_key, url).await
    }
    async fn connect(config: &Config, override_key: Option<String>, url: Url) -> Result<Self> {
        let key = if let Some(value) = override_key {
            Some(value)
        } else if let Some(id) = config.secret.clone() {
            let bound_url = url.to_string();
            Some(
                tokio::task::spawn_blocking(move || owl_security::ai_load(&id, &bound_url))
                    .await
                    .map_err(|_| anyhow!("读取密钥失败"))??,
            )
        } else {
            None
        };
        // 连接池不保存 Authorization。本机服务和外部 HTTPS 分开，避免本地邮件进入代理。
        use std::sync::OnceLock;
        static LOCAL: OnceLock<reqwest::Client> = OnceLock::new();
        static REMOTE: OnceLock<reqwest::Client> = OnceLock::new();
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        let pool = if local { &LOCAL } else { &REMOTE };
        if pool.get().is_none() {
            let mut builder = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(60));
            if local {
                builder = builder.no_proxy();
            }
            let _ = pool.set(builder.build().map_err(|_| anyhow!("无法初始化网络连接"))?);
        }
        Ok(Self {
            meter: None,
            url,
            key,
            client: pool.get().unwrap().clone(),
        })
    }

    async fn exchange(
        &self,
        body: impl Into<reqwest::Body>,
        log: &mut Log,
    ) -> Result<(Vec<u8>, Value)> {
        log.time = chrono::Local::now().timestamp();
        if let Some(meter) = &self.meter {
            match meter.record(log, None).await {
                Ok(msg) => log.trace.notice = msg,
                Err(e) => {
                    log.trace.blocked = true;
                    return Err(e);
                }
            }
        }
        let answer = self.send(body, log).await;
        if let Some(meter) = &self.meter {
            let tokens = log
                .input
                .unwrap_or(0)
                .saturating_add(log.output.unwrap_or(0));
            log.trace.notice = meter.record(log, Some(tokens)).await?;
        }
        answer
    }
    async fn send(
        &self,
        body: impl Into<reqwest::Body>,
        log: &mut Log,
    ) -> Result<(Vec<u8>, Value)> {
        let mut req = self
            .client
            .post(self.url.clone())
            .header("content-type", "application/json")
            .body(body);
        if let Some(key) = &self.key {
            req = req.bearer_auth(key);
        }
        let mut res = req.send().await.map_err(|e| {
            if e.is_connect() && !e.is_timeout() {
                anyhow!(Retryable("连接失败，请检查 API 地址与网络".into()))
            } else if e.is_timeout() {
                anyhow!("请求超时")
            } else {
                anyhow!("连接失败，请检查 API 地址与网络")
            }
        })?;
        if matches!(res.status().as_u16(), 429 | 503) && !res.headers().contains_key("retry-after")
        {
            return Err(anyhow!(Retryable(format!(
                "API 返回 HTTP {}",
                res.status().as_u16()
            ))));
        }
        ensure!(
            res.status().is_success(),
            "API 返回 HTTP {}",
            res.status().as_u16()
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| anyhow!("读取响应失败"))? {
            ensure!(bytes.len() + chunk.len() <= 2 * 1024 * 1024, "模型响应过大");
            bytes.extend_from_slice(&chunk);
        }
        let data: Value =
            serde_json::from_slice(&bytes).map_err(|_| anyhow!("响应不是有效的 JSON"))?;
        log.input = data["usage"]["prompt_tokens"].as_u64();
        log.output = data["usage"]["completion_tokens"].as_u64();
        Ok((bytes, data))
    }
}

async fn call(mut request: Input, override_key: Option<String>) -> Outcome {
    let mut logs = Vec::new();
    let start = Instant::now();
    let result: Result<String> = async {
        let mut api = Api::new(&request.config, override_key).await?;
        api.meter = request.meter.take();
        let k = request.kind;
        let answer = if matches!(
            k,
            Kind::Chat | Kind::Reply | Kind::Summary | Kind::TranslateMail | Kind::Tasks
        ) {
            agent::run(api, &mut request, &mut logs).await?
        } else {
            logs.push(request.log.clone());
            let (_, data) = api
                .exchange(serde_json::to_vec(&request.body)?, &mut logs[0])
                .await?;
            logs[0].ms = start.elapsed().as_millis() as u64;
            data["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        ensure!(
            !answer.is_empty() && answer.len() <= 100_000,
            "未返回可用文本，请检查模型兼容性"
        );
        match k {
            Kind::Threat => {
                owl_ai::threat(&answer)?;
            }
            Kind::Spam => {
                classify(&answer)?;
            }
            Kind::Prioritize => {
                owl_tasks::quadrant(&answer)?;
            }
            Kind::Tasks | Kind::AutoTasks => {
                owl_tasks::parse_proposals(&answer)?;
            }
            _ => {}
        }
        Ok(answer)
    }
    .await;
    if logs.is_empty() {
        logs.push(request.log.clone());
    }
    if let Err(err) = &result {
        let single = logs.len() == 1;
        if let Some(last) = logs.last_mut() {
            last.error = Some(err.to_string());
            if single {
                last.ms = start.elapsed().as_millis() as u64;
            }
        }
    }
    Outcome { result, logs }
}
