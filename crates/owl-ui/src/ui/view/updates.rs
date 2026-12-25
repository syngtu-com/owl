//! 设置中的升级状态机，连接与镜像校验均不阻塞界面。
//! @author Andersen
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use owl_app::updates::{self, Finish, Package, Update};
use std::{sync::atomic::AtomicU64, time::Duration};

/// 自动检查和用户操作共用单一任务。
#[derive(Default)]
enum State {
    /// 尚未检查。
    #[default]
    Idle,
    /// 正在请求版本信息。
    Checking,
    /// 已检查，无需更新。
    Current,
    /// 有符合当前平台的正式安装器。
    Available(Update),
    /// 下载字节数与预期大小。
    Downloading(Arc<AtomicU64>, u64),
    /// 等待用户确认安装。
    Ready(Package),
    /// 正在准备安装，禁止重复操作。
    Installing,
    /// 只读目录使用系统镜像。
    Manual(Package),
    /// 不向用户输出底层 URL 和本机路径。
    Failed(String),
}

/// 保存运行时状态。开发版仅可手动查询正式发行信息。
pub(in crate::ui) struct Updater {
    /// 当前应用是否属于正式身份。
    pub(in crate::ui) official: bool,
    /// 用户允许定时检查。
    auto: bool,
    /// 进行中的任务。
    state: State,
}
impl Updater {
    /// 无法读取偏好时保守关闭后台网络请求。
    pub(in crate::ui) fn load(product: owl_app::Product, db: &Store) -> Self {
        let official =
            !cfg!(debug_assertions) && product.identifier == owl_app::Product::OFFICIAL.identifier;
        let auto = official && matches!(db.updates_disabled().blocking_recv(), Ok(Ok(false)));
        Self {
            official,
            auto,
            state: State::Idle,
        }
    }
}

