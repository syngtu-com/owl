//! 按宿主语言投影系统字段，保持原始邮件、索引、权限与审计记录不变。
//! @author Andersen
use super::*;
use owl_app::safety::Risk;

impl Locale {
    /// 穷举风险类型，新增检测规则时必须同时补齐说明。
    fn risk(self, risk: Risk) -> &'static str {
        match risk {
            Risk::Mismatch => self.risk_mismatch(),
            Risk::Disguised => self.risk_disguised(),
            Risk::InsecureLogin => self.risk_insecure_login(),
            Risk::Download => self.risk_download(),
            Risk::Active => self.risk_active(),
            Risk::Attachment => self.risk_attachment(),
            Risk::Incomplete => self.risk_incomplete(),
            Risk::Organization => self.risk_organization(),
            Risk::DeniedSender => self.risk_denied_sender(),
            Risk::Phishing => self.risk_phishing(),
            Risk::Impersonation => self.risk_impersonation(),
            Risk::Payment => self.risk_payment(),
            Risk::ImageText => self.risk_image_text(),
            Risk::QrLink => self.risk_qr_link(),
        }
    }
    /// 按检测顺序合并说明，不据此决定是否允许访问。
    pub(crate) fn risks(self, risks: impl IntoIterator<Item = Risk>) -> String {
        risks
            .into_iter()
            .map(|r| self.risk(r))
            .collect::<Vec<_>>()
            .join(self.risk_separator())
    }
    /// 先过滤受限地址，正文和标题共用相同规则。
    pub(crate) fn filtered(self, m: &Mail, text: &str) -> String {
        m.filtered_with(text, self.risk_blocked()).into_owned()
    }
    /// 只对原主题为空的邮件生成回退值。
    pub(crate) fn subject(self, m: &Mail) -> String {
        if m.subject.trim().is_empty() {
            self.mail_no_subject().into()
        } else {
            self.filtered(m, &m.subject)
        }
    }
    /// 只对空的发件或草稿收件人显示提示。
    pub(crate) fn contact(self, m: &Mail) -> String {
        if matches!(m.folder, Folder::Sent | Folder::Drafts) && m.to.is_empty() {
            self.mail_no_recipient().into()
        } else {
            self.filtered(m, m.contact())
        }
    }
    /// 空会话只在展示时补标题。
    pub(crate) fn chat(self, title: &str) -> &str {
        if title.is_empty() {
            self.mail_new_chat()
        } else {
            title
        }
    }
    /// 列表和引用只接收已脱敏的片段，绝不拼回被拦截的链接。
    pub(crate) fn cards(self, rows: &mut [Value]) -> Result<()> {
        for row in rows {
            let Some(map) = row.as_object_mut() else {
                continue;
            };
            // 已缓存的列表在切换语言时可用同一组脱敏片段重绘，禁止回读原始链接。
            for (field, parts) in [
                ("title", "titleParts"),
                ("sender", "senderParts"),
                ("from", "fromParts"),
            ] {
                if let Some(values) = map.get(parts).and_then(Value::as_array) {
                    let text = values
                        .iter()
                        .map(|v| v.as_str().context("脱敏片段无效"))
                        .collect::<Result<Vec<_>>>()?
                        .join(self.risk_blocked());
                    map.insert(field.into(), json!(text));
                }
            }
            if map.get("title").and_then(Value::as_str) == Some("") {
                map.insert("missingTitle".into(), json!(true));
                map.insert("title".into(), json!(self.mail_no_subject()));
            }
            if matches!(
                map.get("folder").and_then(Value::as_str),
                Some("Sent" | "Drafts")
            ) && map.get("sender").and_then(Value::as_str) == Some("")
            {
                map.insert("missingRecipient".into(), json!(true));
                map.insert("sender".into(), json!(self.mail_no_recipient()));
            }
            if map.get("restricted") == Some(&Value::Bool(true)) && map.contains_key("snippet") {
                map.insert("snippet".into(), json!(self.risk_restricted()));
            }
            if let Some(risks) = map.get("risks").filter(|v| !v.is_null()) {
                let reason = self.risks(serde_json::from_value::<Vec<Risk>>(risks.clone())?);
                map.insert("reason".into(), json!(reason));
            }
        }
        Ok(())
    }
}

