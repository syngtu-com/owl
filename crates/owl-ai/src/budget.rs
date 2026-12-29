//! 按连接和自然日累计模型用量，并判断当前请求能否继续。
//! @author Andersen
use super::*;
use chrono::{DateTime, Local};

/// 超出调用或用量上限后的处理方式。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Overflow {
    /// 仅提示用量风险。
    Alert,
    /// 只暂停后台自动调用。
    #[default]
    Automation,
    /// 暂停所有模型调用。
    All,
}
impl Overflow {
    /// 展示超限影响范围。
    pub fn label(self) -> &'static str {
        match self {
            Self::Alert => "仅提醒",
            Self::Automation => "暂停自动化",
            Self::All => "暂停全部调用",
        }
    }
}
/// 调用次数和令牌用量上限。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    /// Daily calls, monthly calls, daily tokens, monthly tokens. Zero disables a ceiling.
    pub limits: [u64; 4],
    /// 接近上限的预警百分比。
    pub warning: u8,
    /// 触及上限后的限制范围。
    pub overflow: Overflow,
}
impl Default for Budget {
    /// 默认不限额，预警线为百分之八十。
    fn default() -> Self {
        Self {
            limits: [0; 4],
            warning: 80,
            overflow: Overflow::Automation,
        }
    }
}
/// 四个限额槽位对应的统计口径。
pub const METRICS: [&str; 4] = ["每日调用", "每月调用", "每日 Token", "每月 Token"];
/// 按密钥和日期累计的预算账本。
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger(pub BTreeMap<String, BTreeMap<String, [u64; 2]>>);
/// 针对本次调用的预算判断。
#[derive(Default, Debug)]
pub struct Status {
    /// 当前请求是否应暂停。
    pub paused: bool,
    /// 预警或拦截的可见原因。
    pub message: String,
    /// 与当前提示对应的计量事实，仅用于展示，不持久化或参与判定。
    pub notice: Option<BudgetNotice>,
}
/// 预演按原有优先级选择的单个预警或超限原因。
#[derive(Clone, Copy, Debug)]
pub struct BudgetNotice {
    /// 是否应用当前密钥上限。
    pub per_key: bool,
    /// 与 METRICS 相同的计量槽位。
    pub metric: usize,
    /// 已使用的调用次数或令牌数。
    pub used: u64,
    /// 当前槽位的上限，单位与用量相同。
    pub maximum: u64,
    /// 未超限时为空，只提醒接近上限。
    pub effect: Option<Overflow>,
}
impl Ledger {
    /// 汇总指定密钥或全部密钥的日月用量。
    pub fn totals(&self, key: Option<&str>, date: &str) -> [u64; 4] {
        let mut result = [0u64; 4];
        for (day, entries) in &self.0 {
            if day.get(..7) != date.get(..7) {
                continue;
            }
            for (id, [calls, tokens]) in entries {
                if key.is_some_and(|k| k != id) {
                    continue;
                }
                for (i, v) in [*calls, *tokens].into_iter().enumerate() {
                    let j = i * 2;
                    if day == date {
                        result[j] = result[j].saturating_add(v);
                    }
                    result[j + 1] = result[j + 1].saturating_add(v);
                }
            }
        }
        result
    }
    /// 同时应用全局上限和密钥上限。
    pub fn status(&self, controls: &Controls, key: &str, automatic: bool, date: &str) -> Status {
        let mut status = Status::default();
        for (scope, alias, b) in [
            (None, "全局", controls.budget),
            (
                Some(key),
                "当前密钥",
                controls.keys.get(key).copied().unwrap_or_default(),
            ),
        ] {
            let used = self.totals(scope, date);
            for (i, max) in b.limits.into_iter().enumerate() {
                if max == 0 {
                    continue;
                }
                let full = used[i] >= max;
                let pause = full
                    && (b.overflow == Overflow::All
                        || automatic && b.overflow == Overflow::Automation);
                if full || used[i].saturating_mul(100) >= max.saturating_mul(b.warning.into()) {
                    status.notice = Some(BudgetNotice {
                        per_key: scope.is_some(),
                        metric: i,
                        used: used[i],
                        maximum: max,
                        effect: full.then_some(b.overflow),
                    });
                    status.message = format!(
                        "{alias}{}已用 {} / {max} · {}",
                        METRICS[i],
                        used[i],
                        if full {
                            b.overflow.label()
                        } else {
                            "即将达限"
                        }
                    );
                    if pause {
                        status.paused = true;
                        return status;
                    }
                }
            }
        }
        status
    }
    /// 记入一次尝试及可用的令牌统计。
    pub fn record(&mut self, key: String, date: String, tokens: Option<u64>) {
        let entry = self.0.entry(date).or_default().entry(key).or_default();
        let index = usize::from(tokens.is_some());
        entry[index] = entry[index].saturating_add(tokens.unwrap_or(1));
        let now = Local::now().format("%Y-%m").to_string();
        self.0.retain(|k, _| k.as_str() >= now.as_str());
    }
}
/// 将时间戳转换为本地记账日期。
pub fn day(at: i64) -> String {
    DateTime::from_timestamp(at, 0)
        .unwrap_or_default()
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string()
}
/// 实际计量事务因超限而拒绝请求。原说明仅用于现有审计，窗口使用固定错误码。
#[derive(Debug, Clone)]
pub struct BudgetExceeded(pub String);
impl std::fmt::Display for BudgetExceeded {
    /// 保留原有诊断和审计内容。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for BudgetExceeded {}

/// 计量操作异步返回的记录标识。
pub type Receipt = std::pin::Pin<Box<dyn Future<Output = Result<String>> + Send>>;
/// 对接持久化用量和预算检查。
pub trait Meter: Send + Sync {
    /// None reserves exactly one HTTP attempt, Some settles its reported usage.
    fn record(&self, log: &Log, tokens: Option<u64>) -> Receipt;
}
