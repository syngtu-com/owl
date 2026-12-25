//! 协调待办编辑、四象限分类与到期提醒。
//! @author Andersen
use super::*;
use crate::{
    store::todos::{Change, PlannerData},
    todo::{self, Filter, Quadrant, Todo},
};
use anyhow::{anyhow, ensure};
use std::{collections::HashSet, time::Duration};
use uuid::Uuid;

/// 待办工作区的浏览方式。
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mode {
    /// 按筛选结果列出任务。
    #[default]
    List,
    /// 按四象限展示任务。
    Matrix,
    /// 展示邮件的四象限分类。
    Mail,
}
/// 待办面板发出的操作。
#[derive(Clone, Copy)]
pub(super) enum TaskAction {
    /// 展开任务管理页。
    Open,
    /// 切换四象限看板。
    Board(bool),
    /// 查看尚未分类的邮件。
    Unassigned,
    /// 更改任务浏览方式。
    Mode(Mode),
    /// 选择当前任务范围。
    Filter(Filter),
    /// 在指定象限创建任务。
    New(Quadrant),
    /// 以原信作为待办来源。
    FromMail(usize),
    /// 修改已保存的任务。
    Edit(Uuid),
    /// 提交当前表单。
    Save,
    /// 退出未保存的编辑。
    Cancel,
    /// 请求移除任务。
    Delete,
    /// 确认删除选定任务。
    ConfirmDelete,
    /// 切换任务完成状态。
    Done(Uuid),
    /// 确认模型给出的候选事项。
    Accept(Uuid),
    /// 回到任务关联的原信。
    Source(Uuid),
    /// 调整当前任务象限。
    Priority(Quadrant),
    /// 设置截止时间。
    Time(i64),
    /// 切换到期提醒。
    Remind,
    /// 从现有任务中选择目标。
    Choose(Uuid),
    /// 核对并修改候选内容。
    EditProposal(usize, usize),
    /// 导入选定的待办建议。
    Import(usize),
    /// 暂时忽略当前提示。
    Dismiss,
    /// 展示需要处理的提醒。
    Alerts,
    /// 定位当前邮件。
    Mail(usize),
    /// 直接调整邮件所属象限。
    SetMail(usize, Quadrant),
}
/// 单项待办编辑表单。
pub(super) struct EditTask {
    /// 正在修改的任务快照。
    pub task: Todo,
    /// 任务名称输入。
    pub title: Field,
    /// 相关人员输入。
    pub person: Field,
    /// 可选截止时间输入。
    pub due: Field,
    /// 表单校验提示。
    pub error: String,
    /// 是否等待删除确认。
    pub confirm: bool,
}
/// 本机待办的视图与编辑状态。
#[derive(Default)]
pub(super) struct Planner {
    /// 四象限区域的滚动位置。
    pub matrix_scroll: ScrollHandle,
    /// 各看板单元格独立的滚动状态。
    pub cell_scroll: [ScrollHandle; 8],
    /// 已载入的任务和来源标记。
    pub data: PlannerData,
    /// 是否打开任务面板。
    pub visible: bool,
    /// 是否展示邮件分类看板。
    pub mail_board: bool,
    /// 是否只查看待分类邮件。
    pub unassigned: bool,
    /// 当前工作区的显示模式。
    pub mode: Mode,
    /// 应用于任务列表的筛选条件。
    pub filter: Filter,
    /// 尚未关闭的编辑表单。
    pub form: Option<EditTask>,
    /// 本次会话中已忽略的提示。
    pub skipped: HashSet<Uuid>,
    /// 正在等待用户查看的到期任务。
    pub alerts: Vec<Uuid>,
}
impl std::ops::Deref for Planner {
    /// 供界面直接读取的任务数据类型。
    type Target = PlannerData;
    /// 通过面板访问加载的任务集合。
    fn deref(&self) -> &PlannerData {
        &self.data
    }
}
impl Owl {
    /// 判断当前筛选下是否显示任务。
    pub(super) fn task_visible(&self, t: &Todo) -> bool {
        t.source.as_ref().is_none_or(|s| {
            self.profiles
                .accounts
                .iter()
                .any(|a| a.key() == s.owner && self.profiles.includes(a))
        })
    }
    /// 持久化任务及关联标记并刷新视图。
    pub(super) fn save_tasks(&mut self, change: Change, cx: &mut Context<Self>) {
        let rx = self.db.save_todos(change.clone());
        self.planner.data.apply(change);
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "待办或分类未写入本地数据库，请检查磁盘空间".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }
    /// 提交单项任务的新增或编辑。
    fn put_task(&mut self, task: Todo, cx: &mut Context<Self>) {
        self.planner.alerts.retain(|x| *x != task.id);
        if self
            .planner
            .data
            .todos
            .iter()
            .any(|t| t.id == task.id && t.notified)
        {
            cx.dismiss_system_notification(&task_tag(task.id)).detach();
        }
        self.save_tasks(
            Change {
                put: vec![task],
                ..Default::default()
            },
            cx,
        )
    }
    /// 启动周期性到期检查。
    pub(super) fn start_reminders(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.check_due(cx)).is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
            }
        })
        .detach();
    }
    /// 找出尚未提示的到期任务。
    fn check_due(&mut self, cx: &mut Context<Self>) {
        let now = Local::now().timestamp();
        let mut due = vec![];
        for t in &self.planner.data.todos {
            if t.needs_alert(now) {
                let mut item = t.clone();
                item.notified = true;
                if self.desktop.preferences.tasks {
                    cx.show_system_notification(SystemNotification {
                        tag: task_tag(t.id).into(),
                        title: format!("{} · 待办到期", self.product.name).into(),
                        body: "有一项待办已到期，点击查看".into(),
                        actions: vec![],
                    });
                }
                self.planner.alerts.push(t.id);
                due.push(item);
            }
        }
        if !due.is_empty() {
            self.save_tasks(
                Change {
                    put: due,
                    ..Default::default()
                },
                cx,
            );
            cx.notify();
        } else if self.planner.visible {
            cx.notify();
        }
    }
    /// 为新建或已有待办准备编辑表单。
    pub(super) fn edit_todo(&mut self, t: Todo, w: &mut Window, cx: &mut Context<Self>) {
        let name = field("需要做什么？", &t.title, w, cx);
        name.update(cx, |s, cx| s.focus(w, cx));
        self.planner.form = Some(EditTask {
            title: name,
            person: field("可选", &t.person, w, cx),
            due: field(
                "YYYY-MM-DD HH:MM，留空不设截止时间",
                &todo::format_time(t.due),
                w,
                cx,
            ),
            task: t,
            error: String::new(),
            confirm: false,
        });
    }
    /// 提取当前回答中的有效候选项。
    fn proposal_items(&self, index: usize) -> Result<&[Todo]> {
        self.ai
            .chat
            .as_ref()
            .and_then(|c| self.ai.session(c.id))
            .and_then(|s| s.turns().get(index))
            .and_then(|t| t.proposals.as_deref())
            .ok_or_else(|| anyhow!("未找到待办建议"))
    }
    /// 从任务定位仍可查看的原始来信。
    pub(super) fn view_original(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.planner.visible = false;
        self.planner.mail_board = false;
        self.query.clear();
        self.search.update(cx, |s, cx| s.set_value("", w, cx));
        self.outputs.library = false;
        self.review_drafts = false;
        self.folder = self.mails[index].folder;
        self.select(index, cx);
        if let Some(i) = self.visible().iter().position(|x| *x == index) {
            self.list_scroll.scroll_to_item(i, ScrollStrategy::Top);
        }
    }
    /// 路由待办操作与提醒处理。
    pub(super) fn task_action(
        &mut self,
        op: TaskAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        use TaskAction::*;
        match op {
            Board(show) => {
                self.planner.mail_board = show;
                self.planner.unassigned = false;
                self.focus.focus(w, cx);
            }
            Unassigned => self.planner.unassigned ^= true,
            Open | Alerts => {
                self.outputs.back = None;
                self.outputs.plan = None;
                self.outputs.library = false;
                self.planner.mail_board = false;
                self.planner.visible = true;
                if matches!(op, Alerts) {
                    self.planner.mode = self::Mode::List;
                    self.planner.filter = self::Filter::Alerts;
                    self.planner.alerts.clear();
                } else if self.planner.filter == self::Filter::Alerts {
                    self.planner.filter = self::Filter::Open;
                }
                self.query.clear();
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                self.focus.focus(w, cx);
            }
            Dismiss => self.planner.alerts.clear(),
            Mode(mode) => self.planner.mode = mode,
            Filter(filter) => self.planner.filter = filter,
            New(q) => self.edit_todo(Todo::new(q, None), w, cx),
            FromMail(i) => {
                let m = self.mails.get(i).ok_or_else(|| anyhow!("原邮件不可用"))?;
                let mut t = Todo::new(
                    self.planner.data.analysis(m).quadrant.unwrap_or_default(),
                    Some(crate::todo::Source::of(m)),
                );
                t.title = m.title().chars().take(160).collect();
                self.edit_todo(t, w, cx)
            }
            Edit(id) => self.edit_todo(self.planner.task(id)?, w, cx),
            EditProposal(i, j) => {
                let t = self
                    .proposal_items(i)?
                    .get(j)
                    .ok_or_else(|| anyhow!("待办建议不存在"))?
                    .clone();
                let t = self
                    .planner
                    .candidates(vec![t], true)
                    .pop()
                    .ok_or_else(|| anyhow!("已添加该待办"))?;
                self.edit_todo(t, w, cx);
            }
            Choose(id) => {
                if !self.planner.skipped.remove(&id) {
                    self.planner.skipped.insert(id);
                }
            }
            Import(i) => {
                let items = self
                    .proposal_items(i)?
                    .iter()
                    .filter(|t| !self.planner.skipped.contains(&t.id))
                    .cloned()
                    .collect();
                let added = self.planner.candidates(items, true);
                ensure!(!added.is_empty(), "请选择需要添加的待办");
                self.status = format!("已添加 {} 项待办", added.len());
                self.save_tasks(
                    Change {
                        put: added,
                        ..Default::default()
                    },
                    cx,
                );
            }
            Done(id) | Accept(id) => {
                let mut t = self.planner.task(id)?;
                if t.suggested {
                    t.suggested = false;
                    self.status = "已加入待办事项".into();
                } else {
                    t.done = !t.done;
                }
                self.put_task(t, cx);
            }
            Source(id) => {
                let task = self.planner.task(id)?;
                let i = self
                    .mails
                    .iter()
                    .position(|m| task.source.as_ref().is_some_and(|s| s.matches(m)))
                    .ok_or_else(|| anyhow!("原邮件不在当前邮箱范围或已清除缓存"))?;
                self.view_original(i, w, cx);
            }
            Mail(i) => {
                if i < self.mails.len() {
                    self.outputs.back = Some((
                        None,
                        self.query.clone(),
                        crate::store::chats::mail_ref(&self.mails[i]),
                    ));
                    self.planner.mail_board = false;
                    self.select(i, cx);
                    if let Some(index) = self.visible().iter().position(|id| *id == i) {
                        self.list_scroll.scroll_to_item(index, ScrollStrategy::Top);
                    }
                }
            }
            SetMail(i, q) => {
                if let Some(m) = self.mails.get(i) {
                    let mut a = self.planner.data.analysis(m);
                    a.quadrant = Some(q);
                    self.save_tasks(
                        Change {
                            label: Some((m.owner.clone(), m.id.clone(), a)),
                            ..Default::default()
                        },
                        cx,
                    );
                }
            }
            _ => {
                let Some(f) = &mut self.planner.form else {
                    return Ok(());
                };
                f.error.clear();
                match op {
                    Priority(q) => f.task.quadrant = q,
                    Time(mins) => {
                        let value = if mins == 0 {
                            String::new()
                        } else if mins < 0 {
                            let day =
                                Local::now().date_naive() + chrono::Days::new((-mins - 1) as u64);
                            format!("{} 18:00", day.format("%Y-%m-%d"))
                        } else {
                            todo::format_time(Some(Local::now().timestamp() + mins * 60))
                        };
                        f.due.update(cx, |s, cx| s.set_value(value, w, cx));
                    }
                    Remind => f.task.remind = !f.task.remind,
                    Delete => f.confirm = true,
                    Cancel if f.confirm => f.confirm = false,
                    Cancel => self.planner.form = None,
                    ConfirmDelete if f.confirm => {
                        let id = f.task.id;
                        self.planner.alerts.retain(|x| *x != id);
                        if f.task.notified {
                            cx.dismiss_system_notification(&task_tag(id)).detach();
                        }
                        self.save_tasks(
                            Change {
                                delete: Some(id),
                                ..Default::default()
                            },
                            cx,
                        );
                        self.planner.form = None;
                        self.status = "已删除待办".into();
                    }
                    Save => {
                        let mut t = f.task.clone();
                        t.title = f.title.read(cx).value().trim().into();
                        t.person = f.person.read(cx).value().trim().into();
                        t.due = todo::parse_time(&f.due.read(cx).value())?;
                        t.validate()?;
                        t.suggested = false;
                        if t.due != f.task.due || !t.remind {
                            t.notified = false;
                        }
                        if let Some(existing) = self
                            .planner
                            .data
                            .todos
                            .iter()
                            .find(|x| x.id != t.id && x.matches(&t))
                        {
                            ensure!(existing.suggested, "已经添加过这项待办");
                            t.id = existing.id;
                        }
                        if self.planner.visible
                            && !self.planner.data.todos.iter().any(|x| x.id == t.id)
                        {
                            if !self.planner.filter.includes(&t, Local::now().timestamp()) {
                                self.planner.filter = self::Filter::Open;
                            }
                            self.query.clear();
                            self.search.update(cx, |s, cx| s.set_value("", w, cx));
                        }
                        self.put_task(t, cx);
                        self.planner.form = None;
                        self.status = "已保存待办事项".into();
                    }
                    _ => (),
                }
                if self.planner.form.is_none() {
                    self.focus.focus(w, cx);
                }
            }
        }
        Ok(())
    }
}

