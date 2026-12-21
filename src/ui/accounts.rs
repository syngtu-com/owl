//! 账号配置、单邮箱筛选和统一视图。凭据与 SQLite 分开保存。
use super::Action as A;
use super::*;
use crate::vault;

pub(super) enum Page {
    Accounts,
    Storage(Option<super::storage::Pending>),
    About,
    Edit(Login),
    Remove(usize),
}
enum Change {
    Save {
        account: Account,
        secret: String,
        connect: bool,
    },
    Forget,
    Switch,
    Toggle,
    Clear,
}

impl Owl {
    pub(super) fn mailbox_status(&self) -> String {
        if self.profiles.unified && !self.profiles.all_selected() {
            format!(
                "已选 {} / {} 个邮箱 · 每 5 分钟同步",
                self.profiles.visible_count(),
                self.profiles.enabled().count()
            )
        } else if self.profiles.unified {
            format!(
                "全部邮箱 · 已启用 {} 个 · 每 5 分钟同步",
                self.profiles.enabled().count()
            )
        } else if self.profiles.current().demo() {
            "本地示例 · 不会对外发信".into()
        } else {
            self.profiles.current().email.clone()
        }
    }

    fn edit_account(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let a = index
            .map(|i| self.profiles.accounts[i].clone())
            .unwrap_or_default();
        let saved = self.profiles.vault.contains_key(&a.key());
        let login = Login {
            index,
            email: field("name@example.com", &a.email, w, cx),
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
        let focus = if index.is_some() {
            &login.password
        } else {
            &login.email
        };
        focus.update(cx, |s, cx| s.focus(w, cx));
        self.page = Some(Page::Edit(login));
        self.status = "填写邮箱服务商提供的收发服务器地址".into();
    }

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
            A::Settings | A::About => {
                self.status = self.mailbox_status();
                self.page = Some(if matches!(action, A::About) {
                    Page::About
                } else {
                    Page::Accounts
                });
            }
            A::Configure(index) => self.edit_account(index, w, cx),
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
            A::Connect | A::SaveAccount => {
                let Some(Page::Edit(f)) = &self.page else {
                    return Ok(());
                };
                let read = |s: &Field| s.read(cx).value().trim().to_string();
                let a = Account {
                    email: read(&f.email),
                    imap: read(&f.imap),
                    smtp: read(&f.smtp),
                };
                protocol::validate(&a)?;
                let i = next.upsert(f.index, a.clone())?;
                let secret = f.password.read(cx).value().to_string();
                let connect = matches!(action, A::Connect);
                if connect {
                    anyhow::ensure!(
                        !secret.is_empty() || next.vault.contains_key(&a.key()),
                        "请填写授权码，或选择仅保存配置"
                    );
                    if !next.enabled().any(|(j, _)| j == i) {
                        next.toggle(i)?;
                    }
                    next.select(i)?;
                    next.all();
                }
                self.update_accounts(
                    next,
                    Change::Save {
                        account: a,
                        secret,
                        connect,
                    },
                    cx,
                )
            }
            A::Sync => self.sync_enabled(true, cx),
            _ => unreachable!(),
        }
        Ok(())
    }

    fn update_accounts(&mut self, mut next: Profiles, change: Change, cx: &mut Context<Self>) {
        let db = self.db.clone();
        let rt = self.runtime.clone();
        let previous = self.profiles.vault.clone();
        let connect = matches!(change, Change::Save { connect: true, .. });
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
            let mut created = None;
            let result: Result<_> = async {
                let mut incoming = vec![];
                let mut info = None;
                if let Change::Save {
                    account, secret, ..
                } = &change
                {
                    if connect {
                        let known = db.known(account).await??;
                        let (a, code, flag) = (account.clone(), secret.clone(), stop.clone());
                        let stored = next.vault.get(&account.key()).cloned();
                        let (messages, summary) = rt
                            .spawn_blocking(move || {
                                let code = if !code.is_empty() {
                                    code
                                } else {
                                    vault::load(&a, &stored.unwrap_or_default())?
                                };
                                protocol::receive(&a, &code, known, &flag)
                            })
                            .await??;
                        info = Some(summary.status(messages.len()));
                        incoming = messages;
                    }
                    anyhow::ensure!(!stop.load(Ordering::Relaxed), "同步已取消");
                    this.update(cx, |this, cx| {
                        this.cancel_sync = None;
                        cx.notify()
                    })?;
                    if !secret.is_empty() {
                        let (a, p) = (account.clone(), secret.clone());
                        let id = rt.spawn_blocking(move || vault::save(&a, p)).await??;
                        next.vault.insert(account.key(), id.clone());
                        created = Some(id);
                    }
                }
                // 先让失效会话停止提交，再排入串行事务，保留其他邮箱的拉取任务。
                this.update(cx, |this, _| {
                    this.jobs.retain(|a, flag| {
                        let keep = next.enabled().any(|(_, x)| x == a)
                            && previous.get(&a.key()) == next.vault.get(&a.key());
                        if !keep {
                            flag.store(true, Ordering::Relaxed)
                        }
                        keep
                    });
                })?;
                let mails = db.activate(next.clone(), incoming).await??;
                Ok((mails, info))
            }
            .await;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // 新凭据提交失败时撤销新条目，提交成功后才能清除被替换的旧条目。
            let cleanup: Vec<String> = if result.is_ok() {
                previous
                    .into_iter()
                    .filter(|(key, id)| next.vault.get(key) != Some(id))
                    .map(|(_, id)| id)
                    .collect()
            } else {
                created.into_iter().collect()
            };
            let mut cleanup_failed = false;
            for id in cleanup {
                if !matches!(
                    rt.spawn_blocking(move || vault::remove(&id)).await,
                    Ok(Ok(()))
                ) {
                    cleanup_failed = true;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.cancel_sync = None;
                match result {
                    Ok((list, info)) => {
                        this.mails = list;
                        this.profiles = next;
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
                                    this.page = None;
                                    this.reports.insert(
                                        account,
                                        Ok(format!(
                                            "{} {}",
                                            Local::now().format("%H:%M"),
                                            info.unwrap_or_default()
                                        )),
                                    );
                                    "已连接并同步".into()
                                } else {
                                    "已保存邮箱配置".into()
                                }
                            }
                            Change::Forget => "已移除邮箱，保留本地邮件".into(),
                            Change::Clear => "已清除授权码".into(),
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
                    Err(e) => this.status = format!("邮箱操作失败 · {e:#}"),
                }
                if cleanup_failed {
                    this.status = if matches!(this.page, Some(Page::Edit(_))) {
                        format!("{} · 未能清理临时凭据，请检查系统凭据库", this.status)
                    } else {
                        "配置已更新，但旧授权码未能清除，请检查系统凭据库".into()
                    };
                }
                cx.notify()
            });
        })
        .detach();
    }
}
