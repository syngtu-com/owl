//! 事件标识、原始审计摘要和本地化展示分离，避免按翻译后的文字筛选。@author Andersen
use super::*;
use store::diagnostics::{Event, Level};

impl i18n::Locale {
    /// 返回稳定的严重程度标识及其展示名称。
    pub(super) fn log_level(self, level: Level) -> (&'static str, &'static str) {
        match level {
            Level::Error => ("error", self.journal_level_error()),
            Level::Warning => ("warning", self.journal_level_warning()),
            Level::Info => ("info", self.journal_level_info()),
        }
    }
    /// 模块全集与日志行使用相同名称，顺序沿用存储层定义。
    pub(super) fn log_module(self, module: Module) -> &'static str {
        match module {
            Module::System => self.journal_module_system(),
            Module::Account => self.journal_module_account(),
            Module::Sync => self.journal_module_sync(),
            Module::Send => self.journal_module_send(),
            Module::Link => self.journal_module_link(),
            Module::File => self.journal_module_file(),
            Module::Storage => self.journal_module_storage(),
            Module::Ai => self.journal_module_ai(),
            Module::Workflow => self.journal_module_workflow(),
        }
    }
    /// 事件枚举穷举保证新增诊断时必须提供标题和恢复提示。
    pub(super) fn log_message(self, event: Event) -> (&'static str, &'static str) {
        match event {
            Event::Started => (self.journal_started_title(), self.journal_started_help()),
            Event::Startup => (self.journal_startup_title(), self.journal_startup_help()),
            Event::Window => (self.journal_window_title(), self.journal_window_help()),
            Event::Panic => (self.journal_panic_title(), self.journal_panic_help()),
            Event::Login => (self.journal_login_title(), self.journal_login_help()),
            Event::OAuth => (self.journal_o_auth_title(), self.journal_o_auth_help()),
            Event::Vault => (self.journal_vault_title(), self.journal_vault_help()),
            Event::Profiles => (self.journal_profiles_title(), self.journal_profiles_help()),
            Event::Receive => (self.journal_receive_title(), self.journal_receive_help()),
            Event::Partial => (self.journal_partial_title(), self.journal_partial_help()),
            Event::Manual => (self.journal_manual_title(), self.journal_manual_help()),
            Event::SyncLive => (
                self.journal_sync_live_title(),
                self.journal_sync_live_help(),
            ),
            Event::NoAccount => (
                self.journal_no_account_title(),
                self.journal_no_account_help(),
            ),
            Event::SyncRecovered => (
                self.journal_sync_recovered_title(),
                self.journal_sync_recovered_help(),
            ),
            Event::SyncOptional => (
                self.journal_sync_optional_title(),
                self.journal_sync_optional_help(),
            ),
            Event::SyncProbe => (
                self.journal_sync_probe_title(),
                self.journal_sync_probe_help(),
            ),
            Event::SyncIdle => (
                self.journal_sync_idle_title(),
                self.journal_sync_idle_help(),
            ),
            Event::SyncReuse => (
                self.journal_sync_reuse_title(),
                self.journal_sync_reuse_help(),
            ),
            Event::SyncWorker => (
                self.journal_sync_worker_title(),
                self.journal_sync_worker_help(),
            ),
            Event::Delivery => (self.journal_delivery_title(), self.journal_delivery_help()),
            Event::SentCopy => (
                self.journal_sent_copy_title(),
                self.journal_sent_copy_help(),
            ),
            Event::Draft => (self.journal_draft_title(), self.journal_draft_help()),
            Event::Writeback => (
                self.journal_writeback_title(),
                self.journal_writeback_help(),
            ),
            Event::AddFile => (self.journal_add_file_title(), self.journal_add_file_help()),
            Event::SaveFile => (
                self.journal_save_file_title(),
                self.journal_save_file_help(),
            ),
            Event::Database => (self.journal_database_title(), self.journal_database_help()),
            Event::Storage => (self.journal_storage_title(), self.journal_storage_help()),
            Event::Usage => (self.journal_usage_title(), self.journal_usage_help()),
            Event::Planner => (self.journal_planner_title(), self.journal_planner_help()),
            Event::Preferences => (
                self.journal_preferences_title(),
                self.journal_preferences_help(),
            ),
            Event::Models => (self.journal_models_title(), self.journal_models_help()),
            Event::Inference => (
                self.journal_inference_title(),
                self.journal_inference_help(),
            ),
            Event::Test => (self.journal_test_title(), self.journal_test_help()),
            Event::Automation => (
                self.journal_automation_title(),
                self.journal_automation_help(),
            ),
            Event::Report => (self.journal_report_title(), self.journal_report_help()),
        }
    }
    /// 仅识别既有诊断类别。未知历史原因、HTTP 和 SQLite 状态码原样保留。
    pub(super) fn log_reason(self, reason: &str) -> String {
        let (kind, extra) = reason.split_once(" · ").unwrap_or((reason, ""));
        let label = match kind {
            "连接或读写超时" => self.journal_reason_timeout(),
            "访问被拒绝" => self.journal_reason_denied(),
            "文件或目录不存在" => self.journal_reason_missing(),
            "连接被拒绝" => self.journal_reason_refused(),
            "连接被重置" => self.journal_reason_reset(),
            "磁盘空间不足" => self.journal_reason_disk(),
            "系统读写异常" => self.journal_reason_io(),
            "OAuth 客户端配置缺失或无效" => self.journal_reason_client(),
            "Microsoft 应用配置无效" => self.journal_reason_microsoft(),
            "无法完成授权服务请求" => self.journal_reason_auth_service(),
            "授权未获批准" => self.journal_reason_not_approved(),
            "登录已失效" => self.journal_reason_expired(),
            "系统凭据库不可用" => self.journal_reason_vault(),
            "身份验证失败" => self.journal_reason_auth(),
            "需重新授权" => self.journal_reason_login(),
            "凭据清理失败" => self.journal_reason_cleanup(),
            "登录凭据或服务配置异常" => self.journal_reason_config(),
            "服务商拒绝访问" => self.journal_reason_provider(),
            "接口未开放模型列表" => self.journal_reason_no_list(),
            "服务商限流" => self.journal_reason_limit(),
            "邮箱服务暂不可用" => self.journal_reason_unavailable(),
            "收件连接已中断" => self.journal_reason_disconnect(),
            "预算限制" => self.journal_reason_budget(),
            "请求超时" => self.journal_reason_request(),
            "网络超时" => self.journal_reason_network(),
            "TLS 连接失败" => self.journal_reason_tls(),
            "无法建立连接" => self.journal_reason_connect(),
            "网络连接失败" => self.journal_reason_offline(),
            "附件超过 16 MiB" => self.journal_reason_attachment(),
            "权限不足" => self.journal_reason_permission(),
            "数据库版本不兼容" => self.journal_reason_version(),
            "存储设备不可用" => self.journal_reason_storage(),
            "数据目录正在使用" => self.journal_reason_busy(),
            "目标目录已有数据" => self.journal_reason_exists(),
            _ => return reason.to_owned(),
        };
        if extra.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {extra}")
        }
    }
}
