//! 用独立内存库和无凭据的虚构邮件验证主窗口换肤，禁止连接外部服务。
//! @author Andersen
use gpui_kit::{test::TestWindowExt, *};
use owl_app::{
    ai,
    assistant::AssistantService,
    capabilities::Local,
    model::{Account, Mail},
    store::{
        Store,
        layout::{Density, Skin},
    },
};
use std::{borrow::Cow, cell::RefCell, path::Path, rc::Rc, sync::Arc};

/// 测试仅加载公开的程序图标和内置控件资源。
struct Icons;
impl AssetSource for Icons {
    /// 不访问用户磁盘。
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "owl.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../../assets/owl.png"
            ))));
        }
        if let Some(name) = path.strip_prefix("mail/") {
            let name = if name == "m365.svg" {
                "outlook.svg"
            } else {
                name
            };
            if name.ends_with(".svg") && !name.contains(['/', '\\']) {
                return Ok(Some(Cow::Owned(std::fs::read(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../assets/mail")
                        .join(name),
                )?)));
            }
        }
        assets::AllAssets.load(path)
    }
    /// 仅返回内置名称。
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        assets::AllAssets.list(path)
    }
}

/// 任何模型调用都意味着测试越界。
struct Offline;
impl ai::Backend for Offline {
    /// 外观操作不允许触发模型。
    fn execute(&self, _: ai::Input, _: Option<String>) -> ai::ResponseFuture {
        panic!("unexpected model call")
    }
}

/// 准备能覆盖多邮箱、星标、已读和未读的测试数据。
fn fixture() -> owl_app::Application {
    let (db, mut profiles, _) = Store::open(Path::new(":memory:")).unwrap();
    profiles.accounts = ["work", "life"]
        .map(|name| Account {
            email: format!("{name}@example.invalid"),
            imap: "imap.example.invalid".into(),
            smtp: "smtp.example.invalid".into(),
        })
        .to_vec();
    profiles.unified = true;
    let mails=[
        ("山野编辑部","冬日山脊 · 封面定稿","清晨六点，第一束光落在雪线上。我们沿着松林向北，穿过山谷时，雾刚好散开。\n\n请在周五前确认封面留白与图注。下一轮校样将于周一上午发出。\n\n山野编辑部"),
        ("海岸影像社","周末去海边拍日落","集合地点改到灯塔旁的白色小屋。"),
        ("林一","冬季刊第二轮校样","封面与目录的色样已寄出，明天送达。"),
        ("城市图书馆","预约图书已到馆","你预约的《群山之间》已到馆。"),
        ("设计工作室","一月排期与印刷计划","请核对印刷时间和寄送地址。"),
        ("漫游手记","冬日散步指南 · 第 12 期","沿着河谷寻找这个冬天的第一场雪。"),
        ("陈禾","回复 · 专题采访提纲","周四下午三点可以，期待见面。"),
        ("小岛书店","读书会报名成功","本周六，我们一起读自然文学。"),
    ].into_iter().enumerate().map(|(i,(sender,title,body))| {
        let account=&profiles.accounts[i%2];
        Mail{ owner:account.key(),id:format!("preview-{i}"),name:sender.into(),from:"notes@example.invalid".into(),
        to:account.email.clone(),subject:title.into(),body:body.into(),time:chrono::Local::now().timestamp()-i as i64*2040,
        unread:matches!(i,1|2|4|7),starred:matches!(i,0|3|6), ..Default::default() }
    }).collect();
    owl_app::Application {
        db,
        profiles,
        mails,
        product: owl_app::Product::DEVELOPMENT,
        runtime: Arc::new(tokio::runtime::Runtime::new().unwrap()),
        assistant: AssistantService::new(Arc::new(Offline), Arc::new(Local)),
    }
}

