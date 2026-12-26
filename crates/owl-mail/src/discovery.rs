//! 企业邮箱发现只提交域名，不连接查询返回的主机，不提交登录信息。
//! @author Andersen
use super::*;
use owl_core::model::{CUSTOM, MailProvider};
use serde_json::Value;

/// 待用户核对的建议。只有内置预设允许申请浏览器授权。
#[derive(Debug, PartialEq)]
pub struct Suggestion {
    /// 预设或手动配置。
    pub provider: MailProvider,
    /// 已限制为 TLS 的收件服务器。
    pub imap: String,
    /// 已限制为 TLS 或 STARTTLS 的发件服务器。
    pub smtp: String,
    /// 展示给用户的配置来源。
    pub source: &'static str,
}

/// 只允许公共域名格式，排除地址、路径、内部单标签及特殊用途后缀。
fn valid(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && name.rsplit('.').next().is_some_and(|s| {
            s.len() >= 2
                && s.bytes().all(|b| b.is_ascii_alphabetic())
                && !matches!(
                    s,
                    "local" | "internal" | "localhost" | "invalid" | "test" | "arpa" | "onion"
                )
        })
}

/// 在创建外部请求前剥离本地部分。
pub fn domain(email: &str) -> Result<String> {
    let address = email
        .trim()
        .parse::<lettre::Address>()
        .context("请填写完整的邮箱地址")?;
    let name = address.domain().to_ascii_lowercase();
    ensure!(valid(&name), "该域名不适合公开查询，请手动选择服务商");
    Ok(name)
}

/// 域名后缀在标签边界匹配，MX 仅推荐已知供应商，不直接用作登录主机。
fn known(host: &str) -> Option<MailProvider> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if !valid(&host) {
        return None;
    }
    for (suffix, id) in [
        ("aspmx.l.google.com", "gmail"),
        ("aspmx.googlemail.com", "gmail"),
        ("smtp.google.com", "gmail"),
        ("mail.protection.outlook.com", "m365"),
        ("autodiscover.outlook.com", "m365"),
        ("exmail.qq.com", "tencent"),
        ("qiye.aliyun.com", "aliyun"),
        ("mxhichina.com", "aliyun"),
        ("feishu.cn", "feishu"),
        ("larksuite.com", "feishu"),
    ] {
        if host == suffix || host.strip_suffix(suffix).is_some_and(|s| s.ends_with('.')) {
            return MailProvider::by_id(id);
        }
    }
    None
}

/// 限制 HTTPS 响应字节数，忽略不可用的单个信息源。
async fn body(request: reqwest::RequestBuilder) -> Option<Vec<u8>> {
    let mut res = request.send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if data.len() + chunk.len() > 128 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(data)
}

