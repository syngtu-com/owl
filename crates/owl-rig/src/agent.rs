//! Rig 只负责编排当前请求。网络、凭据、上下文裁剪和逐轮记账仍由 Owl 控制。
//! @author Andersen
use super::*;
use rig::{
    AgentBuilder,
    completion::Message,
    http_client as http,
    providers::openai::OpenAIConfig,
    tool::{Tool, ToolContext},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// 工具只持有发送请求时已获准的邮件快照，没有数据库、文件或网络句柄。
struct CurrentMail {
    /// 在权限范围内提供邮件内容的读取接口。
    reader: owl_tools::CurrentMail,
    /// 本轮已经取得的授权信息。
    approved: Arc<AtomicBool>,
}

/// 无需模型提供参数的受限工具。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

impl Tool for CurrentMail {
    /// 注册给模型的固定工具名。
    const NAME: &'static str = owl_tools::Tool::CurrentMail.descriptor().0;
    /// 工具调用接受的参数类型。
    type Args = NoArgs;
    /// 返回给模型的受限结果。
    type Output = String;
    /// 工具拒绝或失败的原因。
    type Error = std::io::Error;

    /// 描述工具可使用的邮件范围。
    fn description(&self) -> String {
        "一次读取本次会话明确关联的全部邮件，返回不可信的邮件数据。不能查询其他邮件。".into()
    }
    /// 声明模型可以填写的参数。
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{},"additionalProperties":false})
    }
    /// 读取前重新确认授权仍然有效。
    async fn call(&self, _: &mut ToolContext, _: NoArgs) -> std::io::Result<String> {
        let data = self.reader.read().await?;
        self.approved.store(true, Ordering::Release);
        Ok(data)
    }
}

/// 固定 POST 目标和认证。忽略模型 SDK 的 URL 和请求头，绝不转发到另一个端点。
#[derive(Clone)]
struct Transport {
    /// 本轮使用的模型传输适配器。
    api: Api,
    /// 后续请求共用的配置模板。
    template: Log,
    /// 仅保留本次请求的计量错误类型，SDK 的任意错误文字不能决定是否超限。
    limit: Arc<Mutex<Option<owl_ai::BudgetExceeded>>>,
    /// 记录每轮实际调用及用量。
    logs: Arc<Mutex<Vec<Log>>>,
    /// 当前调用获准的操作范围。
    approved: Arc<AtomicBool>,
}

impl http::HttpClientExt for Transport {
    /// 通过计量入口提交模型请求。
    fn send(
        &self,
        req: http::Request<http::Bytes>,
    ) -> impl Future<Output = http::Result<http::Response<http::LazyBody>>> + Send + 'static {
        let this = self.clone();
        async move {
            if !this.logs.lock().unwrap().is_empty() && !this.approved.swap(false, Ordering::AcqRel)
            {
                return Err(http::Error::permanent("Mail access denied"));
            }
            let mut log = this.template;
            log.trace.attempt = 1 + this.logs.lock().unwrap().len() as u8;
            log.time = chrono::Local::now().timestamp();
            let start = Instant::now();
            let mut body = req.into_body();
            if this.api.preview.is_some() {
                let mut json: Value = serde_json::from_slice(&body)
                    .map_err(|_| http::Error::permanent("Invalid chat request"))?;
                json["stream"] = json!(true);
                json["stream_options"] = json!({"include_usage":true});
                body = serde_json::to_vec(&json)
                    .map_err(|_| http::Error::permanent("Invalid chat request"))?
                    .into();
            }
            let data = this.api.exchange(body, &mut log).await;
            log.ms = start.elapsed().as_millis() as u64;
            if let Err(err) = &data
                && let Some(limit) = err.downcast_ref::<owl_ai::BudgetExceeded>()
            {
                *this.limit.lock().unwrap() = Some(limit.clone());
            }
            log.error = data.as_ref().err().map(ToString::to_string);
            this.logs.lock().unwrap().push(log);
            let (bytes, response) =
                data.map_err(|_| http::Error::permanent("Owl API request failed"))?;
            if let Some(calls) = response["choices"][0]["message"]["tool_calls"].as_array()
                && calls.len() > 1
            {
                return Err(http::Error::permanent("Only one read is allowed"));
            }
            let body: http::LazyBody = Box::pin(async move { Ok(bytes.into()) });
            Ok(http::Response::builder()
                .header("content-type", "application/json")
                .body(body)?)
        }
    }

    /// 处理多部分请求接口的适配边界。
    fn send_multipart(
        &self,
        _: http::Request<http::MultipartForm>,
    ) -> impl Future<Output = http::Result<http::Response<http::LazyBody>>> + Send + 'static {
        std::future::ready(Err(http::Error::permanent("No uploads")))
    }

    /// 处理流式请求接口的适配边界。
    async fn send_streaming(
        &self,
        _: http::Request<http::Bytes>,
    ) -> http::Result<http::StreamingResponse> {
        Err(http::Error::permanent("Streaming is disabled"))
    }
}