/// 在真实邮件窗口下放置只读命中探针，不参与鼠标事件处理。
struct TitleProbe {
    /// 保留被测客户端的全部界面和交互。
    owl: Entity<owl_ui::Owl>,
    /// 每次布局后记录位于控件后方的命中区域。
    background: Rc<RefCell<Option<Hitbox>>>,
}

impl Render for TitleProbe {
    /// Windows 标题栏和滚轮路由均查询完整命中列表，悬停样式不能证明点击有效。
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let background = self.background.clone();
        let probe = canvas(
            move |bounds, w, _| {
                background.replace(Some(w.insert_hitbox(bounds, HitboxBehavior::Normal)));
            },
            |_, _, _, _| {},
        );
        div()
            .size_full()
            .relative()
            .child(probe.absolute().size_full())
            .child(self.owl.clone())
    }
}

/// Windows 在标题栏按下事件继续传播时会接管拖动，不再向按钮发出松开事件。
/// 按照该约定模拟空邮箱首次启动时的点击，防止普通合成点击掩盖问题。
fn check_titlebar_settings(app: &mut HeadlessAppContext) {
    let mut session = fixture();
    session.profiles.accounts.clear();
    session.profiles.unified = false;
    session.mails.clear();
    let background = Rc::new(RefCell::new(None));
    let layer = background.clone();
    let window = app
        .open_window(size(px(1380.), px(880.)), move |w, cx| {
            let owl = cx.new(|cx| owl_ui::Owl::new(session, vec![], Default::default(), w, cx));
            let probe = cx.new(|_| TitleProbe {
                owl,
                background: layer,
            });
            cx.new(|cx| base::Root::new(probe, w, cx))
        })
        .unwrap()
        .into();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        // 空白处仍交给系统拖动。空邮箱下点击同步只会进入邮箱管理，不会连接邮件服务器。
        let expanded = w.find("compose").bounds().size.width;
        let gap = w.find("side").bounds().center() + point(px(48.), px(0.));
        for id in [
            None,
            Some("side"),
            Some("title-search"),
            Some("ai-toggle"),
            Some("skin-menu"),
            Some("sync"),
            Some("settings"),
        ] {
            let previous_focus = w.focused(cx);
            let position = id.map_or(gap, |id| w.find(id).bounds().center());
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.render_frame(cx);
            assert_eq!(
                background
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .should_handle_scroll(w),
                id.is_none(),
                "控件与窗口拖动区重叠 {id:?}"
            );
            let down = w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            assert_eq!(
                down.propagate,
                id.is_none(),
                "标题栏按下事件分派错误 {id:?}"
            );
            w.render_frame(cx);
            let up = w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
            if id.is_some() {
                assert!(!up.propagate, "标题栏松开事件传给了系统 {id:?}");
            }
            w.render_frame(cx);
            match id {
                Some("side") => {
                    assert!(w.find("compose").bounds().size.width < expanded);
                    w.click("side", cx);
                }
                Some("title-search") => {
                    assert!(w.focused(cx).is_some() && w.focused(cx) != previous_focus);
                    w.input("owl", cx);
                    w.press("escape", cx);
                }
                Some("ai-toggle") => {
                    assert!(w.find("close-chat").visible());
                    w.click("close-chat", cx);
                }
                Some("skin-menu") => {
                    assert!(w.find("popup-menu").visible());
                    w.press("escape", cx);
                }
                Some("sync" | "settings") => {
                    assert!(w.find("close-settings").visible());
                    w.click("close-settings", cx);
                    assert!(w.find("settings").visible());
                }
                _ => {}
            }
        }
        w.remove_window();
    })
    .unwrap();
    app.run_until_parked();
}

/// 在没有系统托盘的测试环境创建新的渲染根，复用应用会话。
fn reopen(
    session: Entity<owl_ui::Owl>,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<owl_ui::Owl>)>> {
    gpui_kit::open_window(
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        cx,
        move |w, cx| {
            session.update(cx, |owl, cx| owl.attach_main(w, cx));
            session
        },
    )
}

