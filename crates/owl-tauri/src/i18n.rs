//! 宿主在首个窗口创建前读取语言。偏好只含语言代码，不改变邮箱、权限和模型配置。
//! @author Andersen
mod presentation;
use super::*;
use store::modules::ModulePreferences;

include!(concat!(env!("OUT_DIR"), "/locale.rs"));

/// 仅供命令边界传递类型化失败，具体文案由窗口按当前语言生成。
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Failure {}

/// 沿用已发行版本的字符串存储，不能用新版对象覆盖旧偏好。
const KEY: &str = "owl.language";

impl Locale {
    /// 界面与生成语言共用注册表，任务启动后沿用自己的快照。
    pub(super) fn output(self) -> ai::Output {
        ai::Output::parse(self.value()).expect("同一内置语言清单")
    }

    /// 独立助手的系统标题与自绘标题使用同一消息。
    pub fn window_title(self) -> String {
        format!("{} · {}", Product::CURRENT.name, self.assistant_title())
    }
}

/// 窗口间仅比较当前进程内的修订号。
#[derive(Clone, Copy)]
pub(super) struct Snapshot {
    /// 当前已持久化的语言，首次启动使用默认语言。
    pub locale: Locale,
    /// 语言写入序号，独立于邮件列表版本。
    pub revision: u64,
}

/// 本机非敏感语言状态。读取菜单时不等待数据库或主线程。
pub(super) struct Language {
    /// 一次读取完整快照，避免新语言与旧序号混用。
    current: std::sync::Mutex<Snapshot>,
}

impl Language {
    /// 未知旧值或损坏的语言偏好按默认值展示，不主动写回。
    pub async fn load(db: &store::Store) -> Self {
        let value = match ModulePreferences::new(db, KEY) {
            Ok(prefs) => prefs.load::<String>().await.unwrap_or_default(),
            Err(_) => None,
        };
        let locale = value
            .as_deref()
            .and_then(Locale::parse)
            .unwrap_or(Locale::DEFAULT);
        Self {
            current: std::sync::Mutex::new(Snapshot {
                locale,
                revision: 0,
            }),
        }
    }

    /// 复制后立即释放锁，不跨越原生菜单和窗口调用。
    pub fn snapshot(&self) -> Snapshot {
        *self.current.lock().unwrap()
    }

    /// 校验后持久化，失败时不发布任何新状态。
    async fn persist(&self, db: &store::Store, value: &str) -> Result<Snapshot> {
        let locale = Locale::parse(value).context("未知语言")?;
        ModulePreferences::new(db, KEY)?
            .save(locale.value().to_owned())
            .await?;
        let mut current = self.current.lock().unwrap();
        current.locale = locale;
        current.revision += 1;
        Ok(*current)
    }

    /// 主窗口通过原设置命令提交，原生刷新失败仍返回已保存值，允许重新选择重试。
    pub async fn change(&self, app: &AppHandle, db: &store::Store, value: &str) -> Result<Value> {
        let snapshot = self.persist(db, value).await?;
        let locale = snapshot.locale;
        app.state::<Session>().badge_changed.notify_one();
        let title = app
            .get_webview_window("assistant")
            .is_none_or(|w| w.set_title(&locale.window_title()).is_ok());
        let tray = app
            .try_state::<TrayLabels>()
            .is_none_or(|items| items.refresh(locale).is_ok());
        #[cfg(target_os = "macos")]
        let menu = menubar::refresh(app, locale).is_ok();
        #[cfg(not(target_os = "macos"))]
        let menu = true;
        Ok(
            json!({"lang":locale.value(),"languageRevision":snapshot.revision,"menuUpdated":tray&&menu&&title}),
        )
    }
}

/// 托盘按原命令 ID 原地修改标题，不替换图标、事件回调或窗口。
pub(super) struct TrayLabels {
    /// 打开主窗口。
    pub open: MenuItem<tauri::Wry>,
    /// 请求原有的邮件同步流程。
    pub sync: MenuItem<tauri::Wry>,
    /// 仍经过保存和退出保护。
    pub quit: MenuItem<tauri::Wry>,
}

impl TrayLabels {
    /// 在现有菜单项上应用已保存的语言，保留原有命令 ID。
    fn refresh(&self, locale: Locale) -> tauri::Result<()> {
        let name = Product::CURRENT.name;
        self.open.set_text(locale.tray_open(name))?;
        self.sync.set_text(locale.sync_action())?;
        self.quit.set_text(locale.menu_quit(name))
    }
}

