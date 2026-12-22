//! 本机内容授权独立于整封邮件的复核、自动化权限和发件人名单。
use super::{Findings, LINKS, Mail, Risk, SenderRules, executable, parse};
use crate::model::Folder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Kind {
    Image,
    Tracker,
    Link,
    Attachment,
    Qr,
    Active,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Image,
        Self::Tracker,
        Self::Link,
        Self::Attachment,
        Self::Qr,
        Self::Active,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "远程图片",
            Self::Tracker => "疑似追踪",
            Self::Link => "外部链接",
            Self::Attachment => "风险附件",
            Self::Qr => "二维码",
            Self::Active => "活动内容",
        }
    }
    pub fn image(self) -> bool {
        matches!(self, Self::Image | Self::Tracker)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    pub host: String,
    pub count: usize,
}

impl Item {
    pub fn new(kind: Kind, host: &str) -> Self {
        Self {
            kind,
            host: host.into(),
            count: 1,
        }
    }
    pub fn group(items: &mut Vec<Self>, kind: Kind, host: &str) {
        if let Some(item) = items.iter_mut().find(|r| r.kind == kind && r.host == host) {
            item.count += 1;
        } else if items.len() < 64 || items.iter().all(|i| i.kind != kind) {
            items.push(Self::new(kind, host));
        }
    }
    pub fn can_allow(&self) -> bool {
        match self.kind {
            Kind::Image | Kind::Tracker | Kind::Link => !self.host.is_empty(),
            Kind::Attachment | Kind::Qr => true,
            Kind::Active => false,
        }
    }
}

pub fn domain(raw: &str) -> Option<String> {
    let url = parse(raw)?;
    let name = url.domain()?;
    (matches!(url.scheme(), "http" | "https")
        && name.len() <= 253
        && name.contains('.')
        && url.username().is_empty()
        && url.password().is_none()
        && name.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then(|| name.to_owned())
}

pub fn tracking_path(raw: &str) -> bool {
    parse(raw).is_some_and(|url| {
        url.path().split('/').any(|part| {
            matches!(
                part.to_ascii_lowercase().split('.').next(),
                Some("pixel" | "beacon" | "track" | "tracking" | "openpixel" | "open-pixel")
            )
        })
    })
}

/// 只在阅读和预览时构造，含参数的目标不能写入策略、事件或模型上下文。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub host: String,
    pub address: String,
    pub visit: bool,
}
impl Link {
    pub fn inspect(raw: &str) -> Option<Self> {
        if raw.len() > 4096 {
            return None;
        }
        let url = parse(raw)?;
        if !matches!(url.scheme(), "http" | "https" | "ftp") {
            return None;
        }
        let mut f = Findings::default();
        f.link(raw);
        let host = domain(raw).unwrap_or_default();
        let visit = !host.is_empty()
            && url.scheme() == "https"
            && url.port().is_none()
            && !f.blocked()
            && ![
                ".localhost",
                ".internal",
                ".home.arpa",
                ".local",
                ".invalid",
            ]
            .iter()
            .any(|s| host.ends_with(s));
        let mut address = url;
        let _ = address.set_password(None);
        let _ = address.set_username("");
        Some(Self {
            host,
            address: address.into(),
            visit,
        })
    }
}

fn targets(mail: &Mail) -> impl Iterator<Item = &str> {
    [&mail.subject, &mail.body]
        .into_iter()
        .flat_map(|s| LINKS.find_iter(s))
        .take(1024)
        .map(|m| {
            m.as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', ')', ']', '}'])
        })
        .filter(|s| s.len() <= 4096)
}
pub fn links(mail: &Mail) -> Vec<Link> {
    let mut seen = BTreeSet::new();
    targets(mail)
        .filter_map(Link::inspect)
        .filter(|l| seen.insert(l.address.clone()))
        .take(64)
        .collect()
}

