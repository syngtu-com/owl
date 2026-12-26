//! 助手设置、请求与后台分类。会话切换和历史管理见 sessions。
//! @author Andersen
use super::permissions::{ChatReview, Panel as AccessPanel, Pending};
use super::sessions::{AssistantTab, Chat, HistoryAction};
use super::*;
use crate::ai::{
    Access, Automation as RuleSettings, Capability, Config, Kind, RuleId, Settings, Stats, Turn,
};
use crate::ai::{AuditEntry, Decision, Preset, Resource};
use crate::store::chats::Session;
use anyhow::{anyhow, ensure};
use owl_app::automation::{Event, Run, Schedule};
use uuid::Uuid;

/// 模型与助手设置的子页。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    /// 模型连接列表与编辑。
    Model,
    /// 翻译风格与个人词条。
    Translation,
    /// 数据访问和授权范围。
    Permissions,
    /// 分连接用量统计。
    Usage,
    /// 历史数据保留范围。
    Retention,
    /// 调用明细。
    Logs,
}
/// 助手面板与后台流程的交互命令。
#[derive(Clone, Copy)]
pub(super) enum Op {
    /// 调整隐私或预算控制。
    Control(super::control::Pick),
    /// 打开助手入口。
    Open,
    /// 改用独立窗口。
    Detach,
    /// 恢复停靠显示。
    Dock,
    /// 打开助手设置。
    Settings,
    /// 切换设置子页。
    Tab(Tab),
    /// 添加新的模型连接。
    Add,
    /// 编辑已有连接。
    Edit(usize),
    /// 选用服务商预设。
    Provider(usize),
    /// 读取服务商模型目录。
    FetchModels,
    /// 显示或收起可选模型。
    BrowseModels(bool),
    /// 切换模型列表页。
    ModelPage(usize),
    /// 选择目录中的模型。
    PickModel(usize),
    /// 返回前一层界面。
    Back,
    /// 停用当前连接。
    Disable,
    /// 保存并激活当前配置。
    SaveActive,
    /// 取消尚未结束的连接测试。
    CancelTest,
    /// 切换正在使用的密钥。
    Switch(usize),
    /// 更新指定操作的授权等级。
    SetAccess(Capability, Decision),
    /// 切换权限设置的作用范围。
    ScopeAccess(AccessScope),
    /// 沿用上层授权设置。
    Inherit(Option<Capability>),
    /// 勾选待确认的任务步骤。
    CheckStep(Uuid),
    /// 对选中的步骤统一答复。
    AnswerSelected(bool),
    /// 应用一组预设权限。
    Preset(Preset),
    /// 选择权限详情区域。
    AccessPanel(AccessPanel),
    /// 重新读取任务历史。
    RefreshRuns,
    /// 切换运行记录筛选条件。
    RunFilter(usize),
    /// 展开指定运行的详情。
    RunDetail(Uuid),
    /// 处理服务器结果不明的提交。
    ResolveSubmission(Uuid, bool),
    /// 继续加载历史任务。
    MoreRuns,
    /// 展开或收起资源权限组。
    Group(Resource),
    /// 查看授权变更历史。
    AuditPage,
    /// 调整当前规则的权限范围。
    RuleAccess(RuleId),
    /// 修改规则依赖的单项授权。
    RuleDecision(RuleId, Capability, Decision),
    /// 展示可用的快捷操作。
    Shortcuts,
    /// 处理单个工作流确认。
    AnswerStep(Uuid, bool),
    /// 答复当前会话的数据请求。
    AnswerChat(Uuid, bool, bool),
    /// 只对当前会话授予临时访问。
    AllowSession(Uuid),
    /// 撤销本次会话的临时许可。
    RevokeSession,
    /// 切换按需读取方式。
    OnDemand,
    /// 恢复授权的初始设置。
    ResetAccess,
    /// 切换单个自动化规则。
    ToggleRule(RuleId),
    /// 展开对应规则的编辑区。
    Expand(RuleId),
    /// 限定规则适用的邮箱。
    Scope(RuleId, Option<usize>),
    /// 设置计划运行的星期。
    Days(usize, [bool; 7]),
    /// 选择助手的功能页面。
    Panel(AssistantTab),
    /// 隐藏助手并保留会话。
    Hide,
    /// 主动生成指定报告。
    Report(owl_app::automation::ReportType),
    /// 进入报告列表。
    Reports,
    /// 编辑报告的运行计划。
    ReportSettings,
    /// 保存当前表单。
    Save,
    /// 发起模型连接测试。
    Test,
    /// 选择需要移除的密钥。
    RemoveKey(usize),
    /// 确认清除所选连接。
    ConfirmRemove,
    /// 发起指定用途的助手请求。
    Ask(Kind),
    /// 复制某一轮回答。
    Copy(usize),
    /// 把回答放入回复草稿。
    Draft(usize),
    /// 围绕所选邮件开始对话。
    MailChat,
    /// 以选中的多封邮件作为上下文。
    Batch,
    /// 管理历史会话。
    History(HistoryAction),
    /// 打开邮件自动化配置。
    Automation,
    /// 调整安全防护规则。
    Protection,
    /// 选择自动化设置分组。
    Section(Section),
    /// 查看权限设置页。
    PermissionsPage,
    /// 放弃尚未提交的设置。
    DiscardChanges,
    /// 查看待人工核对的回复。
    ReviewDrafts,
    /// 设置记录保留期限。
    Retention,
    /// 请求处理历史邮件。
    Backfill,
    /// 预览单项历史技能的候选邮件。
    HistoryPreview(crate::ai::HistorySkill),
    /// 开始已确认的历史处理。
    HistoryStart,
    /// 取消当前历史批次。
    HistoryCancel,
    /// 切换翻译风格。
    Style(crate::ai::TranslationStyle),
    /// 开始扫描允许处理的邮件。
    Scan,
    /// 停止正在进行的扫描。
    Stop,
}
/// 自动化设置的功能分区。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    /// 收到邮件时执行的动作。
    Incoming,
    /// 本机及增强安全防护。
    Protection,
    /// 定期汇总邮件活动。
    Reports,
    /// 适用范围与执行约束。
    Policy,
}
/// 选择重复计划时的编辑模式。
#[derive(Clone, Copy)]
pub(super) enum RepeatPanel {
    /// 常用日期组合。
    Presets,
    /// 按周一到周日分别选择。
    Custom([bool; 7]),
}
/// 自动化配置的临时编辑状态。
pub(super) struct AutomationForm {
    /// 返回安全中心时保留的原始页面。
    pub origin: Option<Box<guard::Guard>>,
    /// 当前计划及日期选择方式。
    pub repeat: Option<(usize, RepeatPanel)>,
    /// 正在查看的规则分区。
    pub section: Section,

    /// 尚未提交的权限设置。
    pub access: Access,
    /// 正在核对缺失授权的规则。
    pub grant: Option<RuleId>,
    /// 启用状态和邮箱范围草案。
    pub rules: RuleSettings,
    /// 当前展开的规则详情。
    pub expanded: Option<RuleId>,
    /// 日报与周报的时间输入。
    pub times: [Field; 2],
    /// 用于筛选客户来信的输入条件。
    pub customers: Field,
}
/// 汇总当前规则需要的独立操作权限。
pub(super) fn rule_permissions(id: RuleId) -> Vec<Capability> {
    let mut caps = id.required().to_vec();
    if id == RuleId::Meeting {
        caps.extend([Capability::Attachments, Capability::Analyze]);
    }
    caps.retain(|c| c.fixed().is_none());
    caps
}
impl AutomationForm {
    /// 判断临时设置是否偏离已保存内容。
    pub fn changed(&self, saved: &Settings, cx: &App) -> bool {
        self.access != saved.access
            || self.rules.enabled != saved.automation.enabled
            || self.rules.scopes != saved.automation.scopes
            || self.rules.daily.days != saved.automation.daily.days
            || self.rules.weekly.days != saved.automation.weekly.days
            || self.times[0].read(cx).value().as_ref() != saved.automation.daily.time()
            || self.times[1].read(cx).value().as_ref() != saved.automation.weekly.time()
            || self.customers.read(cx).value().trim() != saved.customers
    }
    /// 根据当前配置初始化可编辑状态。
    fn new(settings: &Settings, section: Section, w: &mut Window, cx: &mut Context<Owl>) -> Self {
        let customers = field(
            "例如 client@example.com，多个地址用逗号分隔",
            &settings.customers,
            w,
            cx,
        );
        let rules = settings.automation.clone();
        let times = [rules.daily, rules.weekly].map(|t| field("HH:MM", &t.time(), w, cx));
        for input in [&customers, &times[0], &times[1]] {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            rules,
            access: settings.access.clone(),
            grant: None,
            expanded: None,
            origin: None,
            repeat: None,
            times,
            section,

            customers,
        }
    }
}
/// 助手设置的页面状态。
pub(super) struct Form {
    /// 翻译文体选项。
    pub style: crate::ai::TranslationStyle,
    /// 可选的个人词表输入框。
    pub terms: Option<Field>,
    /// 隐私与预算编辑状态。
    pub protect: super::control::Controls,
    /// 当前助手设置子页。
    pub tab: Tab,
    /// 正在编辑的连接参数。
    pub edit: Option<KeyForm>,
    /// 尚未提交的访问偏好。
    pub access: Access,
    /// 当前编辑的权限层级。
    pub scope: AccessScope,
    /// 所选权限面板。
    pub panel: AccessPanel,
    /// 已展开的资源组。
    pub expanded: Vec<Resource>,

