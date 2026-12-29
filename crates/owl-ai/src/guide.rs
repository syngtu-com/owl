//! 内置设置指南，按需检索。没有账号表单、历史会话或邮件工具入口。
//! @author Andersen
use super::*;
use owl_core::model::MailProvider;
use std::sync::LazyLock;

/// 拦截常见误粘贴，不能据此保证任意自然语言都不包含秘密。
static SENSITIVE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
    r"(?i)@|://|\b(?:\d{1,3}\.){3}\d{1,3}\b|\b\d{6,}\b|[a-z0-9_\-+/=]{16,}|\b(?:[a-z0-9]{4}\s+){3}[a-z0-9]{4}\b|(?:密码|授权码|验证码|密钥|口令|password|secret|token|api[ _-]?key)\s*(?:[=:：]|是)\s*[a-z0-9]"
).expect("固定的敏感信息筛查规则")
});

/// 本地帮助条目，搜索词不随请求发送。
pub struct Article {
    /// 跨语言配对的文章标识，不从标题推断。
    pub id: &'static str,
    /// 稳定的页面标识，旧界面仍可传入原中文主题。
    pub section: &'static str,
    /// 导航中对应的设置分类。
    pub topic: &'static str,
    /// 面向用户的常见问题。
    pub title: &'static str,
    /// 可在不同设置页检索的同义词。
    keywords: &'static str,
    /// 经过审核的本机操作步骤。
    pub answer: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/locale.rs"));

/// 旧界面只使用原始中文索引。
const ARTICLES: &[Article] = Output::LEGACY.articles();

/// 仅接受内置页面或历史主题，拒绝将任意窗口输入拼入系统提示。
fn section(topic: &str) -> Option<&'static str> {
    ARTICLES
        .iter()
        .find(|a| a.section == topic || a.topic == topic)
        .map(|a| a.section)
}

/// 兼容旧版工作区调用。
pub fn lookup(topic: &str, query: &str) -> Vec<&'static Article> {
    Output::LEGACY.lookup(topic, query, None)
}

impl Output {
    /// 推荐以预设代号选取，跨语言搜索按相同文章的最高得分排序，最多返回三条。
    pub fn lookup(self, topic: &str, query: &str, provider: Option<&str>) -> Vec<&'static Article> {
        let page = section(topic);
        let q = query.trim().to_lowercase();
        let entries = self.articles();
        if q.is_empty()
            && page == Some("add")
            && let Some(p) = provider.and_then(MailProvider::by_id)
        {
            let first = match p.id {
                "m365" | "outlook" => "outlook",
                "qq" | "163" | "126" | "yeah" => "code",
                "aliyun" | "tencent" | "feishu" | "custom" => "business",
                other => other,
            };
            let mut hits = Vec::new();
            for id in [first, "protocols", "business", "network"] {
                if let Some(a) = entries.iter().find(|a| a.id == id)
                    && !hits.iter().any(|b: &&Article| b.id == a.id)
                {
                    hits.push(a);
                }
                if hits.len() == 3 {
                    break;
                }
            }
            return hits;
        }
        let mut hits = Vec::new();
        for (i, a) in entries.iter().enumerate() {
            let local = page == Some(a.section);
            let score = if q.is_empty() {
                usize::from(local)
            } else {
                Self::ALL
                    .iter()
                    .map(|language| {
                        let other = &language.articles()[i];
                        let title = other.title.to_lowercase();
                        let topic = other.topic.to_lowercase();
                        if title == q {
                            return 1000;
                        }
                        other
                            .keywords
                            .split_whitespace()
                            .filter(|w| q.contains(&w.to_lowercase()))
                            .map(|w| w.chars().count())
                            .sum::<usize>()
                            + usize::from(title.contains(&q))
                            + 6 * usize::from(topic.contains(&q) || q.contains(&topic))
                    })
                    .max()
                    .unwrap_or_default()
            };
            if score > 0 {
                hits.push(((score, local), a))
            }
        }
        hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        hits.into_iter().take(3).map(|(_, a)| a).collect()
    }
}

impl Settings {
    /// 只把白名单条目、公开预设与用户主动输入的问题交给现有模型服务。
    pub fn settings_help(
        &self,
        topic: &str,
        provider: Option<&str>,
        question: &str,
    ) -> Result<Request> {
        let question = question.trim();
        ensure!(
            !question.is_empty() && question.chars().count() <= 500,
            "请输入 1 到 500 字的配置问题"
        );
        ensure!(
            !SENSITIVE.is_match(question),
            "问题中可能有邮箱地址、密钥或网络信息。请移除这些内容后再提问。"
        );
        let preset = provider
            .and_then(MailProvider::by_id)
            .map(|p| format!("{}。{}", p.name, p.hint))
            .unwrap_or_default();
        let mut hits = self.output.lookup(topic, question, provider);
        if hits.is_empty() {
            hits = self.output.lookup(topic, "", provider);
        }
        let guide = hits
            .iter()
            .map(|a| format!("{} · {} {}", a.topic, a.title, a.answer))
            .collect::<Vec<_>>()
            .join("\n");
        let page = self
            .output
            .articles()
            .iter()
            .find(|a| Some(a.section) == section(topic))
            .map_or("Owl", |a| a.topic);
        let mut request = self.request(Kind::Chat, None, &[], question)?;
        request.body["messages"][0]["content"] = json!(format!(
            "{}\nOwl · {page} · {preset}\n{guide}",
            self.output.guide()
        ));
        Ok(request)
    }
}

