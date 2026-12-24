//! 本机待办与邮件分析。模型只能提供候选内容，状态、关联邮件、提醒由客户端决定。
//! @author Andersen
use anyhow::{Result, anyhow, ensure};
use chrono::{Local, NaiveDateTime, TimeZone};
use owl_core::model::Mail;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// 任务的紧急程度与重要性分类。
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Quadrant {
    /// 重要且紧急。
    Q1,
    /// 重要但不紧急。
    #[default]
    Q2,
    /// 紧急但不重要。
    Q3,
    /// 非紧急且非重要。
    Q4,
}
impl Quadrant {
    /// 四象限的界面排列顺序。
    pub const ALL: [Self; 4] = [Self::Q1, Self::Q2, Self::Q3, Self::Q4];
    /// 显示象限名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Q1 => "重要且紧急",
            Self::Q2 => "重要不紧急",
            Self::Q3 => "紧急不重要",
            Self::Q4 => "不重要不紧急",
        }
    }
    /// 说明对应的时间安排建议。
    pub fn hint(self) -> &'static str {
        match self {
            Self::Q1 => "立即处理",
            Self::Q2 => "安排时间",
            Self::Q3 => "考虑委派",
            Self::Q4 => "稍后再看",
        }
    }
    /// 返回面板中固定的象限下标。
    pub fn index(self) -> usize {
        self as usize
    }
}
/// 指向原信的稳定引用。
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Source {
    /// 邮件所属账号键。
    pub owner: String,
    /// 原始邮件编号。
    pub id: String,
    /// 创建任务时记录的原信标题。
    pub subject: String,
}
impl Source {
    /// 从邮件提取最小来源信息。
    pub fn of(m: &Mail) -> Self {
        Self {
            owner: m.owner.clone(),
            id: m.id.clone(),
            subject: m.title().chars().take(200).collect(),
        }
    }
    /// 同时匹配邮箱和邮件标识。
    pub fn matches(&self, m: &Mail) -> bool {
        self.owner == m.owner && self.id == m.id
    }
}

