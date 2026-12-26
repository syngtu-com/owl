//! 会话目录只持有标题与邮件引用。只有正在查看或等待回复的会话保留完整消息。
//! @author Andersen
use super::*;
use crate::store::chats::{MailRef, Session, mail_ref};
use anyhow::{anyhow, ensure};
use uuid::Uuid;

/// 会话列表与邮件关联操作。
#[derive(Clone, Copy)]
pub(super) enum HistoryAction {
    /// 新建独立对话。
    New,
    /// 恢复指定会话。
    Select(Uuid),
    /// 打开邮件选择器。
    Picker(bool),
    /// 更改某封邮件的选中状态。
    ToggleMail(usize),
    /// 从对话中移除邮件。
    RemoveMail(usize),
    /// 切换会话置顶。
    Pin(Uuid),
    /// 开始修改会话标题。
    Rename(Uuid),
    /// 请求删除会话。
    Delete(Option<Uuid>),
    /// 提交当前管理操作。
    Confirm,
    /// 放弃当前管理操作。
    Cancel,
    /// 复用以往的对话内容。
    Reuse(usize),
    /// 打开历史记录关联的原信。
    Original(usize, usize),
    /// 把已有文字填入输入框。
    Prefill(&'static str),
}
/// 需要二次处理的会话变更。
pub(super) enum Manage {
    /// 编辑会话名称。
    Rename(Uuid, Field),
    /// 确认删除目标会话。
    Delete(Option<Uuid>),
}
/// 助手的主要功能区。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AssistantTab {
    /// 当前对话面板。
    Chat,
    /// 已保存的会话列表。
    History,
    /// 快捷工具集合。
    Toolbox,
    /// 只引用内置说明的设置问答。
    Guide,
}
/// 一次打开的对话交互状态。
pub(super) struct Chat {
    /// 首次查看指南时才分配，关闭会话即取消请求。
    pub guide: Option<guide::Guide>,
    /// 是否显示常用操作。
    pub shortcuts: bool,
    /// 是否暂时收起对话。
    pub minimized: bool,
    /// 当前会话的稳定编号。
    pub id: Uuid,
    /// 正在生成的预览，独立于可持久化的会话记录。
    pub preview: Option<(Uuid, String)>,
    /// 展开的超长回答，关闭会话后丢弃。
    pub expanded: std::cell::RefCell<std::collections::HashSet<usize>>,
    /// 已准备展示的回答内容。
    pub answers: std::cell::RefCell<Vec<(String, Option<SharedString>)>>,
    /// 尚未提交的问题输入框。
    pub input: Field,
    /// 历史会话搜索条件。
    pub search: Field,
    /// 关联邮件的选择状态。
    pub picker: Option<Field>,
    /// 正在等待提交的会话管理操作。
    pub manage: Option<Manage>,
    /// 可以展示给用户的失败原因。
    pub error: String,
    /// 对话内容的滚动位置。
    pub scroll: ScrollHandle,
    /// 当前助手子页面。
    pub tab: AssistantTab,
}

impl Assistant {
    /// 按编号查找已知会话。
    pub(super) fn session(&self, id: Uuid) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }
    /// 收起助手时保留还没提问的邮件组合，仅保存在内存中。
    pub(super) fn park_session(&mut self, id: Uuid) {
        self.last = Some(id);
        if self
            .session(id)
            .is_some_and(|s| s.updated == 0 && !s.mails.is_empty())
        {
            return;
        }
        self.release_session(id);
    }
    /// 释放当前会话关联的临时资源。
    pub(super) fn release_session(&mut self, id: Uuid) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id)
            && !s.pending
            && s.updated != 0
        {
            s.turns = None;
        }
        self.sessions
            .retain(|s| s.id != id || s.updated != 0 || !s.draft.is_empty());
    }
    /// 只有主动点邮件入口时才允许在未配置模型时建立本地引用。
    fn draft_session(&self, selected: Option<&Mail>, explicit: bool) -> Session {
        Session::new(
            selected.filter(|_| explicit || self.settings.permits(crate::ai::Kind::Summary)),
        )
    }
    /// 确定适合恢复的最近会话。
    fn recent(&self, mail: Option<&Mail>) -> Option<Uuid> {
        self.sessions
            .iter()
            .filter(|s| mail.is_none_or(|m| s.mails.len() == 1 && s.linked(m)))
            .max_by_key(|s| (Some(s.id) == self.last, s.updated))
            .map(|s| s.id)
    }
}

