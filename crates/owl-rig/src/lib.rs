//! OpenAI 兼容模型适配器。只有交互式请求使用 Rig，固定 Skills 每步仅一次 HTTP 调用。
//! @author Andersen
mod agent;
mod models;
mod prepare;
mod stream;
use anyhow::{Result, anyhow, ensure};
use owl_ai::*;
use reqwest::Url;
use serde_json::Value;
use std::time::{Duration, Instant};

/// 负责模型交互与固定任务请求的后端。
pub struct RigBackend;
impl Backend for RigBackend {
    /// 发现配置端点支持的模型。
    fn models(&self, config: Config, key: Option<String>) -> ModelsFuture {
        Box::pin(models::list(config, key))
    }
    /// 根据用途选择请求和结果处理流程。
    fn execute(&self, request: Input, override_key: Option<String>) -> ResponseFuture {
        let queued = Instant::now();
        let translation = request.kind == Kind::TranslateMail;
        Box::pin(async move {
            let queue_ms = queued.elapsed().as_millis() as u64;
            let mut outcome = dispatch(request, override_key, queued).await;
            if translation && let [log] = outcome.logs.as_mut_slice() {
                log.trace.timing.get_or_insert_default().queue_ms = queue_ms;
                // Includes runtime scheduling, local vault/client setup and SDK overhead.
                // Keep the original transport duration comparable to existing versions.
                log.trace.preparation_ms =
                    Some((queued.elapsed().as_millis() as u64).saturating_sub(log.ms));
            }
            outcome
        })
    }
}
/// 一次调用依赖的连接与计量状态。
#[derive(Clone)]
struct Api {
    /// 预览仅用于无工具的对话，超时和记账仍由原传输层处理。
    preview: Option<tokio::sync::watch::Sender<String>>,
    /// 中止后续传输的信号。
    cancel: Option<tokio::sync::watch::Receiver<bool>>,
    /// 请求预算和用量的记录接口。
    meter: Option<std::sync::Arc<dyn Meter>>,
    /// 经校验的目标端点。
    url: Url,
    /// 仅为本次调用取得的认证材料。
    key: Option<zeroize::Zeroizing<String>>,
    /// 按传输范围选择的连接池。
    client: reqwest::Client,
}

impl Api {
    /// 准备可发送请求的连接上下文。
    async fn connect(
        config: &Config,
        override_key: Option<String>,
        url: Url,
        background: bool,
        mut timing: Option<&mut TranslationTiming>,
    ) -> Result<Self> {
        let interactive = timing.is_some();
        let start = Instant::now();
        let credentials = if let (None, Some(id)) = (&override_key, &config.secret) {
            if let Some(t) = timing.as_deref_mut() {
                t.waiting = Some(SetupWait::Credential);
            }
            let id = id.clone();
            let bound_url = url.to_string();
            Some(
                prepare::worker(interactive.then_some(&prepare::VAULT), move || {
                    let mut record_us = None;
                    let key =
                        owl_security::ai_load_measured(&id, &bound_url, background, &mut record_us)
                            .map(zeroize::Zeroizing::new);
                    (key, start.elapsed().as_millis() as u64, record_us)
                })
                .await?,
            )
        } else {
            None
        };
        let start = Instant::now();
        let client = if interactive && Self::pool(&url).get().is_none() {
            if let Some(t) = timing.as_deref_mut() {
                t.waiting = Some(SetupWait::Client);
            }
            let endpoint = url.clone();
            prepare::worker(Some(&prepare::CLIENT), move || Self::client(&endpoint))
                .await?
                .await
                .map_err(|_| anyhow!("初始化网络连接失败"))?
        } else {
            Self::client(&url)
        };
        if let Some(t) = timing.as_deref_mut() {
            t.client_ms = start.elapsed().as_millis() as u64;
            t.waiting = credentials.is_some().then_some(SetupWait::Credential);
        }
        let key = if let Some(worker) = credentials {
            let (result, elapsed, record_us) = worker.await.map_err(|_| anyhow!("读取密钥失败"))?;
            if let Some(t) = timing {
                t.credential_ms = elapsed;
                t.record_us = record_us;
                t.waiting = None;
            }
            result.map(Some)
        } else {
            Ok(override_key.map(zeroize::Zeroizing::new))
        };
        Ok(Self {
            preview: None,
            meter: None,
            cancel: None,
            url,
            client: client?,
            key: key?,
        })
    }
    /// 根据地址类型复用客户端。
    fn pool(url: &Url) -> &'static std::sync::OnceLock<reqwest::Client> {
        use std::sync::OnceLock;
        /// 本机模型使用的独立连接池。
        static LOCAL: OnceLock<reqwest::Client> = OnceLock::new();
        /// 外部模型使用的连接池。
        static REMOTE: OnceLock<reqwest::Client> = OnceLock::new();
        if Self::local(url) { &LOCAL } else { &REMOTE }
    }
    /// 判断请求是否面向本机。
    fn local(url: &Url) -> bool {
        matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    }
    /// 为当前连接选取传输实例。
    fn client(url: &Url) -> Result<reqwest::Client> {
        // 连接池不保存 Authorization。本机服务和外部 HTTPS 分开，避免本地邮件进入代理。
        let pool = Self::pool(url);
        if pool.get().is_none() {
            let mut builder = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(60));
            if Self::local(url) {
                builder = builder.no_proxy();
            }
            let _ = pool.set(builder.build().map_err(|_| anyhow!("无法初始化网络连接"))?);
        }
        Ok(pool.get().unwrap().clone())
    }
    /// 完成单次请求与结果交换。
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
        let http = Instant::now();
        let answer = if let Some(mut stop) = self.cancel.clone() {
            let cancelled = async move {
                if stop.wait_for(|v| *v).await.is_err() {
                    std::future::pending::<()>().await
                }
            };
            let mut cancel = std::pin::pin!(cancelled);
            let mut sending = std::pin::pin!(self.send(body, log));
            std::future::poll_fn(|cx| {
                if cancel.as_mut().poll(cx).is_ready() {
                    std::task::Poll::Ready(Err(anyhow!("已取消翻译")))
                } else {
                    sending.as_mut().poll(cx)
                }
            })
            .await
        } else {
            self.send(body, log).await
        };
        if let Some(timing) = &mut log.trace.timing {
            timing.http_ms = http.elapsed().as_millis() as u64;
        }
        if let Some(meter) = &self.meter {
            let tokens = log
                .input
                .unwrap_or(0)
                .saturating_add(log.output.unwrap_or(0));
            log.trace.notice = meter.record(log, Some(tokens)).await?;
        }
        answer
    }
    /// 提交已授权的请求内容。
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
            req = req.bearer_auth(key.as_str());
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
        if let Some(tx) = &self.preview
            && res
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| {
                    s.split(';')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .eq_ignore_ascii_case("text/event-stream")
                })
        {
            let mut stream = stream::ChatStream::default();
            while let Some(chunk) = res.chunk().await.map_err(|_| anyhow!("读取响应失败"))? {
                stream.push(&chunk, tx, log)?;
                if stream.done {
                    break;
                }
            }
            let data = stream.finish(log)?;
            return Ok((serde_json::to_vec(&data)?, data));
        }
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