    /// 等待用户确认移除的配置编号。
    pub remove: Option<usize>,

    /// 最近一次设置操作的反馈。
    pub message: String,
}
/// 修改权限时选择的作用对象。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AccessScope {
    /// 所有任务共用的授权基础。
    Global,
    /// 指定邮箱的附加限制。
    Mailbox(usize),
    /// 指定触发途径的附加限制。
    Origin(crate::ai::Source),
}
impl Form {
    /// 取得当前层级独有的约束。
    pub fn limits(&self, profiles: &Profiles) -> Option<&crate::ai::Limits> {
        match self.scope {
            AccessScope::Global => None,
            AccessScope::Mailbox(i) => self.access.mailboxes.get(&profiles.accounts.get(i)?.key()),
            AccessScope::Origin(src) => self.access.sources.get(&src),
        }
    }
    /// 合并上层限制后查询实际授权等级。
    pub fn level(&self, profiles: &Profiles, c: Capability) -> Decision {
        let base = self.access.decision(c);
        self.limits(profiles)
            .and_then(|l| l.get(&c))
            .map_or(base, |d| base.min(*d))
    }
    /// 收紧当前层级的单项或整组访问范围。
    fn restrict(&mut self, profiles: &Profiles, c: Option<Capability>, d: Option<Decision>) {
        let mut limits = self.limits(profiles).cloned().unwrap_or_default();
        match (c, d) {
            (Some(cap), Some(value)) if cap.fixed().is_none() => {
                limits.insert(cap, value);
            }
            (Some(cap), _) => {
                limits.remove(&cap);
            }
            (None, _) => limits.clear(),
        }
        match self.scope {
            AccessScope::Global => {
                if let (Some(c), Some(d)) = (c, d) {
                    self.access.set(c, d)
                }
            }
            AccessScope::Mailbox(i) => {
                if let Some(a) = profiles.accounts.get(i) {
                    if limits.is_empty() {
                        self.access.mailboxes.remove(&a.key());
                    } else {
                        self.access.mailboxes.insert(a.key(), limits);
                    }
                }
            }
            AccessScope::Origin(src) => {
                if limits.is_empty() {
                    self.access.sources.remove(&src);
                } else {
                    self.access.sources.insert(src, limits);
                }
            }
        }
    }
    /// 从已保存配置恢复表单和选择状态。
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            style: settings.translation.style,
            terms: None,
            protect: Default::default(),
            tab: Tab::Model,
            edit: None,
            access: settings.access.clone(),
            scope: AccessScope::Global,
            panel: AccessPanel::Operations,
            expanded: vec![Resource::Mail],

            remove: None,

            message: String::new(),
        }
    }
}
/// 单个模型连接的编辑状态。
pub(super) struct KeyForm {
    /// 连接的原始配置快照。
    pub config: Config,
    /// 供用户区分连接的名称。
    pub alias: Field,
    /// 服务地址输入框。
    pub endpoint: Field,
    /// 请求模型标识输入框。
    pub model: Field,
    /// 新密钥输入框。
    pub key: Field,
    /// 服务商返回的候选模型。
    pub models: Vec<String>,
    /// 筛选模型名称的输入框。
    pub model_filter: Field,
    /// 丢弃过期模型列表请求的标识。
    pub loading: Option<Uuid>,
    /// 是否展示候选模型目录。
    pub browsing: bool,
    /// 当前模型列表的起始位置。
    pub offset: usize,
    /// 待保存配置关联的用量编号。
    pending_usage_id: Option<String>,
}
impl KeyForm {
    /// 按已有连接或空白预设准备表单。
    fn new(config: Config, w: &mut Window, cx: &mut Context<Owl>) -> Self {
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder(if config.secret.is_some() {
                    "已保存，留空沿用原密钥"
                } else {
                    "输入 API Key，本机服务可留空"
                })
        });
        // 测试和保存同一份输入共用统计 ID，重新输入密钥后开始单独计量。
        cx.subscribe(&key, |this, field, event: &InputEvent, _| {
            if matches!(event, InputEvent::Change)
                && let Some(Page::Ai(f)) = &mut this.page
                && let Some(edit) = &mut f.edit
                && edit.key == field
            {
                edit.pending_usage_id = None;
            }
        })
        .detach();
        let endpoint = field("https://…/v1", &config.endpoint, w, cx);
        let model_filter = field("搜索模型", "", w, cx);
        for input in [&key, &endpoint, &model_filter] {
            cx.subscribe(input, |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(Page::Ai(f)) = &mut this.page
                    && let Some(edit) = &mut f.edit
                {
                    if field == edit.key || field == edit.endpoint {
                        edit.loading = None;
                        edit.models.clear();
                        edit.browsing = false;
                        f.message.clear();
                    }
                    edit.offset = 0;
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            models: vec![],
            model_filter,
            loading: None,
            browsing: false,
            offset: 0,
            pending_usage_id: None,
            alias: field("例如 工作邮箱、个人备用", &config.name, w, cx),
            endpoint,
            model: field("模型名称或接入点 ID", &config.model, w, cx),
            key,
            config,
        }
    }
    /// 筛选可见的模型目录。
    fn catalog(&self, cx: &App) -> Result<(Config, Option<String>)> {
        let mut c = self.config.clone();
        c.endpoint = self
            .endpoint
            .read(cx)
            .value()
            .trim()
            .trim_end_matches('/')
            .to_string();
        if self.config.chat_url().ok() != Some(c.chat_url()?) {
            c.secret = None;
        }
        let key = self.key.read(cx).value().trim().to_string();
        c.validate_endpoint(!key.is_empty() || c.secret.is_some())?;
        Ok((c, (!key.is_empty()).then_some(key)))
    }
    /// 汇集当前输入作为待校验配置。
    fn snapshot(&mut self, settings: &Settings, cx: &App) -> Result<(Config, String)> {
        let read = |f: &Field| f.read(cx).value().trim().to_string();
        let mut c = self.config.clone();
        c.endpoint = read(&self.endpoint).trim_end_matches('/').to_string();
        c.model = read(&self.model);
        c.name = read(&self.alias);
        if c.name.is_empty() {
            c.name = settings.suggest_name(&c.provider);
        }
        let key = read(&self.key);
        ensure!(
            key.is_empty() || !c.name.contains(&key),
            "请勿在名称中填写密钥"
        );
        let url = c.url()?;
        if self.config.url().ok() != Some(url) {
            c.secret = None;
        }
        c.validate(!key.is_empty() || c.secret.is_some())?;
        if !key.is_empty()
            || settings
                .keys
                .iter()
                .find(|k| k.id == c.id)
                .is_some_and(|old| {
                    old.provider != c.provider
                        || old.endpoint != c.endpoint
                        || old.secret != c.secret
                })
        {
            c.usage_id = Some(
                self.pending_usage_id
                    .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
                    .clone(),
            );
        }
        Ok((c, key))
    }
}
/// 助手窗口与会话的运行状态。
#[derive(Default)]
pub(super) struct Assistant {
    /// 停靠或独立窗口的布局偏好。
    pub layout: crate::store::layout::AssistantLayout,
    /// 当前独立助手窗口的句柄。
    pub window: Option<AnyWindowHandle>,
    /// 拖动面板时记录的位置和尺寸。
    pub drag_start: Option<(Point<Pixels>, f32)>,
    /// 已生效的模型和自动化配置。
    pub settings: Settings,
    /// 分密钥记录的调用统计。
    pub stats: Stats,
    /// 独立于展示日志的预算累计值。
    pub ledger: crate::ai::Ledger,
    /// 调用日志占用的字节数。
    pub log_bytes: i64,
    /// 尚未答复的审批请求。
    pub pending: Vec<Pending>,
    /// 最近查询的后台运行记录。
    pub runs: Vec<crate::store::tracking::TaskRun>,
    /// 运行历史的筛选选项。
    pub run_filter: usize,
    /// 正在查看的运行编号。
    pub run_detail: Option<Uuid>,
    /// 继续加载历史时的数量增量。
    pub run_more: usize,
    /// 已选的审批编号。
    pub checked: std::collections::HashSet<Uuid>,
    /// 是否正在提交审批结果。
    pub resolving: bool,
    /// 最近的授权决策记录。
    pub audit: Vec<AuditEntry>,
    /// 尚未批准的会话请求。
    pub chat_review: Option<ChatReview>,
    /// 仅对当前上下文有效的临时授权。
    pub grant: Option<super::permissions::SessionGrant>,
    /// 当前打开的对话面板。
    pub chat: Option<Chat>,
    /// 是否正在执行连接验证。
    pub testing: bool,
    /// 用于排除旧测试回调的标识。
    test_id: u64,
    /// 后台任务的调度状态。
    pub schedule: Schedule,
    /// 用户确认前的历史候选集合。
    pub history_preview: Option<Vec<Pending>>,
    /// 当前历史处理批次的标识。
    pub history_run: Option<Uuid>,
    /// 历史处理的进度或结束说明。
    pub history_status: String,
    /// 是否正在生成报告。
    pub reports_running: bool,
    /// 最近一次报告操作的提示。
    pub report_message: String,
    /// 使过期后台回调失效的代次。
    pub epoch: u64,
    /// 可切换的会话列表。
    pub sessions: Vec<Session>,
    /// 最近一次打开的会话标识。
    pub last: Option<Uuid>,
}