/// 用户待办或待确认的候选事项。
#[derive(Clone, Serialize, Deserialize)]
pub struct Todo {
    /// 任务唯一编号。
    pub id: Uuid,
    /// 用户可编辑的任务名称。
    pub title: String,
    /// 相关人员。
    pub person: String,
    /// 可选截止时间戳。
    pub due: Option<i64>,
    /// 任务所在象限。
    pub quadrant: Quadrant,
    /// 是否启用到期提醒。
    pub remind: bool,
    /// 当前截止时刻是否已通知。
    pub notified: bool,
    /// 是否已完成。
    pub done: bool,
    /// 任务关联的原始来信。
    pub source: Option<Source>,
    /// 是否仍等待用户确认。
    pub suggested: bool,
    /// 用于候选去重的最初提取结果。
    pub extracted_title: Option<String>,
    /// 本地创建时间戳。
    pub created: i64,
}
impl Todo {
    /// 按给定象限和来源创建待办。
    pub fn new(q: Quadrant, source: Option<Source>) -> Self {
        Self {
            id: Uuid::new_v4(),
            title: String::new(),
            person: String::new(),
            due: None,
            quadrant: q,
            remind: true,
            notified: false,
            done: false,
            source,
            suggested: false,
            extracted_title: None,
            created: Local::now().timestamp_millis(),
        }
    }
    /// 对照来源与内容识别重复任务。
    pub fn matches(&self, other: &Self) -> bool {
        self.id == other.id
            || (self.extracted_title.is_some()
                && other.extracted_title.is_some()
                && self
                    .source
                    .as_ref()
                    .zip(other.source.as_ref())
                    .is_some_and(|(a, b)| a.owner == b.owner && a.id == b.id)
                && self.extracted_title == other.extracted_title)
    }
    /// 校验可保存的任务字段。
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty()
                && self.title.chars().count() <= 160
                && !self.title.chars().any(char::is_control),
            "请输入 1 至 160 字的待办标题"
        );
        ensure!(
            self.person.chars().count() <= 64 && !self.person.chars().any(char::is_control),
            "负责人最多 64 字"
        );
        Ok(())
    }
    /// 判断当前是否应提示到期。
    pub fn needs_alert(&self, now: i64) -> bool {
        self.remind
            && !self.suggested
            && !self.done
            && !self.notified
            && self.due.is_some_and(|d| d <= now)
    }
}
/// 将表单时间解析为可选时间戳。
pub fn parse_time(value: &str) -> Result<Option<i64>> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let dt = NaiveDateTime::parse_from_str(value.trim(), "%Y-%m-%d %H:%M")
        .map_err(|_| anyhow!("截止时间请按 年-月-日 时:分 填写，例如 2027-01-15 14:30"))?;
    let at = Local
        .from_local_datetime(&dt)
        .single()
        .ok_or_else(|| anyhow!("该本地时间无效或有歧义，请换一个时间"))?;
    Ok(Some(at.timestamp()))
}
/// 将截止时间还原为表单文字。
pub fn format_time(t: Option<i64>) -> String {
    t.and_then(|x| Local.timestamp_opt(x, 0).single())
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}
/// 单封邮件的任务分析记录。
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
pub struct Analysis {
    /// 已判定的邮件优先级。
    pub quadrant: Option<Quadrant>,
    /// 是否已完成待办提取。
    pub extracted: bool,
}
/// 任务列表的筛选模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Filter {
    /// 尚未完成的事项。
    #[default]
    Open,
    /// 当天到期的事项。
    Today,
    /// 临近截止的事项。
    Soon,
    /// 已超过截止时间的事项。
    Late,
    /// 已完成的事项。
    Done,
    /// 尚未确认的建议。
    Review,
    /// 需要提醒的事项。
    Alerts,
}
impl Filter {
    /// 常用筛选入口的排列顺序。
    pub const ALL: [Self; 6] = [
        Self::Open,
        Self::Today,
        Self::Soon,
        Self::Late,
        Self::Done,
        Self::Review,
    ];
    /// 显示当前筛选条件。
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "未完成",
            Self::Today => "今天",
            Self::Soon => "未来 7 天",
            Self::Late => "已逾期",
            Self::Done => "已完成",
            Self::Review => "待确认",
            Self::Alerts => "全部邮箱到期提醒",
        }
    }
    /// 结合本地时间判断任务是否命中。
    pub fn includes(self, t: &Todo, now: i64) -> bool {
        if t.suggested {
            return self == Self::Review;
        }
        if t.done {
            return self == Self::Done;
        }
        match self {
            Self::Open => true,
            Self::Today => t.due.is_some_and(|d| {
                Local.timestamp_opt(d, 0).single().map(|x| x.date_naive())
                    == Local.timestamp_opt(now, 0).single().map(|x| x.date_naive())
            }),
            Self::Soon => t.due.is_some_and(|d| d >= now && d <= now + 604800),
            Self::Late => t.due.is_some_and(|d| d < now),
            Self::Alerts => t.remind && t.due.is_some_and(|d| d <= now),
            Self::Done | Self::Review => false,
        }
    }
}
/// 严格解析模型返回的结构化内容。
fn decode<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let text = text.trim();
    let raw = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .and_then(|t| t.strip_suffix("```"))
        .unwrap_or(text)
        .trim();
    serde_json::from_str(raw)
        .map_err(|_| anyhow!("模型未返回有效的结构化结果，未更改任何待办或分类"))
}
/// 提取有效的象限判定。
pub fn quadrant(text: &str) -> Result<Quadrant> {
    /// 仅允许包含象限结果的响应。
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Label {
        /// 判定出的任务优先级。
        quadrant: Quadrant,
    }
    Ok(decode::<Label>(text)?.quadrant)
}
/// 解析模型建议允许填写的字段。
pub fn parse_proposals(text: &str) -> Result<Vec<Todo>> {
    /// 一次提取返回的候选列表。
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Items {
        /// 待逐项核验的模型建议。
        tasks: Vec<Item>,
    }
    /// 单个任务候选的输入结构。
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Item {
        /// 建议的任务标题。
        title: String,
        /// 识别出的相关人员。
        person: Option<String>,
        /// 原文中的截止时间。
        due: Option<String>,
        /// 建议放入的象限。
        quadrant: Quadrant,
    }
    let raw: Items = decode(text)?;
    ensure!(raw.tasks.len() <= 12, "一次最多提取 12 项待办");
    let mut tasks: Vec<Todo> = vec![];
    for item in raw.tasks {
        let mut t = Todo::new(item.quadrant, None);
        t.title = item.title.trim().to_owned();
        t.extracted_title = Some(t.title.to_lowercase());
        t.person = item.person.unwrap_or_default().trim().to_string();
        t.due = parse_time(&item.due.unwrap_or_default())?;
        t.suggested = true;
        t.validate()?;
        if !tasks.iter().any(|x| x.extracted_title == t.extracted_title) {
            tasks.push(t)
        }
    }
    Ok(tasks)
}
/// 为已核验的候选绑定原信。
pub fn proposals(text: &str, source: &Source) -> Result<Vec<Todo>> {
    let mut items = parse_proposals(text)?;
    for item in &mut items {
        item.source = Some(source.clone());
    }
    Ok(items)
}