/// 状态栏按读取时语言显示，不缓存上次语言的提示。
#[derive(Clone, Default, PartialEq)]
pub(super) enum Status {
    /// 没有需要展示的提示。
    #[default]
    Empty,
    /// 真实投递与本地记录均成功。
    Sent,
    /// 离线模拟不对外投递，单独标记本地副本写入结果。
    Simulated { saved: bool },
    /// 投递成功而本机副本未保存，禁止引导重复发信。
    Delivered,
    /// 开发邮箱的离线补同步结果，正式版不注册模拟通道。
    #[cfg(debug_assertions)]
    Recovered,
    /// 已生成结果但未能写回原信。
    Artifact,
    /// 本轮翻译仍继续。
    Progress,
    /// 系统托盘不可用。
    Tray,
    /// 只在内存中保留事务结果，不改变存储数据。
    Storage(store::storage::StorageOutcome),
    /// 同步结果键，显示语言由当前窗口决定。
    Sync(SyncStatus),
    /// 临时设备码只在当前会话展示，不写入语言偏好。
    Device(String),
    /// 草稿阻止退出。
    Draft,
    /// 未保存的设置阻止退出。
    Rules,
}

/// 同步作业的展示状态，不参与任务调度。
#[derive(Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum SyncStatus {
    /// 手动同步结束。
    Complete,
    /// 部分任务失败。
    Partial,
    /// 用户主动停止。
    Cancelled,
    /// 列表刷新出错。
    ListFailed,
    /// 收信规则未全部执行。
    RulesFailed,
}

impl Status {
    /// 同步和设备码继续由窗口消费，其他结果在宿主按当前快照渲染。
    pub fn fields(&self, lang: Locale) -> (String, Option<&SyncStatus>, Option<&str>) {
        use store::storage::StorageOutcome;
        let msg = match self {
            Self::Empty => "",
            Self::Sync(code) => return (String::new(), Some(code), None),
            Self::Device(code) => return (String::new(), None, Some(code)),
            Self::Draft => lang.status_draft(),
            Self::Rules => lang.status_rules(),
            Self::Sent => lang.status_sent(),
            Self::Simulated { saved: true } => lang.status_simulated(),
            Self::Simulated { saved: false } => lang.status_simulated_copy(),
            Self::Delivered => lang.status_delivered(),
            #[cfg(debug_assertions)]
            Self::Recovered => lang.status_recovered(),
            Self::Artifact => lang.status_artifact(),
            Self::Progress => lang.status_progress(),
            Self::Tray => lang.status_tray(),
            Self::Storage(StorageOutcome::Moved { old_copies }) => {
                if *old_copies {
                    lang.status_copies()
                } else {
                    lang.status_moved()
                }
            }
            Self::Storage(StorageOutcome::Cleaned {
                account,
                messages,
                files,
                partial,
            }) => {
                let mut label = lang.status_cleaned(*messages as u64, *files as u64);
                if let Some(email) = account {
                    label = format!("{email} · {label}");
                }
                if *partial {
                    label.push_str(" · ");
                    label.push_str(lang.status_partial());
                }
                return (label, None, None);
            }
        };
        (msg.into(), None, None)
    }
}

/// 在准备原生提示时取得语言，不依赖窗口提交的参数。
pub(super) fn locale(app: &AppHandle) -> Locale {
    app.state::<Session>().language.snapshot().locale
}

