//! 通用模型执行边界。每次重试前检查授权、邮箱和邮件是否仍有效。
//! @author Andersen
use super::*;
use owl_ai::Capability;
use owl_core::model::Account;
use owl_skills::flows as skills;
use owl_storage::workflows::{Action, Origin, Product};
use owl_tools as tools;
use std::time::Duration;

#[cfg(test)]
mod tests;

/// 一次工作流中各步骤共用的受控环境。
pub(super) struct Runner<'a, D> {
    /// 本次执行的关联标识。
    pub run: &'a str,
    /// 需要汇总的原始邮件集合。
    pub report: Option<&'a [Mail]>,
    /// 启动当前操作的来源。
    pub source: owl_ai::Source,
    /// 保存进度和结果的串行存储。
    pub db: &'a Store,
    /// 承载异步工作的运行时。
    pub rt: &'a Runtime,
    /// 由宿主注入的模型请求接口。
    pub service: &'a D,
    /// 本次操作采用的有效授权。
    pub settings: &'a Settings,
    /// 各步骤共用的取消状态。
    pub cancelled: std::rc::Rc<std::cell::Cell<bool>>,
}

/// 在读取原信前再次核对邮箱权限。
pub(super) async fn read(
    settings: &Settings,
    db: &Store,
    owner: &str,
    id: &str,
    emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<Option<Mail>> {
    let live = emit(Event::Access(owner))?;
    settings
        .execute(Capability::MailRead, || {
            tools::read_mail(owner, id, live, |a, i| db.inbox_mail(false, a, i))
        })?
        .await
        .map(|mail| mail.filter(|m| !m.restricted()))
}

impl<D: Dispatcher> Runner<'_, D> {
    /// 继承执行上下文并应用更具体的权限。
    pub(super) fn with_settings<'a>(&'a self, settings: &'a Settings) -> Runner<'a, D> {
        Runner {
            settings,
            run: self.run,
            report: self.report,
            source: self.source,
            db: self.db,
            rt: self.rt,
            service: self.service,
            cancelled: self.cancelled.clone(),
        }
    }
    /// 在收件任务的异步边界重新读取已授权的收件箱原信。移出再移回也不能沿用旧任务。
    pub(super) async fn current_inbox(
        &self,
        mail: &Mail,
        emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<bool> {
        let current = read(self.settings, self.db, &mail.owner, &mail.id, emit)
            .await?
            .is_some_and(|live| {
                live.server_revision == mail.server_revision
                    && live.security == mail.security
                    && live.spam_checked == mail.spam_checked
                    && live.message_id == mail.message_id
                    && live.from == mail.from
                    && live.to == mail.to
                    && live.cc == mail.cc
                    && live.subject == mail.subject
                    && live.body == mail.body
            });
        if !current {
            self.cancelled.set(true);
        }
        Ok(current)
    }
    /// 请求模型前核对来源、授权与有效状态。
    pub(super) async fn model(
        &self,
        mail: &Mail,
        kind: Kind,
        skill: Option<Skill>,
        emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<Option<String>> {
        let incoming = self.source == owl_ai::Source::Incoming;
        for attempt in 0..=2 {
            if self.cancelled.get()
                || !self.service.allows(kind)
                || !self.settings.permits(kind)
                || !self.settings.grants_for(&mail.owner).permits(kind)
                || !emit(Event::Access(&mail.owner))?
            {
                return Ok(None);
            }
            if let Some(step) = skill
                && !emit(Event::Check(mail, step))?
            {
                return Ok(None);
            }
            self.db
                .trace(
                    self.run,
                    "running",
                    format!("{} · 第 {} 次调用模型", kind.label(), attempt + 1),
                )
                .await??;
            let mut request = if let Some(rows) = self.report {
                self.settings.report_request(kind, self.source, rows)?
            } else {
                self.settings.request(kind, Some(mail), &[], "")?
            };
            request.trace.source = Some(self.source);
            request.trace.run = self.run.into();
            request.trace.attempt = attempt + 1;
            // 首次请求与每次重试都在最后一次等待后复核，不对报告的合成来源执行单信检查。
            if incoming && !self.current_inbox(mail, emit).await? {
                return Ok(None);
            }
            let out = self.rt.spawn(self.service.dispatch(request)).await?;
            for log in &out.logs {
                let tokens =
                    |v: Option<u64>| v.map_or_else(|| "未知".to_string(), |v| v.to_string());
                self.db
                    .trace(
                        self.run,
                        "running",
                        format!(
                            "{} · {} · {} / {} · 第 {} 次 · 输入 {} / 输出 {} · {} ms · {} · {}",
                            self.source.label(),
                            kind.label(),
                            log.key_name,
                            log.model,
                            log.trace.attempt,
                            tokens(log.input),
                            tokens(log.output),
                            log.ms,
                            log.error.as_deref().unwrap_or("成功"),
                            log.trace.versions
                        ),
                    )
                    .await??;
            }
            if !emit(Event::Usage(out.logs))? || !emit(Event::Access(&mail.owner))? {
                self.cancelled.set(true);
                return Ok(None);
            }
            if let Some(step) = skill
                && !emit(Event::Check(mail, step))?
            {
                return Ok(None);
            }
            // 已派发请求照常记录用量，期间移入垃圾箱的邮件丢弃结果且不再重试。
            if incoming && !self.current_inbox(mail, emit).await? {
                return Ok(None);
            }
            match out.result {
                Ok(answer) => return Ok(Some(answer)),
                Err(e)
                    if attempt < 2
                        && self.settings.grants_for(&mail.owner).retry
                        && owl_ai::Capability::Analyze.manifest().retryable
                        && e.is::<owl_ai::Retryable>() =>
                {
                    self.db
                        .trace(
                            self.run,
                            "retrying",
                            format!("{} · 等待第 {} 次重试", kind.label(), attempt + 1),
                        )
                        .await??;
                    self.rt
                        .spawn(async move {
                            tokio::time::sleep(Duration::from_secs(2 << attempt)).await
                        })
                        .await?;
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }
    /// 按收件动作处理符合条件的邮件。
    pub(super) async fn incoming(
        &self,
        mail: &Mail,
        step: &Step<'_>,
        emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<()> {
        let Some(account) = self.db.enabled_account(mail.owner.clone()).await?? else {
            return Ok(());
        };
        let mut failed = None;
        for action in super::plan(self.settings, mail) {
            if self.cancelled.get() {
                break;
            }
            let origin = Origin {
                owner: mail.owner.clone(),
                source: mail.id.clone(),
                action,
            };
            if self.db.completed(origin.clone()).await?? {
                continue;
            }
            use owl_ai::RuleId;
            let rule = match action {
                Action::Translate => RuleId::Translate,
                Action::Invoice => RuleId::Invoice,
                Action::Meeting => RuleId::Meeting,
                Action::Client => RuleId::Client,
                _ => continue,
            };
            let calendar = mail
                .files
                .iter()
                .any(|f| f.name.to_ascii_lowercase().ends_with(".ics"));
            let granted = match step
                .authorize(
                    self.service,
                    self.settings,
                    Some(rule),
                    calendar,
                    mail.title(),
                    emit,
                )
                .await?
            {
                Gate::Approved(s) => s,
                Gate::Waiting => return Ok(()),
                Gate::Denied => continue,
            };
            let Some(fresh) = read(self.settings, self.db, &mail.owner, &mail.id, emit).await?
            else {
                break;
            };
            if fresh
                .files
                .iter()
                .any(|f| f.name.to_ascii_lowercase().ends_with(".ics"))
                != calendar
                || !super::plan(&granted, &fresh).any(|a| a == action)
            {
                continue;
            }
            let product = match self
                .with_settings(&granted)
                .create(&account, &fresh, action, emit)
                .await
            {
                Ok(Some(product)) => product,
                Ok(None) => continue,
                Err(e) => {
                    self.db
                        .trace(self.run, "failed", format!("{} · 执行失败", rule.label()))
                        .await??;
                    failed = Some(e);
                    continue;
                }
            };
            if !emit(Event::Access(&mail.owner))? {
                break;
            }
            let cap = match rule {
                RuleId::Invoice => Capability::SaveFile,
                RuleId::Meeting => Capability::Tasks,
                RuleId::Client => {
                    granted.run_tool(tools::Tool::Star, || ())?;
                    Capability::Reply
                }
                RuleId::Translate => Capability::Archive,
                _ => continue,
            };
            if let Some(product) = granted
                .execute(cap, || {
                    self.db.publish_tracked(
                        origin,
                        product,
                        Some((self.run.to_string(), rule.label())),
                    )
                })?
                .await??
                && !emit(Event::Produced(&fresh, action, product))?
            {
                break;
            }
        }
        if let Some(e) = failed {
            return Err(e);
        }
        Ok(())
    }
    /// 创建经核对后可由宿主提交的流程产物。
    async fn create(
        &self,
        account: &Account,
        m: &Mail,
        action: Action,
        emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
    ) -> Result<Option<Product>> {
        let message = match action {
            Action::Invoice => {
                let mut files = vec![];
                for f in m.files.iter().filter(|f| skills::invoice_candidate(m, f)) {
                    let data = self
                        .settings
                        .execute(Capability::Attachments, || {
                            tools::read_attachment(m, f, |f| self.db.data(f))
                        })?
                        .await?;
                    if skills::is_invoice(m, f, &data) {
                        files.push(f.clone())
                    }
                }
                if files.is_empty() {
                    return Ok(Some(Product::Empty));
                }
                tools::archive(
                    &m.owner,
                    format!("发票 · {}", m.title()),
                    format!(
                        "原发件人：{}\n按邮件和文件特征归档，未查验发票真伪。",
                        m.from
                    ),
                    files,
                )
            }
            Action::Meeting => {
                let at = if let Some(f) = m
                    .files
                    .iter()
                    .find(|f| f.name.to_ascii_lowercase().ends_with(".ics"))
                {
                    let data = self
                        .settings
                        .execute(Capability::Attachments, || {
                            tools::read_attachment(m, f, |f| self.db.data(f))
                        })?
                        .await?;
                    skills::calendar_start(&data)
                } else {
                    let Some(answer) = self.model(m, Kind::Meeting, None, emit).await? else {
                        return Ok(None);
                    };
                    skills::meeting_start(&answer)?
                };
                let task = self.settings.run_tool(tools::Tool::Reminder, || {
                    at.and_then(|at| tools::reminder(m, at, chrono::Local::now().timestamp()))
                })?;
                return Ok(Some(
                    task.map(|t| Product::Reminder(Box::new(t)))
                        .unwrap_or(Product::Empty),
                ));
            }
            Action::Translate => {
                let Some(answer) = self.model(m, Kind::Translate, None, emit).await? else {
                    return Ok(None);
                };
                let mut item = owl_storage::results::Artifact::new(
                    owl_storage::results::Kind::Translation,
                    m,
                    String::new(),
                    self.source,
                    self.settings
                        .current()
                        .ok_or_else(|| anyhow::anyhow!("模型配置已失效"))?,
                );
                let protected = self
                    .settings
                    .scoped([m.owner.as_str()], owl_ai::Source::Incoming)
                    .access
                    .controls
                    .privacy
                    .protect(m);
                item.set_translation(
                    owl_ai::TranslationPlan::for_mail(
                        m,
                        &protected.body,
                        owl_ai::Language::Chinese,
                        true,
                    ),
                    &answer,
                );
                item.generation = Some(self.settings.output.generation());
                item.run = Some(self.run.to_owned());
                return Ok(Some(Product::Result(Box::new(item))));
            }
            Action::Client => {
                let Some(answer) = self.model(m, Kind::ClientReply, None, emit).await? else {
                    return Ok(None);
                };
                tools::reply(
                    m,
                    account,
                    &answer,
                    self.settings.grants_for(&m.owner).confirm_send,
                )?
            }
            Action::Daily | Action::Weekly => unreachable!(),
        };
        Ok(Some(Product::Mail(Box::new(message))))
    }
}