impl Locale {
    /// 保留复制用原件，只投影已知类型的操作和结果。
    pub(crate) fn audit(self, entries: Vec<ai::AuditEntry>) -> Value {
        use ai::AuditEvent::*;
        let rows = entries.into_iter().map(|e| {
            let (action, result) = match e.event() {
                Some(Translate) => (self.audit_draft(), self.access_once()),
                Some(Security) => (self.audit_update(), self.audit_security()),
                Some(Automation) => (self.audit_update(), self.audit_automation()),
                Some(Budget) => (self.audit_update(), self.audit_budget()),
                Some(Privacy) => (self.audit_update(), self.audit_privacy()),
                Some(Retention) => (self.audit_update(), self.audit_retention()),
                Some(Demand) => (self.audit_update(), self.audit_demand()),
                Some(Permissions) => (self.audit_update(), self.audit_permissions()),
                None => (e.action.as_str(), e.result.as_str()),
            };
            json!({
                "time":e.time,"action":action,"result":result,
                "originalAction":e.action,"originalResult":e.result,"code":e.code
            })
        });
        Value::Array(rows.collect())
    }
}

impl Locale {
    /// 只匹配任务系统的固定标签。没有映射的旧记录原样显示。
    fn run_field(self, value: &str) -> String {
        use owl_app::link::Operation::*;
        let fixed = match value {
            "等待处理" => self.run_queued(),
            "核对邮箱与规则" => self.run_checking(),
            "邮件报告" => self.run_report(),
            "服务商联动" => self.run_link(),
            "等待确认" => self.run_waiting(),
            "队列已取消或权限已变化" => self.run_changed(),
            "本机已完成，等待写回" => self.run_local_pending(),
            "本机已完成，等待服务商写回" => self.run_pending(),
            "审批过期或目标、授权已改变" => self.run_expired(),
            "联动已关闭、目标或权限已变化" => self.run_disabled(),
            "上次提交中断，请先在服务商处核对，未自动重放" => {
                self.run_uncertain()
            }
            "应用退出时执行未结束，请先核对已有结果" => self.run_interrupted(),
            "手动处理历史收件" => self.run_manual(),
            "本机处理失败，请核对已完成步骤" => self.run_failed(),
            "无可执行步骤、已处理或范围已变化" => self.run_skipped(),
            "部分步骤失败，已完成的结果仍保留" => self.run_partial(),
            "服务商写回未授权" => self.run_no_permission(),
            "无可用联动" => self.run_no_link(),
            "已核验授权，正在提交服务商" => self.run_submitting(),
            "服务商未确认，请先核对远端结果" => self.run_check(),
            "提交前失败，请检查网络、授权码或服务商文件夹" => {
                self.run_connection()
            }
            "仅重试服务商写回" => self.run_retry(),
            "用户已核对，停止写回" => self.run_cancel(),
            "已超过审批有效期" => self.run_approval_expired(),
            "服务商已移动，未返回新编号，请核对位置" => self.run_moved(),
            "服务商已确认，本机与远端处理完成" => self.run_done(),
            "用户已批准本次操作" => self.run_approved(),
            "用户拒绝本次操作" => self.run_rejected(),
            "读取收件并匹配规则" => self.run_read(),
            "无匹配结果" => self.run_empty(),
            "本机已完成" => self.run_local(),
            "已保存本机结果" => self.run_saved(),
            "扩展策略限制" => self.run_policy(),
            "未获批准" => self.run_denied(),
            "按策略允许" => self.run_allowed(),
            "执行失败" => self.run_execution(),
            "AI 增强防护未获产品授权" => self.run_unauthorized(),
            "AI 增强防护未完成，已暂停此邮件后续处理，可重试" => {
                self.run_paused()
            }
            "跳过后续收件规则" => self.run_skip_rules(),
            "未加载远程图片" => self.run_remote(),
            "白名单" => self.run_trusted(),
            "跳过垃圾分类" => self.run_skip_spam(),
            "未命中风险规则" => self.run_no_risk(),
            "本机检测" => self.run_scan(),
            "图片检测" => self.run_images(),
            "AI 增强" => self.run_model(),
            "已恢复误报" => self.run_release(),
            "已重新拦截" => self.run_block(),
            "成功" => self.run_success(),
            "未知" => self.run_unknown(),

            _ => {
                if let Some(v) = ai::Source::ALL.into_iter().find(|v| v.label() == value) {
                    return self.source(v).into();
                }
                if let Some(v) = ai::RuleId::ALL.into_iter().find(|v| v.label() == value) {
                    return self.rule(v).into();
                }
                for v in [ai::HistorySkill::Quadrant, ai::HistorySkill::Extract] {
                    if v.label() == value {
                        return self.history(v).into();
                    }
                }
                for flag in [true, false] {
                    for op in [
                        Star(flag),
                        Seen(flag),
                        Archive(flag),
                        Junk(flag),
                        Trash(flag),
                    ] {
                        if op.label() == value {
                            return self.operation(op).0.into();
                        }
                    }
                }
                if let Some(v) = [ai::Decision::Allow, ai::Decision::Ask, ai::Decision::Deny]
                    .into_iter()
                    .find(|v| v.label() == value)
                {
                    return self.decision(v).into();
                }
                if let Some(n) = number(value, "第 ", " 次调用模型") {
                    return self.run_call(n);
                }
                if let Some(n) = number(value, "等待第 ", " 次重试") {
                    return self.run_retrying(n);
                }
                if let Some(n) = number(value, "第 ", " 次") {
                    return self.run_attempt(n);
                }
                if let Some((a, b)) = value
                    .strip_prefix("输入 ")
                    .and_then(|v| v.split_once(" / 输出 "))
                {
                    let token = |s: &str| {
                        if s == "未知" {
                            Some(self.run_unknown().to_string())
                        } else {
                            s.parse::<u64>().ok().map(|n| n.to_string())
                        }
                    };
                    if let (Some(i), Some(o)) = (token(a), token(b)) {
                        return self.run_tokens(&i, &o);
                    }
                }
                if let Some(r) = ALL_RISKS.into_iter().find(|r| r.label() == value) {
                    return self.risk(r).into();
                }
                return self.task_name(self.legacy_cap(value)).into();
            }
        };
        fixed.into()
    }
    /// 仅适配日志字段。调用记录中的自定义模型和密钥名按整体保留。
    pub(crate) fn run_text(self, text: &str) -> String {
        if self == Self::DEFAULT || text.is_ascii() {
            return text.into();
        }
        let submission = self.submission(text);
        if submission != text {
            return submission;
        }
        if let Some((prefix, model)) = text.split_once("允许提供给 ") {
            return format!(
                "{}{}",
                self.run_fields(prefix),
                self.preview_destination(model)
            );
        }
        if let Some((origin, rest)) = text.split_once(" · ")
            && ai::Source::ALL.into_iter().any(|v| v.label() == origin)
            && let Some((kind, details)) = rest.split_once(" · ")
            && let Some((names, usage)) = details.rsplit_once(" · 第 ")
        {
            return format!(
                "{} · {} · {names} · {}",
                self.run_field(origin),
                self.run_field(kind),
                self.run_fields(&format!("第 {usage}"))
            );
        }
        self.run_fields(text)
    }
    /// 处理历史步骤的固定分隔符，保留未识别的字段。
    fn run_fields(self, text: &str) -> String {
        text.split(" · ")
            .map(|field| {
                let direct = self.run_field(field);
                if direct != field {
                    return direct;
                }
                let mut recognized = false;
                let items = field
                    .split(['、', '，'])
                    .map(|item| {
                        if let Some(v) = item.strip_suffix("（固定限制）")
                            && let Some(d) =
                                [ai::Decision::Allow, ai::Decision::Ask, ai::Decision::Deny]
                                    .into_iter()
                                    .find(|d| d.label() == v)
                        {
                            recognized = true;
                            return self
                                .preview_fixed("", self.decision(d))
                                .trim_start_matches(['·', ' '])
                                .to_owned();
                        }
                        let value = self.run_field(item);
                        recognized |= value != item;
                        value
                    })
                    .collect::<Vec<_>>();
                if recognized {
                    items.join(self.risk_separator())
                } else {
                    direct
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}
/// 旧安全事件只存中文风险说明，按枚举精确识别。
const ALL_RISKS: [Risk; 14] = [
    Risk::Mismatch,
    Risk::Disguised,
    Risk::InsecureLogin,
    Risk::Download,
    Risk::Active,
    Risk::Attachment,
    Risk::Incomplete,
    Risk::Organization,
    Risk::DeniedSender,
    Risk::Phishing,
    Risk::Impersonation,
    Risk::Payment,
    Risk::ImageText,
    Risk::QrLink,
];
/// 历史步骤次数仅接受完整的无符号数字。
fn number(value: &str, prefix: &str, suffix: &str) -> Option<u64> {
    value
        .strip_prefix(prefix)?
        .strip_suffix(suffix)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 已阅仍需脱敏，解除及恢复限制沿用原有状态机。
    #[test]
    fn localized_risks_keep_restrictions() -> Result<()> {
        use owl_app::safety::{Findings, RiskReview};
        let en = Locale::parse("en").unwrap();
        let mut findings = Findings::default();
        findings.risks.extend(ALL_RISKS);
        assert_eq!(Locale::DEFAULT.risks(ALL_RISKS), findings.reason());
        let summary = en.risks(ALL_RISKS);
        assert!(summary.contains("phishing") && summary.is_ascii());
        let mut m = Mail {
            security: Some(findings),
            subject: "https://example.invalid/test".into(),
            ..Mail::default()
        };
        for action in [
            RiskReview::Acknowledge,
            RiskReview::Release,
            RiskReview::Reinstate,
        ] {
            m.security.as_mut().unwrap().review(action)?;
            assert_eq!(
                en.subject(&m).contains("example.invalid"),
                matches!(action, RiskReview::Release)
            );
        }
        let mut rows = [
            json!({"risks":ALL_RISKS,"titleParts":m.blocked_parts(&m.subject),"restricted":true,"snippet":"受限内容"}),
        ];
        en.cards(&mut rows)?;
        assert_eq!(rows[0]["reason"], summary);
        assert_eq!(rows[0]["title"], en.risk_blocked());
        assert!(!rows[0].to_string().contains("example.invalid"));
        Ok(())
    }
    /// 旧记录只认完整组合，不改用户内容、导出原文和未知事件。
    #[test]
    fn historical_labels_and_literals() -> Result<()> {
        let en = Locale::parse("en").unwrap();
        let entry = ai::AuditEvent::Translate.entry(1);
        let mut legacy = entry.clone();
        legacy.code = None;
        let mut unknown = entry.clone();
        unknown.code = Some("future".into());
        let mut custom = legacy.clone();
        custom.result = "自定义".into();
        let data = en.audit(vec![entry, legacy, unknown, custom]);
        assert_eq!(data[0]["action"], en.audit_draft());
        assert_eq!(data[0]["originalAction"], "草稿翻译");
        assert_eq!(data[1]["result"], en.access_once());
        assert_eq!(data[2]["action"], "草稿翻译");
        assert_eq!(data[3]["result"], "自定义");
        assert_eq!(en.run_text("本机已完成，等待服务商写回"), en.run_pending());
        assert_eq!(en.run_text("收件规则"), en.source(ai::Source::Incoming));
        assert_eq!(en.run_text("未注册，原文"), "未注册，原文");
        assert_eq!(en.chat("新会话"), "新会话");
        assert_eq!(en.chat(""), "New chat");
        let mut rows = [
            json!({"title":"","sender":"","folder":"Drafts"}),
            json!({"title":"(无主题)","sender":"未填写收件人","folder":"Drafts"}),
        ];
        en.cards(&mut rows)?;
        assert_eq!(rows[0]["title"], en.mail_no_subject());
        assert_eq!(rows[0]["sender"], en.mail_no_recipient());
        assert_eq!(rows[1]["title"], "(无主题)");
        assert_eq!(rows[1]["sender"], "未填写收件人");
        Ok(())
    }
}
