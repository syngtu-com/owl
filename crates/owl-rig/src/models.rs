//! OpenAI 兼容目录查询只读取供应商元数据，不提交邮件或推理请求。
//! @author Andersen
use super::*;

/// 查询连接支持的模型目录。
pub(super) async fn list(config: Config, key: Option<String>) -> Result<Vec<String>> {
    let url = config.validate_endpoint(key.is_some() || config.secret.is_some())?;
    let api = Api::connect(&config, key, url, false, None).await?;
    let mut models = api.url.clone();
    let path = models
        .path()
        .strip_suffix("/chat/completions")
        .ok_or_else(|| anyhow!("不支持的对话地址"))?;
    models.set_path(&format!("{path}/models"));
    let mut request = api.client.get(models).timeout(Duration::from_secs(15));
    if let Some(key) = &api.key {
        request = request.bearer_auth(key.as_str());
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| anyhow!("无法连接模型服务，请检查地址和网络"))?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => anyhow::bail!("供应商拒绝访问，请检查密钥和模型列表权限"),
        404 | 405 => anyhow::bail!("该接口不支持模型列表，请手动填写模型 ID"),
        429 => anyhow::bail!("供应商限制了请求频率，请稍后重试"),
        status => anyhow::bail!("获取模型列表失败（HTTP {status}），仍可手动填写"),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("读取模型列表失败"))?
    {
        ensure!(
            bytes.len() + chunk.len() <= 4 * 1024 * 1024,
            "模型列表过大，请手动填写"
        );
        bytes.extend_from_slice(&chunk);
    }
    parse(&bytes, api.key.as_deref().map(String::as_str))
}

/// 兼容不同服务商的模型列表结构。
fn parse(bytes: &[u8], key: Option<&str>) -> Result<Vec<String>> {
    let data: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("供应商未返回有效的模型列表"))?;
    let entries = data["data"]
        .as_array()
        .or_else(|| data["models"].as_array())
        .or_else(|| data.as_array())
        .ok_or_else(|| anyhow!("无法识别模型列表，请手动填写模型 ID"))?;
    let mut ids: Vec<_> = entries
        .iter()
        .filter_map(|item| {
            item.as_str()
                .or_else(|| item["id"].as_str())
                .or_else(|| item["name"].as_str())
        })
        .map(str::trim)
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 160
                && !id.chars().any(char::is_control)
                && !key.is_some_and(|k| !k.is_empty() && id.contains(k))
        })
        .map(str::to_owned)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ensure!(!ids.is_empty(), "没有可用模型，请检查权限或手动填写模型 ID");
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };
    /// 验证目录格式兼容及异常响应处理。
    #[test]
    fn model_variants_and_invalid_responses() {
        assert_eq!(parse(br#"{"data":[{"id":"z"},{"id":"a"},{"id":"z"},{"id":"x\nz"},{"id":"private-key"}]}"#,Some("private-key")).unwrap(),["a","z"]);
        assert_eq!(
            parse(br#"{"models":[{"name":"llama"}]}"#, None).unwrap(),
            ["llama"]
        );
        assert!(parse(br#"{"error":"key"}"#, None).is_err());
        assert!(parse(br#"{"data":[]}"#, None).is_err());
    }
    /// 错误信息不回显正文且不跟随重定向。
    #[test]
    fn refusal_does_not_show_response_body_or_follow_redirect() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for (status, hint) in [(403, "拒绝访问"), (404, "手动填写"), (302, "HTTP 302")] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut c = Config::preset(4);
            c.endpoint = format!("http://{}/v1", server.local_addr().unwrap());
            let worker = thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                for line in BufReader::new(&stream).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(stream,"HTTP/1.1 {status} error\r\nLocation: http://127.0.0.1:1/other\r\nConnection: close\r\n\r\nprivate").unwrap();
            });
            let err = rt.block_on(list(c, None)).unwrap_err().to_string();
            worker.join().unwrap();
            assert!(err.contains(hint) && !err.contains("private"), "{err}");
        }
    }
    /// 未选择模型时也能查询已绑定端点。
    #[test]
    fn list_with_empty_model_and_bound_url() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut c = Config::preset(4);
        c.endpoint = format!(
            "http://{}/compatible-mode/v1/chat/completions/",
            server.local_addr().unwrap()
        );
        let worker = thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let lines: Vec<_> = BufReader::new(&conn)
                .lines()
                .map(Result::unwrap)
                .take_while(|l| !l.is_empty())
                .collect();
            assert_eq!(lines[0], "GET /compatible-mode/v1/models HTTP/1.1");
            assert!(
                lines
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case("Authorization: Bearer sample-test"))
            );
            write!(conn,"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{{\"data\":[{{\"id\":\"qwen-plus\"}}]}}").unwrap();
        });
        let ids = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(list(c, Some("sample-test".into())))
            .unwrap();
        worker.join().unwrap();
        assert_eq!(ids, ["qwen-plus"]);
    }
}
