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
    /// 导航中对应的设置分类。
    pub topic: &'static str,
    /// 面向用户的常见问题。
    pub title: &'static str,
    /// 可在不同设置页检索的同义词。
    keywords: &'static str,
    /// 经过审核的本机操作步骤。
    pub answer: &'static str,
}

/// 静态索引，不启动后台服务或读写本地数据库。
const fn entry(
    topic: &'static str,
    title: &'static str,
    keywords: &'static str,
    answer: &'static str,
) -> Article {
    Article {
        topic,
        title,
        keywords,
        answer,
    }
}

/// 各设置页的操作路径和容易混淆的权限边界。
const ARTICLES: &[Article] = &[
    entry(
        "邮箱管理",
        "如何快速添加邮箱？",
        "添加邮箱 配置邮箱 新增 登录 收件箱",
        "在「邮箱管理」点「添加邮箱」，填写完整地址。Owl 在本机匹配常见服务商。确认服务商和登录方式后连接，首次同步可在后台继续。",
    ),
    entry(
        "邮箱管理",
        "如何同步被跳过的大邮件？",
        "跳过 查找 补同步 大邮件 附件 单封超过 16 MiB 额度不足",
        "在「邮箱管理」展开对应账号的「查看跳过的邮件」，确认主题与大小后点「同步此邮件」。常规同步上限仍为 16 MiB。单封补同步最多 32 MiB，超过时请在邮箱网页版查看。列表为空时可先同步此邮箱。",
    ),
    entry(
        "邮箱管理",
        "怎样更新失效的登录？",
        "重新登录 重新授权 重复 失效 同步失败",
        "在「邮箱管理」查看最近同步结果。对已有地址重新登录或更新授权，保留原账号和本机草稿。先检查代理和服务商是否允许第三方登录。",
    ),
    entry(
        "添加邮箱",
        "QQ 和网易邮箱怎么获取授权码？",
        "qq foxmail 网易 163 126 yeah 授权码",
        "在服务商网页设置里开启 IMAP/SMTP，按提示生成客户端授权码。只粘贴到 Owl 的授权码输入框，不要发给助手。",
    ),
    entry(
        "添加邮箱",
        "Gmail 如何登录？",
        "gmail google 谷歌 应用专用密码",
        "选择 Gmail。可用 Google 账号生成的应用专用密码，或配置自己的桌面 OAuth 应用后在浏览器授权。连接超时时先检查该邮箱的代理。",
    ),
    entry(
        "添加邮箱",
        "Outlook 能用浏览器授权吗？",
        "outlook microsoft 微软 365 hotmail msn 浏览器 oauth 设备代码 客户端 ID 租户",
        "Owl 正式版已预置 Microsoft 登录。在添加邮箱中，MSN、Hotmail、Live 和 Outlook.com 选 Outlook / Hotmail，工作或学校邮箱选 Microsoft 365，在浏览器确认账号并授权。组织要求审批时请联系管理员。可在应用配置中使用自有应用或指定租户。浏览器回调受限时可尝试设备代码登录。授权后编辑邮箱可单独检查 IMAP 和 SMTP AUTH 权限。请勿分享设备代码。",
    ),
    entry(
        "添加邮箱",
        "如何连接 iCloud 邮箱？",
        "icloud apple 苹果",
        "选择 iCloud，填写完整邮箱地址，在 Apple 账户生成 App 专用密码并填入登录框。",
    ),
    entry(
        "添加邮箱",
        "Yahoo 邮箱如何使用应用专用密码？",
        "yahoo ymail",
        "在 Yahoo 账户安全设置中生成应用专用密码。回到 Owl，选择 Yahoo 邮箱，填写完整邮箱地址和应用专用密码。请勿把密码粘贴到助手对话中。",
    ),
    entry(
        "添加邮箱",
        "企业邮箱如何查找服务器？",
        "企业 域名 服务器 自动发现 阿里 飞书 腾讯企业邮",
        "优先使用服务商预设。手动查找会把域名发给 Cloudflare DNS 和 Thunderbird。对照管理员提供的地址核实收发服务器后再登录。",
    ),
    entry(
        "添加邮箱",
        "为什么测试通过却不能收发？",
        "测试 imap smtp 端口 连接失败 收不到 发不出",
        "分别测试 IMAP 收件和 SMTP 发件。测试只验证加密连接，登录还需有效授权和协议权限。检查服务商要求的端口与邮箱代理。",
    ),
    entry(
        "网络与代理",
        "如何只让指定邮箱走代理？",
        "代理 vpn socks5 http 超时 网络",
        "打开「代理设置」，选择系统代理、HTTP 或 SOCKS5，勾选邮箱后保存。添加邮箱时也可以单独选择网络。VPN 由系统管理，直连仍遵循系统路由。",
    ),
    entry(
        "通知管理",
        "收不到新邮件或待办提醒怎么办？",
        "通知 提醒 横幅 角标 待办 未读",
        "在「通知管理」打开对应提醒，发送测试通知。检查系统通知权限和专注模式。待办建议需确认后才会启用提醒。",
    ),
    entry(
        "通知管理",
        "关掉窗口后还能同步吗？",
        "托盘 后台 关闭窗口 菜单栏",
        "在「通知管理」开启后台运行。托盘或菜单栏可用时关闭窗口，Owl 保留同步和提醒。选择「退出」会停止后台任务。",
    ),
    entry(
        "外观",
        "怎么切换皮肤和调整列表？",
        "皮肤 深色 浅色 主题 字体 头像 密度 外观 自定义配色 强调色 HEX",
        "在「外观」点「创建配色」或「编辑配色」，点击色块或输入 HEX 后按回车。预览三栏效果，点「应用配色」。标题栏调色板可切换主题。列表密度和头像显示也可在「外观」调整。",
    ),
    entry(
        "操作联动",
        "已读或星标会同步到服务器吗？",
        "联动 已读 星标 删除 归档 写回",
        "在「邮箱管理」中打开目标邮箱的「… → 操作联动」，开启总开关，选择项目并保存。每个邮箱独立配置。",
    ),
    entry(
        "凭据安全",
        "如何检查本机保存的凭据？",
        "凭据 钥匙串 授权码存储 迁移密钥",
        "在「凭据安全」刷新本机状态，按提示迁移旧凭据。替换授权码请回到邮箱管理，替换模型密钥请打开 AI 助手设置。",
    ),
    entry(
        "活动记录",
        "在哪里排查同步失败？",
        "日志 活动记录 排查 诊断 同步错误",
        "在「活动记录」查看对应时间的运行记录，结合邮箱管理中的同步状态排查登录、网络和服务器问题。不要把原始日志发给模型。",
    ),
    entry(
        "安全防护",
        "如何处理被拦截的邮件？",
        "安全 风险 钓鱼 拦截 误报 远程图片",
        "到「安全中心」复核风险原因和受限内容。确认发件人、目标地址和附件可信后再单独恢复。需要调整检测范围时打开「安全防护」。",
    ),
    entry(
        "安全防护",
        "如何开启垃圾邮件过滤？",
        "垃圾 垃圾邮件 垃圾邮件过滤 反垃圾 垃圾箱 spam junk",
        "打开「安全防护 → 垃圾邮件过滤」，选择邮箱，开启并保存。需要启用模型，授权读取邮件、自动化与报告数据和移动邮件。模型判为垃圾邮件且置信度达到 90% 时，邮件移入本地垃圾箱，跳过后续规则。误判可移回收件箱。写回服务商需单独开启联动并授权。",
    ),
    entry(
        "邮件自动化",
        "如何只对工作邮箱启用规则？",
        "自动化 规则 范围 提取待办 四象限 发票",
        "在「邮件自动化 → 新邮件处理」选择规则和适用邮箱，启用并保存。规则开关不会自动授予权限，标记 AI 的规则还需要可用模型。",
    ),
    entry(
        "定时报告",
        "如何安排自动生成报告？",
        "报告 日报 周报 定时",
        "在「邮件自动化 → 定时报告」选择邮箱和执行计划，检查模型、分析和结果保存权限。定时执行需要 Owl 保持运行。",
    ),
    entry(
        "执行策略",
        "为什么自动化在等待确认？",
        "策略 确认 审批 自动执行",
        "查看「邮件自动化 → 执行策略」及「权限管理」中的审批要求。核对请求的操作和邮箱后再决定是否允许。",
    ),
    entry(
        "AI 助手",
        "怎么接入模型？",
        "模型 api key 密钥 供应商 接入 deepseek",
        "打开「AI 助手 → API Key 管理」，添加密钥，核对供应商、API 地址和模型，验证后启用。未配置模型时也可查阅本机指南。",
    ),
    entry(
        "翻译",
        "在哪里调整译文？",
        "翻译 术语 词条 译文",
        "在 AI 助手设置的翻译选项中调整风格和个人词条。翻译邮件前确认所用模型和邮件读取权限。",
    ),
    entry(
        "权限管理",
        "怎样限制 AI 读取邮件？",
        "权限 读取 隐私 授权 访问 安全性",
        "在「权限管理」检查读取邮件和对话邮件数据的授权，并核对邮箱和来源限制。用权限检查模拟目标操作，确认后再保存。",
    ),
    entry(
        "用量与限额",
        "怎么控制模型费用？",
        "用量 限额 费用 预算 统计 token",
        "打开「AI 助手 → 用量与限额」，检查全局和单条密钥的用量及上限。设置指南的本地查找不会调用模型。",
    ),
    entry(
        "调用明细",
        "如何追查 AI 调用？",
        "调用 明细 计费",
        "在 AI 助手的调用记录中查找相应时间和密钥的请求，结合用量统计检查失败和费用。",
    ),
    entry(
        "本地存储",
        "如何安全释放空间？",
        "存储 缓存 清理 空间 磁盘",
        "在「本地存储」先查看各类占用，备份重要数据，核对清理类别与范围后再确认。需要保留的离线邮件、草稿和附件请先独立备份。",
    ),
    entry(
        "各邮箱占用",
        "怎么查看单个邮箱的占用？",
        "占用 大小 各邮箱",
        "在「本地存储」按邮箱查看用量，确认目标账号和本机数据的可恢复性，再决定是否清理。",
    ),
    entry(
        "自动清理",
        "如何设置保留时间？",
        "自动清理 保留 日志保留 过期",
        "打开「本地存储 → 自动清理」，检查维护范围和保留期限，保存策略。修改前先备份需要长期保留的本机记录。",
    ),
    entry(
        "更改位置",
        "怎样迁移本地数据？",
        "目录 位置 迁移 路径 备份",
        "先备份数据，在「本地存储」选择新位置并按提示迁移。完成并核对邮件和草稿前保留原副本。",
    ),
    entry(
        "关于 Owl",
        "怎么下载稳定版更新？",
        "更新 升级 稳定版 版本 发布页",
        "在「关于 Owl」重新检查更新。暂时无法获取稳定版时可查看发布页。手动安装前请备份并从托盘或菜单栏退出旧版。",
    ),
    entry(
        "扩展",
        "扩展设置由谁提供？",
        "扩展 模块",
        "扩展设置由相应模块提供。按页面说明确认适用范围和保存方式，缺少说明时请联系模块管理员。",
    ),
];

