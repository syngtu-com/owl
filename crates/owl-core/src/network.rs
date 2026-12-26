//! 非敏感的邮箱网络选择。代理不改变邮箱身份、授权范围或服务器名称。
//! @author Andersen
use crate::model::Account;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// VPN 仅使用操作系统已有路由，不代表已建立隧道。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxyMode {
    /// 读取当前系统静态代理。
    #[default]
    System,
    /// 明文代理上的 CONNECT 隧道，邮件连接仍由 TLS 加密。
    Http,
    /// 在 SOCKS5 代理端解析目标服务器。
    Socks5,
    /// 交给系统路由，不另加应用层代理。
    Vpn,
}

/// 随邮箱配置一起提交，旧版配置默认不选择任何账号。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    /// 选中账号使用的连接模式。
    pub mode: ProxyMode,
    /// 手工代理地址，只接受主机和端口。
    pub endpoint: String,
    /// 允许使用上述模式的邮箱键。
    pub selected: HashSet<String>,
    /// 本邮箱独立的代理，不受共享代理地址变更影响。
    pub overrides: HashMap<String, (ProxyMode, String)>,
}

/// 每次网络任务取得独立快照，杜绝修改进程环境导致其他邮箱串用代理。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// 使用操作系统 IP 路由。
    Direct,
    /// 使用当前系统代理。
    System,
    /// 指定的 HTTP 或 SOCKS5 代理。
    Proxy(url::Url),
}

impl Network {
    /// 禁止把用户信息、查询参数或凭据混入偏好和日志。
    pub fn configured(&self) -> Result<Route> {
        let scheme = match self.mode {
            ProxyMode::System => return Ok(Route::System),
            ProxyMode::Vpn => return Ok(Route::Direct),
            ProxyMode::Http => "http",
            ProxyMode::Socks5 => "socks5h",
        };
        let invalid = "请填写代理主机和端口，例如 127.0.0.1:7890，不含协议、账号或密码";
        let addr = self.endpoint.trim();
        ensure!(
            addr.len() <= 260
                && addr
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)),
            "{invalid}"
        );
        let (host, port) = addr.rsplit_once(':').context(invalid)?;
        ensure!(
            !host.is_empty() && port.parse::<u16>().is_ok_and(|n| n > 0),
            "{invalid}"
        );
        let url = url::Url::parse(&format!("{scheme}://{addr}")).context(invalid)?;
        ensure!(
            url.host().is_some() && url.port_or_known_default().is_some(),
            "{invalid}"
        );
        Ok(Route::Proxy(url))
    }
    /// 清除本账号两类路由。
    pub fn clear_account(&mut self, key: &str) {
        self.selected.remove(key);
        self.overrides.remove(key);
    }
    /// 未选中邮箱不使用其他账号的网络配置。
    pub fn route(&self, a: &Account) -> Result<Route> {
        if let Some((mode, endpoint)) = self.overrides.get(&a.key()) {
            Self {
                mode: *mode,
                endpoint: endpoint.clone(),
                ..Default::default()
            }
            .configured()
        } else if self.selected.contains(&a.key()) {
            self.configured()
        } else {
            Ok(Route::Direct)
        }
    }
}

/// 验证授权隔离、代理远程解析、无凭据和账号清理。
#[test]
fn per_account_routes_are_opt_in_and_scoped() {
    use crate::model::Profiles;
    let a = Account {
        email: "a@example.invalid".into(),
        ..Default::default()
    };
    let b = Account {
        email: "b@example.invalid".into(),
        ..Default::default()
    };
    let mut p = Profiles::from_legacy(a.clone());
    p.upsert(None, b.clone()).unwrap();
    assert_eq!(p.network.route(&a).unwrap(), Route::Direct);
    p.network.selected.insert(a.key());
    assert_eq!(p.network.route(&a).unwrap(), Route::System);
    p.network.mode = ProxyMode::Socks5;
    for invalid in [
        "a:b@host:123",
        "host:0",
        "::1:1080",
        "localhost:99999",
        "host:1080/path",
        "host:80#test",
        "host:1\r\nabc",
    ] {
        p.network.endpoint = invalid.to_owned();
        assert!(p.network.route(&a).is_err());
        assert_eq!(p.network.route(&b).unwrap(), Route::Direct);
    }
    p.network.endpoint = "[::1]:1080".to_owned();
    assert!(matches!(p.network.route(&a),Ok(Route::Proxy(u)) if u.scheme()=="socks5h"));
    p.network
        .overrides
        .insert(b.key(), (ProxyMode::Http, "proxy.example.org:7890".into()));
    assert!(matches!(p.network.route(&b),Ok(Route::Proxy(u)) if u.scheme()=="http"));
    assert!(matches!(p.network.route(&a),Ok(Route::Proxy(u)) if u.scheme()=="socks5h"));
    let mut updated = b.clone();
    updated.imap = "imap.example.org:993".into();
    p.upsert(Some(1), updated).unwrap();
    assert!(p.network.overrides.is_empty());
    p.remove(0).unwrap();
    assert!(p.network.selected.is_empty());
}
