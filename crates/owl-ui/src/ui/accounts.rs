//! 账号配置、单邮箱筛选和统一视图。凭据与邮件库分开保存。
//! @author Andersen
use super::Action as A;
use super::*;
use owl_app::accounts::{Change, Progress, Updated};

use owl_app::oauth::Provider;
impl OAuthForm {
    /// 根据现有账号或预设初始化编辑表单。
    pub(super) fn new(
        p: model::MailProvider,
        password_mode: bool,
        w: &mut Window,
        cx: &mut Context<Owl>,
    ) -> Option<Self> {
        let provider = Provider::from_preset(p)?;
        let id = provider.client_id();
        let managed = owl_app::oauth::Policy::current()
            .ok()
            .and_then(|p| p.managed);
        let tenant = owl_app::oauth::Tenant::for_preset(p, managed);
        let value = match tenant {
            owl_app::oauth::Tenant::Directory(id) => id.to_string(),
            _ => String::new(),
        };
        let directory = field("Microsoft Entra 目录 ID", &value, w, cx);
        let app_id = field("桌面应用的客户端 ID", &id, w, cx);
        let secret = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("Google 桌面应用配置中的 client_secret")
        });
        for input in [&app_id, &secret, &directory] {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        Some(Self {
            provider,
            id: app_id,
            directory,
            tenant,
            challenge: None,
            secret,
            password_mode: password_mode && provider == Provider::Google,
            options: provider == Provider::Microsoft && id.is_empty(),
            waiting: None,
            error: String::new(),
        })
    }
}
/// 代理页草稿。离开时不会写入未确认的设置。
pub(super) struct ProxyForm {
    /// 待保存的代理模式和账号范围。
    pub(super) draft: owl_app::network::Network,
    /// 只接受主机与端口。
    pub(super) address: Field,
    /// 最近一次保存或测试的结果。
    pub(super) message: String,
    /// 通过序号拒绝过期测试结果。
    pub(super) testing: Option<uuid::Uuid>,
}
/// 主窗口可显示的设置及确认页。
pub(super) enum Page {
    /// 邮箱管理列表。
    Accounts,
    /// 跨邮箱复用的公开应用配置。
    OAuthApps(Box<OAuthForm>),
    /// 账号已安全提交，后台同步状态来自同一个任务列表。
    Connected(Account),
    /// 本机凭据安全概览。
    Credentials(super::credentials::Panel),
    /// 模块注册的附加界面。
    Extension(usize, AnyView),
    /// 运行与诊断记录。
    Logs(super::logs::LogPanel),
    /// 邮件安全中心。
    Guard(super::guard::Guard),
    /// 服务商联动设置。
    Link(usize, owl_app::link::LinkSettings),
    /// 收件及报告自动化。
    Automation(super::assistant::AutomationForm),
    /// 模型与访问设置。
    Ai(Box<super::assistant::Form>),
    /// 本地存储管理。
    Storage(Option<super::storage::Pending>),
    /// 客户端和许可信息。
    About,
    /// 客户端配色和列表布局。
    Appearance(Option<super::view::appearance::ColorDraft>),
    /// 按提醒种类配置通知和托盘。
    Notifications,
    /// 邮箱代理配置。
    Proxy(ProxyForm),
    /// 当前账号的编辑表单。
    Edit(Login),
    /// 移除邮箱前的确认界面。
    Remove(usize),
}
impl Owl {
    /// 解析目标操作的设置页路径。
    pub(super) fn settings_destination(&self, page: &Page) -> (A, Option<A>) {
        use assistant::{Section, Tab};
        match page {
            Page::Ai(f) => match f.tab {
                Tab::Permissions => (
                    A::Ai(Op::PermissionsPage),
                    Some(A::Ai(Op::AccessPanel(f.panel))),
                ),
                Tab::Retention => (A::Ai(Op::Retention), None),
                tab => (A::Ai(Op::Settings), Some(A::Ai(Op::Tab(tab)))),
            },
            Page::Automation(f) if f.section == Section::Protection => {
                (A::Ai(Op::Protection), None)
            }
            Page::Automation(f) => (A::Ai(Op::Automation), Some(A::Ai(Op::Section(f.section)))),
            Page::Credentials(_) => (A::Credentials(credentials::Operation::Show), None),
            Page::Storage(_) => (
                A::Storage(StorageAction::Show),
                Some(A::Storage(StorageAction::Tab(self.storage_tab))),
            ),
            Page::Logs(_) => (A::Logs(LogAction::Open), None),
            Page::Proxy(_) => (A::Proxy, None),
            Page::Notifications => (A::Notifications, None),
            Page::Appearance(_) => (A::Appearance, None),
            Page::About => (A::About, None),
            Page::Extension(i, _) => (A::Extension(*i), None),
            _ => (A::Settings, None),
        }
    }
    /// 判断当前目标是否都是离线模拟邮箱。
    pub(super) fn only_simulated(&self) -> bool {
        self.profiles.current().is_some()
            && self.profiles.enabled().all(|(_, a)| protocol::simulated(a))
    }

