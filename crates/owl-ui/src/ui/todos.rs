use super::*;
use crate::{
    store::todos::{Change, PlannerData},
    todo::{self, Filter, Quadrant, Todo},
};
use anyhow::{anyhow, ensure};
use std::{collections::HashSet, time::Duration};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mode {
    #[default]
    List,
    Matrix,
    Mail,
}
#[derive(Clone, Copy)]
pub(super) enum TaskAction {
    Open,
    Board(bool),
    Unassigned,
    Mode(Mode),
    Filter(Filter),
    New(Quadrant),
    FromMail(usize),
    Edit(Uuid),
    Save,
    Cancel,
    Delete,
    ConfirmDelete,
    Done(Uuid),
    Accept(Uuid),
    Source(Uuid),
    Priority(Quadrant),
    Time(i64),
    Remind,
    Choose(Uuid),
    EditProposal(usize, usize),
    Import(usize),
    Dismiss,
    Alerts,
    Mail(usize),
    SetMail(usize, Quadrant),
}
pub(super) struct EditTask {
    pub task: Todo,
    pub title: Field,
    pub person: Field,
    pub due: Field,
    pub error: String,
    pub confirm: bool,
}
#[derive(Default)]
pub(super) struct Planner {
    pub matrix_scroll: ScrollHandle,
    pub cell_scroll: [ScrollHandle; 8],
    pub data: PlannerData,
    pub visible: bool,
    pub mail_board: bool,
    pub unassigned: bool,
    pub mode: Mode,
    pub filter: Filter,
    pub form: Option<EditTask>,
    pub skipped: HashSet<Uuid>,
    pub alerts: Vec<Uuid>,
}
impl std::ops::Deref for Planner {
    type Target = PlannerData;
    fn deref(&self) -> &PlannerData {
        &self.data
    }
}
impl Owl {
    pub(super) fn task_visible(&self, t: &Todo) -> bool {
        t.source.as_ref().is_none_or(|s| {
            self.profiles
                .accounts
                .iter()
                .any(|a| a.key() == s.owner && self.profiles.includes(a))
        })
    }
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
    fn put_task(&mut self, task: Todo, cx: &mut Context<Self>) {
        self.planner.alerts.retain(|x| *x != task.id);
        if self
            .planner
            .data
            .todos
            .iter()
            .any(|t| t.id == task.id && t.notified)
        {
            cx.dismiss_system_notification(&format!("todo-{}", task.id))
                .detach();
        }
        self.save_tasks(
            Change {
                put: vec![task],
                ..Default::default()
            },
            cx,
        )
    }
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
    fn check_due(&mut self, cx: &mut Context<Self>) {
        let now = Local::now().timestamp();
        let mut due = vec![];
        for t in &self.planner.data.todos {
            if t.needs_alert(now) {
                let mut item = t.clone();
                item.notified = true;
                cx.show_system_notification(SystemNotification {
                    tag: format!("todo-{}", t.id).into(),
                    title: format!("{} · 待办到期", self.product.name).into(),
                    body: t.title.clone().into(),
                    actions: vec![],
                });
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
    fn proposal_items(&self, index: usize) -> Result<&[Todo]> {
        self.ai
            .chat
            .as_ref()
            .and_then(|c| self.ai.session(c.id))
            .and_then(|s| s.turns().get(index))
            .and_then(|t| t.proposals.as_deref())
            .ok_or_else(|| anyhow!("未找到待办建议"))
    }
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
                            cx.dismiss_system_notification(&format!("todo-{id}"))
                                .detach();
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

#[cfg(test)]
mod tests {
    use super::Planner;
    use crate::todo::{Source, proposals};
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