impl Assistant {
    /// 从本地存储载入助手状态。
    pub fn load(db: &Store) -> Result<Self> {
        let (settings, stats) = db.ai_preferences().blocking_recv()??;

        Ok(Self {
            ledger: db.ledger().blocking_recv()??,
            pending: db.waiting(settings.clone()).blocking_recv()??,
            settings,
            stats,
            audit: db.permission_history().blocking_recv()??,
            layout: db
                .assistant_layout()
                .blocking_recv()
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            sessions: db.sessions().blocking_recv()??,
            ..Self::default()
        })
    }
    /// 取消旧连接测试并使对应回调失效。
    pub fn cancel_test(&mut self) {
        self.test_id += 1;
        self.testing = false;
    }
    /// 关闭对话界面并收尾临时状态。
    pub fn close_chat(&mut self) {
        self.chat_review = None;
        self.grant = None;
        self.drag_start = None;
        self.cancel_test();
        if let Some(chat) = self.chat.take() {
            self.park_session(chat.id);
        }
    }
}

impl Owl {
    /// 在当前助手页面显示处理结果。
    pub(super) fn ai_message(&mut self, msg: String) {
        if let Some(Page::Ai(f)) = &mut self.page {
            f.message = msg.clone();
        }
        if let Some(c) = &mut self.ai.chat {
            c.error = msg.clone();
        }
        self.status = msg;
    }
    /// 提交更新后的调用统计。
    pub(super) fn persist_stats(&self, cx: &mut Context<Self>) {
        self.refresh_meter(cx);
        let rx = self.db.save_preference("ai_stats", self.ai.stats.clone());
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "AI 调用统计未能写入本地数据库".into();
                    cx.notify()
                });
            }
        })
        .detach();
    }
    /// 判断当前状态能否改变邮件读取方式。
    pub(super) fn can_change_read_mode(&self) -> bool {
        !self.busy
            && !self.ai.testing
            && self.ai.chat.as_ref().is_some_and(|c| c.picker.is_some())
            && self.ai.chat_review.is_none()
            && !self.ai.sessions.iter().any(|s| s.pending)
            && !matches!(self.page, Some(Page::Ai(_)))
    }

    /// 统一处理助手动作和用户反馈。
    pub(super) fn ai_action(&mut self, op: Op, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.ai_handle(op, w, cx) {
            self.ai_message(e.to_string());
        }
        if matches!(op, Op::Open | Op::MailChat | Op::Batch)
            && self.ai.layout.detached
            && self.ai.chat.is_some()
            && self.ai.window.is_none()
        {
            self.detach_assistant(w, cx);
        }
    }
    /// 对照当前面板执行具体操作。
    fn ai_handle(&mut self, op: Op, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        use Op::*;
        if matches!(op, Hide) || (matches!(op, Open) && self.ai.chat.is_some()) {
            self.dismiss_assistant(cx);
            if w.window_handle() == self.main_window {
                self.focus.focus(w, cx);
            }
            return Ok(());
        }
        if self.ai.testing && !matches!(op, CancelTest | Stop) {
            return Ok(());
        }
        match op {
            Detach | Dock => (),
            Batch | MailChat | Open if self.ai.chat.as_ref().is_some_and(|c| c.minimized) => {
                if let Some(chat) = &mut self.ai.chat {
                    chat.minimized = false;
                }
                if matches!(op, Batch) {
                    self.checked_session(w, cx)?
                } else if matches!(op, MailChat) {
                    self.attach_selected(w, cx)?
                }
            }
            Batch => self.checked_session(w, cx)?,
            Open => {
                self.open_chat(false, w, cx);
                if self.page.is_some() {
                    self.ai_handle(Panel(AssistantTab::Guide), w, cx)?;
                }
            }
            MailChat => self.attach_selected(w, cx)?,
            OnDemand => {
                ensure!(
                    self.can_change_read_mode(),
                    "请先完成当前请求或关闭 AI 设置"
                );
                let mut next = self.ai.settings.clone();
                next.access.on_demand ^= true;
                let enabled = next.access.on_demand;
                let rx = self.db.save_preference("ai_config", next);
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let saved = matches!(rx.await, Ok(Ok(())));
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        if saved {
                            this.ai.settings.access.on_demand = enabled;
                            this.ai.grant = None;
                            this.status = "已保存对话读取方式".into();
                        } else {
                            this.ai_message("未能保存对话读取方式，已保留原设置".into());
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            History(action) => self.history_action(action, w, cx)?,

            AnswerStep(id, allow) => self.answer_steps(vec![id], allow, cx),
            AccessPanel(p) => {
                if let Some(Page::Ai(f)) = &mut self.page {
                    f.panel = p;
                    f.protect.clear = false;
                    if p == self::AccessPanel::Runs && f.protect.search.is_none() {
                        let input = field("搜索运行编号、规则或邮箱", "", w, cx);
                        cx.observe(&input, |_, _, cx| cx.notify()).detach();
                        f.protect.search = Some(input);
                    }
                    self.refresh_meter(cx);
                }
                if p == self::AccessPanel::Runs {
                    self.refresh_runs(cx);
                }
                if p == self::AccessPanel::History {
                    self.refresh_reviews(cx);
                }
            }
            MoreRuns => self.ai.run_more += 40,
            RefreshRuns => self.refresh_runs(cx),
            RunFilter(i) => {
                self.ai.run_filter = i;
                self.ai.run_more = 0;
            }
            RunDetail(id) => self.ai.run_detail = (self.ai.run_detail != Some(id)).then_some(id),
            ResolveSubmission(id, retry) => self.handle_submission(id, retry, cx),
            CheckStep(id) => {
                if !self.ai.checked.remove(&id) {
                    self.ai.checked.insert(id);
                }
            }
            AnswerSelected(yes) => {
                self.answer_steps(self.ai.checked.iter().copied().collect(), yes, cx)
            }
            RevokeSession => {
                self.ai.grant = None;
                self.audit("对话临时授权", "已撤销", cx);
            }
            AllowSession(id) | AnswerChat(id, _, _) => {
                let approve = !matches!(op, AnswerChat(_, false, _));
                let Some(review) = self.ai.chat_review.take().filter(|r| r.id == id) else {
                    return Ok(());
                };
                let label = if review.draft.is_some() {
                    "创建回复草稿"
                } else {
                    review.kind.label()
                };
                if !approve {
                    self.audit(label, "已拒绝", cx);
                    return Ok(());
                }
                ensure!(
                    self.ai.epoch == review.epoch
                        && self.ai.chat.as_ref().is_some_and(|c| c.id == review.session
                            && c.input.read(cx).value().trim() == review.prompt)
                        && self
                            .ai
                            .session(review.session)
                            .is_some_and(|s| s.mails == review.mails),
                    "邮件或设置已变化，请重新申请"
                );
                if let Some(i) = review.draft {
                    self.place_draft(i, true, w, cx)?;
                } else {
                    self.ask(review.kind, true, w, cx)?;
                    if matches!(op, AllowSession(_)) {
                        self.ai.grant = Some(super::permissions::SessionGrant {
                            session: review.session,
                            mails: review.mails,
                            kind: review.kind,
                            epoch: review.epoch,
                            until: std::time::Instant::now() + std::time::Duration::from_secs(900),
                        });
                        self.audit(review.kind.label(), "本会话同一组邮件 · 15 分钟内允许", cx);
                    }
                }
            }
            Shortcuts => {
                if let Some(chat) = &mut self.ai.chat {
                    chat.shortcuts ^= true;
                }
            }
            RuleAccess(id) => {
                if let Some(Page::Automation(f)) = &mut self.page {
                    f.grant = (f.grant != Some(id)).then_some(id);
                }
            }
            RuleDecision(id, c, d) => {
                if let Some(Page::Automation(f)) = &mut self.page
                    && f.grant == Some(id)
                    && rule_permissions(id).contains(&c)
                {
                    f.access.set(c, d);
                }
            }
            Settings | PermissionsPage | AuditPage => {
                // 保留邮件对话和未发送输入，设置助手单独检索本机指南。
                self.focus.focus(w, cx);
                let mut form = Form::new(&self.ai.settings);
                self.status = if !matches!(op, Settings) {
                    form.tab = self::Tab::Permissions;
                    if matches!(op, AuditPage) {
                        self.refresh_reviews(cx);
                        form.panel = self::AccessPanel::History;
                    }
                    "权限管理"
                } else {
                    "AI 助手 · 同一时间仅使用一条 API Key"
                }
                .into();
                self.page = Some(Page::Ai(Box::new(form)));
            }
            CancelTest => {
                self.ai.cancel_test();
                self.ai_message("已取消，忽略本次验证结果".into());
            }
            Switch(i) => {
                let Some(c) = self.ai.settings.keys.get(i).cloned() else {
                    return Ok(());
                };
                if !self.ai.settings.selected(&c) {
                    self.verify_key(c, String::new(), true, w, cx)?;
                }
            }
            Ask(k) if self.ai.chat_review.is_none() => self.ask(k, false, w, cx)?,
            Ask(_) => (),
            Panel(tab) => {
                if let Some(chat) = &mut self.ai.chat {
                    chat.tab = tab;
                    chat.picker = None;
                    chat.manage = None;
                    match tab {
                        AssistantTab::Chat => chat.input.update(cx, |s, cx| s.focus(w, cx)),
                        AssistantTab::History => chat.search.update(cx, |s, cx| s.focus(w, cx)),
                        AssistantTab::Toolbox => self.focus.focus(w, cx),
                        AssistantTab::Guide => {
                            let guide = chat.guide.get_or_insert_with(|| guide::Guide::new(w, cx));
                            guide.input.update(cx, |s, cx| s.focus(w, cx));
                        }
                    }
                }
            }
            Report(_) | Reports => {
                if self.editor.is_none() && self.page.is_none() {
                    self.act(Action::Output(view::OutputOp::Library), w, cx);
                    if let Report(ty) = op {
                        self.act(Action::Output(view::OutputOp::Plan(ty)), w, cx);
                    }
                }
            }
            Copy(i) => {
                if let Some(turn) = self
                    .ai
                    .chat
                    .as_ref()
                    .and_then(|c| self.ai.session(c.id))
                    .and_then(|s| s.turns().get(i))
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(turn.answer.clone()));
                }
            }
            Draft(i) => self.place_draft(i, false, w, cx)?,
            Automation | Protection | DiscardChanges | ReportSettings => {
                self.focus.focus(w, cx);
                let section = match &self.page {
                    Some(Page::Automation(f)) if matches!(op, DiscardChanges) => f.section,
                    _ if matches!(op, Protection) => self::Section::Protection,
                    _ if matches!(op, ReportSettings) => self::Section::Reports,
                    _ => self::Section::Incoming,
                };
                let mut form = AutomationForm::new(&self.ai.settings, section, w, cx);
                if section == self::Section::Protection {
                    form.origin = match self.page.take() {
                        Some(Page::Guard(mut g)) => {
                            g.reset_scope();
                            Some(Box::new(g))
                        }
                        Some(Page::Automation(f)) => f.origin,
                        _ => None,
                    };
                }
                self.page = Some(Page::Automation(form));
                self.status = if matches!(op, DiscardChanges) {
                    "已撤销未保存的更改"
                } else {
                    if section == self::Section::Protection {
                        "安全防护"
                    } else {
                        "邮件自动化"
                    }
                }
                .into();
            }
            Section(section) => {
                if let Some(Page::Automation(f)) = &mut self.page {
                    f.section = section;
                    f.repeat = None;
                    self.focus.focus(w, cx);
                }
            }
            Retention => {
                if matches!(self.page, Some(Page::Storage(None))) {
                    let mut f = Form::new(&self.ai.settings);
                    f.tab = self::Tab::Retention;
                    self.page = Some(Page::Ai(Box::new(f)));
                    self.refresh_meter(cx);
                    self.status = "本地存储 · 日志保留".into();
                }
            }
            ReviewDrafts => {
                if matches!(&self.page,Some(Page::Automation(f)) if !f.changed(&self.ai.settings,cx))
                {
                    self.page = None;
                    self.query.clear();
                    self.search.update(cx, |s, cx| s.set_value("", w, cx));
                    self.act(Action::Folder(Folder::Drafts), w, cx);
                    self.review_drafts = true;
                    self.first();
                    self.status = "请在草稿箱核对收发件人和正文，点击发送才会投递".into();
                }
            }
            ToggleRule(rule) | Expand(rule) | Scope(rule, _) => {
                let Some(Page::Automation(f)) = &mut self.page else {
                    return Ok(());
                };
                match op {
                    ToggleRule(_) => f.rules.toggle(rule),
                    Expand(_) => f.expanded = (f.expanded != Some(rule)).then_some(rule),
                    Scope(_, None) => {
                        f.rules.scopes.remove(&rule);
                    }
                    Scope(_, Some(i)) => {
                        let Some(account) = self.profiles.accounts.get(i) else {
                            return Ok(());
                        };
                        let key = account.key();
                        let selected = f.rules.scopes.entry(rule).or_default();
                        if !selected.remove(&key) {
                            selected.insert(key);
                        }
                    }
                    _ => unreachable!(),
                }
            }
            Days(i, days) => {
                if let Some(Page::Automation(f)) = &mut self.page {
                    ensure!(days.contains(&true), "请至少选择一天");
                    f.repeat = None;
                    self.focus.focus(w, cx);
                    if i == 0 {
                        f.rules.daily.days = days;
                    } else {
                        f.rules.weekly.days = days;
                    }
                }
            }
            Save if matches!(self.page, Some(Page::Automation(_))) => {
                if let Some(Page::Automation(f)) = &mut self.page {
                    let mut next = self.ai.settings.clone();

                    next.access = f.access.clone();
                    next.automation = f.rules.clone();
                    for (&id, owners) in &f.rules.scopes {
                        if owners.is_empty() {
                            f.section = match id {
                                RuleId::Security | RuleId::ImageSafety | RuleId::Threat => {
                                    self::Section::Protection
                                }
                                RuleId::Daily | RuleId::Weekly => self::Section::Reports,
                                RuleId::Retry | RuleId::Confirm => self::Section::Policy,
                                _ => self::Section::Incoming,
                            };
                            f.expanded = Some(id);
                            return Err(anyhow!("请至少选择一个邮箱，或选择全部已启用邮箱"));
                        }
                    }
                    for (i, t) in [&mut next.automation.daily, &mut next.automation.weekly]
                        .into_iter()
                        .enumerate()
                    {
                        let raw = f.times[i].read(cx).value();
                        let Ok(time) = chrono::NaiveTime::parse_from_str(&raw, "%H:%M") else {
                            f.section = self::Section::Reports;
                            f.times[i].update(cx, |s, cx| s.focus(w, cx));
                            return Err(anyhow!("请按 24 小时制填写执行时间，例如 09:30"));
                        };
                        use chrono::Timelike;
                        t.minutes = (time.hour() * 60 + time.minute()) as u16;
                        if raw.as_ref() != t.time() {
                            f.times[i].update(cx, |s, cx| s.set_value(t.time(), w, cx));
                        }
                    }
                    next.customers = f.customers.read(cx).value().trim().to_string();
                    let validation = owl_app::skills::flows::validate_customers(&next.customers)
                        .and_then(|()| {
                            ensure!(
                                !f.rules.enabled.contains(&RuleId::Client)
                                    || owl_app::skills::flows::addresses(&next.customers)
                                        .next()
                                        .is_some(),
                                "请填写重要客户的邮箱地址"
                            );
                            Ok(())
                        });
                    if let Err(e) = validation {
                        f.section = self::Section::Incoming;
                        f.customers.update(cx, |s, cx| s.focus(w, cx));
                        return Err(e);
                    }
                    self.commit_keys(next, None, "已保存邮件自动化设置".into(), w, cx);
                }
            }
            HistoryPreview(skill) => {
                ensure!(
                    self.ai.history_run.is_none() && !self.ai.schedule.running(),
                    "已有收件任务正在运行"
                );
                self.ai.history_preview = None;
                let settings = skill.isolated(&self.ai.settings);
                let mut items = vec![];
                if settings.available(skill.kind()) && self.assistant.allows(skill.kind()) {
                    for mail in &self.mails {
                        if !self
                            .profiles
                            .owner(mail)
                            .is_some_and(|a| self.profiles.includes(a))
                            || !self.history_ready(mail, skill, &settings)
                        {
                            continue;
                        }
                        let job = crate::store::jobs::JobRef {
                            owner: mail.owner.clone(),
                            id: mail.id.clone(),
                            spam_only: false,
                        };
                        items.push(Pending::history(&job, &self.ai.settings, skill));
                        if items.len() == 50 {
                            break;
                        }
                    }
                }
                self.ai.history_status = if items.is_empty() {
                    "没有符合条件的收件，请检查模型、收件规则权限和邮箱范围。".into()
                } else {
                    let owners = items
                        .iter()
                        .map(|t| &t.owner)
                        .collect::<std::collections::HashSet<_>>()
                        .len();
                    format!(
                        "{} · 当前视图 {owners} 个邮箱 · {} 封",
                        skill.label(),
                        items.len()
                    )
                };
                if !items.is_empty() {
                    self.ai.history_preview = Some(items);
                }
            }
            HistoryCancel => {
                self.ai.history_preview = None;
                self.ai.history_status = if self.ai.history_run.take().is_some() {
                    "已停止后续处理，已发出的请求可能计费。".into()
                } else {
                    String::new()
                };
            }
            HistoryStart => self.run_history(cx)?,
            Backfill => {
                ensure!(
                    owl_app::automation::incoming_enabled(&self.ai.settings),
                    "请先保存收件规则并配置所需的模型"
                );
                ensure!(!self.ai.schedule.running(), "正在处理邮件");
                let list = owl_app::automation::backfill(
                    &self.db,
                    &self.ai.settings,
                    &self.mails,
                    &self.planner.data,
                );
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let result = list.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        match result {
                            Ok(Ok(items)) if !items.is_empty() => {
                                this.status = format!("正在处理 {} 封收件", items.len());
                                this.enqueue_scan(items, cx);
                            }
                            Ok(Ok(_)) => this.status = "当前收件箱没有尚未处理的匹配邮件".into(),
                            _ => this.status = "无法读取工作流记录，请检查本地数据库".into(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Scan => {
                ensure!(
                    self.ai.settings.available(Kind::Spam),
                    "请在邮件自动化中启用垃圾邮件过滤"
                );
                ensure!(!self.ai.schedule.running(), "正在分析邮件");
                let items: Vec<_> = self
                    .mails
                    .iter()
                    .filter(|m| m.can_scan() && self.ai.settings.candidates(Some(&m.owner)).spam)
                    .take(50)
                    .map(|m| (m.owner.clone(), m.id.clone()))
                    .collect();
                ensure!(!items.is_empty(), "所选邮箱没有待分析的收件");
                self.status = format!("正在分析 {} 封收件", items.len());
                self.enqueue_jobs(items, true, cx);
            }
            Stop => {
                self.cancel_scans(cx);
                self.status = "已停止分析，忽略在途的分类结果".into();
            }
            _ => {
                let Some(Page::Ai(f)) = &mut self.page else {
                    return Ok(());
                };
                f.message.clear();
                let mut next = self.ai.settings.clone();
                match op {
                    Style(style) => f.style = style,
                    Save if f.tab == self::Tab::Translation => {
                        let Some(field) = &f.terms else { return Ok(()) };
                        next.translation = crate::ai::TranslationPreferences {
                            style: f.style,
                            terms: field.read(cx).value().to_string(),
                        }
                        .validated()?;
                        self.commit_keys(next, None, "翻译设置已保存，下次翻译生效".into(), w, cx);
                    }
                    Tab(tab) => {
                        if tab == self::Tab::Translation && f.terms.is_none() {
                            f.terms = Some(field(
                                "例如 工单中心=Support Center",
                                &next.translation.terms,
                                w,
                                cx,
                            ));
                        }
                        f.tab = tab;
                        if matches!(tab, self::Tab::Usage) && f.protect.fields.is_none() {
                            f.load_inputs(&next, w, cx);
                        }
                        f.remove = None;
                        if matches!(tab, self::Tab::Usage) {
                            self.refresh_meter(cx);
                        }
                    }
                    Add | Edit(_) => {
                        let config = if let Edit(i) = op {
                            next.keys[i].clone()
                        } else {
                            Config::preset(0)
                        };
                        f.remove = None;
                        f.tab = self::Tab::Model;
                        f.edit = Some(KeyForm::new(config, w, cx));
                    }
                    FetchModels => {
                        let Some(form) = &mut f.edit else {
                            return Ok(());
                        };
                        let (config, key) = form.catalog(cx)?;
                        owl_app::retry_ai();
                        let id = Uuid::new_v4();
                        form.loading = Some(id);
                        form.browsing = false;
                        let task = self.runtime.spawn(self.assistant.models(config, key));
                        cx.spawn_in(w, async move |this, cx| {
                            let result = task
                                .await
                                .unwrap_or_else(|_| Err(anyhow!("获取模型列表失败")));
                            let _ = this.update_in(cx, |this, w, cx| {
                                if let Some(Page::Ai(f)) = &mut this.page
                                    && let Some(edit) = &mut f.edit
                                    && edit.loading == Some(id)
                                {
                                    edit.loading = None;
                                    match result {
                                        Ok(models) => {
                                            edit.models = models;
                                            edit.offset = 0;
                                            edit.browsing = true;
                                            edit.model_filter.update(cx, |s, cx| {
                                                s.set_value("", w, cx);
                                                s.focus(w, cx)
                                            });
                                        }
                                        Err(err) => f.message = err.to_string(),
                                    }
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    PickModel(i) => {
                        if let Some(edit) = &mut f.edit
                            && let Some(model) = edit.models.get(i).cloned()
                        {
                            edit.model.update(cx, |s, cx| s.set_value(model, w, cx));
                            edit.browsing = false;
                        }
                    }
                    BrowseModels(show) => {
                        if let Some(edit) = &mut f.edit {
                            edit.browsing = show;
                            if show {
                                edit.model_filter.update(cx, |s, cx| s.focus(w, cx));
                            }
                        }
                    }
                    ModelPage(offset) => {
                        if let Some(edit) = &mut f.edit {
                            edit.offset = offset;
                        }
                    }
                    Provider(i) => {
                        let Some(form) = &mut f.edit else {
                            return Ok(());
                        };
                        let mut preset = Config::preset(i);
                        if preset.provider == form.config.provider {
                            return Ok(());
                        }
                        preset.id = form.config.id.clone();
                        preset.name = form.alias.read(cx).value().trim().to_string();
                        *form = KeyForm::new(preset, w, cx);
                        f.message = "请重新填写密钥。启用后将沿用全局模型权限。".into();
                    }
                    Back => {
                        f.edit = None;
                        f.remove = None;
                    }
                    SetAccess(c, d) => f.restrict(&self.profiles, Some(c), Some(d)),
                    Control(pick) => {
                        let clear = pick == super::control::Pick::Confirm && f.protect.clear;
                        f.pick(pick, &next, &self.profiles, w, cx)?;
                        if clear {
                            self.clear_records(cx);
                        }
                    }
                    ScopeAccess(s) => f.scope = s,
                    Inherit(c) => f.restrict(&self.profiles, c, None),
                    Preset(p) => f.access.apply(p),

                    Group(r) => {
                        if f.expanded.contains(&r) {
                            f.expanded.retain(|g| *g != r)
                        } else {
                            f.expanded.push(r)
                        }
                    }
                    ResetAccess => {
                        f.access = next.access.clone();
                        f.load_inputs(&next, w, cx);
                    }
                    RemoveKey(i) => f.remove = Some(i),
                    ConfirmRemove => {
                        let Some(i) = f.remove.take() else {
                            return Ok(());
                        };
                        next.remove(i);
                        self.commit_keys(next, None, "已删除该配置及本机密钥".into(), w, cx);
                    }
                    Disable => {
                        next.active = None;
                        self.commit_keys(next, None, "已停用 AI，密钥仍保存在本机".into(), w, cx);
                    }
                    Save if matches!(
                        f.tab,
                        self::Tab::Permissions | self::Tab::Usage | self::Tab::Retention
                    ) =>
                    {
                        f.sync_budget(&next, cx)?;
                        next.access = f.access.clone();
                        self.commit_keys(next, None, "设置已保存".into(), w, cx);
                    }
                    Save | SaveActive | Test => {
                        let Some(form) = &mut f.edit else {
                            return Ok(());
                        };
                        let (c, key) = form.snapshot(&next, cx)?;
                        next.upsert(c.clone())?;
                        if matches!(op, Test | SaveActive) || next.selected(&c) {
                            self.verify_key(c, key, !matches!(op, Test), w, cx)?;
                        } else {
                            self.commit_keys(
                                next,
                                Some((c.id, key)),
                                "已保存，当前启用项未改变".into(),
                                w,
                                cx,
                            );
                        }
                    }
                    _ => (),
                }
            }
        }
        Ok(())
    }
    /// 测试不带任何邮件。只在验证成功后开始修改系统凭据和数据库。
    fn verify_key(
        &mut self,
        c: Config,
        key: String,
        activate: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let request = c.test_request()?;
        owl_app::retry_ai();
        let mut settings = self.ai.settings.clone();
        settings.upsert(c.clone())?;
        self.ai.testing = true;
        let id = self.ai.test_id;
        self.ai_message(format!("正在验证「{}」…", c.name));
        let task = self.runtime.spawn(
            self.assistant
                .call(request, (!key.is_empty()).then(|| key.clone())),
        );
        cx.spawn_in(w, async move |this, cx| {
            let outcome = task.await;
            let _ = this.update_in(cx, |this, w, cx| {
                let result = match outcome {
                    Ok(out) => {
                        for log in out.logs {
                            this.ai.stats.add(log);
                        }
                        this.persist_stats(cx);
                        out.result
                    }
                    Err(_) => Err(anyhow!("验证任务中断")),
                };
                cx.notify();
                if id != this.ai.test_id {
                    return;
                }
                this.ai.testing = false;
                let result = if activate {
                    settings.activate_verified(&c.id, result)
                } else {
                    result.map(|_| ())
                };
                match result {
                    Ok(()) if activate => this.commit_keys(
                        settings,
                        Some((c.id, key)),
                        format!("已启用「{}」", c.name),
                        w,
                        cx,
                    ),
                    Ok(()) => this.ai_message("连接成功，尚未更改启用项".into()),
                    Err(e) => this.ai_message(format!("验证失败 · {e}。当前启用项未改变")),
                }
            });
        })
        .detach();
        Ok(())
    }

    /// 协调连接验证、密钥保存和启用状态。
    fn commit_keys(
        &mut self,
        mut next: Settings,
        replace: Option<(String, String)>,
        message: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.ai.settings.clone();
        let db = self.db.clone();
        let rt = self.runtime.clone();
        self.busy = true;
        cx.spawn_in(w, async move |this, cx| {
            let (saved, failed) =
                owl_app::assistant::save_keys(&db, &rt, &before, &mut next, replace).await;
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                let msg = match saved {
                    Ok(()) => {
                        if before.current() != next.current()
                            || before.access != next.access
                            || before.customers != next.customers
                            || before.automation != next.automation
                        {
                            this.ai.settings = next.clone();
                            this.cancel_scans(cx);
                        }
                        if before.access != next.access {
                            if before.access.controls != next.access.controls {
                                let days = next.access.controls.days;
                                if days > 0 {
                                    this.trim_logs(
                                        Local::now().timestamp() - i64::from(days) * 86400,
                                    );
                                }
                                this.audit("保护设置", "已更新数据保护、预算或日志留存设置", cx);
                                this.refresh_meter(cx);
                                this.refresh_runs(cx);
                            }
                            use crate::ai::Resource::*;
                            let changes = [Mail, Attachment, Todo, Model, Provider]
                                .into_iter()
                                .flat_map(Capability::group)
                                .filter(|&&c| before.access.decision(c) != next.access.decision(c))
                                .map(|&c| {
                                    format!("{} · {}", c.label(), next.access.decision(c).label())
                                })
                                .collect::<Vec<_>>();
                            if before.access.mailboxes != next.access.mailboxes {
                                this.audit("邮箱权限", "已更新邮箱的独立限制", cx);
                            }
                            if before.access.sources != next.access.sources {
                                this.audit("来源权限", "已更新调用来源限制", cx);
                            }
                            if !changes.is_empty() {
                                this.audit("权限变更", changes.join("，"), cx);
                            }
                        }
                        this.ai.settings = next;
                        // 保存设置不重建对话，也不在错误的窗口创建输入控件。
                        if !matches!(this.page, Some(Page::Ai(_)))
                            && before.current() != this.ai.settings.current()
                            && this
                                .ai
                                .window
                                .is_none_or(|handle| handle == w.window_handle())
                            && let Some(session) = this
                                .ai
                                .chat
                                .as_ref()
                                .filter(|chat| chat.tab != AssistantTab::Guide)
                                .and_then(|chat| this.ai.session(chat.id))
                        {
                            // 切换密钥时不能把会话指向阅读区后来选中的另一封邮件。
                            let next_session = Session::with_mails(session.mails.clone());
                            this.start_session(next_session, w, cx);
                            this.status = format!("{message}，已开始新对话");
                            cx.notify();
                            return;
                        }
                        if let Some(Page::Ai(f)) = &mut this.page
                            && !matches!(
                                f.tab,
                                Tab::Permissions | Tab::Usage | Tab::Retention | Tab::Translation
                            )
                        {
                            **f = Form::new(&this.ai.settings);
                        }
                        message
                    }
                    Err(e) => format!("保存失败 · {e}"),
                };
                this.ai_message(if failed {
                    format!("{msg} · 旧密钥未能清理，请检查系统凭据库")
                } else {
                    msg
                });
                cx.notify();
            });
        })
        .detach();
    }
    /// 将选中回答放入可人工核对的草稿。
    fn place_draft(
        &mut self,
        i: usize,
        approved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(self.page.is_none(), "请先退出设置再创建回复草稿");
        let Some(c) = &self.ai.chat else {
            return Ok(());
        };
        let Some(session) = self.ai.session(c.id) else {
            return Ok(());
        };
        ensure!(
            session.can_reply_to(i),
            "邮件范围已变化，请针对单封邮件重新起草"
        );
        let scoped = self.ai.settings.scoped(
            session.mails.iter().map(|m| m.0.as_str()),
            crate::ai::Source::Assistant,
        );
        ensure!(scoped.available(Kind::Reply), "请先授权创建草稿");
        if !approved
            && scoped
                .access
                .check(&[Capability::MailRead, Capability::Reply])
                == Decision::Ask
        {
            self.ai.chat_review = Some(ChatReview {
                id: Uuid::new_v4(),
                session: c.id,
                mails: session.mails.clone(),
                kind: Kind::Reply,
                prompt: c.input.read(cx).value().trim().to_string(),
                epoch: self.ai.epoch,
                draft: Some(i),
            });
            return Ok(());
        }
        let answer = &session.turns()[i].answer;
        ensure!(!answer.is_empty(), "没有可用的回复");
        let mail = self
            .session_mail(session)
            .filter(|m| !matches!(m.folder, Folder::Drafts | Folder::Trash))
            .ok_or_else(|| anyhow!("关联邮件不可用"))?;
        let owner = self
            .profiles
            .owner(mail)
            .filter(|a| self.profiles.includes(a))
            .ok_or_else(|| anyhow!("邮箱不可用"))?;
        let grant = scoped
            .for_approved_operation(&[Capability::MailRead, Capability::Reply])
            .ok_or_else(|| anyhow!("创建草稿未获授权"))?;
        let mut draft = grant.execute(Capability::Reply, || {
            owl_app::tools::respond(mail, owner, false)
        })?;
        draft.body.insert_str(0, answer);
        self.audit(
            "创建回复草稿",
            if approved {
                "仅本次允许"
            } else {
                "按策略允许"
            },
            cx,
        );
        self.start_edit(draft, w, cx);
        Ok(())
    }
    /// 核验上下文授权后发起模型请求。
    fn ask(
        &mut self,
        k: Kind,
        approved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(chat) = self.ai.chat.as_ref() else {
            return Ok(());
        };
        let id = chat.id;
        let Some(session) = self.ai.session(id) else {
            return Ok(());
        };
        if session.pending || session.turns.is_none() {
            return Ok(());
        }
        let prompt = chat.input.read(cx).value().trim().to_string();
        ensure!(k != Kind::Chat || !prompt.is_empty(), "请输入问题");
        ensure!(prompt.chars().count() <= 4000, "每次最多输入 4000 字");
        let mails = self.conversation_mails(session)?;
        let mail = mails.first().copied();
        let scoped = self.ai.settings.scoped(
            mails.iter().map(|m| m.owner.as_str()),
            crate::ai::Source::Assistant,
        );
        let needs = k.assistant_needs(mails.len(), &scoped.access);
        let check = scoped.evaluate(needs);
        let decision = check.decision;
        ensure!(decision != Decision::Deny, "{}", check.reasons.join("，"));
        let temporary = self
            .ai
            .grant
            .as_ref()
            .is_some_and(|g| g.applies(session.id, &session.mails, k, self.ai.epoch));
        if !approved && !temporary && decision == Decision::Ask {
            self.ai.chat_review = Some(ChatReview {
                id: Uuid::new_v4(),
                session: id,
                mails: session.mails.clone(),
                kind: k,
                prompt,
                epoch: self.ai.epoch,
                draft: None,
            });
            return Ok(());
        }
        let scoped = scoped
            .for_approved_operation(needs)
            .ok_or_else(|| anyhow!("权限已变化"))?;
        let mut request =
            scoped.conversation_request(k, &mails, session.context_turns(), &prompt)?;
        let translation = request.translation_plan();
        let key = self
            .ai
            .settings
            .current()
            .ok_or_else(|| anyhow!("请先启用 API Key"))?;
        let ask = if k == Kind::Chat {
            prompt
        } else {
            format!("{}  {}", k.label(), prompt).trim().to_owned()
        };
        let title = if mails.len() > 1 && k == Kind::Summary {
            format!("综合总结 · {} 封邮件", mails.len())
        } else if let Some(m) = mail
            && k != Kind::Chat
        {
            format!("{} · {}", k.label(), m.title())
        } else {
            ask.clone()
        };
        let source = mail.map(crate::todo::Source::of);
        let epoch = self.ai.epoch;
        let session_only = mails.len() == 1
            && matches!(k, Kind::Summary | Kind::TranslateMail)
            && !needs.contains(&Capability::Archive);
        let saved = if needs.contains(&Capability::Archive) {
            use crate::store::results::{Artifact, Kind as Output};
            mail.map(|m| {
                Artifact::new(
                    if k == Kind::Summary {
                        Output::Summary
                    } else {
                        Output::Translation
                    },
                    m,
                    String::new(),
                    crate::ai::Source::Assistant,
                    key,
                )
            })
        } else {
            None
        };
        // 模型发起工具调用时，重新检查会话、所选邮箱、关联邮件、密钥和授权。
        if let Some(check) = request.mail_check() {
            let epoch = self.ai.epoch;
            let original = session.mails.clone();
            let key = key.clone();
            cx.spawn(async move |this, cx| {
                if let Ok(reply) = check.await {
                    let allowed = this
                        .update(cx, |this, _| {
                            this.ai.settings.current() == Some(&key)
                                && this.ai.settings.access.on_demand
                                && this.ai.session(id).is_some_and(|s| {
                                    s.pending
                                        && s.mails == original
                                        && this.ai.epoch == epoch
                                        && this.ai.settings.available(Kind::Summary)
                                        && original
                                            .iter()
                                            .all(|key| this.resolve_mail(key).is_some())
                                })
                        })
                        .unwrap_or(false);
                    let _ = reply.send(allowed);
                }
            })
            .detach();
        }
        let turn = Turn {
            context: scoped.context_revision(),
            sources: if mail.is_some() {
                session.mails.clone()
            } else {
                vec![]
            },
            action: k.label().into(),
            ask,
            time: Local::now().timestamp(),
            key_id: key.usage_id().to_owned(),
            key_name: key.name.clone(),
            model: key.model.clone(),
            used_mail: mail.is_some(),
            ..Turn::default()
        };
        if !needs.is_empty() {
            self.audit(
                k.label(),
                if temporary {
                    "本会话临时允许"
                } else if approved {
                    "仅本次允许"
                } else {
                    "按策略允许"
                },
                cx,
            );
        }
        let session = self.ai.sessions.iter_mut().find(|s| s.id == id).unwrap();
        session.begin(turn, &title);
        session.draft.clear();
        let chat = self.ai.chat.as_mut().unwrap();
        chat.error.clear();
        if session_only {
            chat.error =
                "仅保存到会话。如需关联原邮件，请在权限管理中允许「保存 AI 结果」。".into();
        }
        chat.input.update(cx, |s, cx| s.set_value("", w, cx));
        chat.scroll.scroll_to_bottom();
        self.write_session(id, true, cx);
        owl_app::retry_ai();
        let generation = Uuid::new_v4();
        if let Some(mut updates) = request.preview() {
            if let Some(chat) = self.ai.chat.as_mut().filter(|chat| chat.id == id) {
                chat.preview = Some((generation, String::new()));
            }
            cx.spawn(async move |this, cx| {
                while updates.changed().await.is_ok() {
                    let text = updates.borrow_and_update().clone();
                    if !this
                        .update(cx, |this, cx| {
                            if this.ai.epoch != epoch {
                                return false;
                            }
                            let Some(chat) = this.ai.chat.as_mut().filter(|c| c.id == id) else {
                                return false;
                            };
                            let Some((key, content)) = &mut chat.preview else {
                                return false;
                            };
                            if *key != generation {
                                return false;
                            }
                            *content = text;
                            if chat.scroll.max_offset().y + chat.scroll.offset().y < px(48.) {
                                chat.scroll.scroll_to_bottom();
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        let task = self.runtime.spawn(self.assistant.call(request, None));
        cx.spawn(async move |this, cx| {
            let response = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(chat) = this.ai.chat.as_mut().filter(|c| {
                    c.id == id
                        && c.preview
                            .as_ref()
                            .is_some_and(|(key, _)| *key == generation)
                }) {
                    chat.preview = None;
                }
                let result = match response {
                    Ok(out) => {
                        for log in out.logs {
                            this.ai.stats.add(log);
                        }
                        this.persist_stats(cx);
                        out.result
                    }
                    Err(_) => Err(anyhow!("请求中断")),
                };
                let mut result = result;
                let mut saved = saved;
                if let (Ok(raw), Some(plan)) = (&mut result, translation) {
                    if let Some(item) = &mut saved {
                        item.set_translation(plan, raw);
                        raw.clone_from(&item.body);
                    } else {
                        *raw = plan.finish(raw).1;
                    }
                }
                if let (Ok(body), Some(mut item)) = (&result, saved)
                    && this.ai.epoch == epoch
                    && this.ai.session(id).is_some()
                    && this.profiles.can_process(&item.owner)
                {
                    item.body = body.clone();
                    item.run = Some(id.to_string());
                    let source = item
                        .sources
                        .first()
                        .map(|key| (item.owner.clone(), key.clone()));
                    if let Ok(write) =
                        scoped.execute(Capability::Archive, || this.db.save_mail_result(item))
                    {
                        cx.spawn(async move |this, cx| {
                            let ok = matches!(write.await, Ok(Ok(())));
                            let _ = this.update(cx, |this, cx| {
                                if ok {
                                    this.outputs.changed(source);
                                } else {
                                    this.status = "结果只保留在会话中，未能关联原邮件".into();
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                }
                if let Some(session) = this.ai.sessions.iter_mut().find(|s| s.id == id) {
                    let result = if k == Kind::Tasks {
                        result.and_then(|raw| {
                            let items = crate::todo::proposals(
                                &raw,
                                source.as_ref().ok_or_else(|| anyhow!("缺少原邮件"))?,
                            )?;
                            let message = if items.is_empty() {
                                "未识别到明确的待办事项".into()
                            } else {
                                format!("已识别 {} 项待办", items.len())
                            };
                            if let Some(t) = session.turns.as_mut().and_then(|v| v.last_mut()) {
                                t.proposals = Some(items);
                            }
                            Ok(message)
                        })
                    } else {
                        result
                    };
                    session.finish(result);
                    this.write_session(id, true, cx);
                    if let Some(chat) = &this.ai.chat
                        && chat.id == id
                    {
                        chat.scroll.scroll_to_bottom();
                    } else {
                        this.ai.release_session(id);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
}

/// 汇总单轮后台扫描的实际结果。
#[derive(Default)]
pub(super) struct Report {
    /// 生成的业务结果数量。
    produced: usize,
    /// 已移动的邮件数。
    moved: usize,
    /// 本批次已检查的邮件键。
    scanned: std::collections::HashSet<(String, String)>,
    /// 未成功完成的检查数量。
    failed_checks: usize,
    /// 被安全策略限制的项目数。
    restricted: usize,
    /// 已更新的分类标签数。
    labeled: usize,
    /// 新增的候选待办数。
    suggested: usize,
}
impl Owl {
    /// 恢复仍满足执行条件的排队任务。
    pub(super) fn resume_scans(&mut self, cx: &mut Context<Self>) {
        match self.ai.schedule.restore(&self.db, &self.ai.settings) {
            Ok(Some(run)) => self.start_scan(run, cx),
            Ok(None) => {}
            Err(e) => {
                self.db.error(LogEvent::Automation, &e);
                self.status = "自动处理队列读取失败，请检查本地数据库".into()
            }
        }
    }

    /// 为新到邮件安排扫描。
    pub(super) fn enqueue_scan(&mut self, items: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.enqueue_jobs(items, false, cx)
    }

    /// 将待处理引用写入相应批次。
    fn enqueue_jobs(
        &mut self,
        items: Vec<(String, String)>,
        spam_only: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(run) = self
            .ai
            .schedule
            .enqueue(&self.db, &self.ai.settings, items, spam_only)
        {
            self.start_scan(run, cx);
        }
    }

    /// 判断历史邮件是否符合选定技能的处理条件。
    fn history_ready(&self, mail: &Mail, skill: crate::ai::HistorySkill, s: &Settings) -> bool {
        !mail.restricted()
            && self.profiles.can_process(&mail.owner)
            && !self
                .ai
                .pending
                .iter()
                .any(|p| p.owner == mail.owner && p.source == mail.id && p.report.is_none())
            && owl_app::skills::steps(
                owl_app::skills::Trigger::Backfill,
                s.candidates(Some(&mail.owner)),
            )
            .any(|step| {
                step.kind == skill.kind() && step.ready(mail, self.planner.data.analysis(mail))
            })
    }

    /// 运行用户确认过的历史邮件批次。
    fn run_history(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.ai.history_run.is_none() && !self.ai.schedule.running(),
            "正在处理收件"
        );
        let items = self
            .ai
            .history_preview
            .take()
            .ok_or_else(|| anyhow!("请重新选择操作"))?;
        let settings = self.ai.settings.clone();
        ensure!(
            items.iter().all(|t| t.valid(&settings)),
            "设置已变更，请重新选择操作"
        );
        let id = Uuid::new_v4();
        let epoch = self.ai.epoch;
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let service = self.assistant.clone();
        let total = items.len();
        self.ai.history_run = Some(id);
        cx.spawn(async move |this, cx| {
            let mut report = Report::default();
            let mut waiting = 0;
            let result: Result<()> = async {
                for (i, ticket) in items.into_iter().enumerate() {
                    let skill = ticket.history.ok_or_else(|| anyhow!("操作已失效"))?;
                    let ready = this.update(cx, |this, cx| -> Result<bool> {
                        ensure!(
                            this.ai.history_run == Some(id) && this.ai.epoch == epoch,
                            "处理已停止"
                        );
                        this.ai.history_status =
                            format!("正在{} · {} / {total}", skill.label(), i + 1);
                        cx.notify();
                        Ok(this
                            .mails
                            .iter()
                            .find(|m| m.owner == ticket.owner && m.id == ticket.source)
                            .is_some_and(|m| {
                                this.profiles
                                    .owner(m)
                                    .is_some_and(|a| this.profiles.includes(a))
                                    && this.history_ready(m, skill, &skill.isolated(&settings))
                            }))
                    })??;
                    if !ready {
                        continue;
                    }
                    owl_app::automation::history(&db, &rt, &service, &settings, ticket, |event| {
                        if matches!(event, Event::Waiting(_)) {
                            waiting += 1;
                        }
                        this.update(cx, |this, cx| {
                            this.scoped_scan_event(
                                this.ai.history_run == Some(id) && this.ai.epoch == epoch,
                                Some(skill),
                                event,
                                &mut report,
                                cx,
                            )
                        })
                    })
                    .await?;
                }
                Ok(())
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.refresh_reviews(cx);
                if this.ai.history_run == Some(id) {
                    this.ai.history_run = None;
                    this.ai.history_status = match result {
                        Ok(()) => format!(
                            "已检查 {total} 封 · 分类 {} 封 · 待确认 {} 项 · 待审批 {waiting} 封",
                            report.labeled, report.suggested
                        ),
                        Err(e) => {
                            this.db.error(LogEvent::Automation, &e);
                            "处理暂停，请查看执行记录。已完成的结果已保留。".into()
                        }
                    };
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
    /// 根据批次有效性分派扫描事件。
    pub(super) fn scoped_scan_event(
        &mut self,
        current: bool,
        history: Option<crate::ai::HistorySkill>,
        event: Event<'_>,
        report: &mut Report,
        cx: &mut Context<Self>,
    ) -> bool {
        if let (Some(skill), Event::Check(m, step)) = (history, &event) {
            let s = skill.isolated(&self.ai.settings);
            return current
                && s.available(skill.kind())
                && step.kind == skill.kind()
                && self.history_ready(m, skill, &s);
        }
        self.scan_event(current, event, report, cx)
    }
    /// 将后台进度合并到界面状态。
    pub(super) fn scan_event(
        &mut self,
        current: bool,
        event: Event<'_>,
        report: &mut Report,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            Event::Usage(logs) => {
                for log in logs {
                    self.ai.stats.add(log);
                }
                self.persist_stats(cx);
            }
            _ if !current => return false,
            Event::Permission(review) => self.review_step(review, cx),
            Event::Waiting(ticket) => self.waiting_step(*ticket, cx),
            Event::Access(owner) => return self.profiles.can_process(owner),
            Event::Produced(mail, action, product) => {
                report.produced +=
                    usize::from(!matches!(product, owl_app::automation::Product::Empty));
                self.workflow_product(mail, action, product);
                if action == owl_app::automation::Action::Client {
                    self.wake_provider(&mail.owner, cx);
                }
            }
            Event::Check(mail, skill) => {
                return self.ai.settings.available(skill.kind)
                    && self
                        .ai
                        .settings
                        .candidates(Some(&mail.owner))
                        .permits(skill.kind)
                    && self.profiles.can_process(&mail.owner)
                    && skill.ready(mail, self.planner.data.analysis(mail));
            }
            Event::SecurityFailed => report.failed_checks += 1,
            Event::Security(mail) => {
                report.scanned.insert((mail.owner.clone(), mail.id.clone()));
                report.restricted += usize::from(mail.restricted());
                if let Some(local) = self
                    .mails
                    .iter_mut()
                    .find(|m| m.owner == mail.owner && m.id == mail.id)
                {
                    local.security.clone_from(&mail.security);
                }
            }
            Event::Verdict(mail, spam) => {
                report.moved += usize::from(spam);
                if spam {
                    self.wake_provider(&mail.owner, cx);
                }
                if let Some(i) = self
                    .mails
                    .iter()
                    .position(|m| m.owner == mail.owner && m.id == mail.id)
                {
                    let m = &mut self.mails[i];
                    m.apply_verdict(spam);
                    if refresh_selection(self.selected, i, self.folder, m, &self.query) {
                        self.first();
                    }
                }
            }
            Event::Analysis(mail, effect, update) => {
                let priority = matches!(effect, owl_app::skills::Effect::Priority(_));
                if let Some(change) = owl_app::skills::change(&self.planner.data, mail, effect) {
                    report.labeled += usize::from(priority);
                    report.suggested += change.put.len();
                    self.planner.data.apply(change.clone());
                    *update = Some(change);
                }
            }
        }
        cx.notify();
        current
    }

    /// 使当前扫描停止并忽略后续旧结果。
    pub(super) fn cancel_scans(&mut self, cx: &mut Context<Self>) {
        self.ai.history_preview = None;
        self.ai.history_run = None;
        self.ai.history_status.clear();
        self.ai.epoch = self.ai.epoch.wrapping_add(1);
        self.cancel_reviews(cx);
        let receipt = self.ai.schedule.cancel(&self.db);
        cx.spawn(async move |this, cx| {
            if !matches!(receipt.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "未能清空本地分析队列，重启后可能继续处理".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// 启动串行处理且保留批次身份。
    fn start_scan(&mut self, run: Run, cx: &mut Context<Self>) {
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let service = self.assistant.clone();
        let settings = self.ai.settings.clone();
        cx.spawn(async move |this, cx| {
            let mut report = Report::default();
            let result: Result<()> = async {
                while let Some(work) = this.update(cx, |this, _| {
                    this.ai.schedule.next(run, &db, &settings)
                })? {
                    work.process(&db, &rt, &service, &settings, |event| {
                        this.update(cx, |this, cx| this.scan_event(this.ai.schedule.current(run), event, &mut report, cx))
                    }).await?;
                }
                Ok(())
            }.await;
            let _ = this.update(cx, |this, cx| {
                if !this.ai.schedule.current(run) {
                    return;
                }
                if result.is_ok() {
                    this.ai.schedule.finish();
                } else {
                    this.cancel_scans(cx);
                }
                this.refresh_reviews(cx);
                let Report { moved, labeled, suggested, produced, scanned, restricted, failed_checks } = report;
                let scanned=scanned.len();
                let safety = if scanned > 0 { format!(" · 安全检测 {scanned} 封 · 风险 {restricted} 封") } else { String::new() };
                this.status = match result {
                    Ok(()) if failed_checks>0=>format!("处理完成{safety} · {failed_checks} 封 AI 防护未完成，请在执行记录中核对"),
                    Ok(()) if produced>0=>format!("处理完成{safety} · 工作流结果 {produced} 项 · 垃圾邮件 {moved} 封 · 分类 {labeled} 封 · 待确认 {suggested} 项"),
                    Ok(()) => format!(
                        "处理完成{safety} · 垃圾邮件 {moved} 封 · 四象限分类 {labeled} 封 · 待确认 {suggested} 项"
                    ),
                    Err(e) => {this.db.error(LogEvent::Automation,&e);format!("自动处理暂停 · {e} · 可在邮件自动化中重试")},
                };
                cx.notify();
            });
        }).detach();
    }
}
/// 按剩余可见邮件恢复阅读焦点。
fn refresh_selection(
    selected: Option<usize>,
    index: usize,
    folder: Folder,
    mail: &Mail,
    query: &str,
) -> bool {
    let matches =
        super::list_matches(folder, mail, selected == Some(index)) && mail.contains(query);
    (folder != Folder::Unread && selected.is_none() && matches)
        || (selected == Some(index) && !matches)
}

#[cfg(test)]
mod tests {
    use super::{Folder, Mail, refresh_selection};
    /// 打开首封垃圾邮件时不得覆盖其他有效选择。
    #[test]
    fn first_spam_opens_without_stealing_another_selection() {
        let mut m = Mail::default();
        m.apply_verdict(true);
        assert!(refresh_selection(None, 2, Folder::Spam, &m, ""));
        assert!(refresh_selection(Some(2), 2, Folder::Inbox, &m, ""));
        assert!(!refresh_selection(Some(0), 2, Folder::Spam, &m, ""));
        assert!(!refresh_selection(None, 2, Folder::Spam, &m, "other"));
    }
}

#[cfg(test)]
mod rule_tests {
    use super::{Capability, RuleId, rule_permissions};
    /// 规则内授权仅限所需能力且不能放宽固定策略。
    #[test]
    fn inline_permissions_cover_only_the_rule_and_never_override_fixed_policy() {
        for id in RuleId::ALL {
            let caps = rule_permissions(id);
            assert!(caps.iter().all(|c| c.fixed().is_none()
                && (id.needs(false).contains(c) || id.needs(true).contains(c))));
            assert!(!caps.contains(&Capability::Send));
        }
        for c in [Capability::Analyze, Capability::Attachments] {
            assert!(rule_permissions(RuleId::Meeting).contains(&c));
        }
    }
}
