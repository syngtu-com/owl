//! 邮箱接入的临时状态。授权与配置只在用户确认且收件验证通过后一起提交。
//! @author Andersen
use super::*;
use anyhow::{Context as _, ensure};
use owl_app::{
    accounts::Change,
    network::{Network, ProxyMode, Route},
    oauth::{Authorized, DeviceFlow, Flow, Tenant},
};
use protocol::discovery::{self, Suggestion};
use uuid::Uuid;

/// 两种授权共用取消、确认及保存流程。
enum Authorization {
    /// 带 PKCE 的回环登录。
    Browser(Flow),
    /// 轮询设备授权。
    Device(DeviceFlow),
}

/// 表单中的路由选择，独立代理绝不修改已有邮箱的共享配置。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Choice {
    /// 不使用应用层代理。
    Direct,
    /// 复用代理设置页的值。
    Shared,
    /// 此账号专用。
    Own(ProxyMode),
}

/// 快捷操作，异步操作的结果须匹配原表单。
#[derive(Clone, Copy)]
pub(super) enum Step {
    /// 选择预设，有发行配置时直接发起快速登录。
    Pick(model::MailProvider),
    /// 返回服务商列表。
    Back,
    /// 按地址建议连接方式。
    Detect,
    /// 应用用户核对过的服务器。
    Accept,
    /// 选择代理模式。
    Network(Choice),
    /// 展开或收起代理编辑区。
    Expand,
    /// 测试收件或发件，不提交凭据。
    Probe(bool),
    /// 使用现有凭据分别验证收件和发件权限。
    Verify(bool),
    /// 主动读取剪贴板。
    Paste,
    /// 确认原账号授权更新或补填地址。
    Confirm,
    /// 快捷修复已有登录。
    Renew(usize),
}

/// 异步任务与未提交的设置只在当前表单有效。
pub(super) struct Setup {
    /// 该邮箱的网络选择。
    pub mode: Choice,
    /// 手工代理地址。
    pub endpoint: Field,
    /// 是否显示网络选项。
    pub expanded: bool,
    /// 状态或建议操作。
    pub message: String,
    /// 外部发现任务编号。
    pub discovering: Option<Uuid>,
    /// 仅展示候选配置，等待用户确认。
    pub suggestion: Option<Suggestion>,
    /// 收件和发件分别保留任务编号及结果。
    pub probes: [(Option<Uuid>, String); 2],
    /// 独立保存 IMAP 和 SMTP 权限检查的结果。
    pub checks: [(Option<Uuid>, String); 2],
    /// 一次性授权等待用户补全或确认地址。
    pub pending: Option<Authorized>,
    /// 授权等待期内可重新打开，禁止持久化。
    pub url: Option<String>,
}

impl Setup {
    /// 从原账号恢复网络选择。
    pub(super) fn new(
        network: &Network,
        a: &Account,
        w: &mut Window,
        cx: &mut Context<Owl>,
    ) -> Self {
        let (mode, endpoint) = if let Some((mode, address)) = network.overrides.get(&a.key()) {
            (Choice::Own(*mode), address)
        } else {
            (
                if network.selected.contains(&a.key()) {
                    Choice::Shared
                } else {
                    Choice::Direct
                },
                &network.endpoint,
            )
        };
        Self {
            mode,
            endpoint: field("127.0.0.1:7890", endpoint, w, cx),
            expanded: false,
            message: String::new(),
            discovering: None,
            suggestion: None,
            probes: Default::default(),
            checks: Default::default(),
            pending: None,
            url: None,
        }
    }
    /// 变更网络或主机时不再接收旧诊断结果。
    pub(super) fn invalidate(&mut self) {
        self.discovering = None;
        self.suggestion = None;
        self.probes = Default::default();
        self.checks = Default::default();
        self.message.clear();
    }
    /// 只更新副本，验证或保存失败时不会改变正在使用的路由。
    fn apply(&self, net: &mut Network, a: &Account, cx: &App) -> Result<Route> {
        net.clear_account(&a.key());
        match self.mode {
            Choice::Direct => (),
            Choice::Shared => {
                net.selected.insert(a.key());
            }
            Choice::Own(mode) => {
                let address = if matches!(mode, ProxyMode::Http | ProxyMode::Socks5) {
                    self.endpoint.read(cx).value().trim().to_string()
                } else {
                    String::new()
                };
                net.overrides.insert(a.key(), (mode, address));
            }
        }
        net.route(a)
    }
}