pub fn inventory(m: &Mail) -> Vec<Item> {
    if matches!(m.folder, Folder::Drafts) {
        return vec![];
    }
    let mut items = m
        .html_signals
        .as_ref()
        .map(|s| s.resources.clone())
        .unwrap_or_default();
    if m.has_remote_images() && !items.iter().any(|i| i.kind.image()) {
        items.push(Item::new(Kind::Image, ""));
    }
    let has = |risk| {
        [m.security.as_ref(), m.html_signals.as_ref()]
            .into_iter()
            .flatten()
            .any(|s| s.risks.contains(&risk))
    };
    if has(Risk::Active) {
        items.push(Item::new(Kind::Active, ""))
    }
    if has(Risk::QrLink) || m.security.as_ref().is_some_and(|s| s.qr) {
        items.push(Item::new(Kind::Qr, ""))
    }
    for f in &m.files {
        if executable(&f.name) {
            Item::group(&mut items, Kind::Attachment, "")
        }
    }
    if has(Risk::Attachment) && !items.iter().any(|i| i.kind == Kind::Attachment) {
        items.push(Item::new(Kind::Attachment, ""))
    }
    let suspect = [
        Risk::Download,
        Risk::Disguised,
        Risk::InsecureLogin,
        Risk::Mismatch,
    ]
    .into_iter()
    .any(has);
    if m.restricted() || suspect {
        for l in links(m) {
            Item::group(&mut items, Kind::Link, &l.host)
        }
        if suspect && !items.iter().any(|i| i.kind == Kind::Link) && !has(Risk::QrLink) {
            items.push(Item::new(Kind::Link, ""));
        }
    }
    items
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Message(String),
    Sender(String),
    Domain,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub owner: Option<String>,
    pub kind: Kind,
    pub host: String,
    pub scope: Scope,
    pub block: bool,
    pub paused: bool,
}
impl Rule {
    pub fn message(m: &Mail, i: &Item) -> Self {
        Self {
            owner: Some(m.owner.clone()),
            kind: i.kind,
            host: i.host.clone(),
            scope: Scope::Message(m.id.clone()),
            block: false,
            paused: false,
        }
    }
    pub fn sender(m: &Mail, i: &Item) -> Option<Self> {
        let from = SenderRules::normalize(&m.from).ok()?;
        (!from.starts_with('@')).then(|| Self {
            scope: Scope::Sender(from),
            ..Self::message(m, i)
        })
    }
    pub fn valid(&self) -> bool {
        let item = Item::new(self.kind, &self.host);
        (self.block || item.can_allow())
            && (self.host.is_empty()
                || (matches!(self.kind, Kind::Image | Kind::Tracker | Kind::Link)
                    && domain(&format!("https://{}", self.host)).as_ref() == Some(&self.host)))
            && self.owner.as_ref().is_none_or(|o| !o.is_empty())
            && match &self.scope {
                Scope::Message(id) => self.owner.is_some() && !id.is_empty(),
                Scope::Sender(s) => {
                    !s.starts_with('@') && SenderRules::normalize(s).as_ref().ok() == Some(s)
                }
                Scope::Domain => !self.host.is_empty(),
            }
    }
    pub fn same_target(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.kind == other.kind
            && self.host == other.host
            && self.scope == other.scope
    }
    pub fn matches(&self, m: &Mail, i: &Item) -> bool {
        !self.paused
            && self.kind == i.kind
            && (self.host == i.host || (self.block && self.host.is_empty()))
            && self.owner.as_ref().is_none_or(|k| k == &m.owner)
            && match &self.scope {
                Scope::Message(id) => self.owner.is_some() && id == &m.id,
                Scope::Sender(s) => s.eq_ignore_ascii_case(m.from.trim()),
                Scope::Domain => !i.host.is_empty(),
            }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Ask,
    Allow,
    Block,
    Locked,
}
impl Decision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ask => "待确认",
            Self::Allow => "已授权",
            Self::Block => "已阻止",
            Self::Locked => "受限",
        }
    }
}
pub fn decide(rules: &[Rule], m: &Mail, i: &Item, organization_block: bool) -> Decision {
    if organization_block || i.kind == Kind::Active {
        return Decision::Locked;
    }
    let mut result = Decision::Ask;
    for rule in rules.iter().filter(|r| r.matches(m, i)) {
        if rule.block {
            return Decision::Block;
        }
        if i.can_allow() {
            result = Decision::Allow
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Mail {
        Mail {
            owner: "a".into(),
            id: "one".into(),
            from: "Sender@example.com".into(),
            ..Default::default()
        }
    }
    #[test]
    fn isolated_by_mailbox_kind_and_exact_origin() {
        let m = sample();
        let img = Item::new(Kind::Image, "img.example.org");
        let mut rules = vec![Rule::message(&m, &img)];
        assert_eq!(decide(&rules, &m, &img, false), Decision::Allow);
        assert_eq!(decide(&rules, &m, &img, true), Decision::Locked);
        for other in [
            Item::new(Kind::Tracker, &img.host),
            Item::new(Kind::Link, &img.host),
            Item::new(Kind::Image, "sub.img.example.org"),
        ] {
            assert_eq!(decide(&rules, &m, &other, false), Decision::Ask)
        }
        let mut second = m.clone();
        second.id = "two".into();
        assert_eq!(decide(&rules, &second, &img, false), Decision::Ask);
        rules.push(Rule::sender(&m, &img).unwrap());
        assert_eq!(decide(&rules, &second, &img, false), Decision::Allow);
        second.owner = "b".into();
        assert_eq!(decide(&rules, &second, &img, false), Decision::Ask);
        rules.push(Rule {
            scope: Scope::Domain,
            owner: None,
            block: true,
            ..Rule::message(&m, &img)
        });
        for mail in [&m, &second] {
            assert_eq!(decide(&rules, mail, &img, false), Decision::Block)
        }
        rules[2].paused = true;
        assert_eq!(decide(&rules, &m, &img, false), Decision::Allow);
    }
    #[test]
    fn groups_risk_items_and_never_opens_active_payloads() {
        let mut m = sample();
        let mut f = Findings {
            remote_images: true,
            qr: true,
            ..Default::default()
        };
        f.risks.insert(Risk::Download);
        m.security = Some(f);
        m.body = "https://a.example/a.exe https://a.example/other https://a.example/other".into();
        m.files.push(crate::model::File::new("test.EXE", vec![]));
        let items = inventory(&m);
        assert_eq!(items.len(), 4);
        assert_eq!(
            items.iter().find(|i| i.kind == Kind::Link).unwrap().count,
            2
        );
        assert!(!links(&m)[0].visit);
        assert!(links(&m)[1].visit);
        for raw in [
            "file:///a",
            "javascript:x",
            "http://a.example/a",
            "https://127.0.0.1/",
            "https://me:secret@a.example/",
            "https://a.local/",
            "https://a.example/file?name=a.exe",
        ] {
            assert!(!Link::inspect(raw).is_some_and(|l| l.visit))
        }
        assert!(!Rule::message(&m, &Item::new(Kind::Active, "")).valid());
    }
}
