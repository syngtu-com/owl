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
use std::{borrow::Cow, path::Path, sync::Arc};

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

/// 在同一 GPUI 窗口切换配色并核验保存及实际渲染。
pub(super) fn run(out: &Path) {
    let mut app = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(Icons),
        platform::current_headless_renderer,
    );
    app.update(gpui_kit::init);
    app.update(owl_ui::theme::apply);
    let session = fixture();
    let db = session.db.clone();
    let window = app
        .open_window(size(px(1280.), px(800.)), move |w, cx| {
            let owl = cx.new(|cx| owl_ui::Owl::new(session, vec![], Default::default(), w, cx));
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
    click(&mut app, "settings".into());
    capture(&mut app, "settings");
    click(&mut app, ("preferences", 7usize).into());
    capture(&mut app, "appearance");
    for (index, skin, name) in [
        (1usize, Skin::Snow, "snow"),
        (3, Skin::Pine, "pine"),
        (2, Skin::Night, "dark"),
    ] {
        click(&mut app, ("appearance-skin", index).into());
        let saved = db.appearance().blocking_recv().unwrap().unwrap();
        assert_eq!(saved.skin, skin);
        capture(&mut app, &format!("settings-{name}"));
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
            point(menu.size.width * 0.5, menu.size.height * 0.84),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(
        db.appearance().blocking_recv().unwrap().unwrap().skin,
        Skin::Pine
    );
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
    click(&mut app, ("appearance-skin", 0usize).into());
    assert_eq!(
        db.appearance().blocking_recv().unwrap().unwrap().skin,
        Skin::System
    );
}