impl Login {
    /// 优先使用服务商返回的地址提示，缺失时接受用户补填。
    pub(super) fn address(&self, cx: &App) -> String {
        self.setup
            .pending
            .as_ref()
            .map(|g| g.account().email.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.email.read(cx).value().trim().to_string())
    }
    /// 保留表单中的服务器，仅浏览器登录使用绑定的预设。
    fn snapshot(&self, cx: &App) -> Account {
        Account {
            email: self.address(cx),
            imap: self.imap.read(cx).value().trim().into(),
            smtp: self.smtp.read(cx).value().trim().into(),
        }
    }
    /// 按完整邮箱地址查重，包含当前停用账号。
    pub(super) fn duplicate(&self, profiles: &Profiles, cx: &App) -> Option<usize> {
        let email = self.address(cx);
        profiles
            .accounts
            .iter()
            .enumerate()
            .find(|(i, a)| Some(*i) != self.index && a.email.eq_ignore_ascii_case(&email))
            .map(|(i, _)| i)
    }
}

impl Owl {
    /// 处理用户主动发起的辅助操作。
    pub(super) fn setup_action(
        &mut self,
        step: Step,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Step::Renew(i) = step {
            self.edit_account(Some(i), w, cx);
            if let Some(Page::Edit(f)) = &self.page
                && f.oauth.as_ref().is_some_and(|o| !o.password_mode)
                && self
                    .profiles
                    .vault
                    .get(&self.profiles.accounts[i].key())
                    .is_some_and(|id| id.starts_with("oauth:"))
            {
                self.begin_login(cx)?;
            }
            return Ok(());
        }
        let Some(Page::Edit(f)) = &mut self.page else {
            return Ok(());
        };
        match step {
            Step::Renew(_) => unreachable!(),
            Step::Network(mode) => {
                f.setup.mode = mode;
                f.setup.invalidate();
            }
            Step::Expand => f.setup.expanded ^= true,

            Step::Back => {
                f.setup.invalidate();
                f.setup.pending = None;
                f.oauth = None;
                if let Some(previous) = f.provider.take() {
                    f.server_drafts.insert(
                        previous.id,
                        (
                            f.imap.read(cx).value().to_string(),
                            f.smtp.read(cx).value().to_string(),
                        ),
                    );
                }
                f.password.update(cx, |s, cx| s.set_value("", w, cx));
                f.email.update(cx, |s, cx| s.focus(w, cx));
            }
            Step::Confirm => self.submit_login(true, true, cx)?,
            Step::Paste => {
                let value = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .context("剪贴板没有文字")?;
                let value = if f.provider == Some(model::CUSTOM) {
                    value.as_str()
                } else {
                    value.trim()
                };
                ensure!(
                    !value.is_empty() && !value.chars().any(char::is_control),
                    "请复制单行授权码"
                );
                f.password
                    .update(cx, |s, cx| s.set_value(value.to_owned(), w, cx));
            }
            Step::Pick(p) => {
                let quick = f.index.is_none()
                    && f.duplicate(&self.profiles, cx).is_none()
                    && owl_app::oauth::Provider::from_preset(p).is_some_and(|o| o.configured());
                self.account_action(Action::ChooseProvider(p), w, cx)?;
                if quick {
                    self.begin_login(cx)?;
                }
            }
            Step::Accept => {
                let s = f.setup.suggestion.take().context("请重新识别")?;
                // 只有用户确认识别结果后，才沿用服务商卡片的一键授权流程。
                if owl_app::oauth::Provider::from_preset(s.provider)
                    == Some(owl_app::oauth::Provider::Microsoft)
                {
                    return self.setup_action(Step::Pick(s.provider), w, cx);
                }
                self.account_action(Action::ChooseProvider(s.provider), w, cx)?;
                if let Some(Page::Edit(f)) = &mut self.page
                    && s.provider == model::CUSTOM
                {
                    f.imap.update(cx, |v, cx| v.set_value(s.imap, w, cx));
                    f.smtp.update(cx, |v, cx| v.set_value(s.smtp, w, cx));
                }
            }
            Step::Detect => {
                let a = f.snapshot(cx);
                if let Some(p) = model::MailProvider::suggest(&a.email) {
                    return self.setup_action(Step::Pick(p), w, cx);
                }
                let domain = discovery::domain(&a.email)?;
                let route = f.setup.apply(&mut self.profiles.network.clone(), &a, cx)?;
                f.setup.invalidate();
                let id = Uuid::new_v4();
                f.setup.discovering = Some(id);
                f.setup.message = format!("正在查询 {domain} 的邮箱服务…");
                let task = self.runtime.spawn(discovery::discover(domain, route));
                cx.spawn(async move |this, cx| {
                    let result = task
                        .await
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("发现任务中断")));
                    let _ = this.update(cx, |this, cx| {
                        if let Some(Page::Edit(f)) = &mut this.page
                            && f.setup.discovering == Some(id)
                        {
                            f.setup.discovering = None;
                            match result {
                                Ok(s) => {
                                    f.setup.suggestion = Some(s);
                                    f.setup.message.clear();
                                }
                                Err(e) => f.setup.message = e.to_string(),
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Step::Verify(smtp) => {
                let a = f.snapshot(cx);
                ensure!(
                    f.index.and_then(|i| self.profiles.accounts.get(i)) == Some(&a),
                    "请先保存邮箱设置再检查权限"
                );
                let key = self
                    .profiles
                    .vault
                    .get(&a.key())
                    .context("请先登录邮箱")?
                    .clone();
                let route = self.profiles.network.route(&a)?;
                let index = usize::from(smtp);
                let id = Uuid::new_v4();
                f.setup.checks[index] = (Some(id), "正在检查已保存的授权…".into());
                let task = self.runtime.spawn_blocking(move || {
                    owl_app::accounts::verify_oauth(&a, &key, &route, smtp)
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(Page::Edit(f)) = &mut this.page
                            && f.setup.checks[index].0 == Some(id)
                        {
                            let message = match result {
                                Ok(Ok(())) if smtp => "SMTP 认证通过，未发送邮件".into(),
                                Ok(Ok(())) => "IMAP 收件箱可读".into(),
                                Ok(Err(e)) => e.to_string(),
                                Err(_) => "检查已中断".into(),
                            };
                            f.setup.checks[index] = (None, message);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Step::Probe(smtp) => {
                let a = f.snapshot(cx);
                let route = f.setup.apply(&mut self.profiles.network.clone(), &a, cx)?;
                ensure!(!protocol::simulated(&a), "离线模拟邮箱不连接服务器");
                let index = usize::from(smtp);
                let id = Uuid::new_v4();
                f.setup.probes[index] = (Some(id), "正在测试…".into());
                let task = self.runtime.spawn_blocking(move || {
                    if smtp {
                        protocol::test_smtp(&a, &route)
                    } else {
                        protocol::test_imap(&a, &route)
                    }
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(Page::Edit(f)) = &mut this.page
                            && f.setup.probes[index].0 == Some(id)
                        {
                            f.setup.probes[index] = (
                                None,
                                match result {
                                    Ok(Ok(())) => "加密连接正常".into(),
                                    Ok(Err(e)) => format!("连接失败 · {e}"),
                                    Err(_) => "测试已中断".into(),
                                },
                            );
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        Ok(())
    }

    /// 使用桌面配置或原凭据中的应用身份。回环监听及凭据读取均在工作线程执行。
    pub(super) fn begin_login(&mut self, cx: &mut Context<Self>) -> Result<()> {
        self.start_login(false, cx)
    }
    /// 切换授权方式时保持原有代理、账号绑定与取消语义。
    pub(super) fn start_login(&mut self, device: bool, cx: &mut Context<Self>) -> Result<()> {
        let Some(Page::Edit(f)) = &mut self.page else {
            return Ok(());
        };
        let o = f
            .oauth
            .as_mut()
            .filter(|o| !o.password_mode)
            .context("请选择浏览器登录")?;
        let provider = o.provider;
        let preset = f.provider.context("请选择邮箱服务商")?;
        let a = Account {
            email: f.email.read(cx).value().trim().into(),
            imap: preset.imap.into(),
            smtp: preset.smtp.into(),
        };
        if f.index.is_some() || !a.email.is_empty() {
            protocol::validate(&a)?;
        }
        let route = f.setup.apply(&mut self.profiles.network.clone(), &a, cx)?;
        let id = o.id.read(cx).value().trim().to_owned();
        let secret = o.secret.read(cx).value().trim().to_owned();
        let renew = f
            .index
            .filter(|&i| self.profiles.accounts[i] == a && !o.options)
            .and_then(|_| self.profiles.vault.get(&a.key()))
            .filter(|id| id.starts_with("oauth:"))
            .cloned();
        let tenant = if renew.is_some() {
            Tenant::Common
        } else {
            o.selected_tenant(cx)?
        };
        let stop = Arc::new(AtomicBool::new(false));
        o.challenge = None;
        o.waiting = Some(stop.clone());
        f.setup.pending = None;
        f.setup.message.clear();
        o.error.clear();
        self.busy = true;
        self.status = "正在准备邮箱授权…".into();
        let task = self
            .runtime
            .spawn_blocking(move || -> Result<Authorization> {
                if device {
                    return Ok(Authorization::Device(DeviceFlow::start(
                        &a,
                        id,
                        tenant,
                        renew.as_deref(),
                        route,
                    )?));
                }
                let flow = match renew {
                    Some(key) => Flow::renew(&a, &key),
                    None => Flow::start_in(provider, &a, id, secret, tenant),
                }?;
                Ok(Authorization::Browser(flow.with_route(route)))
            });
        let rt = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = async {
                let flow = task.await.context("登录任务中断")??;
                ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
                this.update(cx, |this, cx| {
                    if let Some(Page::Edit(f)) = &mut this.page
                        && let Some(o) = &mut f.oauth
                        && o.waiting
                            .as_ref()
                            .is_some_and(|flag| Arc::ptr_eq(flag, &stop))
                    {
                        match &flow {
                            Authorization::Browser(browser) => {
                                f.setup.url = Some(browser.url.to_string());
                                this.status = "请在系统浏览器中完成邮箱授权".into();
                                cx.open_url(browser.url.as_str());
                            }
                            Authorization::Device(challenge) => {
                                let (code, secs) = challenge.challenge();
                                o.challenge = Some((code.to_owned(), secs));
                                f.setup.url = Some(challenge.verification_url().into());
                                this.status = "请在 Microsoft 验证页输入设备代码".into();
                            }
                        }
                        cx.notify();
                    } else {
                        stop.store(true, Ordering::Relaxed);
                    }
                })?;
                let flag = stop.clone();
                rt.spawn_blocking(move || match flow {
                    Authorization::Browser(browser) => browser.finish(&flag),
                    Authorization::Device(device) => device.finish(&flag),
                })
                .await
                .context("登录任务中断")?
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                this.busy = false;
                if let Some(Page::Edit(f)) = &mut this.page
                    && let Some(o) = &mut f.oauth
                {
                    o.waiting = None;
                    o.challenge = None;
                    f.setup.url = None;
                    match result {
                        Err(e) => {
                            this.db.error(LogEvent::OAuth, &e);
                            f.setup.message = e.to_string();
                            this.status = e.to_string();
                        }
                        Ok(mut grant) => {
                            // 无效的登录名（例如组织账户的别名）需要用户补填可验证的收件地址。
                            if protocol::validate(grant.account()).is_err() {
                                grant.request_address();
                            }
                            f.setup.pending = Some(grant);
                            if f.address(cx).is_empty() || f.duplicate(&this.profiles, cx).is_some()
                            {
                                this.status = "请确认授权邮箱".into();
                            } else if let Err(e) = this.submit_login(true, false, cx) {
                                this.status = e.to_string();
                                if let Some(Page::Edit(f)) = &mut this.page {
                                    f.setup.message = e.to_string();
                                }
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// 查重先于凭据交接。确认续期只允许原主机，保留原有账号键、联动、视图及启用状态。
    pub(super) fn submit_login(
        &mut self,
        connect: bool,
        confirm: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(Page::Edit(f)) = &mut self.page else {
            return Ok(());
        };
        let mut next = self.profiles.clone();
        let mut a = f.snapshot(cx);
        if let Some(grant) = &f.setup.pending {
            a.imap = grant.account().imap.clone();
            a.smtp = grant.account().smtp.clone();
        }
        protocol::validate(&a)?;
        let provider = f.provider.context("请选择邮箱服务商")?;
        let duplicate = f.duplicate(&next, cx);
        let index = if let Some(i) = duplicate {
            ensure!(confirm && f.index.is_none(), "该邮箱已添加，请确认更新授权");
            let old = &next.accounts[i];
            ensure!(
                a.imap == old.imap && a.smtp == old.smtp,
                "服务器与原账号不同，请返回邮箱管理编辑原账号"
            );
            a = old.clone();
            i
        } else {
            if let Some(i) = f.index
                && a.email.eq_ignore_ascii_case(&next.accounts[i].email)
            {
                a.email = next.accounts[i].email.clone();
            }
            let i = next.save_provider(f.index, a.clone(), provider, f.custom_icon)?;
            f.setup.apply(&mut next.network, &a, cx)?;
            i
        };
        if connect && f.index.is_none() && duplicate.is_none() {
            next.select(index)?;
            next.all();
        }
        let mut secret = if f.oauth.as_ref().is_some_and(|o| !o.password_mode) {
            String::new()
        } else {
            f.password.read(cx).value().to_string()
        };
        if provider != model::CUSTOM {
            secret = secret.trim().to_owned();
        }
        if connect && f.setup.pending.is_none() && secret.is_empty() {
            ensure!(
                duplicate.is_none() && next.vault.contains_key(&a.key()),
                "请填写授权码或使用浏览器登录"
            );
        }
        if let Some(grant) = &mut f.setup.pending {
            grant.confirm_address(a.email.clone())?;
        }
        let oauth = f.setup.pending.take().map(Arc::new);
        f.setup.message.clear();
        self.update_accounts(
            next,
            Change::Save {
                account: a,
                secret,
                oauth,
                connect,
            },
            cx,
        );
        Ok(())
    }
}