/// 对接模型任务和调用日志。
#[cfg(test)]
async fn call(request: Input, override_key: Option<String>) -> Outcome {
    dispatch(request, override_key, Instant::now()).await
}

/// 执行对应用途的模型请求。
async fn dispatch(mut request: Input, override_key: Option<String>, queued: Instant) -> Outcome {
    let mut logs = Vec::new();
    let start = Instant::now();
    let result: Result<String> = async {
        let k = request.kind;
        let translation = k == Kind::TranslateMail;
        let setup = async {
            let url = request
                .config
                .validate(override_key.is_some() || request.config.secret.is_some())?;
            let background = matches!(
                request.log.trace.source,
                Some(Source::Incoming | Source::Scheduled)
            );
            let timing = translation.then(|| request.log.trace.timing.get_or_insert_default());
            Api::connect(&request.config, override_key, url, background, timing).await
        };
        let mut api = if translation {
            let result =
                prepare::wait(request.cancel.clone(), queued + prepare::LIMIT, setup).await;
            if let Some(t) = request.log.trace.timing.as_mut()
                && (t.record_us.is_some() || matches!(t.waiting, Some(SetupWait::Credential)))
            {
                let status = owl_security::status();
                t.vault_db_ms = Some(status.database_ms);
                t.vault_unlock_ms = Some(status.unlock_ms);
            }
            result.inspect_err(|_| request.log.trace.blocked = true)?
        } else {
            setup.await?
        };
        api.meter = request.meter.take();
        if k == Kind::Chat && request.tool_mail.is_none() {
            api.preview = request.preview.take();
        }
        api.cancel = request.cancel.take();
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
            if single && request.kind != Kind::TranslateMail {
                last.ms = start.elapsed().as_millis() as u64;
            }
        }
    }
    Outcome { result, logs }
}

#[cfg(test)]
mod cancel_tests {
    use super::*;
    /// 取消翻译时禁止新请求且必须完成结算。
    #[test]
    fn cancelled_translation_does_not_dispatch_or_skip_settlement() {
        use std::sync::{Arc, Mutex};
        /// 追踪预算调用的测试替身。
        #[derive(Default)]
        struct Observer(Mutex<Vec<Option<u64>>>);
        impl Meter for Observer {
            /// 捕获计量事件以供断言。
            fn record(&self, _: &Log, usage: Option<u64>) -> Receipt {
                self.0.lock().unwrap().push(usage);
                Box::pin(async { Ok(String::new()) })
            }
        }
        let meter = Arc::new(Observer::default());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut key = Config::preset(4);
            key.endpoint = "http://127.0.0.1:1/v1".into();
            key.model = "offline".into();
            let mut api = Api::connect(
                &key,
                Some("unused".into()),
                key.validate(true).unwrap(),
                false,
                None,
            )
            .await
            .unwrap();
            api.meter = Some(meter.clone());
            let mut req = key.test_request().unwrap();
            let sender = req.cancellation();
            sender.send(true).unwrap();
            let mut input = req.into_input();
            api.cancel = input.cancel;
            input.log.task = Kind::TranslateMail.label().into();
            let error = api.exchange("{}", &mut input.log).await.unwrap_err();
            assert_eq!(error.to_string(), "已取消翻译");
            assert_eq!(*meter.0.lock().unwrap(), [None, Some(0)]);
        });
    }
}
