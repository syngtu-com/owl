//! 将受限的 OpenAI 文本事件还原成原适配器使用的完整响应。仅供无工具对话使用。
//! @author Andersen
use super::*;
use serde_json::json;
use tokio::sync::watch;
/// 同一请求只持有当前行、累计文字和结束信息。
#[derive(Default)]
pub(super) struct ChatStream {
    /// 已接收字节数，包含注释和无关事件。
    total: usize,
    /// HTTP 分块可能在任意 UTF-8 字节中间断开。
    line: Vec<u8>,
    /// 当前未提交的显示内容。
    text: String,
    /// 完成标记。未收到时拒绝保存。
    pub(super) done: bool,
    /// 服务端停止原因。
    stop: Option<String>,
    /// 上次通知时间，避免逐字刷新。
    notified: Option<Instant>,
}
impl ChatStream {
    /// 按行接收，使用原有响应大小和文本上限，不向界面转发推理、工具或事件元数据。
    pub(super) fn push(
        &mut self,
        bytes: &[u8],
        tx: &watch::Sender<String>,
        log: &mut Log,
    ) -> Result<()> {
        self.total = self.total.saturating_add(bytes.len());
        ensure!(self.total <= 2 * 1024 * 1024, "模型响应过大");
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            self.line.extend_from_slice(piece);
            if !piece.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)
                .map_err(|_| anyhow!("模型响应编码无效"))?
                .trim();
            if let Some(data) = line.strip_prefix("data:").map(str::trim) {
                if data == "[DONE]" {
                    self.done = true;
                    self.line.clear();
                    break;
                }
                let event: Value =
                    serde_json::from_str(data).map_err(|_| anyhow!("流式响应格式无效"))?;
                ensure!(event.get("error").is_none(), "模型未完成回答");
                if let Some(u) = event.get("usage").filter(|x| x.is_object()) {
                    log.input = u["prompt_tokens"].as_u64();
                    log.output = u["completion_tokens"].as_u64();
                }
                if let Some(c) = event["choices"].as_array().and_then(|a| a.first()) {
                    ensure!(
                        c["index"].as_u64().unwrap_or(0) == 0
                            && c["delta"]["tool_calls"].is_null()
                            && c["delta"]["function_call"].is_null(),
                        "不支持此类流式响应"
                    );
                    if let Some(reason) = c["finish_reason"].as_str() {
                        ensure!(matches!(reason, "stop" | "length"), "模型未完成回答");
                        self.stop = Some(reason.into());
                    }
                    if let Some(s) = c["delta"]["content"].as_str() {
                        ensure!(self.text.len() + s.len() <= 100_000, "回答超出长度限制");
                        self.text.push_str(s);
                    }
                }
            }
            self.line.clear();
        }
        if !self.done
            && !self.text.is_empty()
            && self
                .notified
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(80))
        {
            self.notified = Some(Instant::now());
            tx.send_replace(self.text.clone());
        }
        Ok(())
    }
    /// 仅完整响应可进入 Rig 的最终解析与持久化流程。
    pub(super) fn finish(self, log: &Log) -> Result<Value> {
        ensure!(
            self.done && self.stop.is_some() && !self.text.is_empty(),
            "模型响应中断"
        );
        let mut value = json!({"id":"owl-chat","object":"chat.completion","created":0,"model":log.model,"choices":[{"index":0,"message":{"role":"assistant","content":self.text},"finish_reason":self.stop}]});
        if let (Some(a), Some(b)) = (log.input, log.output) {
            value["usage"] =
                json!({"prompt_tokens":a,"completion_tokens":b,"total_tokens":a.saturating_add(b)});
        }
        Ok(value)
    }
}
