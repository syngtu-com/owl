use super::*;
use chrono::{DateTime, Local};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Overflow {
    Alert,
    #[default]
    Automation,
    All,
}
impl Overflow {
    pub fn label(self) -> &'static str {
        match self {
            Self::Alert => "仅提醒",
            Self::Automation => "暂停自动化",
            Self::All => "暂停全部调用",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    /// Daily calls, monthly calls, daily tokens, monthly tokens. Zero disables a ceiling.
    pub limits: [u64; 4],
    pub warning: u8,
    pub overflow: Overflow,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            limits: [0; 4],
            warning: 80,
            overflow: Overflow::Automation,
        }
    }
}
pub const METRICS: [&str; 4] = ["每日调用", "每月调用", "每日 Token", "每月 Token"];
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger(pub BTreeMap<String, BTreeMap<String, [u64; 2]>>);
#[derive(Default, Debug)]
pub struct Status {
    pub paused: bool,
    pub message: String,
}
impl Ledger {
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
    pub fn record(&mut self, key: String, date: String, tokens: Option<u64>) {
        let entry = self.0.entry(date).or_default().entry(key).or_default();
        let index = usize::from(tokens.is_some());
        entry[index] = entry[index].saturating_add(tokens.unwrap_or(1));
        let now = Local::now().format("%Y-%m").to_string();
        self.0.retain(|k, _| k.as_str() >= now.as_str());
    }
}
pub fn day(at: i64) -> String {
    DateTime::from_timestamp(at, 0)
        .unwrap_or_default()
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string()
}
pub type Receipt = std::pin::Pin<Box<dyn Future<Output = Result<String>> + Send>>;
pub trait Meter: Send + Sync {
    /// None reserves exactly one HTTP attempt, Some settles its reported usage.
    fn record(&self, log: &Log, tokens: Option<u64>) -> Receipt;
}