    /// 生成与实际同步方式一致的邮箱提示。
    pub(super) fn mailbox_status(&self) -> String {
        let cadence = if self.only_simulated() {
            "离线模拟 · 仅本机"
        } else if self.profiles.enabled().any(|(_, a)| protocol::simulated(a)) {
            "仅已登录的非模拟邮箱自动同步"
        } else {
            "每 5 分钟同步"
        };
        if self.profiles.enabled().count() == 1 {
            cadence.to_owned()
        } else if self.profiles.unified && !self.profiles.all_selected() {
            format!(
                "已选 {} / {} 个邮箱 · {cadence}",
                self.profiles.visible_count(),
                self.profiles.enabled().count()
            )
        } else if self.profiles.unified {
            format!(
                "全部邮箱 · 已启用 {} 个 · {cadence}",
                self.profiles.enabled().count()
            )
        } else if let Some(current) = self.profiles.current() {
            if protocol::simulated(current) {
                format!("{} · 离线模拟 · 仅本机", current.email)
            } else {
                current.email.clone()
            }
        } else if self.profiles.accounts.is_empty() {
            "请先添加邮箱".into()
        } else {
            "没有启用的邮箱".into()
        }
    }

    /// 为指定账号打开编辑器。
    pub(super) fn edit_account(
        &mut self,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let a = index
            .map(|i| self.profiles.accounts[i].clone())
            .unwrap_or_default();
        let saved = self.profiles.vault.contains_key(&a.key());
        let provider = index.map(|_| self.profiles.provider(&a));
        let password_mode = self
            .profiles
            .vault
            .get(&a.key())
            .is_some_and(|id| !id.starts_with("oauth:"));
        let email = field("name@example.com", &a.email, w, cx);
        let login = Login {
            setup: Box::new(onboarding::Setup::new(&self.profiles.network, &a, w, cx)),
            custom_icon: self.profiles.custom_icon(&a),
            oauth: provider.and_then(|p| {
                OAuthForm::new(
                    p,
                    password_mode || (!saved && !Provider::Google.configured()),
                    w,
                    cx,
                )
                .map(|mut o| {
                    if saved {
                        o.options = false;
                    }
                    o
                })
            }),
            provider,
            server_drafts: HashMap::new(),
            advanced: provider
                .is_some_and(|p| p == model::CUSTOM || a.imap != p.imap || a.smtp != p.smtp),
            index,
            email,
            imap: field("imap.example.com:993", &a.imap, w, cx),
            smtp: field("smtp.example.com:465", &a.smtp, w, cx),
            password: cx.new(|cx| {
                InputState::new(w, cx).masked(true).placeholder(if saved {
                    "已保存，留空沿用原授权码"
                } else {
                    "请输入客户端授权码"
                })
            }),
        };
        for field in [
            &login.email,
            &login.imap,
            &login.smtp,
            &login.setup.endpoint,
        ] {
            cx.subscribe(field, |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(Page::Edit(f)) = &mut this.page
                    && [&f.email, &f.imap, &f.smtp, &f.setup.endpoint].contains(&&field)
                {
                    f.setup.invalidate();
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe_in(&login.email, w, |this, input, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && let Some(Page::Edit(f)) = &this.page
                && f.email == *input
                && f.provider.is_none()
                && f.setup.discovering.is_none()
                && model::MailProvider::suggest(&f.address(cx)).is_some()
                && f.duplicate(&this.profiles, cx).is_none()
            {
                this.act(A::Setup(onboarding::Step::Detect), w, cx);
            }
        })
        .detach();
        if index.is_none() {
            login.email.update(cx, |s, cx| s.focus(w, cx));
        }
        if index.is_some() && login.oauth.as_ref().is_none_or(|o| o.password_mode) {
            login.password.update(cx, |s, cx| s.focus(w, cx));
        }
        self.page = Some(Page::Edit(login));
        self.status = "选择邮箱服务商或手动配置收发服务器".into();
    }

    /// 将表单操作转换为应用层变更。
    pub(super) fn account_action(
        &mut self,
        action: A,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let mut next = self.profiles.clone();
        if !matches!(action, A::Filter(_)) {
            self.focus.focus(w, cx);
        }
        match action {
            A::Settings | A::Appearance | A::Notifications | A::Proxy | A::About => {
                self.status = self.mailbox_status();
                self.page = Some(if matches!(action, A::About) {
                    Page::About
                } else if matches!(action, A::Proxy) {
                    let address = field("127.0.0.1:7890", &next.network.endpoint, w, cx);
                    cx.subscribe(&address, |this, _, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change)
                            && let Some(Page::Proxy(form)) = &mut this.page
                        {
                            form.message.clear();
                            form.testing = None;
                            cx.notify();
                        }
                    })
                    .detach();
                    Page::Proxy(ProxyForm {
                        address,
                        draft: next.network,
                        message: String::new(),
                        testing: None,
                    })
                } else if matches!(action, A::Notifications) {
                    Page::Notifications
                } else if matches!(action, A::Appearance) {
                    Page::Appearance(None)
                } else {
                    Page::Accounts
                });
            }
            A::OAuth(op) => self.oauth_action(op, w, cx)?,
            A::Setup(step) => self.setup_action(step, w, cx)?,
            A::Configure(index) => self.edit_account(index, w, cx),
            A::OAuthOptions | A::LoginMethod => {
                if let Some(Page::Edit(f)) = &mut self.page
                    && let Some(o) = &mut f.oauth
                {
                    f.setup.message.clear();
                    o.error.clear();
                    if matches!(action, A::OAuthOptions) {
                        o.options ^= true;
                    } else if o.provider == Provider::Google {
                        o.password_mode ^= true;
                        f.password.update(cx, |s, cx| s.set_value("", w, cx));
                    }
                }
            }
            A::ServerOptions => {
                if let Some(Page::Edit(f)) = &mut self.page {
                    f.advanced ^= true;
                }
            }
            A::SetMailIcon(icon) => {
                if let Some(Page::Edit(f)) = &mut self.page
                    && f.provider == Some(model::CUSTOM)
                {
                    f.custom_icon = icon;
                }
            }
            A::ChooseProvider(p) => {
                if let Some(Page::Edit(f)) = &mut self.page {
                    f.setup.invalidate();
                    f.setup.pending = None;

                    if f.provider == Some(p) {
                        return Ok(());
                    }
                    if let Some(previous) = f.provider {
                        f.server_drafts.insert(
                            previous.id,
                            (
                                f.imap.read(cx).value().to_string(),
                                f.smtp.read(cx).value().to_string(),
                            ),
                        );
                    }
                    let (imap, smtp) = f
                        .server_drafts
                        .remove(p.id)
                        .unwrap_or_else(|| (p.imap.into(), p.smtp.into()));
                    f.advanced = p == model::CUSTOM || imap != p.imap || smtp != p.smtp;
                    let saved = f.index.is_some_and(|i| {
                        let original = &self.profiles.accounts[i];
                        self.profiles.vault.contains_key(&original.key())
                            && original.imap == imap
                            && original.smtp == smtp
                            && original.email == f.email.read(cx).value().trim()
                    });
                    f.imap.update(cx, |s, cx| s.set_value(imap, w, cx));
                    f.smtp.update(cx, |s, cx| s.set_value(smtp, w, cx));
                    // A newly entered password must never follow a provider change.
                    f.password = cx.new(|cx| {
                        InputState::new(w, cx).masked(true).placeholder(if saved {
                            "已保存，留空沿用原授权码"
                        } else {
                            "请输入客户端授权码"
                        })
                    });
                    f.oauth = OAuthForm::new(p, !Provider::Google.configured(), w, cx);
                    f.provider = Some(p);

                    if !f.email.read(cx).value().is_empty()
                        && f.oauth.as_ref().is_none_or(|o| o.password_mode)
                    {
                        f.password.update(cx, |s, cx| s.focus(w, cx));
                    } else {
                        f.email.update(cx, |s, cx| s.focus(w, cx));
                    }
                    self.status = format!(
                        "{} · {}",
                        p.name,
                        if p == model::CUSTOM {
                            "手动配置收发服务器"
                        } else {
                            "已填入收发服务器"
                        }
                    );
                }
            }
            A::Switch(i) => {
                next.select(i)?;
                self.update_accounts(next, Change::Switch, cx)
            }
            A::Filter(i) => {
                next.toggle_visible(i)?;
                self.update_accounts(next, Change::Switch, cx)
            }
            A::All => {
                next.all();
                self.update_accounts(next, Change::Switch, cx)
            }
            A::Toggle(i) => {
                next.toggle(i)?;
                self.update_accounts(next, Change::Toggle, cx)
            }
            A::ClearSecret(i) => {
                next.links.remove(&next.accounts[i].key());
                next.vault.remove(&next.accounts[i].key());
                self.update_accounts(next, Change::Clear, cx)
            }
            A::ConfirmRemoval(i) => self.page = Some(Page::Remove(i)),
            A::Forget(i) => {
                anyhow::ensure!(
                    matches!(self.page,Some(Page::Remove(j)) if i==j),
                    "请先确认移除邮箱"
                );
                next.remove(i)?;
                self.update_accounts(next, Change::Forget, cx)
            }
            A::Authorize => self.begin_login(cx)?,
            A::Connect | A::SaveAccount => {
                self.submit_login(matches!(action, A::Connect), false, cx)?
            }
            A::Sync => self.sync_enabled(true, cx),
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 应用已确认的账号变更并刷新关联视图。
    pub(super) fn update_accounts(
        &mut self,
        mut next: Profiles,
        change: Change,
        cx: &mut Context<Self>,
    ) {
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let previous = self.profiles.vault.clone();
        let connect = matches!(change, Change::Save { connect: true, .. });
        let added = next.accounts.len() > self.profiles.accounts.len();
        self.busy = true;
        self.status = if connect {
            "正在连接并验证邮箱…"
        } else {
            "正在更新邮箱…"
        }
        .into();
        let stop = Arc::new(AtomicBool::new(false));
        if connect {
            self.cancel_sync = Some(stop.clone())
        }
        cx.spawn(async move |this, cx| {
            let (result, cleanup_failed) = owl_app::accounts::update(
                &db,
                &rt,
                previous,
                &mut next,
                &change,
                stop.clone(),
                |event| {
                    this.update(cx, |this, cx| match event {
                        Progress::Validated => {
                            this.cancel_sync = None;
                            cx.notify();
                        }
                        Progress::Committing(next, previous) => {
                            for (a, writer) in &this.writers {
                                let key = a.key();
                                if !next.enabled().any(|(_, x)| x == a)
                                    || next.links.get(&key) != this.profiles.links.get(&key)
                                    || next.network.route(a).ok()
                                        != this.profiles.network.route(a).ok()
                                    || previous.get(&key) != next.vault.get(&key)
                                {
                                    writer.stop.store(true, Ordering::Relaxed);
                                }
                            }
                            this.jobs.retain(|a, flag| {
                                let keep = next.enabled().any(|(_, x)| x == a)
                                    && next.network.route(a).ok()
                                        == this.profiles.network.route(a).ok()
                                    && previous.get(&a.key()) == next.vault.get(&a.key());
                                if !keep {
                                    flag.store(true, Ordering::Relaxed)
                                }
                                keep
                            });
                        }
                    })
                },
            )
            .await;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.cancel_sync = None;
                if matches!(change, Change::Network) {
                    this.status = match result {
                        Ok(_) => {
                            this.profiles = next;
                            "代理设置已保存，下次连接时生效".into()
                        }
                        Err(_) => "代理设置未能保存，请重试".into(),
                    };
                    if let Some(Page::Proxy(form)) = &mut this.page {
                        form.message = this.status.clone();
                    }
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Updated { mails: list }) => {
                        if let Change::Link(i) = change {
                            let account = next.accounts[i].clone();
                            this.profiles = next;
                            this.page = Some(Page::Accounts);
                            this.link_errors.remove(&account);
                            this.push_actions(account, cx);
                            this.refresh_reviews(cx);
                            this.status = "已保存操作联动设置".into();
                            cx.notify();
                            return;
                        }
                        this.mails = list;
                        this.link_errors.retain(|a, _| {
                            next.enabled().any(|(_, x)| x == a)
                                && next.links.get(&a.key()).is_some_and(|s| s.enabled)
                                && next.vault.get(&a.key()) == this.profiles.vault.get(&a.key())
                        });
                        this.profiles = next;
                        this.ai.settings.access.controls.owners.retain(|key, _| {
                            this.profiles.accounts.iter().any(|a| &a.key() == key)
                        });
                        this.ai.settings.access.mailboxes.retain(|key, _| {
                            this.profiles.accounts.iter().any(|a| &a.key() == key)
                        });
                        this.ai.grant = None;
                        this.ai.chat_review = None;
                        this.refresh_reviews(cx);

                        this.reports.retain(|a, _| {
                            this.profiles.enabled().any(|(_, x)| a == x)
                                && this.profiles.vault.contains_key(&a.key())
                        });
                        if !matches!(change, Change::Switch) {
                            this.folder = Folder::Inbox;
                        }
                        this.first();
                        this.page = Some(Page::Accounts);
                        this.status = match change {
                            Change::Save {
                                account, connect, ..
                            } => {
                                this.reports.remove(&account);
                                if connect {
                                    this.page = Some(Page::Connected(account.clone()));
                                    this.sync_target(false, Some(&account), cx);
                                    if added {
                                        "邮箱已添加"
                                    } else {
                                        "邮箱已验证并保存"
                                    }
                                    .into()
                                } else {
                                    "已保存邮箱配置".into()
                                }
                            }
                            Change::Link(_) | Change::Network => unreachable!(),
                            Change::Forget => "已移除邮箱，保留本地邮件".into(),
                            Change::Clear => "已清除登录凭据".into(),
                            Change::Switch => {
                                this.page = None;
                                this.mailbox_status()
                            }
                            Change::Toggle => {
                                this.sync_enabled(false, cx);
                                this.mailbox_status()
                            }
                        };
                    }
                    Err(e) => {
                        this.status = format!("邮箱操作失败 · {e:#}");
                        if let Some(Page::Edit(f)) = &mut this.page {
                            f.setup.message = this.status.clone();
                        }
                    }
                }
                if cleanup_failed {
                    this.status = if matches!(this.page, Some(Page::Edit(_))) {
                        format!("{} · 未能清理临时凭据，请检查系统凭据库", this.status)
                    } else {
                        "配置已更新，但旧登录凭据未能清除，请检查系统凭据库".into()
                    };
                }
                cx.notify()
            });
        })
        .detach();
    }
}
