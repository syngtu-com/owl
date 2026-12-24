//! 规则的授权范围独立于当前收件箱筛选。缺少条目表示动态跟随所有已启用邮箱。

use chrono::{DateTime, Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleId {
    Security,
    ImageSafety,
    Threat,
    Spam,
    Quadrant,
    Extract,
    Translate,
    Invoice,
    Meeting,
    Client,
    Daily,
    Weekly,
    Retry,
    Confirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTime {
    /// 周一到周日，以本地日历为准。
    pub days: [bool; 7],
    pub minutes: u16,
}
impl ReportTime {
    pub fn time(self) -> String {
        format!("{:02}:{:02}", self.minutes / 60, self.minutes % 60)
    }
    pub fn due(self, now: DateTime<Local>) -> bool {
        self.days[now.weekday().num_days_from_monday() as usize]
            && now.hour() * 60 + now.minute() >= self.minutes as u32
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Automation {
    #[serde(skip)]
    pub history: Option<HistorySkill>,
    pub enabled: BTreeSet<RuleId>,
    pub scopes: BTreeMap<RuleId, BTreeSet<String>>,
    pub daily: ReportTime,
    pub weekly: ReportTime,
}
impl Default for Automation {
    fn default() -> Self {
        Self {
            history: None,
            enabled: BTreeSet::new(),
            scopes: BTreeMap::new(),
            daily: ReportTime {
                days: [true; 7],
                minutes: 540,
            },
            weekly: ReportTime {
                days: [false, false, false, false, true, false, false],
                minutes: 1020,
            },
        }
    }
}
impl Automation {
    pub fn includes(&self, rule: RuleId, owner: &str) -> bool {
        self.scopes.get(&rule).is_none_or(|s| s.contains(owner))
    }
}

/// One explicit history action. The shortlist excludes destructive and external operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistorySkill {
    Quadrant,
    Extract,
}
impl HistorySkill {
    pub fn rule(self) -> RuleId {
        match self {
            Self::Quadrant => RuleId::Quadrant,
            Self::Extract => RuleId::Extract,
        }
    }
    pub fn kind(self) -> super::Kind {
        match self {
            Self::Quadrant => super::Kind::Prioritize,
            Self::Extract => super::Kind::AutoTasks,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Quadrant => "四象限分类",
            Self::Extract => "提取待办",
        }
    }
    pub fn isolated(self, base: &super::Settings) -> super::Settings {
        let mut s = base.clone();
        s.automation.enabled.retain(|r| {
            matches!(
                r,
                RuleId::Security | RuleId::ImageSafety | RuleId::Threat | RuleId::Retry
            )
        });
        s.automation.enabled.insert(self.rule());
        s.automation.history = Some(self);
        s
    }
}
