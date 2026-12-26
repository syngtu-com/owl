//! 现有助手内的设置指南，独立于邮件会话的临时输入和单次请求。
//! @author Andersen
use super::*;
use crate::ai::{
    Kind,
    guide::{Article, lookup},
};
use uuid::Uuid;

/// 本地操作和显式模型请求分开，回车永远只检索本机。
#[derive(Clone, Copy)]
pub(super) enum Command {
    /// 检索已打包的设置说明。
    Lookup,
    /// 阅读预设问题。
    Pick(&'static Article),
    /// 提交当前问题。
    Ask,
    /// 取消单次请求。
    Stop,
    /// 恢复当前页面推荐。
    Clear,
}

/// 仅在打开指南后持有输入控件，没有持久化或邮件访问接口。
pub(super) struct Guide {
    /// 独立问题框。
    pub input: Field,
    /// 已提交的查询，空值表示跟随当前页面。
    pub query: String,
    /// 当前展示的模型结果或提示。
    pub response: Option<String>,
    /// 单次请求的标识与取消信号。
    pub task: Option<(Uuid, tokio::sync::watch::Sender<bool>)>,
}

impl Drop for Guide {
    /// 关闭助手或更换会话后不再等待模型输出。
    fn drop(&mut self) {
        self.stop();
    }
}

impl Guide {
    /// 创建按回车只触发本地查找的输入框。
    fn field(value: &str, w: &mut Window, cx: &mut Context<Owl>) -> Field {
        let input = field("搜索设置或输入问题…", value, w, cx);
        cx.subscribe_in(&input, w, |this, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && this
                    .ai
                    .chat
                    .as_ref()
                    .and_then(|c| c.guide.as_ref())
                    .is_some_and(|g| g.input == *field)
            {
                this.act(Action::Guide(Command::Lookup), w, cx);
            }
        })
        .detach();
        input
    }
    /// 延迟初始化，不影响正常邮件对话。
    pub fn new(w: &mut Window, cx: &mut Context<Owl>) -> Self {
        Self {
            input: Self::field("", w, cx),
            query: String::new(),
            response: None,
            task: None,
        }
    }
    /// 在独立窗口及停靠窗口间保留草稿。
    pub fn rebind(&mut self, w: &mut Window, cx: &mut Context<Owl>) {
        self.input = Self::field(&self.input.read(cx).value(), w, cx);
    }
    /// 移除标识后迟到的结果不能覆盖新问题。
    fn stop(&mut self) {
        if let Some((_, signal)) = self.task.take() {
            let _ = signal.send(true);
        }
    }
}

impl Owl {
    /// 只返回设置分类及公开预设。不取账号、扩展标题、表单输入和诊断记录。
    pub(super) fn guide_topic(&self) -> (&'static str, Option<model::MailProvider>) {
        use assistant::{Section, Tab};
        let topic = match &self.page {
            Some(Page::Edit(f)) => return ("添加邮箱", f.provider),
            Some(Page::Credentials(_)) => "凭据安全",
            Some(Page::Extension(..)) => "扩展",
            Some(Page::Logs(_)) => "活动记录",
            Some(Page::Guard(_)) => "安全防护",
            Some(Page::Link(..)) => "操作联动",
            Some(Page::Automation(f)) => match f.section {
                Section::Protection => "安全防护",
                Section::Incoming => "邮件自动化",
                Section::Reports => "定时报告",
                Section::Policy => "执行策略",
            },
            Some(Page::Ai(f)) => match f.tab {
                Tab::Model => "AI 助手",
                Tab::Translation => "翻译",
                Tab::Permissions => "权限管理",
                Tab::Usage => "用量与限额",
                Tab::Logs => "调用明细",
                Tab::Retention => "自动清理",
            },
            Some(Page::Storage(_)) => match self.storage_tab {
                storage::Tab::Overview => "本地存储",
                storage::Tab::Mailboxes => "各邮箱占用",
                storage::Tab::Automatic => "自动清理",
                storage::Tab::Location => "更改位置",
            },
            Some(Page::About) => "关于 Owl",
            Some(Page::Appearance(_)) => "外观",
            Some(Page::Notifications) => "通知管理",
            Some(Page::Proxy(_)) => "网络与代理",
            Some(Page::OAuthApps(_) | Page::Accounts | Page::Connected(_) | Page::Remove(_))
            | None => "邮箱管理",
        };
        (topic, None)
    }

    /// 本地检索不需要模型。仅点击询问时走原有权限、计费及日志路径。
    pub(super) fn guide_action(
        &mut self,
        command: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (topic, provider) = self.guide_topic();
        let Some(g) = self
            .ai
            .chat
            .as_mut()
            .filter(|c| c.tab == sessions::AssistantTab::Guide)
            .and_then(|c| c.guide.as_mut())
        else {
            return;
        };
        cx.notify();
        if matches!(command, Command::Stop | Command::Clear) {
            g.stop();
            g.query.clear();
            g.response = None;
            if matches!(command, Command::Clear) {
                g.input.update(cx, |s, cx| s.set_value("", w, cx));
            }
            return;
        }
        if g.task.is_some() {
            return;
        }
        g.response = None;
        if let Command::Pick(article) = command {
            g.input
                .update(cx, |s, cx| s.set_value(article.title, w, cx));
        }
        let value = g.input.read(cx).value();
        if value.trim().chars().count() > 500 {
            g.response = Some("请将问题缩短到 500 字以内。".into());
            return;
        }
        g.query = value.trim().into();
        if !matches!(command, Command::Ask) {
            if !g.query.is_empty() && lookup(topic, &g.query).is_empty() {
                g.response = Some("没有找到相关说明，请尝试更短的关键词。".into());
            }
            return;
        }
        if !self.assistant.allows(Kind::Chat) || self.ai.testing || self.busy {
            g.response = Some("暂时无法调用模型，仍可查阅本地指南。".into());
            return;
        }
        let mut request =
            match self
                .ai
                .settings
                .settings_help(topic, provider.map(|p| p.id), &g.query)
            {
                Ok(r) => r,
                Err(e) => {
                    g.response = Some(e.to_string());
                    return;
                }
            };
        let id = Uuid::new_v4();
        g.task = Some((id, request.cancellation()));
        owl_app::retry_ai();
        let task = self.runtime.spawn(self.assistant.call(request, None));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let answer = match result {
                    Ok(out) => {
                        for log in out.logs {
                            this.ai.stats.add(log);
                        }
                        this.persist_stats(cx);
                        out.result.ok()
                    }
                    Err(_) => None,
                };
                if let Some(g) = this.ai.chat.as_mut().and_then(|c| c.guide.as_mut())
                    && g.task.as_ref().is_some_and(|(n, _)| *n == id)
                {
                    g.task = None;
                    g.response = Some(
                        answer
                            .map(|s| format!("AI 回答 · {topic}\n{s}"))
                            .unwrap_or_else(|| {
                                "请求未完成，请检查模型、权限和用量限制。仍可使用本地指南。".into()
                            }),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
