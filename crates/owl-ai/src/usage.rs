//! 按连接记录用量、执行上下文与分阶段耗时。
//! @author Andersen
use super::*;
/// 按连接统计模型使用情况。
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Stats {
    /// 分密钥累计的用量。
    #[serde(default)]
    pub keys: BTreeMap<String, KeyUsage>,
    // 旧供应商汇总没有密钥 ID，日志也不完整，不能据此拆分。
    #[serde(default, alias = "providers", deserialize_with = "read_totals")]
    pub legacy: BTreeMap<String, Totals>,
    /// 逐次调用的诊断明细。
    pub logs: Vec<Log>,
}
/// 单条连接的累计用量。
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct KeyUsage {
    /// 最后记录的配置名称。
    pub name: String,
    /// 连接所属服务商。
    pub provider: String,
    /// 合计请求和令牌数。
    pub totals: Totals,
}
/// 用于跨连接合并的计数器。
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Totals {
    /// 实际尝试次数。
    pub calls: u64,
    /// 失败次数。
    pub errors: u64,
    /// 累计输入令牌数。
    pub input: u64,
    /// 累计输出令牌数。
    pub output: u64,
    /// 未返回用量的调用次数。
    pub missing: u64,
}
impl Totals {
    /// 合计已知的输入输出令牌。
    pub fn tokens(&self) -> u64 {
        self.input.saturating_add(self.output)
    }
}
/// 恢复已有用量汇总。
fn read_totals<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<BTreeMap<String, Totals>, D::Error> {
    let mut totals = BTreeMap::<String, Totals>::deserialize(de)?;
    if let Some(old) = totals.remove(OLD_OPENAI) {
        let current = totals.entry(OPENAI.into()).or_default();
        current.calls = current.calls.saturating_add(old.calls);
        current.errors = current.errors.saturating_add(old.errors);
        current.missing = current.missing.saturating_add(old.missing);
        current.input = current.input.saturating_add(old.input);
        current.output = current.output.saturating_add(old.output);
    }
    Ok(totals)
}
/// 一次模型尝试的运行记录。
#[derive(Clone, Serialize, Deserialize)]
pub struct Log {
    /// 操作来源与版本信息。
    #[serde(default)]
    pub trace: Trace,
    /// 调用绑定的配置标识。
    #[serde(default)]
    pub key_id: String,
    /// 调用当时的配置名称。
    #[serde(default)]
    pub key_name: String,
    /// 发生时间戳。
    pub time: i64,
    /// 请求的服务商。
    #[serde(deserialize_with = "read_provider")]
    pub provider: String,
    /// 发起请求的任务名称。
    pub task: String,
    /// 实际请求的模型。
    pub model: String,
    /// 调用耗时，单位为毫秒。
    pub ms: u64,
    /// 可展示的失败说明。
    pub error: Option<String>,
    /// 服务商报告的输入令牌数。
    pub input: Option<u64>,
    /// 服务商报告的输出令牌数。
    pub output: Option<u64>,
}
impl Stats {
    /// 合计本次已知的令牌用量。
    pub fn tokens(&self) -> u64 {
        self.keys
            .values()
            .map(|k| &k.totals)
            .chain(self.legacy.values())
            .fold(0u64, |sum, t| sum.saturating_add(t.tokens()))
    }

    /// 同步更新累计值和明细。
    pub fn add(&mut self, entry: Log) {
        if entry.trace.blocked {
            self.logs.insert(0, entry);
            self.logs.truncate(100);
            return;
        }
        let usage = self.keys.entry(entry.key_id.clone()).or_default();
        usage.name.clone_from(&entry.key_name);
        usage.provider.clone_from(&entry.provider);
        let totals = &mut usage.totals;
        totals.calls += 1;
        totals.errors += u64::from(entry.error.is_some());
        totals.missing += u64::from(entry.input.is_none() || entry.output.is_none());
        totals.input = totals.input.saturating_add(entry.input.unwrap_or(0));
        totals.output = totals.output.saturating_add(entry.output.unwrap_or(0));
        self.logs.insert(0, entry);
        self.logs.truncate(100);
    }
}