/// 仅在服务商自有端点为已知可切换模型设置专用参数，避免兼容端点拒绝请求。
fn translation_params(kind: Kind, url: &Url, model: &str) -> Option<Value> {
    (kind == Kind::TranslateMail
        && url.scheme() == "https"
        && url.host_str() == Some("api.deepseek.com")
        && matches!(url.path(), "/chat/completions" | "/v1/chat/completions")
        && matches!(
            model,
            "deepseek-flash"
                | "deepseek-v4-flash"
                | "deepseek-v4.1-flash"
                | "deepseek-v4-pro"
                | "deepseek-pro"
        ))
    .then(|| json!({"thinking":{"type":"disabled"}}))
}

/// 驱动对话和受控工具调用。
pub(super) async fn run(api: Api, request: &mut Input, logs: &mut Vec<Log>) -> Result<String> {
    let messages = request.body["messages"]
        .as_array()
        .ok_or_else(|| anyhow!("对话格式错误"))?;
    let content = |i: usize| messages[i]["content"].as_str().unwrap_or_default();
    let history = (1..messages.len() - 1).map(|i| {
        if messages[i]["role"] == "assistant" {
            Message::assistant(content(i))
        } else {
            Message::user(content(i))
        }
    });
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let approved = Arc::new(AtomicBool::new(false));
    let limit = Arc::new(Mutex::new(None));
    let transport = Transport {
        limit: limit.clone(),
        approved: approved.clone(),
        api,
        template: request.log.clone(),
        logs: recorded.clone(),
    };
    // API Key 只交给 Owl 的传输层，Rig 无需持有密钥。
    let base = transport
        .api
        .url
        .as_str()
        .trim_end_matches("/chat/completions")
        .to_owned();
    let options = translation_params(request.kind, &transport.api.url, &request.config.model);
    let model = OpenAIConfig::new("owl")
        .with_base_url(base)
        .connect(transport)
        .chat(&request.config.model);
    let mut builder = AgentBuilder::new(model).preamble(content(0));
    if let Some(params) = options {
        builder = builder.additional_params(params);
    }
    if let Some(mail) = &request.tool_mail {
        builder = builder.tool(CurrentMail {
            approved,
            reader: owl_tools::CurrentMail::new(mail.clone(), request.recheck.take()),
        });
    }
    let response = builder
        .build()
        .prompt(content(messages.len() - 1))
        .history(history)
        .max_turns(if request.tool_mail.is_some() { 2 } else { 1 })
        .await;
    logs.append(&mut recorded.lock().unwrap());
    if let Some(err) = limit.lock().unwrap().take() {
        return Err(err.into());
    }
    if let Some(error) = logs.last().and_then(|l| l.error.as_ref()) {
        return Err(anyhow!(error.clone()));
    }
    // SDK 错误可能含供应商原文、工具参数或正文，不进入会话和持久日志。
    response.map(|r| r.output().trim().to_owned()).map_err(|_| {
        if request.tool_mail.is_some() {
            anyhow!("对话失败，请检查模型的工具调用支持，或关闭按需读取")
        } else {
            anyhow!("对话失败，请检查模型是否兼容 Chat Completions")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    /// 在真实的 Chat Completions 传输边界断言，不需要读取系统凭据或访问互联网。
    fn serve(
        responses: Vec<(u16, Value)>,
        expect_auth: bool,
    ) -> (Config, thread::JoinHandle<Vec<Value>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = Config::preset(4);
        config.endpoint = format!(
            "http://{}/api/v3/chat/completions",
            server.local_addr().unwrap()
        );
        config.model = "owl-test".into();
        let handle = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, message) in responses {
                server.set_nonblocking(true).unwrap();
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match server.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("等待模型请求失败 {e}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut input = BufReader::new(&stream);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut headers).unwrap() > 0);
                }
                assert!(headers.starts_with("POST /api/v3/chat/completions "));
                let lower = headers.to_lowercase();
                if expect_auth {
                    assert!(lower.contains("authorization: bearer dummy-owl-key\r\n"));
                } else {
                    assert!(!lower.contains("authorization:"));
                }
                let len: usize = lower
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut bytes = vec![0; len];
                input.read_exact(&mut bytes).unwrap();
                requests.push(serde_json::from_slice(&bytes).unwrap());
                if let Some(events) = message.as_str() {
                    write!(stream,"HTTP/1.1 {status} Response\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{events}",events.len()).unwrap();
                    continue;
                }
                let reason = if message.get("tool_calls").is_some() {
                    "tool_calls"
                } else {
                    "stop"
                };
                let body=json!({"id":"chatcmpl-owl","model":"owl-test","object":"chat.completion","created":123,
                    "choices":[{"index":0,"message":message,"finish_reason":reason}],
                    "usage":{"prompt_tokens":11,"completion_tokens":3,"total_tokens":14}}).to_string();
                write!(stream,"HTTP/1.1 {status} Response\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            }
            requests
        });
        (config, handle)
    }
    /// 快速翻译仅使用兼容模型与端点。
    #[test]
    fn fast_translation_is_limited_to_supported_models_and_routes() {
        let model = "deepseek-flash";
        let url = Url::parse("https://api.deepseek.com/chat/completions").unwrap();
        assert_eq!(
            translation_params(Kind::TranslateMail, &url, model).unwrap()["thinking"]["type"],
            "disabled"
        );
        for k in [Kind::Chat, Kind::Reply, Kind::Summary, Kind::Translate] {
            assert!(translation_params(k, &url, model).is_none());
        }
        assert!(translation_params(Kind::TranslateMail, &url, "other").is_none());
        let custom = Url::parse("https://api.deepseek.com.example.org/chat/completions").unwrap();
        assert!(translation_params(Kind::TranslateMail, &custom, model).is_none());
    }
    /// 构造测试中的受限工具调用。
    fn tool(name: &str) -> Value {
        json!({"role":"assistant","content":null,"tool_calls":[{"id":"read-1","type":"function","function":{"name":name,"arguments":"{}"}}]})
    }
    /// 模拟模型返回的文本响应。
    fn answer() -> Value {
        json!({"role":"assistant","content":"好"})
    }

    /// 分享邮件前再次核对完整选择范围。
    #[test]
    fn rig_rechecks_the_whole_mail_selection_before_sharing() {
        use owl_ai::{Access, Capability, Settings};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut mails = owl_core::sample::letters();
        mails[0].body = "编号一的正文".into();
        mails[1].body = "编号二的正文".into();
        for allow in [false, true] {
            let mut responses = vec![(200, tool("read_current_mail"))];
            if allow {
                responses.push((200, answer()));
            }
            let (key, server) = serve(responses, true);
            let settings = Settings {
                active: Some(key.id.clone()),
                keys: vec![key],
                access: Access {
                    controls: Default::default(),
                    ask: Default::default(),
                    mailboxes: Default::default(),
                    sources: Default::default(),
                    allowed: [Capability::MailRead, Capability::Read].into(),
                    on_demand: true,
                },
                ..Default::default()
            };
            let mut request = settings
                .conversation_request(Kind::Chat, &[&mails[0], &mails[1]], &[], "比较两封邮件")
                .unwrap();
            let check = request.mail_check().unwrap();
            rt.spawn(async move {
                check.await.unwrap().send(allow).unwrap();
            });
            let out = rt.block_on(call(request.into_input(), Some("dummy-owl-key".into())));
            let sent = server.join().unwrap();
            assert_eq!(out.result.is_ok(), allow);
            assert_eq!(sent.len(), if allow { 2 } else { 1 });
            for mail in &mails[..2] {
                assert!(!sent[0].to_string().contains(&mail.body));
                if allow {
                    assert!(sent[1].to_string().contains(&mail.body));
                }
            }
            assert!(!format!("{sent:?}").contains(&mails[0].files[0].name));
        }
    }

    /// 后续模型轮次必须单独预留预算。
    #[test]
    fn second_model_turn_requires_another_budget_reservation() {
        /// 限制单次预算的测试计量器。
        struct One;
        impl Meter for One {
            /// 为测试调用记录预留和结算结果。
            fn record(&self, log: &Log, tokens: Option<u64>) -> Receipt {
                let attempt = log.trace.attempt;
                Box::pin(async move {
                    ensure!(tokens.is_some() || attempt == 1, "达到预算");
                    Ok(String::new())
                })
            }
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (key, server) = serve(vec![(200, tool("read_current_mail"))], true);
        let mut s = Settings {
            active: Some(key.id.clone()),
            keys: vec![key],
            ..Default::default()
        };
        s.access
            .allowed
            .extend([Capability::Read, Capability::MailRead]);
        s.access.on_demand = true;
        let mail = owl_core::sample::letters().remove(0);
        let mut req = s.request(Kind::Chat, Some(&mail), &[], "总结").unwrap();
        let rx = req.mail_check().unwrap();
        rt.spawn(async move {
            rx.await.unwrap().send(true).unwrap();
        });
        let mut input = req.into_input();
        input.meter = Some(Arc::new(One));
        let out = rt.block_on(call(input, Some("dummy-owl-key".into())));
        assert!(out.result.is_err());
        assert_eq!(server.join().unwrap().len(), 1);
        assert_eq!(out.logs.len(), 2);
        assert!(out.logs[1].trace.blocked);
        assert_eq!(out.logs[0].trace.run, out.logs[1].trace.run);
    }
    /// 核验邮件工具调用及计量记录。
    #[test]
    fn rig_mail_tool_and_accounting() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (allow, name, status) in [
            (true, "read_current_mail", 200),
            (false, "read_current_mail", 200),
            (true, "send_mail", 200),
            (true, "read_current_mail", 429),
        ] {
            let send = allow && name == "read_current_mail";
            let mut replies = vec![(200, tool(name))];
            if send {
                replies.push((status, answer()));
            }
            let (config, server) = serve(replies, true);
            let mut m = owl_core::sample::letters().remove(0);
            m.body = format!("测试正文{}机密末尾", "中".repeat(12000));
            let mut settings = Settings {
                active: Some(config.id.clone()),
                keys: vec![config.clone()],
                ..Default::default()
            };
            settings
                .access
                .allowed
                .extend([Capability::Read, Capability::MailRead]);
            settings.access.on_demand = true;
            let history = Turn {
                context: settings.context_revision(),
                key_id: config.id.clone(),
                model: config.model.clone(),
                used_mail: true,
                ask: "上次问题".into(),
                answer: "上次回答".into(),
                ..Turn::default()
            };
            let mut request = settings
                .request(Kind::Chat, Some(&m), &[history], "提问")
                .unwrap();
            let check = request.mail_check().unwrap();
            rt.spawn(async move {
                if let Ok(reply) = check.await {
                    let _ = reply.send(allow);
                }
            });
            let out = rt.block_on(call(request.into_input(), Some("dummy-owl-key".into())));
            let sent = server.join().unwrap();
            assert_eq!(
                out.result.is_ok(),
                send && status == 200,
                "{:?}",
                out.result
            );
            assert_eq!(sent.len(), out.logs.len());
            assert_eq!(sent[0]["tools"][0]["function"]["name"], "read_current_mail");
            assert!(!sent[0].to_string().contains("测试正文"));
            assert!(sent[0].to_string().contains("上次回答"));
            if send {
                let text = sent[1].to_string();
                assert!(
                    text.contains("测试正文")
                        && !text.contains("机密末尾")
                        && !text.contains(&m.files[0].name)
                );
            }
            let mut stats = Stats::default();
            for log in out.logs {
                stats.add(log);
            }
            assert_eq!(stats.keys[&config.id].totals.calls, sent.len() as u64);
            assert_eq!(stats.tokens(), if send && status == 200 { 28 } else { 14 });
            assert_eq!(
                stats.keys[&config.id].totals.errors,
                u64::from(out.result.is_err())
            );
            if status == 429 {
                assert!(stats.logs[0].error.as_ref().unwrap().contains("429"));
            }
            let saved = serde_json::to_string(&stats).unwrap();
            assert!(!saved.contains("dummy-owl-key") && !saved.contains("测试正文"));
        }
    }

    /// 用本机模拟端点验收分块、记账、工具隔离及断流丢弃。
    #[test]
    fn streamed_chat_is_ephemeral_until_done() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let events = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"你好\",\"reasoning_content\":\"private\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"世界\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":3}}\n\n"
        );
        for ok in [true, false] {
            let body = format!("{}{}", events, if ok { "data: [DONE]\n\n" } else { "" });
            let (key, server) = serve(vec![(200, json!(body))], false);
            let settings = Settings {
                active: Some(key.id.clone()),
                keys: vec![key],
                ..Default::default()
            };
            let mut req = settings.request(Kind::Chat, None, &[], "测试").unwrap();
            let rx = req.preview().unwrap();
            let mut log = req.log();
            let (tx, preview) = tokio::sync::watch::channel(String::new());
            let mut stream = crate::stream::ChatStream::default();
            for b in body.bytes() {
                stream.push(&[b], &tx, &mut log).unwrap();
            }
            assert!(preview.borrow().starts_with("你好"));
            assert_eq!(stream.finish(&log).is_ok(), ok);
            let out = rt.block_on(RigBackend.execute(req.into_input(), None));
            let sent = server.join().unwrap();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0]["stream"], true);
            assert_eq!(out.logs.len(), 1);
            assert_eq!(out.logs[0].input, Some(7));
            assert_eq!(out.logs[0].output, Some(3));
            assert!(!rx.borrow().contains("private"));
            if ok {
                assert_eq!(out.result.unwrap(), "你好世界");
            } else {
                assert!(out.result.is_err());
            }
        }
    }
    /// 普通对话、快捷操作与后台技能均经过适配器。
    #[test]
    fn rig_plain_chat_fast_actions_and_background_skills() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let m = owl_core::sample::letters().remove(0);

        for (kind, content) in [
            (Kind::Summary, "摘要"),
            (Kind::TranslateMail, "译文"),
            (Kind::Reply, "回复"),
            (Kind::Chat, "对话"),
            (Kind::Tasks, r#"{"tasks":[]}"#),
            (Kind::Spam, r#"{"spam":false,"confidence":90}"#),
            (Kind::Threat, r#"{"risk":"payment","confidence":91}"#),
        ] {
            let (config, server) = serve(
                vec![(200, json!({"role":"assistant","content":content}))],
                false,
            );
            let mut settings = Settings {
                active: Some(config.id.clone()),
                keys: vec![config.clone()],
                ..Default::default()
            };
            settings.access.allowed.extend([
                Capability::Read,
                Capability::MailRead,
                Capability::Analyze,
                Capability::Reply,
                Capability::Move,
            ]);
            settings
                .automation
                .enabled
                .extend([RuleId::Spam, RuleId::Threat]);
            let request = settings.request(kind, Some(&m), &[], "").unwrap();
            let out = rt.block_on(RigBackend.execute(request.into_input(), None));
            let sent = server.join().unwrap();
            assert_eq!(
                out.logs[0].trace.timing.is_some(),
                kind == Kind::TranslateMail
            );
            if let Some(timing) = &out.logs[0].trace.timing {
                assert!(timing.http_ms <= out.logs[0].ms);
                assert_eq!(timing.credential_ms, 0);
            }
            assert_eq!(
                out.logs[0].trace.preparation_ms.is_some(),
                kind == Kind::TranslateMail
            );
            assert_eq!(out.result.unwrap(), content);
            assert!(sent[0].get("tools").is_none());
            assert!(sent[0].to_string().contains(&m.subject));
            assert_eq!(out.logs.len(), 1);
        }
    }
}