/// 真实移除窗口，检查草稿落盘、无窗口同步命令、重复唤醒和失败保护。
fn check_background(app: &mut HeadlessAppContext) {
    use owl_ui::DesktopAction;
    use std::time::Duration;

    let session = fixture();
    let db = session.db.clone();
    let account = session.profiles.accounts[0].clone();
    let mut draft = Mail::draft(&account);
    draft.to = "qa@example.invalid".into();
    draft.cc = "copy@example.invalid".into();
    draft.subject = "保留未发送的主题".into();
    draft.body = "第一行中文和 emoji 🦉".into();
    draft
        .files
        .push(owl_app::model::File::new("test.txt", b"draft".to_vec()));
    let state = Rc::new(RefCell::new(None));
    let output = state.clone();
    app.update(|cx| cx.set_quit_mode(QuitMode::Explicit));
    let initial = app
        .open_window(size(px(1280.), px(800.)), move |w, cx| {
            let owl = cx.new(|cx| {
                let mut owl = owl_ui::Owl::new(session, vec![], Default::default(), w, cx);
                let owner = cx.weak_entity();
                owl.connect_desktop(w, cx, reopen, |_, send| {
                    output.replace(Some((owner, send)));
                    None
                });
                owl
            });
            cx.new(|cx| base::Root::new(owl, w, cx))
        })
        .unwrap()
        .into();
    app.run_until_parked();
    let (weak, send) = state.take().unwrap();
    let session = weak.upgrade().unwrap();
    let hide = |app: &mut HeadlessAppContext, handle, mail| {
        app.update_window(handle, |_, w, cx| {
            session.update(cx, |owl, cx| owl.visual_background(mail, w, cx));
        })
        .unwrap();
        app.run_until_parked();
    };
    hide(app, initial, Some(draft.clone()));
    send(DesktopAction::Show);
    app.run_until_parked();
    app.advance_clock(Duration::from_secs(2));
    assert_eq!(app.update(|cx| cx.windows()), vec![initial]);

    hide(app, initial, None);
    app.advance_clock(Duration::from_secs(2));
    app.run_until_parked();
    assert!(app.update(|cx| cx.windows()).is_empty());
    assert!(
        db.known(&account)
            .blocking_recv()
            .unwrap()
            .unwrap()
            .contains(&draft.id)
    );
    assert_eq!(
        db.data(draft.files[0].clone())
            .blocking_recv()
            .unwrap()
            .unwrap(),
        b"draft"
    );
    send(DesktopAction::Sync);
    app.run_until_parked();
    assert!(app.update(|cx| cx.windows()).is_empty());
    send(DesktopAction::Notification("todo-offline".into()));
    send(DesktopAction::Show);
    app.run_until_parked();
    let handles = app.update(|cx| cx.windows());
    assert_eq!(handles.len(), 1);
    assert_ne!(handles[0], initial);
    let restored = app.update(|cx| session.read(cx).visual_draft(cx).unwrap());
    assert_eq!(restored.id, draft.id);
    assert_eq!(restored.subject, draft.subject);
    assert_eq!(restored.to, draft.to);
    assert_eq!(restored.cc, draft.cc);
    assert_eq!(restored.body, draft.body);
    assert_eq!(restored.files[0].id, draft.files[0].id);

    // 模拟存储拒绝发件人不匹配的快照。编辑器和原有持久化记录必须仍在。
    draft.from = "invalid@example.invalid".into();
    draft.subject = "不能丢弃的修改".into();
    hide(app, handles[0], Some(draft.clone()));
    app.advance_clock(Duration::from_secs(2));
    app.run_until_parked();
    assert_eq!(app.update(|cx| cx.windows()), handles);
    app.update(|cx| {
        assert!(!session.read(cx).in_background());
        assert_eq!(
            session.read(cx).visual_draft(cx).unwrap().subject,
            draft.subject
        );
    });
    app.update_window(handles[0], |_, w, _| w.remove_window())
        .unwrap();
    app.run_until_parked();
}