/// 阅读翻译各阶段的耗时分解。
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationTiming {
    /// 主要等待环节。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<SetupWait>,
    /// 队列等待毫秒数。
    pub queue_ms: u64,
    /// 凭据准备毫秒数。
    pub credential_ms: u64,
    /// 凭据库访问毫秒数。
    pub vault_db_ms: Option<u64>,
    /// 系统解锁毫秒数。
    pub vault_unlock_ms: Option<u64>,
    /// 单条记录处理微秒数。
    pub record_us: Option<u64>,
    /// 客户端准备毫秒数。
    pub client_ms: u64,
    /// 网络请求毫秒数。
    pub http_ms: u64,
}

/// 请求准备阶段的等待原因。
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum SetupWait {
    /// 等待凭据可用。
    Credential,
    /// 等待模型客户端。
    Client,
    /// 其他启动等待。
    #[serde(other)]
    Other,
}
/// 关联同一业务操作下的调用和重试。
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Trace {
    /// 绑定传输前检查的上下文。
    #[serde(skip)]
    pub delivery: Option<Delivery>,
    // Aggregate local timing and counts only. Never record text or credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preparation_ms: Option<u64>,
    /// 准备期间是否有邮箱同步。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync_active: Option<bool>,
    /// 翻译任务的分阶段耗时。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<TranslationTiming>,
    /// 直接复用的片段数量。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reused_segments: Option<usize>,
    /// 跨尝试共用的运行标识。
    pub run: String,
    /// 发起操作的入口。
    pub source: Option<Source>,
    /// 从一开始的尝试序号。
    pub attempt: u8,
    /// 本次执行采用的策略版本。
    pub versions: String,
    /// 面向用户的调用说明。
    pub notice: String,
    /// 是否在传输前被拦截。
    pub blocked: bool,
}
impl Trace {
    /// 以新运行标识初始化首次尝试。
    pub fn new() -> Self {
        Self {
            run: uuid::Uuid::new_v4().to_string(),
            source: Some(Source::Assistant),
            attempt: 1,
            versions: format!(
                "策略{POLICY_VERSION} · 数据{DATA_VERSION} · 工具{TOOL_VERSION} · 技能{SKILL_VERSION} · 流程{WORKFLOW_VERSION}"
            ),
            ..Default::default()
        }
    }
}

/// Ephemeral only. Recheck the unpromoted policy just before each HTTP exchange.
#[derive(Clone)]
pub struct Delivery {
    /// 授权覆盖的邮箱键。
    pub owners: Vec<String>,
    /// 本次传输的触发来源。
    source: Source,
    /// 绑定隐私与授权配置的快照。
    stamp: String,
    /// 触发请求的规则。
    rule: Option<RuleId>,
    /// 单次历史处理限定的技能。
    history: Option<HistorySkill>,
}
impl Delivery {
    /// 提交前检查连接与授权是否仍一致。
    pub fn valid(&self, s: &Settings, key: &str) -> bool {
        let scoped = s.scoped(self.owners.iter().map(String::as_str), self.source);
        scoped.current().is_some_and(|c| c.usage_id() == key)
            && self.stamp == scoped.context_revision()
            && self.rule.is_none_or(|r| {
                (self.source == Source::ManualReport
                    || (self.source == Source::Incoming
                        && self.history.is_some_and(|h| h.rule() == r))
                    || s.automation.enabled.contains(&r))
                    && self
                        .owners
                        .iter()
                        .all(|owner| s.automation.includes(r, owner))
            })
    }
}
impl Request {
    /// 记录本次授权限定的来源和邮箱。
    pub(crate) fn bind(&mut self, scoped: &Settings, source: Source, owners: Vec<String>) {
        self.trace.source = Some(source);
        let rule = match self.kind {
            Kind::Threat => Some(RuleId::Threat),
            Kind::Spam => Some(RuleId::Spam),
            Kind::Prioritize => Some(RuleId::Quadrant),
            Kind::AutoTasks => Some(RuleId::Extract),
            Kind::Translate => Some(RuleId::Translate),
            Kind::Meeting => Some(RuleId::Meeting),
            Kind::ClientReply => Some(RuleId::Client),
            Kind::Daily => Some(RuleId::Daily),
            Kind::Weekly => Some(RuleId::Weekly),
            _ => None,
        };
        self.trace.delivery = Some(Delivery {
            owners,
            source,
            stamp: scoped.context_revision(),
            history: scoped.automation.history,
            rule,
        });
    }
}