impl Locale {
    /// 只翻译展示名称，不改变 ai::Capability 的枚举值和权限含义。
    pub(super) fn cap(self, value: ai::Capability) -> &'static str {
        match value {
            ai::Capability::ProviderStar => self.cap_provider_star(),
            ai::Capability::ProviderJunk => self.cap_provider_junk(),
            ai::Capability::MailRead => self.cap_mail_read(),
            ai::Capability::Reply => self.cap_reply(),
            ai::Capability::Organize => self.cap_organize(),
            ai::Capability::Move => self.cap_move(),
            ai::Capability::Archive => self.cap_archive(),
            ai::Capability::Send => self.cap_send(),
            ai::Capability::Delete => self.cap_delete(),
            ai::Capability::Purge => self.cap_purge(),
            ai::Capability::Attachments => self.cap_attachments(),
            ai::Capability::SaveFile => self.cap_save_file(),
            ai::Capability::Tasks => self.cap_tasks(),
            ai::Capability::Read => self.cap_read(),
            ai::Capability::Analyze => self.cap_analyze(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Capability 的枚举值和权限含义。
    pub(super) fn detail(self, value: ai::Capability) -> &'static str {
        match value {
            ai::Capability::ProviderStar => self.detail_provider_star(),
            ai::Capability::ProviderJunk => self.detail_provider_junk(),
            ai::Capability::MailRead => self.detail_mail_read(),
            ai::Capability::Reply => self.detail_reply(),
            ai::Capability::Organize => self.detail_organize(),
            ai::Capability::Move => self.detail_move(),
            ai::Capability::Archive => self.detail_archive(),
            ai::Capability::Send => self.detail_send(),
            ai::Capability::Delete => self.detail_delete(),
            ai::Capability::Purge => self.detail_purge(),
            ai::Capability::Attachments => self.detail_attachments(),
            ai::Capability::SaveFile => self.detail_save_file(),
            ai::Capability::Tasks => self.detail_tasks(),
            ai::Capability::Read => self.detail_read(),
            ai::Capability::Analyze => self.detail_analyze(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Decision 的枚举值和权限含义。
    pub(super) fn decision(self, value: ai::Decision) -> &'static str {
        match value {
            ai::Decision::Deny => self.decision_deny(),
            ai::Decision::Ask => self.decision_ask(),
            ai::Decision::Allow => self.decision_allow(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Source 的枚举值和权限含义。
    pub(super) fn source(self, value: ai::Source) -> &'static str {
        match value {
            ai::Source::Assistant => self.source_assistant(),
            ai::Source::Incoming => self.source_incoming(),
            ai::Source::ManualReport => self.source_manual_report(),
            ai::Source::Scheduled => self.source_scheduled(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Preset 的枚举值和权限含义。
    pub(super) fn preset(self, value: ai::Preset) -> &'static str {
        match value {
            ai::Preset::Off => self.preset_off(),
            ai::Preset::View => self.preset_view(),
            ai::Preset::Assist => self.preset_assist(),
            ai::Preset::Auto => self.preset_auto(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Field 的枚举值和权限含义。
    pub(super) fn field(self, value: ai::Field) -> &'static str {
        match value {
            ai::Field::Subject => self.field_subject(),
            ai::Field::From => self.field_from(),
            ai::Field::To => self.field_to(),
            ai::Field::Cc => self.field_cc(),
            ai::Field::Body => self.field_body(),
            ai::Field::Quotes => self.field_quotes(),
            ai::Field::Signature => self.field_signature(),
        }
    }
    /// 只翻译展示名称，不改变 ai::Language 的枚举值和权限含义。
    pub(super) fn language(self, value: ai::Language) -> &'static str {
        match value {
            ai::Language::Chinese => self.language_chinese(),
            ai::Language::English => self.language_english(),
            ai::Language::Traditional => self.language_traditional(),
            ai::Language::Japanese => self.language_japanese(),
            ai::Language::Korean => self.language_korean(),
            ai::Language::French => self.language_french(),
            ai::Language::German => self.language_german(),
        }
    }
    /// 报告资格由工作流判定，映射只作用于返回的说明。
    pub(super) fn report_reason(self, value: owl_app::automation::ReportExclusion) -> &'static str {
        use owl_app::automation::ReportExclusion::*;
        match value {
            Outside => self.output_outside(),
            Unavailable => self.output_unavailable(),
            Scope => self.output_scope(),
            Model => self.output_model(),
            Privacy => self.output_privacy(),
            Permissions => self.output_permissions(),
        }
    }
    /// 固定任务历史只匹配完整名称，用户文本和未知记录保留原文。
    pub(super) fn task_name(self, value: &str) -> &str {
        use ai::Kind::*;
        [
            Test,
            Chat,
            Summary,
            TranslateMail,
            Tasks,
            Reply,
            Threat,
            Spam,
            Prioritize,
            AutoTasks,
            Translate,
            Meeting,
            ClientReply,
            Daily,
            Weekly,
        ]
        .into_iter()
        .find(|k| k.label() == value)
        .map_or(value, |k| self.kind(k))
    }
    /// 只翻译展示名称，不改变 ai::Kind 的枚举值和权限含义。
    pub(super) fn kind(self, value: ai::Kind) -> &'static str {
        match value {
            ai::Kind::Test => self.kind_test(),
            ai::Kind::Chat => self.kind_chat(),
            ai::Kind::Summary => self.kind_summary(),
            ai::Kind::TranslateMail => self.kind_translate_mail(),
            ai::Kind::Tasks => self.kind_tasks(),
            ai::Kind::Reply => self.kind_reply(),
            ai::Kind::Threat => self.kind_threat(),
            ai::Kind::Spam => self.kind_spam(),
            ai::Kind::Prioritize => self.kind_prioritize(),
            ai::Kind::AutoTasks => self.kind_auto_tasks(),
            ai::Kind::Translate => self.kind_translate(),
            ai::Kind::Meeting => self.kind_meeting(),
            ai::Kind::ClientReply => self.kind_client_reply(),
            ai::Kind::Daily => self.kind_daily(),
            ai::Kind::Weekly => self.kind_weekly(),
        }
    }
    /// 只翻译展示名称，不改变 ai::RuleId 的枚举值和权限含义。
    pub(super) fn rule(self, value: ai::RuleId) -> &'static str {
        match value {
            ai::RuleId::Security => self.rule_security(),
            ai::RuleId::ImageSafety => self.rule_image_safety(),
            ai::RuleId::Threat => self.rule_threat(),
            ai::RuleId::Spam => self.rule_spam(),
            ai::RuleId::Quadrant => self.rule_quadrant(),
            ai::RuleId::Extract => self.rule_extract(),
            ai::RuleId::Translate => self.rule_translate(),
            ai::RuleId::Invoice => self.rule_invoice(),
            ai::RuleId::Meeting => self.rule_meeting(),
            ai::RuleId::Client => self.rule_client(),
            ai::RuleId::Daily => self.rule_daily(),
            ai::RuleId::Weekly => self.rule_weekly(),
            ai::RuleId::Retry => self.rule_retry(),
            ai::RuleId::Confirm => self.rule_confirm(),
        }
    }
    /// 只翻译展示名称，不改变 ai::HistorySkill 的枚举值和权限含义。
    pub(super) fn history(self, value: ai::HistorySkill) -> &'static str {
        match value {
            ai::HistorySkill::Quadrant => self.history_quadrant(),
            ai::HistorySkill::Extract => self.history_extract(),
        }
    }
    /// 只翻译展示名称，不改变 owl_app::safety::content::Kind 的枚举值和权限含义。
    pub(super) fn content(self, value: owl_app::safety::content::Kind) -> &'static str {
        match value {
            owl_app::safety::content::Kind::Image => self.content_image(),
            owl_app::safety::content::Kind::Tracker => self.content_tracker(),
            owl_app::safety::content::Kind::Link => self.content_link(),
            owl_app::safety::content::Kind::Attachment => self.content_attachment(),
            owl_app::safety::content::Kind::Qr => self.content_qr(),
            owl_app::safety::content::Kind::Active => self.content_active(),
            _ => self.content_unknown(),
        }
    }
    /// 从已收窄的权限集列出本次需要确认的能力；不授予任何权限。
    pub(super) fn requested(self, access: &ai::Access, needs: &[ai::Capability]) -> String {
        needs
            .iter()
            .filter(|&&cap| access.decision(cap) == ai::Decision::Ask)
            .map(|&cap| self.cap(cap))
            .collect::<Vec<_>>()
            .join(self.access_separator())
    }
    /// 旧审批只存权限名。仅对既有目录逐项精确匹配，不能识别时保留原文，绝不据此执行操作。
    pub(super) fn legacy_cap(self, label: &str) -> &str {
        use ai::Resource::*;
        [Provider, Mail, Attachment, Todo, Model]
            .into_iter()
            .flat_map(ai::Capability::group)
            .find(|cap| cap.label() == label)
            .map(|&cap| self.cap(cap))
            .unwrap_or_else(|| {
                if label == "读取附件或自动化与报告数据" {
                    self.approval_either()
                } else {
                    label
                }
            })
    }
    /// 同一服务商操作的名称和后果，始终根据原始方向区分添加、撤销、移动与恢复。
    pub(super) fn operation(self, op: owl_app::link::Operation) -> (&'static str, &'static str) {
        use owl_app::link::Operation::*;
        let title = match op {
            Star(true) => self.approval_star(),
            Star(false) => self.approval_unstar(),
            Seen(true) => self.approval_seen(),
            Seen(false) => self.approval_unseen(),
            Archive(true) => self.approval_archive(),
            Junk(true) => self.approval_junk(),
            Trash(true) => self.approval_trash(),
            Trash(false) => self.approval_restore(),
            Archive(false) | Junk(false) => self.approval_inbox(),
        };
        let impact = match op {
            Star(_) | Seen(_) => self.approval_flags(),
            Trash(true) | Junk(true) => self.approval_risk(),
            _ => self.approval_move(),
        };
        (title, impact)
    }
}

impl Locale {
    /// 预演只翻译稳定标识，不重新计算操作、索引和权限。
    pub(super) fn preview_action(self, action: owl_app::simulation::PreviewAction) -> &'static str {
        use owl_app::simulation::PreviewAction::*;
        match action {
            Summary => self.kind(ai::Kind::Summary),
            Reply => self.kind(ai::Kind::Reply),
            Tasks => self.kind(ai::Kind::Tasks),
            Send => self.cap(ai::Capability::Send),
            Delete => self.cap(ai::Capability::Delete),
            Purge => self.cap(ai::Capability::Purge),
            Spam => self.rule(ai::RuleId::Spam),
            Quadrant => self.rule(ai::RuleId::Quadrant),
            Extract => self.rule(ai::RuleId::Extract),
            Translate => self.rule(ai::RuleId::Translate),
            Invoice => self.rule(ai::RuleId::Invoice),
            Ics => self.preview_ics(),
            Body => self.preview_body(),
            Client => self.rule(ai::RuleId::Client),
            Star => self.cap(ai::Capability::ProviderStar),
            Junk => self.preview_junk(),
            Security => self.rule(ai::RuleId::Security),
            ImageSafety => self.rule(ai::RuleId::ImageSafety),
            Threat => self.rule(ai::RuleId::Threat),
            Daily => self.rule(ai::RuleId::Daily),
            Weekly => self.rule(ai::RuleId::Weekly),
        }
    }
    /// 按操作和限制来源展示，模型名作为完整参数保留。
    pub(super) fn preview_reason(self, reason: &ai::CheckReason) -> String {
        use ai::CheckReason::*;
        match reason {
            Unavailable => self.preview_tool().into(),
            ModelDisabled => self.preview_enable_model().into(),
            Privacy => self.preview_privacy().into(),
            DisabledRule => self.preview_rule().into(),
            Outside => self.preview_range().into(),
            DisabledAccount => self.preview_enable().into(),
            Link => self.preview_link().into(),
            Product => self.preview_product().into(),

            Destination(model) => self.preview_destination(model),
            Access(c, d, true) => self.preview_fixed(self.cap(*c), self.decision(*d)),
            Access(c, d, false) => format!("{} · {}", self.cap(*c), self.decision(*d)),
            Limit(true, c, d, g) => {
                self.preview_account(self.cap(*c), self.decision(*d), self.decision(*g))
            }
            Limit(false, c, d, g) => {
                self.preview_source(self.cap(*c), self.decision(*d), self.decision(*g))
            }
            Budget(message) => message.clone(),
        }
    }

    /// 服务商任务只在操作方向与旧记录精确匹配时本地化，保留原始审计描述。
    pub(super) fn submission(self, label: &str) -> String {
        use owl_app::link::Operation::*;
        for (prefix, origin) in [
            ("手动联动 · ", self.approval_manual()),
            ("自动联动 · ", self.approval_automatic()),
        ] {
            if let Some(action) = label.strip_prefix(prefix) {
                for value in [false, true] {
                    for op in [
                        Star(value),
                        Seen(value),
                        Archive(value),
                        Junk(value),
                        Trash(value),
                    ] {
                        if op.label() == action {
                            return format!("{origin} · {}", self.operation(op).0);
                        }
                    }
                }
            }
        }
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 模拟旧偏好和无关设置，验证拒绝未知值、跨重启保存、损坏值不覆写。
    #[test]
    fn preferences_survive_restart_without_rewriting_unknown_values() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("language.sqlite");
        tokio::runtime::Runtime::new()?.block_on(async {
            let (db, _, _) = store::Store::open(&path)?;
            let state = Language::load(&db).await;
            assert_eq!(state.snapshot().locale.value(), "zh");
            let other = ModulePreferences::new(&db, api::TRANSLATION_FIRST)?;
            other.save(true).await?;
            let prefs = ModulePreferences::new(&db, KEY)?;
            prefs.save("en").await?;
            let old = Language::load(&db).await;
            assert_eq!(old.snapshot().locale.sync_action(), "Sync mail");
            assert!(old.persist(&db, "unknown").await.is_err());
            assert_eq!(old.snapshot().revision, 0);
            assert_eq!(prefs.load::<String>().await?.as_deref(), Some("en"));
            assert_eq!(old.persist(&db, "zh-Hans").await?.revision, 1);
            assert_eq!(prefs.load::<String>().await?.as_deref(), Some("zh"));
            assert_eq!(old.persist(&db, "en").await?.revision, 2);
            drop((other, prefs, db));
            let (db, _, _) = store::Store::open(&path)?;
            assert_eq!(Language::load(&db).await.snapshot().locale.value(), "en");
            assert_eq!(
                ModulePreferences::new(&db, api::TRANSLATION_FIRST)?
                    .load::<bool>()
                    .await?,
                Some(true)
            );
            let prefs = ModulePreferences::new(&db, KEY)?;
            prefs.save("future").await?;
            assert_eq!(Language::load(&db).await.snapshot().locale, Locale::DEFAULT);
            assert_eq!(prefs.load::<String>().await?.as_deref(), Some("future"));
            prefs.save(123).await?;
            assert_eq!(Language::load(&db).await.snapshot().locale, Locale::DEFAULT);
            assert_eq!(prefs.load::<u32>().await?, Some(123));
            Ok(())
        })
    }

    /// 两种语言的删除对象是待办，关联邮件保留；插值不能再次解释为格式串。
    #[test]
    fn native_labels_preserve_scope() {
        let en = Locale::parse("en").unwrap();
        let zh = Locale::parse("zh").unwrap();
        assert_eq!(en.tray_open("Owl {name}"), "Open Owl {name}");
        assert_eq!(zh.task_delete_action(), "删除待办");
        assert!(zh.task_delete_body().contains("关联邮件将保留"));
        assert_eq!(en.task_delete_action(), "Delete task");
        assert!(en.task_delete_body().contains("linked email will be kept"));
        assert_eq!(en.dialog_cancel(), "Cancel");
        assert_eq!(zh.dialog_cancel(), "取消");
    }

    /// 预演描述、历史审批和固定能力都不能改变权限决定或未知记录。
    #[test]
    fn protected_actions_keep_their_decisions() {
        use ai::{Capability::*, Decision::*};
        let en = Locale::parse("en").unwrap();
        let zh = Locale::DEFAULT;
        let mut access = ai::Access::default();
        access.set(MailRead, Ask);
        access.set(Read, Allow);
        let needs = [MailRead, Read, Delete, Send, Purge];
        assert_eq!(zh.requested(&access, &needs), access.requested(&needs));
        assert_eq!(en.requested(&access, &needs), "Read mail, Send email");
        assert_eq!(access.check(&needs), Deny);
        assert_eq!(en.legacy_cap("未知旧记录"), "未知旧记录");
        assert_eq!(
            en.preview_reason(&ai::CheckReason::Access(Send, Ask, true)),
            "Send email · Ask every time (fixed restriction)"
        );
        assert_eq!(
            en.preview_reason(&ai::CheckReason::Limit(true, MailRead, Deny, Allow)),
            "Account limit · Read mail: Deny (global: Allow)"
        );
        assert_eq!(
            en.submission("自动联动 · 移至垃圾邮件"),
            "Automatic provider action · Move to Spam"
        );
        assert_eq!(en.submission("未知旧记录"), "未知旧记录");
    }

    /// 模拟与真实投递的按钮必须可区分，警告不能诱导重复投递或丢失旧副本。
    #[test]
    fn delivery_and_storage_feedback_are_unambiguous() {
        for lang in [Locale::DEFAULT, Locale::parse("en").unwrap()] {
            assert_ne!(lang.send_test_action(), lang.send_action());
            let body = lang.send_body("A", "B", "C", "{count}", 2);
            assert!(body.contains("{count}") && body.contains('2') && body.lines().count() == 5);
            assert_eq!(Status::Delivered.fields(lang).0, lang.status_delivered());
            assert_ne!(
                Status::Sent.fields(lang).0,
                Status::Simulated { saved: true }.fields(lang).0
            );
            assert_eq!(
                Status::Simulated { saved: false }.fields(lang).0,
                lang.status_simulated_copy()
            );
            assert_eq!(
                Status::Storage(store::storage::StorageOutcome::Moved { old_copies: true })
                    .fields(lang)
                    .0,
                lang.status_copies()
            );
            assert_ne!(lang.status_copies(), lang.status_moved());
            assert!(lang.notify_due(42).contains("42"));
            assert!(lang.notify_incoming(17).contains("17"));
        }
    }
}