/// 只解析指定类型，忽略 CNAME 链中的其他记录。
async fn records(client: &reqwest::Client, name: &str, kind: u16) -> Vec<String> {
    let url = format!("https://cloudflare-dns.com/dns-query?name={name}&type={kind}");
    let Some(data) = body(client.get(url).header("accept", "application/dns-json")).await else {
        return vec![];
    };
    let value: Value = serde_json::from_slice(&data).unwrap_or_default();
    value["Answer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["type"] == kind)
        .filter_map(|r| r["data"].as_str().map(str::to_owned))
        .collect()
}

/// 只接受受支持端口，优先级较小的 SRV 记录优先。
fn srv(rows: &[String], expected: u16) -> Option<String> {
    rows.iter()
        .filter_map(|row| {
            let fields: Vec<_> = row.split_ascii_whitespace().collect();
            let [priority, _, port, host] = fields.as_slice() else {
                return None;
            };
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            if port.parse::<u16>().ok()? != expected || !valid(&host) {
                return None;
            }
            Some((priority.parse::<u16>().ok()?, format!("{host}:{expected}")))
        })
        .min()
        .map(|(_, v)| v)
}

/// ISPDB 只接受成对的安全配置，不接受脚本、变量、重定向或明文协议。
fn autoconfig(xml: &[u8], domain: &str) -> Option<(String, String)> {
    let doc = roxmltree::Document::parse(std::str::from_utf8(xml).ok()?).ok()?;
    let provider = doc.descendants().find(|n| {
        n.has_tag_name("emailProvider")
            && n.children()
                .any(|c| c.has_tag_name("domain") && c.text() == Some(domain))
    })?;
    let endpoint = |tag: &str, kind: &str| {
        provider
            .children()
            .filter(|n| n.has_tag_name(tag) && n.attribute("type") == Some(kind))
            .find_map(|node| {
                let field = |key: &str| {
                    node.children()
                        .find(|c| c.has_tag_name(key))?
                        .text()
                        .map(str::trim)
                };
                let host = field("hostname")?.to_ascii_lowercase();
                let port = field("port")?;
                if !valid(&host)
                    || !matches!(
                        (kind, port, field("socketType")?),
                        ("imap", "993", "SSL")
                            | ("smtp", "465", "SSL")
                            | ("smtp", "587", "STARTTLS")
                    )
                {
                    return None;
                }
                Some(format!("{host}:{port}"))
            })
    };
    Some((
        endpoint("incomingServer", "imap")?,
        endpoint("outgoingServer", "smtp")?,
    ))
}

/// 仅由用户主动触发。固定 HTTPS 查询目标，遵循当前代理，无自动直连重试。
pub async fn discover(name: String, route: Route) -> Result<Suggestion> {
    ensure!(valid(&name), "域名无效");
    let builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none());
    let client = match route {
        Route::System => builder,
        Route::Direct => builder.no_proxy(),
        Route::Proxy(url) => builder.no_proxy().proxy(reqwest::Proxy::all(url)?),
    }
    .build()?;
    let auto = format!("autodiscover.{name}");
    let imap_name = format!("_imaps._tcp.{name}");
    let smtp_name = format!("_submissions._tcp.{name}");
    let submit_name = format!("_submission._tcp.{name}");
    let (mx, aliases, imap, smtp, submission, xml) = tokio::join!(
        records(&client, &name, 15),
        records(&client, &auto, 5),
        records(&client, &imap_name, 33),
        records(&client, &smtp_name, 33),
        records(&client, &submit_name, 33),
        body(client.get(format!("https://autoconfig.thunderbird.net/v1.1/{name}")))
    );
    for (rows, source) in [(&aliases, "Autodiscover CNAME"), (&mx, "MX")] {
        if let Some(provider) = rows
            .iter()
            .filter_map(|s| s.split_whitespace().last())
            .find_map(known)
        {
            return Ok(Suggestion {
                provider,
                imap: provider.imap.into(),
                smtp: provider.smtp.into(),
                source,
            });
        }
    }
    let (imap, smtp, source) = if let (Some(i), Some(s)) = (
        srv(&imap, 993),
        srv(&smtp, 465).or_else(|| srv(&submission, 587)),
    ) {
        (i, s, "DNS SRV")
    } else if let Some((i, s)) = xml.and_then(|x| autoconfig(&x, &name)) {
        (i, s, "Thunderbird Autoconfig")
    } else {
        anyhow::bail!("未找到可用配置或网络不可达。请检查代理、选择服务商或手动配置。")
    };
    Ok(Suggestion {
        provider: CUSTOM,
        imap,
        smtp,
        source,
    })
}

/// 域名只精确命中可信后缀，收发建议不采纳不安全的端口。
#[test]
fn recommendations_have_boundaries() {
    assert_eq!(domain("Person@Example.COM").unwrap(), "example.com");
    for bad in [
        "local@localhost",
        "a@127.0.0.1",
        "a@host.local",
        "a@example.com/path",
        "a@bad..com",
    ] {
        assert!(domain(bad).is_err());
    }
    assert_eq!(
        known("tenant.mail.protection.outlook.com.").unwrap().id,
        "m365"
    );
    assert_eq!(known("aspmx.l.google.com.").unwrap().id, "gmail");
    assert!(known("badexmail.qq.com").is_none());
    assert!(known("exmail.qq.com.attacker.org").is_none());
    assert_eq!(
        srv(
            &[
                "0 1 143 mx.example.org".into(),
                "1 1 993 mail.example.org.".into()
            ],
            993
        )
        .unwrap(),
        "mail.example.org:993"
    );
    let xml = "<emailProvider><domain>example.org</domain><incomingServer type='imap'><hostname>imap.example.org</hostname><port>993</port><socketType>SSL</socketType></incomingServer><outgoingServer type='smtp'><hostname>smtp.example.org</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer></emailProvider>";
    assert!(autoconfig(xml.as_bytes(), "example.org").is_some());
    assert!(autoconfig(xml.as_bytes(), "example.net").is_none());
    assert!(autoconfig(xml.replace("STARTTLS", "plain").as_bytes(), "example.org").is_none());
}