/// 检查请求中没有邮件、工具和对话历史，未识别的预设不会直接传入提示词。
#[test]
fn provider_recommendations_are_local_and_do_not_override_search() {
    for (id, title) in [
        ("qq", "QQ"),
        ("163", "网易"),
        ("126", "网易"),
        ("yeah", "网易"),
        ("icloud", "iCloud"),
        ("gmail", "Gmail"),
        ("yahoo", "Yahoo"),
        ("m365", "Outlook"),
        ("outlook", "Outlook"),
        ("tencent", "企业"),
        ("aliyun", "企业"),
        ("feishu", "企业"),
        ("custom", "企业"),
    ] {
        let hits = Output::LEGACY.lookup("添加邮箱", " ", Some(id));
        assert_eq!(hits.len(), 3, "{id}");
        assert!(hits[0].title.contains(title), "{id}");
        assert_ne!(hits[0].title, hits[2].title);
    }
    for (topic, q, id) in [
        ("添加邮箱", "gmail", "icloud"),
        ("添加邮箱", "", "unknown"),
        ("翻译", "", "icloud"),
    ] {
        let titles = |hits: Vec<&Article>| hits.into_iter().map(|a| a.title).collect::<Vec<_>>();
        assert_eq!(
            titles(Output::LEGACY.lookup(topic, q, Some(id))),
            titles(lookup(topic, q))
        );
    }
}

#[test]
fn help_is_single_turn_and_rejects_obvious_secrets() -> Result<()> {
    let mut settings = Settings::default();
    let key = Config::preset(0);
    settings.active = Some(key.id.clone());
    settings.keys.push(key);
    let request = settings.settings_help("添加邮箱", Some("qq"), "怎样生成授权码？")?;
    assert!(!request.reads_current_mail() && !request.uses_tool());
    let input = request.into_input();
    assert!(input.recheck.is_none());
    assert_eq!(input.body["messages"].as_array().unwrap().len(), 2);
    assert!(input.body.to_string().contains("QQ 邮箱"));
    assert!(
        !settings
            .settings_help(
                "private.example.org",
                Some("private.example.org"),
                "怎么配置？"
            )?
            .into_input()
            .body
            .to_string()
            .contains("private.example.org")
    );
    settings.output = Output::parse("en").unwrap();
    let english = settings
        .settings_help("appearance", None, "How do I change the theme?")?
        .into_input();
    let system = english.body["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains(settings.output.guide()) && system.contains("Open Appearance"));
    for q in [
        "my@example.org",
        "验证码是123456",
        "abcd efgh ijkl mnop",
        "授权码:abc123",
        "127.0.0.1:1234",
        "abcdefghijklmnop",
        "",
    ] {
        assert!(settings.settings_help("添加邮箱", None, q).is_err());
    }
    Ok(())
}

/// 新版的过滤开关只在安全防护中维护，其他页面提问也应命中同一个入口。
#[test]
fn spam_help_follows_the_protection_setting() {
    for query in ["如何启用垃圾邮件过滤？", "反垃圾", "Spam", "JUNK filter"] {
        let hits = lookup("邮件自动化", query);
        assert_eq!(hits[0].topic, "安全防护", "{query}");
        assert!(hits[0].answer.contains("安全防护 → 垃圾邮件过滤"));
        assert!(!hits.iter().any(|a| a.topic == "邮件自动化"));
    }
    assert!(
        lookup("安全防护", "")
            .iter()
            .any(|a| a.title.contains("垃圾邮件过滤"))
    );
    assert_eq!(lookup("安全防护", "发票")[0].topic, "邮件自动化");
}

/// 异页搜索优先于当前页，且未命中时不伪造结果。
#[test]
fn offline_search_follows_topic_and_specific_question() {
    assert_eq!(
        lookup("外观", "如何为指定邮箱设置代理？")[0].topic,
        "网络与代理"
    );
    assert_eq!(lookup("通知管理", "").len(), 2);
    assert!(lookup("外观", "不相关的搜索短语").is_empty());
    for a in ARTICLES {
        assert_eq!(lookup("外观", a.title)[0].title, a.title);
    }
}

/// 每个内置语言按同一标识排序，跨语言检索不会改变答案语言。
#[test]
fn guides_share_ids_and_local_search_never_requires_a_model() {
    for &lang in Output::ALL {
        assert_eq!(lang.articles().len(), 34);
        assert_eq!(
            lang.lookup("accounts", "服务器文件夹", None)[0].id,
            "folders"
        );
        for (a, b) in lang.articles().iter().zip(ARTICLES) {
            assert_eq!((a.section, a.id), (b.section, b.id));
            assert_eq!(lang.lookup(a.section, a.title, None)[0].id, a.id);
        }
        assert_eq!(lang.lookup("add", "", Some("qq"))[0].id, "code");
        assert_eq!(lang.lookup("add", "", Some("icloud"))[0].id, "icloud");
        assert_eq!(lang.lookup("add", "language", None)[0].id, "theme");
        assert!(lang.lookup("add", "zzzyyy", None).is_empty());
    }
}
