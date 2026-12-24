use super::*;
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Stats {
    #[serde(default)]
    pub keys: BTreeMap<String, KeyUsage>,
    // 旧供应商汇总没有密钥 ID，日志也不完整，不能据此拆分。
    #[serde(default, alias = "providers", deserialize_with = "read_totals")]
    pub legacy: BTreeMap<String, Totals>,
    pub logs: Vec<Log>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct KeyUsage {
    pub name: String,
    pub provider: String,
    pub totals: Totals,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Totals {
    pub calls: u64,
    pub errors: u64,
    pub input: u64,
    pub output: u64,
    pub missing: u64,
}
impl Totals {
    pub fn tokens(&self) -> u64 {
        self.input.saturating_add(self.output)
    }
}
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
#[derive(Clone, Serialize, Deserialize)]
pub struct Log {
    #[serde(default)]
    pub trace: Trace,
    #[serde(default)]
    pub key_id: String,
    #[serde(default)]
    pub key_name: String,
    pub time: i64,
    #[serde(deserialize_with = "read_provider")]
    pub provider: String,
    pub task: String,
    pub model: String,
    pub ms: u64,
    pub error: Option<String>,
    pub input: Option<u64>,
    pub output: Option<u64>,
}
impl Stats {
    pub fn tokens(&self) -> u64 {
        self.keys
            .values()
            .map(|k| &k.totals)
            .chain(self.legacy.values())
            .fold(0u64, |sum, t| sum.saturating_add(t.tokens()))
    }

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

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationTiming {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<SetupWait>,
    pub queue_ms: u64,
    pub credential_ms: u64,
    pub vault_db_ms: Option<u64>,
    pub vault_unlock_ms: Option<u64>,
    pub record_us: Option<u64>,
    pub client_ms: u64,
    pub http_ms: u64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum SetupWait {
    Credential,
    Client,
    #[serde(other)]
    Other,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Trace {
    #[serde(skip)]
    pub delivery: Option<Delivery>,
    // Aggregate local timing and counts only. Never record text or credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preparation_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync_active: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<TranslationTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reused_segments: Option<usize>,
    pub run: String,
    pub source: Option<Source>,
    pub attempt: u8,
    pub versions: String,
    pub notice: String,
    pub blocked: bool,
}
impl Trace {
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
    pub owners: Vec<String>,
    source: Source,
    stamp: String,
    rule: Option<RuleId>,
    history: Option<HistorySkill>,
}
impl Delivery {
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
