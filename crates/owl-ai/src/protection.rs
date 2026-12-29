//! 在交给模型前过滤邮件内容并核对传输范围。
//! @author Andersen
use super::*;
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

/// 传输前的隐私、审批与预算约束。
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Controls {
    /// 仅本次执行有效的审批上下文。
    #[serde(skip)]
    pub(crate) approval_context: Option<String>,
    /// 对所有邮箱生效的内容限制。
    pub privacy: Privacy,
    /// 按邮箱附加的隐私约束。
    pub owners: BTreeMap<String, Privacy>,
    /// 全部连接共享的用量上限。
    pub budget: Budget,
    /// 单个连接可用的预算。
    pub keys: BTreeMap<String, Budget>,
    /// 记录保留周期，单位为天。
    pub days: u16,
}
/// 传递给模型前的字段过滤规则。
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    /// 是否完全阻止传输。
    pub blocked: bool,
    /// 是否限于本地模型。
    pub local: bool,
    /// 允许接收数据的端点标识集合。
    pub targets: Option<BTreeSet<String>>,
    /// 传输前必须省略的字段。
    pub hidden: BTreeSet<Field>,
    /// 是否遮盖邮箱地址。
    pub mask_email: bool,
    /// 是否遮盖电话号码。
    pub mask_phone: bool,
}
/// 邮件中可单独隐藏的内容。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Field {
    /// 标题文字。
    Subject,
    /// 发件人信息。
    From,
    /// 收件人列表。
    To,
    /// 抄送地址列表。
    Cc,
    /// 主体内容。
    Body,
    /// 引用的往来邮件。
    Quotes,
    /// 发件签名块。
    Signature,
}
impl Field {
    /// 隐私设置的字段显示顺序。
    pub const ALL: [Self; 7] = [
        Self::Subject,
        Self::From,
        Self::To,
        Self::Cc,
        Self::Body,
        Self::Quotes,
        Self::Signature,
    ];
    /// 对应的中文字段名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Subject => "主题",
            Self::From => "发件人",
            Self::To => "收件人",
            Self::Cc => "抄送",
            Self::Body => "正文",
            Self::Quotes => "引用",
            Self::Signature => "签名",
        }
    }
}
impl Config {
    /// 绑定连接、端点和模型的目标标识。
    pub fn target(&self) -> String {
        revision((
            &self.id,
            &self.provider,
            self.url().ok().map(|u| u.to_string()),
            &self.model,
        ))
    }
}
impl Privacy {
    /// 叠加更严格的隐私规则。
    pub fn restrict(&mut self, other: &Self) {
        self.blocked |= other.blocked;
        self.local |= other.local;
        self.mask_phone |= other.mask_phone;
        self.mask_email |= other.mask_email;
        self.hidden.extend(other.hidden.iter().copied());
        if let Some(set) = &other.targets {
            if let Some(own) = &mut self.targets {
                own.retain(|t| set.contains(t));
            } else {
                self.targets = Some(set.clone());
            }
        }
    }
    /// 检查目标是否符合本地与名单限制。
    pub fn permits(&self, c: &Config) -> bool {
        !self.blocked
            && c.url().is_ok_and(|u| {
                !self.local || matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            })
            && self
                .targets
                .as_ref()
                .is_none_or(|t| t.contains(&c.target()))
    }
    /// 清除禁止传输的敏感片段。
    pub fn clean(&self, s: &str) -> String {
        /// 识别正文中的敏感凭据信息。
        static SECRET: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(concat!(
            r"(?i)https?://[^\s<>]*(?:reset|verify|recover|token=|password|activate|magic.link)[^\s<>]*",
            r"|(?:验证码|校验码|授权码|动态码|密码|口令|verification code|one.time password|otp|passcode|security code|login code|api[ _-]?key|access[ _-]?token|bearer)[\s:：=为是-]*(?:is\s+)?[a-z0-9._/-]{4,}",
            r"|\b(?:sk-|gh[pousr]_|xox[baprs]-|eyJ)[a-z0-9._-]{8,}",
            r"|\b[0-9]{4,8}\s+(?:is your|是您的)",
            r"|[0-9]{17}[0-9x]|(?:[0-9][ -]?){12,18}[0-9]"
        )).unwrap()
        });
        /// 识别需要遮盖的号码。
        static PHONE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:\+?86[ -]?)?1[3-9](?:[ -]?[0-9]){9}|\+[0-9][0-9 ()-]{7,}[0-9]").unwrap()
        });
        /// 识别需要遮盖的邮箱地址。
        static EMAIL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)[\w.+%-]+@[\w.-]+\.[\w-]+").unwrap());
        let mut text = SECRET.replace_all(s, "[敏感信息]").into_owned();
        if self.mask_phone {
            text = PHONE.replace_all(&text, "[电话]").into_owned();
        }
        if self.mask_email {
            text = EMAIL.replace_all(&text, "[邮箱]").into_owned();
        }
        text
    }
    /// 按允许的字段重建可发送正文。
    fn body(&self, s: &str) -> String {
        if self.hidden.contains(&Field::Body) {
            return String::new();
        }
        let quote = self.hidden.contains(&Field::Quotes);
        let sign = self.hidden.contains(&Field::Signature);
        if !quote && !sign {
            return self.clean(s);
        }
        let mut lines = vec![];
        for line in s.lines() {
            let t = line.trim().to_lowercase();
            if quote
                && (t.contains("original message")
                    || t.contains("原始邮件")
                    || t.ends_with("wrote:")
                    || t.ends_with("写道：")
                    || t.starts_with("from:")
                    || t.starts_with("发件人："))
            {
                break;
            }
            if quote && t.starts_with('>') {
                continue;
            }
            if sign
                && (matches!(
                    t.as_str(),
                    "--" | "此致" | "谢谢！" | "regards," | "best regards,"
                ) || t.starts_with("sent from my")
                    || t.starts_with("发自我的"))
            {
                break;
            }
            lines.push(line);
        }
        self.clean(&lines.join("\n"))
    }
    /// Only copy the fields snapshots can use. Never copy credentials, files or raw headers.
    pub fn protect(&self, m: &Mail) -> Mail {
        let field = |f, s: &str| {
            if self.hidden.contains(&f) {
                String::new()
            } else {
                self.clean(s)
            }
        };
        Mail {
            owner: m.owner.clone(),
            id: m.id.clone(),
            folder: m.folder,
            time: m.time,
            spam_checked: m.spam_checked,
            from: field(Field::From, &m.from),
            to: field(Field::To, &m.to),
            cc: field(Field::Cc, &m.cc),
            subject: field(Field::Subject, &m.filtered(&m.subject)),
            body: self.body(&m.display_body()),
            ..Default::default()
        }
    }
}
impl Settings {
    /// 计算本次授权上下文的版本。
    pub fn context_revision(&self) -> String {
        if let Some(stamp) = &self.access.controls.approval_context {
            return stamp.clone();
        }
        revision((
            &self.access.allowed,
            &self.access.ask,
            self.access.on_demand,
            &self.access.controls.privacy,
            self.current().map(Config::target),
        ))
    }
    /// 过滤可以复用的历史内容。
    pub(crate) fn protected_history(&self, turns: &[Turn]) -> Vec<Turn> {
        let stamp = self.context_revision();
        let start = turns
            .iter()
            .rposition(|t| t.context != stamp)
            .map_or(0, |i| i + 1);
        let p = &self.access.controls.privacy;
        turns[start..]
            .iter()
            .rev()
            .take(6)
            .rev()
            .map(|t| Turn {
                ask: p.clean(&t.ask),
                answer: p.clean(&t.answer),
                ..t.clone()
            })
            .collect()
    }
}

