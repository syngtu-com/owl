//! 规则的授权范围独立于当前收件箱筛选。缺少条目表示动态跟随所有已启用邮箱。
//! @author Andersen

use chrono::{DateTime, Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 持久化的自动化规则标识。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleId {
    /// 本机安全复核。
    Security,
    /// 远程图片安全检查。
    ImageSafety,
    /// 模型辅助威胁判定。
    Threat,
    /// 垃圾邮件识别。
    Spam,
    /// 待办优先级分类。
    Quadrant,
    /// 来信提取待办。
    Extract,
    /// 自动翻译与概括。
    Translate,
    /// 发票识别。
    Invoice,
    /// 会议邀请处理。
    Meeting,
    /// 客户回复建议。
    Client,
    /// 每日邮件汇总。
    Daily,
    /// 每周邮件汇总。
    Weekly,
    /// 瞬时失败重试。
    Retry,
    /// 发送前确认。
    Confirm,
}

/// 按本地日历安排的报告时刻。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTime {
    /// 周一到周日，以本地日历为准。
    pub days: [bool; 7],
    /// 从当天零点起的分钟数。
    pub minutes: u16,
}
impl ReportTime {
    /// 格式化为小时和分钟。
    pub fn time(self) -> String {
        format!("{:02}:{:02}", self.minutes / 60, self.minutes % 60)
    }
    /// 判断本地日期和时间是否满足计划。
    pub fn due(self, now: DateTime<Local>) -> bool {
        self.days[now.weekday().num_days_from_monday() as usize]
            && now.hour() * 60 + now.minute() >= self.minutes as u32
    }
}

/// 独立于当前收件视图的规则配置。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Automation {
    /// 本次历史处理选中的单一技能。
    #[serde(skip)]
    pub history: Option<HistorySkill>,
    /// 已开启的规则集合。
    pub enabled: BTreeSet<RuleId>,
    /// 每项规则限定的邮箱键，缺省跟随启用邮箱。
    pub scopes: BTreeMap<RuleId, BTreeSet<String>>,
    /// 日报执行计划。
    pub daily: ReportTime,
    /// 周报执行计划。
    pub weekly: ReportTime,
}
impl Default for Automation {
    /// 默认不主动执行收件规则。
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
    /// 判断邮箱是否属于规则范围。
    pub fn includes(&self, rule: RuleId, owner: &str) -> bool {
        self.scopes.get(&rule).is_none_or(|s| s.contains(owner))
    }
}

/// One explicit history action. The shortlist excludes destructive and external operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistorySkill {
    /// 历史邮件四象限分类。
    Quadrant,
    /// 历史邮件提取任务。
    Extract,
}
impl HistorySkill {
    /// 定位沿用的自动化开关。
    pub fn rule(self) -> RuleId {
        match self {
            Self::Quadrant => RuleId::Quadrant,
            Self::Extract => RuleId::Extract,
        }
    }
    /// 对应的模型任务类型。
    pub fn kind(self) -> super::Kind {
        match self {
            Self::Quadrant => super::Kind::Prioritize,
            Self::Extract => super::Kind::AutoTasks,
        }
    }
    /// 历史处理确认页名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Quadrant => "四象限分类",
            Self::Extract => "提取待办",
        }
    }
    /// 生成仅运行所选技能的临时设置。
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