/// 任务视图使用的本机状态。
#[derive(Default)]
pub struct PlannerData {
    /// 手动任务和自动提取建议。
    pub todos: Vec<Todo>,
    /// 按邮箱和邮件分组的分析结果。
    pub labels: HashMap<(String, String), Analysis>,
}
impl PlannerData {
    /// 查找当前来信的已保存分析。
    pub fn analysis(&self, m: &Mail) -> Analysis {
        self.labels
            .get(&(m.owner.clone(), m.id.clone()))
            .copied()
            .unwrap_or_default()
    }
    /// 将已提交的变更应用到内存列表。
    pub fn apply(&mut self, change: Change) {
        for todo in change.put {
            if let Some(old) = self.todos.iter_mut().find(|t| t.id == todo.id) {
                *old = todo
            } else {
                self.todos.push(todo)
            }
        }
        if let Some(id) = change.delete {
            self.todos.retain(|t| t.id != id);
        }
        if let Some((owner, id, label)) = change.label {
            self.labels.insert((owner, id), label);
        }
    }
}
/// 一次保存需要同步的任务与标记。
#[derive(Default, Clone)]
pub struct Change {
    /// 待新增或替换的任务。
    pub put: Vec<Todo>,
    /// 需要移除的任务编号。
    pub delete: Option<Uuid>,
    /// 同次提交的来源分析标记。
    pub label: Option<(String, String, Analysis)>,
}
impl PlannerData {
    /// 检查候选是否已存在。
    pub fn has(&self, t: &Todo) -> bool {
        self.todos.iter().any(|x| x.matches(t) && !x.suggested)
    }
    /// 按标识找回当前任务。
    pub fn task(&self, id: Uuid) -> Result<Todo> {
        self.todos
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| anyhow!("找不到该待办"))
    }
    /// 过滤重复建议并形成待确认变更。
    pub fn candidates(&self, items: Vec<Todo>, confirm: bool) -> Vec<Todo> {
        let mut result = Vec::new();
        for mut t in items {
            if let Some(old) = self.todos.iter().find(|x| x.matches(&t)) {
                if !confirm || !old.suggested {
                    continue;
                }
                t = old.clone();
            }
            if confirm {
                t.suggested = false;
            }
            if !result.iter().any(|x: &Todo| x.matches(&t)) {
                result.push(t);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 模型只能提供候选字段。
    #[test]
    fn proposals_only_allow_candidate_fields() -> Result<()> {
        let m = owl_core::sample::letters().remove(0);
        let source = Source::of(&m);
        let items = proposals(
            r#"```json
        {"tasks":[{"title":" 核对打样 ","person":"小李","due":"2027-01-20 12:45","quadrant":"Q1"},{"title":"核对打样","quadrant":"Q2"}]}
        ```"#,
            &source,
        )?;
        assert_eq!(items.len(), 1);
        let t = &items[0];
        assert!(t.suggested && !t.done && !t.notified && !t.needs_alert(i64::MAX));
        assert!(t.source.as_ref().unwrap().matches(&m));
        assert_eq!(format_time(t.due), "2027-01-20 12:45");
        assert_eq!(t.person, "小李");
        assert!(parse_proposals(r#"{"tasks":[]}"#)?.is_empty());
        for object in [
            r#"{"title":"","quadrant":"Q3"}"#,
            r#"{"title":"打开","quadrant":"Q1","done":true}"#,
            r#"{"title":"误报","quadrant":"Q2","due":"2027-02-29 20:00"}"#,
            r#"{"title":"隐藏","quadrant":"Q4","source":null}"#,
        ] {
            assert!(parse_proposals(&format!(r#"{{"tasks":[{object}]}}"#)).is_err());
        }
        assert_eq!(quadrant(r#"{"quadrant":"Q3"}"#)?, Quadrant::Q3);
        assert!(quadrant(r#"{"quadrant":"Q5"}"#).is_err());
        assert!(quadrant(r#"{"quadrant":"Q3","move":"trash"}"#).is_err());
        Ok(())
    }

    /// 验证截止时间筛选与提醒状态转换。
    #[test]
    fn due_filter_and_reminder_lifecycle() -> Result<()> {
        let now = parse_time("2027-05-18 12:00")?.unwrap();
        let mut t = Todo::new(Quadrant::Q2, None);
        assert!(!t.needs_alert(now));
        t.due = Some(now);
        assert!(Filter::Today.includes(&t, now));
        assert!(Filter::Soon.includes(&t, now - 604800));
        assert!(!Filter::Soon.includes(&t, now - 604801));
        assert!(!t.needs_alert(now - 1));
        assert!(t.needs_alert(now) && t.needs_alert(now + 3600));
        assert!(Filter::Alerts.includes(&t, now));
        assert!(Filter::Late.includes(&t, now + 1));
        t.notified = true;
        assert!(!t.needs_alert(now + 1));
        t.notified = false;
        t.done = true;
        assert!(Filter::Done.includes(&t, now) && !Filter::Today.includes(&t, now));
        assert!(!t.needs_alert(now));
        t.done = false;
        t.suggested = true;
        assert!(Filter::Review.includes(&t, now) && !Filter::Open.includes(&t, now));
        assert!(!t.needs_alert(now));
        t.suggested = false;
        t.remind = false;
        assert!(!t.needs_alert(now));
        assert!(!Filter::Alerts.includes(&t, now));
        Ok(())
    }
}