impl Owl {
    /// 定位会话关联的原始邮件。
    pub(super) fn session_mail<'a>(&'a self, session: &Session) -> Option<&'a Mail> {
        if !self
            .ai
            .settings
            .scoped(
                session.mails.iter().map(|k| k.0.as_str()),
                crate::ai::Source::Assistant,
            )
            .available(crate::ai::Kind::Summary)
            || session.mails.len() != 1
        {
            return None;
        }
        self.resolve_mail(&session.mails[0])
    }
    /// 按邮箱和稳定编号解析本地引用。
    pub(super) fn resolve_mail(&self, key: &MailRef) -> Option<&Mail> {
        self.mails.iter().find(|m| {
            m.owner == key.0
                && m.id == key.1
                && self
                    .profiles
                    .owner(m)
                    .is_some_and(|a| self.profiles.includes(a))
        })
    }
    /// 收集本次对话允许关联的邮件。
    pub(super) fn conversation_mails(&self, session: &Session) -> Result<Vec<&Mail>> {
        if !self
            .ai
            .settings
            .scoped(
                session.mails.iter().map(|k| k.0.as_str()),
                crate::ai::Source::Assistant,
            )
            .available(crate::ai::Kind::Summary)
        {
            return Ok(Vec::new());
        }
        session
            .mails
            .iter()
            .map(|key| {
                self.resolve_mail(key)
                    .ok_or_else(|| anyhow!("有邮件不在当前邮箱范围内或已被清理，请移除后重试"))
            })
            .collect()
    }
    /// 确认选中会话仍符合当前范围。
    pub(super) fn checked_session(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some(keys) = &self.checked else {
            return Ok(());
        };
        ensure!(
            !keys.is_empty() && keys.len() <= crate::ai::MAX_CHAT_MAILS,
            "请先勾选邮件"
        );
        let visible = self.visible();
        ensure!(
            keys.iter().all(|key| self.resolve_mail(key).is_some()
                && visible
                    .iter()
                    .any(|&i| self.mails[i].owner == key.0 && self.mails[i].id == key.1)),
            "列表已变化，请重新选择邮件"
        );
        let keys = keys.clone();
        if !self.append_to_open(&keys, w, cx)? {
            self.start_session(Session::with_mails(keys), w, cx);
        }
        self.checked = None;
        Ok(())
    }
    /// 将已选邮件加入对话上下文。
    pub(super) fn attach_selected(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let key = mail_ref(
            self.selected_mail()
                .ok_or_else(|| anyhow!("请先选择邮件"))?,
        );
        if !self.append_to_open(&[key], w, cx)? {
            self.open_chat(true, w, cx);
        }
        Ok(())
    }
    /// 向已打开的会话追加原信。
    fn append_to_open(
        &mut self,
        keys: &[MailRef],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let Some(chat) = &mut self.ai.chat else {
            return Ok(false);
        };
        ensure!(
            self.ai.chat_review.is_none() && chat.manage.is_none(),
            "请先完成当前会话的确认操作"
        );
        let id = chat.id;
        let session = self
            .ai
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("当前会话已不可用"))?;
        let changed = session.append_mails(keys)?;
        if changed {
            self.ai.grant = None;
        }
        chat.tab = AssistantTab::Chat;
        chat.picker = None;
        chat.error.clear();
        chat.input.update(cx, |s, cx| s.focus(w, cx));
        if changed && session.updated != 0 {
            self.write_session(id, false, cx);
        }
        cx.notify();
        Ok(true)
    }
    /// 返回当前可供对话使用的选择。
    pub(super) fn selected_mail(&self) -> Option<&Mail> {
        // 写信和看板没有可见的阅读区，不把上次选中的邮件附给新会话。
        if self.editor.is_some()
            || self.outputs.library
            || self.planner.visible
            || self.planner.mail_board
            || self.page.is_some()
        {
            return None;
        }
        self.selected.and_then(|i| self.mails.get(i))
    }
    /// 打开助手并按来源选择会话。
    pub(super) fn open_chat(&mut self, for_mail: bool, w: &mut Window, cx: &mut Context<Self>) {
        let target = if for_mail { self.selected_mail() } else { None };
        if let Some(id) = self.ai.recent(target) {
            self.select_session(id, w, cx);
        } else {
            self.new_session(for_mail, w, cx);
        }
    }
    /// 初始化独立的空白问题与历史。
    pub(super) fn new_session(&mut self, explicit: bool, w: &mut Window, cx: &mut Context<Self>) {
        let session = self.ai.draft_session(self.selected_mail(), explicit);
        self.start_session(session, w, cx);
    }
    /// 将目标会话置为活动对话。
    pub(super) fn start_session(
        &mut self,
        session: Session,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = session.id;
        self.ai.sessions.push(session);
        self.select_session(id, w, cx);
    }
    /// 更新当前问题并保留草稿。
    fn chat_input(id: Uuid, value: &str, w: &mut Window, cx: &mut Context<Self>) -> Field {
        let input = field("输入问题或回复要求…", value, w, cx);
        cx.subscribe_in(&input, w, move |this, field, event: &InputEvent, w, cx| {
            if !this
                .ai
                .chat
                .as_ref()
                .is_some_and(|c| c.id == id && c.input == *field && c.tab == AssistantTab::Chat)
            {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => {
                    this.act(Action::Ai(Op::Ask(crate::ai::Kind::Chat)), w, cx)
                }
                InputEvent::Change => {
                    if let Some(s) = this.ai.sessions.iter_mut().find(|s| s.id == id) {
                        s.draft = field.read(cx).value().to_string();
                    }
                }
                _ => (),
            }
        })
        .detach();
        input
    }
    /// 修改历史对话筛选条件。
    fn chat_search(value: &str, w: &mut Window, cx: &mut Context<Self>) -> Field {
        let search = field("搜索会话标题", value, w, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        search
    }
    /// 更新关联邮件选择器的检索内容。
    fn mail_search(value: &str, w: &mut Window, cx: &mut Context<Self>) -> Field {
        let search = field("搜索主题、发件人或正文…", value, w, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        search
    }
    /// 重建窗口时为尚未提交的会话名重新绑定回车事件。
    fn rename_input(title: &str, w: &mut Window, cx: &mut Context<Self>) -> Field {
        let name = field("会话名称", title, w, cx);
        cx.subscribe_in(&name, w, |this, _, e: &InputEvent, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.act(Action::Ai(Op::History(HistoryAction::Confirm)), w, cx)
            }
        })
        .detach();
        name.update(cx, |s, cx| s.focus(w, cx));
        name
    }

    /// 输入法和回车监听依赖所属窗口。移动时只重建输入控件，保留会话和请求。
    pub(super) fn rebind_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.ai.chat.as_mut() else {
            return;
        };
        if let Some(guide) = &mut chat.guide {
            guide.rebind(w, cx);
        }
        let draft = chat.input.read(cx).value().to_string();
        let query = chat.search.read(cx).value().to_string();
        chat.input = Self::chat_input(chat.id, &draft, w, cx);
        chat.search = Self::chat_search(&query, w, cx);
        if let Some(Manage::Rename(_, name)) = &mut chat.manage {
            *name = Self::rename_input(&name.read(cx).value(), w, cx);
        } else if let Some(search) = &mut chat.picker {
            let value = search.read(cx).value().to_string();
            *search = Self::mail_search(&value, w, cx);
            search.update(cx, |s, cx| s.focus(w, cx));
        } else {
            match chat.tab {
                AssistantTab::Chat => chat.input.update(cx, |s, cx| s.focus(w, cx)),
                AssistantTab::History => chat.search.update(cx, |s, cx| s.focus(w, cx)),
                AssistantTab::Guide => {
                    if let Some(g) = &chat.guide {
                        g.input.update(cx, |s, cx| s.focus(w, cx));
                    }
                }
                AssistantTab::Toolbox => (),
            }
        }
        cx.notify();
    }
    /// 切换到指定会话并恢复输入。
    fn select_session(&mut self, id: Uuid, w: &mut Window, cx: &mut Context<Self>) {
        if self.ai.session(id).is_none() {
            return;
        }
        self.ai.chat_review = None;
        self.ai.grant = None;
        let previous = self.ai.chat.take();
        if let Some(old) = previous.as_ref().map(|c| c.id).or(self.ai.last)
            && old != id
        {
            self.ai.release_session(old);
        }
        let session = self.ai.session(id).unwrap();
        let load = session.turns.is_none();
        let input = Self::chat_input(id, &session.draft, w, cx);
        let search = previous
            .map(|chat| chat.search)
            .unwrap_or_else(|| Self::chat_search("", w, cx));
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        input.update(cx, |s, cx| s.focus(w, cx));
        self.ai.chat = Some(Chat {
            guide: None,
            shortcuts: false,
            minimized: false,
            preview: None,
            expanded: Default::default(),
            answers: Default::default(),
            id,
            input,
            search,
            picker: None,
            manage: None,
            error: String::new(),
            scroll,
            tab: AssistantTab::Chat,
        });
        self.ai.last = Some(id);
        if load {
            let rx = self.db.turns(id);
            cx.spawn(async move |this, cx| {
                let result = rx.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(chat) = &mut this.ai.chat
                        && chat.id == id
                        && let Some(session) = this
                            .ai
                            .sessions
                            .iter_mut()
                            .find(|s| s.id == id && s.turns.is_none())
                    {
                        match result {
                            Ok(Ok(turns)) => {
                                session.turns = Some(turns);
                                chat.scroll.scroll_to_bottom();
                            }
                            _ => chat.error = "读取历史失败，请重新选择该会话。".into(),
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
    /// 将对话状态写入本地存储。
    pub(super) fn write_session(&mut self, id: Uuid, with_turn: bool, cx: &mut Context<Self>) {
        let Some(session) = self.ai.session(id) else {
            return;
        };
        let rx = self.db.save_session(session, with_turn);
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    let msg = "会话历史保存失败，请检查本地存储空间。";
                    this.status = msg.into();
                    if let Some(chat) = &mut this.ai.chat {
                        chat.error = msg.into();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
    /// 分派会话管理与邮件引用操作。
    pub(super) fn history_action(
        &mut self,
        action: HistoryAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        use HistoryAction::*;
        let Some(chat) = &mut self.ai.chat else {
            return Ok(());
        };
        let current = chat.id;
        chat.error.clear();
        match action {
            New => {
                chat.search.update(cx, |s, cx| s.set_value("", w, cx));
                self.new_session(false, w, cx);
            }
            Original(turn, index) => {
                ensure!(
                    self.editor.is_none() && self.page.is_none(),
                    "请先结束当前操作"
                );
                let key = self
                    .ai
                    .session(current)
                    .and_then(|s| s.turns().get(turn))
                    .and_then(|t| t.sources.get(index))
                    .ok_or_else(|| anyhow!("原信不可用"))?;
                let m = self
                    .resolve_mail(key)
                    .ok_or_else(|| anyhow!("原信不在当前邮箱范围内"))?;
                if let Some(i) = self.mails.iter().position(|x| std::ptr::eq(x, m)) {
                    self.view_original(i, w, cx);
                }
            }
            Prefill(template) => {
                ensure!(
                    chat.input.read(cx).value().trim().is_empty(),
                    "请先处理输入框中的内容"
                );
                chat.input.update(cx, |s, cx| {
                    s.set_value(template, w, cx);
                    s.focus(w, cx);
                });
            }
            Select(id) => self.select_session(id, w, cx),
            Picker(open) => {
                chat.picker = open.then(|| Self::mail_search("", w, cx));
                chat.picker
                    .as_ref()
                    .unwrap_or(&chat.input)
                    .update(cx, |s, cx| s.focus(w, cx));
            }
            ToggleMail(_) | RemoveMail(_) => {
                let key = if let ToggleMail(i) = action {
                    let m = self
                        .mails
                        .get(i)
                        .filter(|m| {
                            self.profiles
                                .owner(m)
                                .is_some_and(|a| self.profiles.includes(a))
                        })
                        .ok_or_else(|| anyhow!("该邮件已不可用"))?;
                    Some(mail_ref(m))
                } else {
                    None
                };
                if let Some(s) = self.ai.sessions.iter_mut().find(|s| s.id == current) {
                    let mut links = s.mails.clone();
                    if let Some(key) = key {
                        if let Some(i) = links.iter().position(|x| x == &key) {
                            links.remove(i);
                        } else {
                            links.push(key);
                        }
                    } else if let RemoveMail(i) = action
                        && i < links.len()
                    {
                        links.remove(i);
                    }
                    s.set_mails(links)?;
                    self.ai.grant = None;
                    chat.scroll.scroll_to_bottom();
                    if s.updated != 0 {
                        self.write_session(current, false, cx);
                    }
                }
            }
            Pin(id) => {
                if let Some(s) = self.ai.sessions.iter_mut().find(|s| s.id == id) {
                    s.pinned = !s.pinned;
                    if s.updated == 0 {
                        s.updated = Local::now().timestamp_millis();
                    }
                    self.write_session(id, false, cx);
                }
            }
            Rename(id) => {
                let s = self
                    .ai
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or_else(|| anyhow!("会话不存在"))?;
                let name = Self::rename_input(s.title(), w, cx);
                chat.manage = Some(Manage::Rename(id, name));
            }
            Delete(id) => chat.manage = Some(Manage::Delete(id)),
            Cancel => {
                chat.manage = None;
                chat.search.update(cx, |s, cx| s.focus(w, cx));
            }
            Confirm => match &chat.manage {
                None => (),
                Some(Manage::Rename(id, name)) => {
                    let id = *id;
                    let title = name.read(cx).value().trim().to_string();
                    ensure!(
                        !title.is_empty()
                            && title.chars().count() <= 64
                            && !title.chars().any(char::is_control),
                        "请填写 1 至 64 字的会话名称"
                    );
                    if let Some(s) = self.ai.sessions.iter_mut().find(|s| s.id == id) {
                        s.title = title;
                        if s.updated == 0 {
                            s.updated = Local::now().timestamp_millis();
                        }
                        chat.manage = None;
                        chat.search.update(cx, |s, cx| s.set_value("", w, cx));
                        chat.search.update(cx, |s, cx| s.focus(w, cx));
                        self.write_session(id, false, cx);
                    }
                }
                Some(Manage::Delete(target)) => {
                    let target = *target;
                    let task = self.db.delete_sessions(target);
                    self.busy = true;
                    cx.spawn_in(w, async move |this, cx| {
                        let ok = matches!(task.await, Ok(Ok(())));
                        let _ = this.update_in(cx, |this, w, cx| {
                            this.busy = false;
                            if let Some(chat) = &mut this.ai.chat {
                                chat.manage = None;
                                if !ok {
                                    chat.error = "删除会话失败，请稍后重试。".into();
                                }
                            }
                            if ok {
                                this.ai
                                    .sessions
                                    .retain(|s| target.is_some_and(|id| s.id != id));
                                if this.ai.session(current).is_none() {
                                    this.ai.chat = None;
                                    this.open_chat(false, w, cx);
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            },
            Reuse(i) => {
                if let Some(t) = self
                    .ai
                    .sessions
                    .iter()
                    .find(|s| s.id == current)
                    .and_then(|s| s.turns().get(i))
                {
                    chat.input.update(cx, |s, cx| {
                        s.set_value(t.ask.clone(), w, cx);
                        s.focus(w, cx)
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Assistant, Session};
    use crate::ai::Turn;

    /// 验证授权前关联邮件仅保存在本机。
    #[test]
    fn explicit_mail_context_is_local_before_authorization() {
        use crate::ai::{Config, Kind};
        let mut ai = Assistant::default();
        let mail = &crate::sample::letters()[0];
        let session = ai.draft_session(Some(mail), true);
        assert!(session.linked(mail));
        assert!(ai.draft_session(Some(mail), false).mails.is_empty());
        assert!(ai.draft_session(None, true).mails.is_empty());
        assert!(
            ai.settings
                .request(Kind::Chat, Some(mail), &[], "测试")
                .is_err()
        );
        let key = Config::preset(0);
        ai.settings.active = Some(key.id.clone());
        ai.settings.keys.push(key);
        assert!(!ai.settings.permits(Kind::Summary));
        assert!(ai.draft_session(Some(mail), true).linked(mail));
        assert!(
            ai.settings
                .request(Kind::Summary, Some(mail), &[], "")
                .is_err()
        );
        ai.settings
            .access
            .allowed
            .extend([crate::ai::Capability::MailRead, crate::ai::Capability::Read]);
        assert!(ai.draft_session(Some(mail), false).linked(mail));
        assert!(ai.settings.permits(Kind::Summary));
    }

    /// 未发送的多信会话隐藏后不并入单信对话。
    #[test]
    fn hiding_an_unsent_batch_keeps_it_separate_from_single_mail_chats() {
        let mut ai = Assistant::default();
        let mails = crate::sample::letters();
        let group = Session::with_mails(mails.iter().take(2).map(super::mail_ref).collect());
        let id = group.id;
        ai.sessions.push(group);
        ai.park_session(id);
        assert_eq!(ai.recent(None), Some(id));
        assert_eq!(ai.recent(Some(&mails[0])), None);
        ai.release_session(id);
        assert!(ai.sessions.is_empty());
    }

    /// 按原信或最近会话恢复并释放后台生成状态。
    #[test]
    fn open_by_mail_or_last_session_and_release_background_generation() {
        let mut ai = Assistant::default();
        let mails = crate::sample::letters();
        let mut first = Session::new(Some(&mails[0]));
        let a = first.id;
        first.begin(Turn::default(), "先问");
        let mut second = Session::new(Some(&mails[1]));
        let b = second.id;
        second.draft = "打了一半".into();
        ai.sessions.extend([first, second]);
        ai.last = Some(b);
        ai.release_session(a);
        assert!(ai.session(a).unwrap().pending && ai.session(a).unwrap().turns.is_some());
        assert_eq!(ai.recent(None), Some(b));
        assert_eq!(ai.recent(Some(&mails[0])), Some(a));
        assert_eq!(ai.recent(Some(&mails[2])), None);
        ai.sessions[0].finish(Ok("答复".into()));
        ai.release_session(a);
        assert!(ai.session(a).unwrap().turns.is_none());
        ai.release_session(b);
        assert_eq!(ai.session(b).unwrap().draft, "打了一半");
        ai.sessions[1].draft.clear();
        ai.release_session(b);
        assert!(ai.session(b).is_none());
    }
}