impl Owl {
    /// 延迟首次检查，之后每十二小时一次，保持用户已准备好的安装包。
    pub(in crate::ui) fn schedule_updates(&self, cx: &mut Context<Self>) {
        if !self.updater.official {
            return;
        }
        // 升级回收无需联网。等待首屏启动，给尚未退出的 Windows 安装器一次重试机会。
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let mut delay = 5;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(delay))
                    .await;
                if this.upgrade().is_none() {
                    break;
                }
                let _ = runtime.spawn_blocking(updates::maintain_installation).await;
                delay = if delay == 5 { 60 } else { 3600 };
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut delay = Duration::from_secs(15);
            loop {
                cx.background_executor().timer(delay).await;
                if this
                    .update(cx, |this, cx| {
                        if this.updater.auto
                            && matches!(
                                this.updater.state,
                                State::Idle
                                    | State::Current
                                    | State::Failed(_)
                                    | State::Available(_)
                            )
                        {
                            this.check_updates(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                delay = Duration::from_secs(12 * 3600);
            }
        })
        .detach();
    }
    /// 仅在有可操作的更新时显示状态栏入口。
    pub(super) fn update_available(&self) -> bool {
        matches!(self.updater.state, State::Available(_) | State::Ready(_))
    }
    /// 网络查询使用共享 Tokio 运行时，不读取任何邮件设置。
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.updater.state = State::Checking;
        let job = self.runtime.spawn(updates::check());
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.updater.state = match result {
                    Ok(Ok(Some(u))) => State::Available(u),
                    Ok(Ok(None)) => State::Current,
                    Ok(Err(e)) => State::Failed(updates::check_message(&e).into()),
                    Err(_) => State::Failed("更新检查中断，请重试".into()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    /// 以每秒最多四次的频率刷新下载进度。
    fn download_update(&mut self, offer: Update, cx: &mut Context<Self>) {
        let bytes = Arc::new(AtomicU64::new(0));
        self.updater.state = State::Downloading(bytes.clone(), offer.size());
        let job = self
            .runtime
            .spawn(async move { offer.download(|n| bytes.store(n, Ordering::Relaxed)).await });
        cx.spawn(async move |this, cx| {
            while !job.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    job.abort();
                    return;
                }
            }
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.updater.state = match result {
                    Ok(Ok(package)) => State::Ready(package),
                    _ => State::Failed("下载或校验失败，原版本未改变".into()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    /// 用户明确要求安装时才准备替换，遇到未保存状态则留在原程序。
    fn install_update(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || !self.updater.official
            || self.editor.is_some()
            || !self.risk_writes.is_empty()
        {
            return;
        }
        let State::Ready(package) = std::mem::replace(&mut self.updater.state, State::Installing)
        else {
            return;
        };
        self.capture_main_window(w, cx);
        self.busy = true;
        let job = self.runtime.spawn_blocking(move || package.prepare());
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.updater.state = match result {
                    Ok(Ok(ready)) if !ready.requires_exit() || this.close_window(cx) => {
                        match ready.install() {
                            Ok(Finish::Restart(path)) => {
                                cx.set_restart_path(path);
                                cx.restart();
                                State::Failed("已替换，请重新打开 Owl".into())
                            }
                            Ok(Finish::Quit) => {
                                cx.quit();
                                State::Installing
                            }
                            Ok(Finish::Manual(file)) => State::Manual(file),
                            Err(_) => State::Failed("未能安装，请查看发布页手动更新".into()),
                        }
                    }
                    Ok(Ok(_)) => State::Failed("无法安全退出，请保存工作后重试".into()),
                    _ => State::Failed("无法验证或准备安装，原版本未改变".into()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    /// 将按钮操作绑定到最新状态，重复点击不启动并发下载。
    fn update_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match &self.updater.state {
            State::Idle | State::Current | State::Failed(_) => self.check_updates(cx),
            State::Available(u) if self.updater.official => self.download_update(u.clone(), cx),
            State::Available(_) => cx.open_url(updates::RELEASES),
            State::Ready(_) => self.install_update(w, cx),
            _ => {}
        }
    }
    /// 提供检查、下载和重启入口，便携版会进入安装向导。
    pub(super) fn update_panel(&self, cx: &Context<Self>) -> Div {
        let official = self.updater.official;
        let (status, label) = match &self.updater.state {
            State::Idle if !official => ("开发版仅手动检查，不会覆盖本机程序".into(), "检查更新"),
            State::Idle => ("从 GitHub Releases 获取稳定版".into(), "检查更新"),
            State::Checking => ("正在检查更新…".into(), ""),
            State::Current => ("当前已是最新版本".into(), "再次检查"),
            State::Available(u) => (
                format!(
                    "发现 v{} · {:.1} MB",
                    u.version(),
                    u.size() as f64 / 1048576.
                ),
                if official {
                    "下载更新"
                } else {
                    "查看新版"
                },
            ),
            State::Downloading(n, total) => (
                format!("正在下载 · {}%", n.load(Ordering::Relaxed) * 100 / total),
                "",
            ),
            State::Ready(p) => (
                format!("v{} 已校验，请先保存工作并备份数据", p.version()),
                if cfg!(windows) {
                    "退出并安装"
                } else {
                    "安装并重启"
                },
            ),
            State::Installing => ("正在准备安装…".into(), ""),
            State::Manual(p) => (format!("请退出后从磁盘映像安装 v{}", p.version()), ""),
            State::Failed(msg) => (msg.clone(), "重新检查"),
        };
        v_flex()
            .gap_2()
            .p_3()
            .rounded(px(11.))
            .bg(rgb(palette().list))
            .border_1()
            .border_color(rgb(palette().edge))
            .child(
                h_flex()
                    .gap_2()
                    .child(text("软件更新", 14., palette().text).font_weight(FontWeight::MEDIUM))
                    .child(spacer())
                    .child(
                        Button::new("update-releases")
                            .small()
                            .ghost()
                            .label("发布页")
                            .on_click(|_, _, cx| cx.open_url(updates::RELEASES)),
                    )
                    .when(!label.is_empty(), |e| {
                        e.child(
                            Button::new("update-action")
                                .small()
                                .outline()
                                .label(label)
                                .disabled(
                                    self.busy
                                        || !self.risk_writes.is_empty()
                                        || (self.editor.is_some()
                                            && matches!(self.updater.state, State::Ready(_))),
                                )
                                .on_click(cx.listener(|this, _, w, cx| this.update_action(w, cx))),
                        )
                    }),
            )
            .child(text(status, 12.5, palette().sub))
            .when(official, |e| {
                e.child(
                    Checkbox::new("update-auto")
                        .label("自动检查更新")
                        .checked(self.updater.auto)
                        .on_change(cx.listener(|this, on, _, cx| {
                            let on = *on;
                            this.updater.auto = on;
                            let saved = this.db.save_preference("updates_disabled", !on);
                            cx.spawn(async move |this, cx| {
                                if !matches!(saved.await, Ok(Ok(()))) {
                                    let _ = this.update(cx, |this, cx| {
                                        if this.updater.auto == on {
                                            this.updater.auto = !on;
                                            this.status = "自动检查设置保存失败".into();
                                            cx.notify();
                                        }
                                    });
                                }
                            })
                            .detach();
                            cx.notify();
                        })),
                )
            })
    }
}