impl Settings {
    /// 仅从已授权的邮件组成报告请求。
    pub fn report_request(&self, kind: Kind, source: Source, rows: &[Mail]) -> Result<Request> {
        use owl_core::model::Folder;
        ensure!(
            matches!(kind, Kind::Weekly | Kind::Daily)
                && matches!(source, Source::ManualReport | Source::Scheduled),
            "未知报告"
        );
        let owner = &rows.first().ok_or_else(|| anyhow!("报告没有邮件"))?.owner;
        ensure!(
            rows.iter().all(|m| &m.owner == owner
                && (m.folder == Folder::Inbox || kind == Kind::Weekly && m.folder == Folder::Sent)),
            "报告邮箱或文件夹不一致"
        );
        let scoped = self.scoped([owner.as_str()], source);
        let rule = if kind == Kind::Weekly {
            RuleId::Weekly
        } else {
            RuleId::Daily
        };
        ensure!(
            scoped.evaluate_rule(owner, rule, false).decision == Decision::Allow,
            "报告未经授权"
        );
        let n = rows.len().min(50);
        let limit = 3000 / n;
        let body = rows
            .iter()
            .take(n)
            .map(|row| {
                let row = scoped.access.controls.privacy.protect(row);
                let side = if row.folder == Folder::Sent {
                    "发"
                } else {
                    "收"
                };
                let text = format!(
                    "{} {side} {} {} {}",
                    owl_tasks::format_time(Some(row.time)),
                    row.contact(),
                    row.title(),
                    row.body
                );
                text.chars().take(limit - 1).collect::<String>() + "\n"
            })
            .collect::<String>();

        let data = Mail {
            owner: owner.clone(),
            body,
            ..Default::default()
        };
        let config = scoped.current().ok_or_else(|| anyhow!("请先启用模型"))?;
        let mut r = scoped.execute(Capability::Analyze, || {
            config.build_request(scoped.effective(), kind, &[&data], &[], "", self.output)
        })??;
        r.bind(&scoped, source, vec![owner.clone()]);
        Ok(r)
    }
}