/// 沿用原有通知编号，更新后仍能撤销同一项提醒。
pub(super) fn task_tag(id: Uuid) -> String {
    format!("todo-{id}")
}

#[cfg(test)]
mod tests {
    use super::Planner;
    use crate::todo::{Source, proposals};
    /// 修改已存在的候选任务后只确认一次。
    #[test]
    fn confirm_existing_suggestion_once_even_after_edit() -> anyhow::Result<()> {
        let mut planner = Planner::default();
        let raw = r#"{"tasks":[{"title":"核对","quadrant":"Q3"}]}"#;
        let mut source = Source::of(&crate::sample::letters().remove(0));
        let pending = proposals(raw, &source)?.remove(0);
        let id = pending.id;
        planner.data.todos.push(pending);
        assert!(
            planner
                .candidates(proposals(raw, &source)?, false)
                .is_empty()
        );
        let mut chosen = planner.candidates(proposals(raw, &source)?, true).remove(0);
        assert_eq!(chosen.id, id);
        assert!(!chosen.suggested);
        chosen.title = "核对会议地址".into();
        planner.data.todos[0] = chosen;
        assert!(
            planner
                .candidates(proposals(raw, &source)?, true)
                .is_empty()
        );
        source.owner = "other".into();
        assert_eq!(planner.candidates(proposals(raw, &source)?, false).len(), 1);
        Ok(())
    }
}