/// 在同一 GPUI 窗口切换配色并核验保存及实际渲染。
pub(super) fn run(out: &Path) {
    let mut app = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(Icons),
        platform::current_headless_renderer,
    );
    app.update(gpui_kit::init);
    app.update(owl_ui::theme::apply);
    check_titlebar_settings(&mut app);
    check_background(&mut app);
    let mut session = fixture();
    let storage = tempfile::tempdir().unwrap();
    let (db, _, _) = Store::open_managed(storage.path()).unwrap();
    session.db = db.clone();
    storage_fixture(&session).unwrap();
    // 与实际反馈一致，仅开启第二项。测试邮箱没有登录凭据，也不会触发模型调用。
    let mut settings = ai::Settings::default();
    settings.automation.enabled.insert(ai::RuleId::Quadrant);
    // 仅在模拟后端启用无凭据的预设，确保普通对话可输入。任何模型调用都会让测试失败。
    let preset = ai::Config::preset(0);
    settings.active = Some(preset.id.clone());
    settings.keys.push(preset);
    db.save_preference("ai_config", settings)
        .blocking_recv()
        .unwrap()
        .unwrap();
    let accounts = session.profiles.accounts.clone();
    let root = Rc::new(RefCell::new(None));
    let handle = root.clone();
    let window = app
        .open_window(size(px(1280.), px(800.)), move |w, cx| {
            let owl = cx.new(|cx| owl_ui::Owl::new(session, vec![], Default::default(), w, cx));
            handle.replace(Some(owl.clone()));
            cx.new(|cx| base::Root::new(owl, w, cx))
        })
        .unwrap()
        .into();
    app.simulate_window_scale_factor_change(window, 1.);
    let capture = |app: &mut HeadlessAppContext, name: &str| {
        for _ in 0..3 {
            app.run_until_parked();
            app.update_window(window, |_, w, cx| w.render_frame(cx))
                .unwrap();
        }
        let shot = app.capture_screenshot(window).unwrap();
        shot.save(out.join(format!("owl-{name}.png"))).unwrap();
        shot.get_pixel(shot.width() - 20, shot.height() / 2).0
    };
    let click = |app: &mut HeadlessAppContext, id: ElementId| {
        app.update_window(window, |_, w, cx| w.click(id, cx))
            .unwrap();
        app.run_until_parked();
    };
    let night = capture(&mut app, "night");
    // 进入后台时不再渲染工具栏与阅读区，唤醒后复用同一窗口及其状态。
    for hide in [true, false] {
        app.update_window(window, |_, w, cx| {
            root.borrow()
                .as_ref()
                .unwrap()
                .update(cx, |owl, cx| owl.visual_tray(hide, w, cx));
            w.render_frame(cx);
            assert_eq!(w.try_find("settings").is_none(), hide);
        })
        .unwrap();
        app.run_until_parked();
    }
    click(&mut app, "settings".into());
    capture(&mut app, "settings");
    // 从设置直接打开同一个助手，本地查找不调用模型。
    click(&mut app, "ai-toggle".into());
    capture(&mut app, "settings-guide");
    click(&mut app, ("guide-suggestion", 0usize).into());
    click(&mut app, "guide-local".into());
    click(&mut app, "guide-clear".into());
    click(&mut app, "preferences-notifications".into());
    capture(&mut app, "notifications-guide");
    click(&mut app, ("assistant-tab", 0usize).into());
    click(&mut app, "close-settings".into());
    app.update_window(window, |_, w, cx| {
        assert!(w.find("send-chat").visible());
        w.click("close-chat", cx);
    })
    .unwrap();
    app.run_until_parked();
    // 从普通对话进入设置不会丢失对话面板，切换指南也不会关闭助手。
    click(&mut app, "ai-toggle".into());
    app.update_window(window, |_, w, cx| w.input("保留这条未发送的问题", cx))
        .unwrap();
    click(&mut app, "settings".into());
    capture(&mut app, "settings-conversation");
    app.update_window(window, |_, w, _| assert!(w.find("send-chat").visible()))
        .unwrap();
    click(&mut app, ("assistant-tab", 3usize).into());
    click(&mut app, ("preferences", 0usize).into());
    click(&mut app, "close-chat".into());
    // 在离线环境检查应用管理和自定义目录的切换。
    let wait_template = |app: &mut HeadlessAppContext, exists: bool| {
        for _ in 0..60 {
            db.flush().unwrap();
            app.run_until_parked();
            if app
                .update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    w.try_find(("oauth-use", 0usize)).is_some() == exists
                })
                .unwrap()
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("应用模板状态未更新");
    };
    click(&mut app, "oauth-manager".into());
    app.update_window(window, |_, w, cx| {
        w.input("12345678-1234-4234-8234-123456789abc", cx);
        w.render_frame(cx);
    })
    .unwrap();
    click(&mut app, ("oauth-scope", 3usize).into());
    capture(&mut app, "oauth-directory");
    click(&mut app, ("oauth-scope", 1usize).into());
    click(&mut app, "oauth-remember".into());
    wait_template(&mut app, true);
    click(&mut app, "oauth-back".into());
    // GPUI 测试平台拦截浏览器打开请求，登录仅监听回环端口，不交换令牌。
    let quick = owl_app::oauth::Provider::Microsoft.configured();
    let cancel_quick = |app: &mut HeadlessAppContext| {
        for _ in 0..100 {
            app.run_until_parked();
            if app
                .update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    w.try_find("reopen-login").is_some()
                })
                .unwrap()
            {
                click(app, "stop-login".into());
                app.update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    assert!(w.try_find("reopen-login").is_none());
                    assert!(w.find("sign-in").visible());
                })
                .unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("未进入浏览器授权等待状态");
    };
    if quick {
        click(&mut app, "new-account".into());
        click(&mut app, "m365".into());
        cancel_quick(&mut app);
        click(&mut app, "cancel".into());
    }
    click(&mut app, "new-account".into());
    app.update_window(window, |_, w, cx| {
        w.input("demo@msn.com", cx);
        w.render_frame(cx);
    })
    .unwrap();
    click(&mut app, "detect-provider".into());
    if quick {
        cancel_quick(&mut app);
        click(&mut app, "oauth-settings".into());
    }
    app.update_window(window, |_, w, _| {
        for id in ["device-login", "sign-in", "oauth-remember"] {
            assert!(w.find(id).visible(), "{id}");
        }
    })
    .unwrap();
    click(&mut app, ("oauth-use", 0usize).into());
    capture(&mut app, "oauth-personal");
    click(&mut app, "cancel".into());
    click(&mut app, "oauth-manager".into());
    click(&mut app, ("oauth-forget", 0usize).into());
    wait_template(&mut app, false);
    click(&mut app, "oauth-back".into());
    // 输入本地可识别的地址并检查两项网络诊断入口，不触发真实网络或凭据库。
    click(&mut app, "new-account".into());
    capture(&mut app, "add-mailbox");
    app.update_window(window, |_, w, cx| {
        w.input("demo@foxmail.com", cx);
        w.render_frame(cx);
        assert!(w.find("detect-provider").visible());
    })
    .unwrap();
    click(&mut app, "detect-provider".into());
    click(&mut app, "login-network".into());
    click(&mut app, ("login-route", 4usize).into());
    capture(&mut app, "add-qq");
    app.update_window(window, |_, w, _| {
        for id in [
            "get-app-password",
            "paste-code",
            "connect",
            "change-provider",
        ] {
            assert!(w.find(id).visible(), "{id}");
        }
        for i in 0..2usize {
            assert!(w.find(("probe", i)).visible());
        }
    })
    .unwrap();
    click(&mut app, "change-provider".into());
    click(&mut app, "back-accounts".into());
    click(&mut app, "new-account".into());
    app.update_window(window, |_, w, cx| {
        w.input("WORK@example.invalid", cx);
        w.render_frame(cx);
    })
    .unwrap();
    click(&mut app, "detect-provider".into());
    app.update_window(window, |_, w, _| assert!(w.find("only-save").visible()))
        .unwrap();
    click(&mut app, "back-accounts".into());
    // 两个系统通知开关必须互相独立，测试在无系统托盘的隔离窗口执行。
    click(&mut app, "preferences-notifications".into());
    capture(&mut app, "notifications");
    let preferences = || db.desktop_preferences().blocking_recv().unwrap().unwrap();
    assert_eq!(preferences(), Default::default());
    for (id, mail, tasks) in [
        ("mail-notify", false, true),
        ("task-notify", false, false),
        ("mail-notify", true, false),
        ("task-notify", true, true),
    ] {
        click(&mut app, id.into());
        let p = preferences();
        assert_eq!(
            (p.mail, p.tasks, p.badge, p.close_to_tray),
            (mail, tasks, true, true)
        );
    }
    // 保存代理范围后读取实际数据库，确保另一个邮箱继续直连。
    click(&mut app, "preferences-proxy".into());
    click(&mut app, "proxy-socks".into());
    capture(&mut app, "proxy-manual");
    click(&mut app, "proxy-system".into());
    click(&mut app, ("proxy-account", 0usize).into());
    capture(&mut app, "proxy");
    click(&mut app, "proxy-save".into());
    for _ in 0..50 {
        db.flush().unwrap();
        app.run_until_parked();
        if matches!(
            db.mail_route(&accounts[0]).blocking_recv(),
            Ok(Ok(owl_app::network::Route::System))
        ) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        db.mail_route(&accounts[0])
            .blocking_recv()
            .unwrap()
            .unwrap(),
        owl_app::network::Route::System
    );
    assert_eq!(
        db.mail_route(&accounts[1])
            .blocking_recv()
            .unwrap()
            .unwrap(),
        owl_app::network::Route::Direct
    );
    app.run_until_parked();
    // 开发身份提供手动检查入口，但不能启用正式版后台任务。
    click(&mut app, "preferences-about".into());
    capture(&mut app, "updates");
    app.update_window(window, |_, w, _| {
        assert!(w.find("update-action").visible());
        assert!(w.find("update-releases").visible());
        assert!(w.try_find("update-auto").is_none());
    })
    .unwrap();
    // 只在临时库验证缓存清理。取消后图片仍在，确认后邮件、附件及草稿保持不变。
    let wait_storage = |app: &mut HeadlessAppContext| {
        for _ in 0..60 {
            db.flush().unwrap();
            app.run_until_parked();
            if app
                .update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    w.try_find("clean-disposable").is_some()
                })
                .unwrap()
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("未显示缓存管理");
    };
    let usage = || db.usage().blocking_recv().unwrap().unwrap();
    let before = usage();
    assert_eq!(
        (before.messages, before.attachments, before.images),
        (2, 1, 1)
    );
    click(&mut app, "preferences-storage".into());
    wait_storage(&mut app);
    capture(&mut app, "storage");
    click(&mut app, "clean-disposable".into());
    capture(&mut app, "storage-confirm");
    click(&mut app, "storage-cancel".into());
    wait_storage(&mut app);
    assert_eq!(usage().images, 1);
    click(&mut app, "clean-disposable".into());
    click(&mut app, "storage-confirm".into());
    wait_storage(&mut app);
    let after = usage();
    assert_eq!((after.messages, after.attachments, after.images), (2, 1, 0));
    assert_eq!(before.attachment_bytes, after.attachment_bytes);
    assert_eq!(before.message_bytes, after.message_bytes);
    click(&mut app, "preferences-appearance".into());
    capture(&mut app, "appearance");
    for (index, skin, name) in [
        (1usize, Skin::Snow, "snow"),
        (3, Skin::Violet, "violet"),
        (4, Skin::Ocean, "ocean"),
        (5, Skin::Amber, "amber"),
        (2, Skin::Night, "dark"),
    ] {
        click(&mut app, ("appearance-skin", index).into());
        let saved = db.appearance().blocking_recv().unwrap().unwrap();
        assert_eq!(saved.skin, skin);
        capture(&mut app, &format!("settings-{name}"));
        click(&mut app, ("preferences", 2usize).into());
        capture(&mut app, &format!("automation-{name}"));
        app.update(|cx| {
            let tokens = &component::Theme::global(cx).tokens;
            assert_ne!(tokens.switch, tokens.primary, "{name} 的开关状态同色");
        });
        click(&mut app, "preferences-appearance".into());
        click(&mut app, "close-settings".into());
        let pixel = capture(&mut app, name);
        assert_eq!(night == pixel, skin == Skin::Night);
        click(&mut app, "settings".into());
    }
    click(&mut app, ("density", 0usize).into());
    click(&mut app, "sender-avatars".into());
    let saved = db.appearance().blocking_recv().unwrap().unwrap();
    assert!(saved.hide_avatars);
    assert_eq!(saved.density, Density::Compact);
    click(&mut app, ("appearance-skin", 3usize).into());
    click(&mut app, "close-settings".into());
    capture(&mut app, "compact");
    click(&mut app, "settings".into());
    click(&mut app, "reset-appearance".into());
    assert_eq!(
        db.appearance().blocking_recv().unwrap().unwrap(),
        Default::default()
    );
    click(&mut app, "close-settings".into());
    click(&mut app, "skin-menu".into());
    capture(&mut app, "menu");
    // 切换菜单最后一项。相对位置随菜单缩放，避免依赖屏幕坐标。
    app.update_window(window, |_, w, cx| {
        let menu = w.find("popup-menu").bounds();
        w.click_at(
            "popup-menu",
            point(menu.size.width * 0.5, menu.size.height * 0.90),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(
        db.appearance().blocking_recv().unwrap().unwrap().skin,
        Skin::Amber
    );
    // 从内置主题配色开始，取消不写入，实际取色并保存后可从其他主题切回。
    click(&mut app, "settings".into());
    click(&mut app, "edit-custom".into());
    click(&mut app, ("custom-base", 4usize).into());
    capture(&mut app, "custom-editor");
    click(&mut app, "cancel-custom".into());
    let saved = db.appearance().blocking_recv().unwrap().unwrap();
    assert_eq!(saved.skin, Skin::Amber);
    assert!(saved.custom.is_none());
    click(&mut app, "edit-custom".into());
    click(&mut app, ("custom-base", 3usize).into());
    click(&mut app, ("custom-field", 0usize).into());
    capture(&mut app, "custom-picker");
    click(&mut app, "input-state".into());
    app.update_window(window, |_, w, cx| {
        w.press("cmd-a", cx);
        w.input("#FFB0CD", cx);
        w.press("enter", cx);
    })
    .unwrap();
    app.run_until_parked();
    capture(&mut app, "custom-preview");
    click(&mut app, "save-custom".into());
    let custom = db.appearance().blocking_recv().unwrap().unwrap();
    assert_eq!(custom.skin, Skin::Custom);
    let colors = custom.custom.unwrap();
    assert_eq!(colors.page, 0x211e2cff);
    assert_eq!(colors.accent, 0xffb0cdff);
    capture(&mut app, "custom-saved");
    click(&mut app, ("appearance-skin", 1usize).into());
    click(&mut app, "use-custom".into());
    assert_eq!(db.appearance().blocking_recv().unwrap().unwrap(), custom);
    click(&mut app, "edit-custom".into());
    click(&mut app, ("custom-base", 4usize).into());
    click(&mut app, "save-custom".into());
    assert_eq!(
        db.appearance()
            .blocking_recv()
            .unwrap()
            .unwrap()
            .custom
            .unwrap()
            .page,
        0x182c40ff
    );
    app.update(|_| assert_eq!(owl_ui::theme::visual_document_colors().page, 0x182c40));
    click(&mut app, "reset-appearance".into());
    let reset = db.appearance().blocking_recv().unwrap().unwrap();
    assert_eq!(reset.skin, Skin::Night);
    assert!(reset.custom.is_some());
    click(&mut app, "close-settings".into());
    click(&mut app, "inbox-more".into());
    capture(&mut app, "more");
    app.update_window(window, |_, w, cx| {
        assert!(w.find("popup-menu").visible());
        w.press("escape", cx);
        w.resize(size(px(800.), px(540.)));
    })
    .unwrap();
    app.simulate_window_scale_factor_change(window, 1.);
    capture(&mut app, "narrow");
    click(&mut app, "settings".into());
    capture(&mut app, "narrow-settings");
    click(&mut app, "ai-toggle".into());
    capture(&mut app, "narrow-guide");
    app.update_window(window, |_, w, cx| {
        assert!(w.find("guide-local").visible());
        w.input("代理", cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| w.press("enter", cx))
        .unwrap();
    capture(&mut app, "narrow-guide-search");
    app.update_window(window, |_, w, _| {
        assert!(w.try_find("guide-clear").is_some_and(|b| b.visible()));
    })
    .unwrap();
    click(&mut app, "close-chat".into());
    click(&mut app, ("appearance-skin", 0usize).into());
    assert_eq!(
        db.appearance().blocking_recv().unwrap().unwrap().skin,
        Skin::System
    );

    // 在浅色模式下勾选并等待内存库写入，确认多选不会关闭弹窗。
    click(&mut app, ("appearance-skin", 1usize).into());
    click(&mut app, "close-settings".into());
    click(&mut app, "account".into());
    click(&mut app, ("include", 1usize).into());
    db.flush().unwrap();
    capture(&mut app, "mailbox-picker");
    app.update_window(window, |_, w, cx| {
        assert_eq!(w.find(("include", 1usize)).checked(), Some(false));
        assert!(w.try_find("filter-done").is_none());
        w.press("escape", cx);
        assert!(w.try_find("manage-accounts").is_none());
        w.click("account", cx);
        assert_eq!(w.find(("include", 1usize)).checked(), Some(false));
        w.click("title-search", cx);
        assert!(w.try_find("manage-accounts").is_none());
        w.click("account", cx);
        w.click("manage-accounts", cx);
        assert!(w.find("close-settings").visible());
    })
    .unwrap();
}

/// 使用受信任的静态图片、一封原信和带本机附件的草稿验证清理范围。
fn storage_fixture(session: &owl_app::Application) -> anyhow::Result<()> {
    use owl_app::{
        model::{File, Folder, reading::WebDocument},
        safety::content::{Item, Kind, Rule},
        store::pictures::Document,
    };
    let account = &session.profiles.accounts[0];
    let db = &session.db;
    let mail = Mail {
        owner: account.key(),
        id: "imap-1".into(),
        message_id: "preview-id".into(),
        from: "news@example.org".into(),
        web: Some(Arc::new(WebDocument::default())),
        ..Default::default()
    };
    let item = Item::new(Kind::Image, "cdn.example.org");
    db.set_content_rule(None, Rule::sender(&mail, &item))
        .blocking_recv()??;
    db.put(account, &mail).blocking_recv()??;
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(64, 1);
    db.put_pictures(
        Document::new(&mail).unwrap(),
        item,
        vec![],
        vec![(0, bytes)],
    )
    .blocking_recv()??;
    let draft = Mail {
        owner: account.key(),
        id: "draft-one".into(),
        folder: Folder::Drafts,
        from: account.address().to_owned(),
        body: "待发送的工作草稿".into(),
        files: vec![File::new("请保留.txt", vec![42; 320])],
        ..Default::default()
    };
    db.save_draft(account, &draft).blocking_recv()??;
    Ok(())
}