/// 优先匹配明确的问题，分数相同时优先当前设置页。空问题只推荐当前页。
pub fn lookup(topic: &str, query: &str) -> Vec<&'static Article> {
    let q = query.trim().to_ascii_lowercase();
    let mut hits = Vec::new();
    for article in ARTICLES {
        let local = article.topic == topic;
        let score = if q.is_empty() {
            usize::from(local)
        } else if article.title.to_ascii_lowercase() == q {
            1000
        } else {
            article
                .keywords
                .split_whitespace()
                .filter(|word| q.contains(word))
                .map(|w| w.chars().count())
                .sum::<usize>()
                + usize::from(article.title.to_ascii_lowercase().contains(&q))
                + 6 * usize::from(article.topic.contains(&q) || q.contains(article.topic))
        };
        if score > 0 {
            hits.push(((score, local), article));
        }
    }
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    hits.into_iter().take(3).map(|(_, a)| a).collect()
}

/// 推荐只读取服务商标识。用户主动搜索时仍可跨页查找其他服务商。
pub fn lookup_for_provider(
    topic: &str,
    query: &str,
    provider: Option<&str>,
) -> Vec<&'static Article> {
    if topic != "添加邮箱" || !query.trim().is_empty() {
        return lookup(topic, query);
    }
    let Some(preset) = provider.and_then(MailProvider::by_id) else {
        return lookup(topic, "");
    };
    let keyword = match preset.id {
        "m365" => "outlook",
        "aliyun" | "tencent" | "feishu" | "custom" => "企业",
        other => other,
    };
    let mut entries = Vec::new();
    for tag in [keyword, "imap", "企业", "代理"] {
        if let Some(item) = ARTICLES
            .iter()
            .find(|a| a.keywords.split_whitespace().any(|k| k == tag))
            && !entries.iter().any(|a: &&Article| a.title == item.title)
        {
            entries.push(item);
        }
        if entries.len() == 3 {
            break;
        }
    }
    entries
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
        let mut hits = lookup(topic, question);
        if hits.is_empty() {
            hits = lookup_for_provider(topic, "", provider);
        }
        let guide = hits
            .iter()
            .map(|a| format!("{} · {} {}", a.topic, a.title, a.answer))
            .collect::<Vec<_>>()
            .join("\n");
        let page = ARTICLES
            .iter()
            .find(|a| a.topic == topic)
            .map_or("设置", |a| a.topic);
        let mut request = self.request(Kind::Chat, None, &[], question)?;
        request.body["messages"][0]["content"] = json!(format!(
            "你是 Owl 设置助手。当前页为{page}。{preset} 只依据以下内置指南解释设置，用简短中文纯文本给出操作路径。资料不足请明确说明。不能操作客户端或读取表单，不索要密码、验证码、密钥、账号或原始日志，不输出链接，不建议关闭安全保护。\n{guide}"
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
        let hits = lookup_for_provider("添加邮箱", " ", Some(id));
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
            titles(lookup_for_provider(topic, q, Some(id))),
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
