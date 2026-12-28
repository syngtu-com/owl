//! 主窗口和助手独立存储布局。损坏或缺失的偏好按首次启动处理。
//! @author Andersen
use super::*;
use serde::{Deserialize, Serialize};

/// 应用外观独立保存，损坏时不影响主窗口位置或账号状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// 配色方案，旧版没有该偏好时沿用深色。
    pub skin: Skin,
    /// 用户最后保存的配色。切换到内置主题时仍可再次选用。
    pub custom: Option<CustomColors>,
    /// 邮件列表纵向密度。
    pub density: Density,
    /// 隐藏列表发件人头像，多选框仍然可用。
    pub hide_avatars: bool,
}

/// 本地取色器原值，格式为 RRGGBBAA。前景、交互和安全提示色由界面统一推导。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomColors {
    /// 按钮、链接和未读标记。
    pub accent: u32,
    /// 导航栏底色。
    pub side: u32,
    /// 邮件列表底色。
    pub list: u32,
    /// 阅读区底色，同时决定深浅模式。
    pub page: u32,
}

/// 只接受已支持的配色标识，忽略未知的新版本主题。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skin {
    /// 跟随操作系统浅色或深色外观。
    System,
    /// 中性浅色与蓝色操作。
    Snow,
    /// 黑紫色阅读面和浅紫色高亮。
    Violet,
    /// 海军蓝底色和冰蓝色高亮。
    Ocean,
    /// 原暖白主题用户升级后保留浅色偏好，下一次保存只写入新标识。
    #[serde(alias = "pine")]
    Amber,
    /// 选用本机自定义配色。
    Custom,
    /// 延续旧版深色。
    #[default]
    #[serde(other)]
    Night,
}

/// 本机所有邮箱共享的邮件顺序，独立于主题和窗口布局。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailSort {
    /// 默认按时间从新到旧。
    #[default]
    Newest,
    /// 按时间从旧到新。
    Oldest,
    /// 优先显示第一象限，未分类排在第四象限之后。
    Priority,
    /// 未读在前，组内按时间从新到旧。
    Unread,
}

/// 列表行间距和摘要显示策略。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    /// 紧凑模式省略普通摘要，风险提示仍显示。
    Compact,
    /// 更宽松的上下留白。
    Comfortable,
    /// 默认保留单行摘要。
    #[default]
    #[serde(other)]
    Standard,
}

/// 主窗口的跨启动布局偏好。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MainLayout {
    /// 上一次使用的显示器。
    pub display: Option<String>,
    /// 窗口在屏幕中的位置与大小。
    pub bounds: Option<[f32; 4]>,
    /// 是否以上次最大化状态打开。
    pub maximized: bool,
    /// 未手动切换过时，侧栏随可用空间自动适配。
    pub sidebar_collapsed: Option<bool>,
    /// 手动调整的列表宽度，空值使用自适应布局。
    pub list_width: Option<f32>,
}

/// 独立窗口使用显示器的逻辑坐标，停靠的两个方向分别保留尺寸。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantLayout {
    /// 助手是否使用独立窗口。
    pub detached: bool,
    /// 独立助手所在显示器。
    pub display: Option<String>,
    /// 助手窗口上次的位置与大小。
    pub bounds: Option<[f32; 4]>,
    /// 停靠区宽度。
    pub dock_width: Option<f32>,
    /// 停靠区高度。
    pub dock_height: Option<f32>,
}

/// 在数据库线程读取指定布局，旧偏好缺字段或无法解码时沿用首次启动行为。
fn load_layout<T: serde::de::DeserializeOwned + Default>(
    db: &Connection,
    key: &'static str,
) -> Result<T> {
    let value: Option<String> = db
        .query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(value
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

impl Store {
    /// 读取可恢复的窗口偏好。
    fn read_layout<T: serde::de::DeserializeOwned + Default + Send + 'static>(
        &self,
        key: &'static str,
    ) -> oneshot::Receiver<Result<T>> {
        self.run(move |db| load_layout(db, key))
    }

    /// 读、合并、写入只排队一次，关窗与面板调整交错时不会互相覆盖。
    fn update_layout<T: serde::de::DeserializeOwned + Default + Serialize>(
        &self,
        key: &'static str,
        change: impl FnOnce(&mut T) + Send + 'static,
    ) -> oneshot::Receiver<Result<()>> {
        self.run(move |db| {
            let tx = db.transaction()?;
            let mut value = load_layout(&tx, key)?;
            change(&mut value);
            tx.execute(
                "INSERT OR REPLACE INTO preferences VALUES(?,?)",
                params![key, serde_json::to_string(&value)?],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// 在存储队列更新主窗口布局。闭包只可修改字段，不访问 UI 或阻塞等待。
    pub fn update_main_layout(
        &self,
        change: impl FnOnce(&mut MainLayout) + Send + 'static,
    ) -> oneshot::Receiver<Result<()>> {
        self.update_layout("main_layout", change)
    }

    /// 在存储队列更新独立助手布局。闭包只可修改字段，不访问 UI 或阻塞等待。
    pub fn update_assistant_layout(
        &self,
        change: impl FnOnce(&mut AssistantLayout) + Send + 'static,
    ) -> oneshot::Receiver<Result<()>> {
        self.update_layout("assistant_layout", change)
    }

    /// 正式版允许关闭自动检查，不存储下载链接或安装指令。
    pub fn updates_disabled(&self) -> oneshot::Receiver<Result<bool>> {
        self.read_layout("updates_disabled")
    }

    /// 从本机偏好队列恢复外观，不访问邮件或凭据。
    pub fn appearance(&self) -> oneshot::Receiver<Result<Appearance>> {
        self.read_layout("appearance")
    }

    /// 与其他布局写入顺序一致，快速连续切换时最后一次选择生效。
    pub fn save_appearance(&self, value: Appearance) -> oneshot::Receiver<Result<()>> {
        self.save_preference("appearance", value)
    }

    /// 旧数据库缺失或无法识别此偏好时保持原有的最新优先。
    pub fn mail_sort(&self) -> oneshot::Receiver<Result<MailSort>> {
        self.read_layout("mail_sort")
    }

    /// 只写入排序标识，不触碰外观、邮箱选择或邮件状态。
    pub fn save_mail_sort(&self, value: MailSort) -> oneshot::Receiver<Result<()>> {
        self.save_preference("mail_sort", value)
    }

    /// 查询主窗口上次布局。
    pub fn main_layout(&self) -> oneshot::Receiver<Result<MainLayout>> {
        self.read_layout("main_layout")
    }
    /// 查询与会话独立的助手布局。
    pub fn assistant_layout(&self) -> oneshot::Receiver<Result<AssistantLayout>> {
        self.read_layout("assistant_layout")
    }
}

/// 兼容未保存过排序的数据库，重开时恢复最后一次选择。
#[test]
fn mail_sort_survives_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mail.sqlite");
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.mail_sort().blocking_recv()??, MailSort::Newest);
    db.save_mail_sort(MailSort::Oldest).blocking_recv()??;
    db.save_mail_sort(MailSort::Priority).blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.mail_sort().blocking_recv()??, MailSort::Priority);
    db.save_mail_sort(MailSort::Unread).blocking_recv()??;
    db.save_appearance(Appearance::default())
        .blocking_recv()??;
    assert_eq!(db.mail_sort().blocking_recv()??, MailSort::Unread);
    db.save_preference("mail_sort", "future")
        .blocking_recv()??;
    assert_eq!(db.mail_sort().blocking_recv()??, MailSort::Newest);
    Ok(())
}

/// 主窗口布局可恢复且忽略无效值。
#[test]
fn main_layout_survives_restart_and_ignores_invalid_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mail.sqlite");
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.main_layout().blocking_recv()??, MainLayout::default());
    db.save_preference(
        "main_layout",
        serde_json::json!({"sidebar_collapsed":true, "maximized":true}),
    )
    .blocking_recv()??;
    let legacy = db.main_layout().blocking_recv()??;
    assert!(legacy.maximized);
    assert_eq!(legacy.sidebar_collapsed, Some(true));
    assert_eq!(legacy.list_width, None);
    let mut layout = MainLayout {
        display: Some("secondary".into()),
        bounds: Some([-1500., 45., 1350., 750.]),
        maximized: true,
        sidebar_collapsed: Some(true),
        list_width: Some(324.),
    };
    db.save_preference("main_layout", layout.clone())
        .blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.main_layout().blocking_recv()??, layout);
    assert_eq!(
        db.assistant_layout().blocking_recv()??,
        AssistantLayout::default()
    );
    layout.sidebar_collapsed = Some(false);
    db.save_preference("main_layout", layout.clone())
        .blocking_recv()??;
    assert_eq!(db.main_layout().blocking_recv()??, layout);
    db.save_preference("main_layout", "broken")
        .blocking_recv()??;
    assert_eq!(db.main_layout().blocking_recv()??, MainLayout::default());
    Ok(())
}

/// 慢任务期间关窗只排队；不持有应答也能写入，立即恢复应读取合并后的最终布局。
#[test]
fn closing_windows_does_not_wait_for_storage_or_lose_pending_panel_changes() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let (release, gate) = mpsc::channel();
    let blocked = db.run(move |_| {
        gate.recv_timeout(std::time::Duration::from_secs(5))?;
        Ok(())
    });
    let bounds = Some([100., 30., 800., 600.]);
    drop(db.update_main_layout(|v| v.list_width = Some(420.)));
    drop(db.update_main_layout(move |v| v.bounds = bounds));
    drop(db.update_assistant_layout(move |v| v.bounds = bounds));
    drop(db.update_assistant_layout(|v| v.detached = true));
    let mut main = db.main_layout();
    assert!(matches!(
        main.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    release.send(())?;
    blocked.blocking_recv()??;
    let restored = main.blocking_recv()??;
    assert_eq!(restored.bounds, bounds);
    assert_eq!(restored.list_width, Some(420.));
    let assistant = db.assistant_layout().blocking_recv()??;
    assert_eq!(assistant.bounds, bounds);
    assert!(assistant.detached);
    Ok(())
}

/// 助手默认停靠，布局与对话分别保存。
#[test]
fn layout_defaults_to_dock_and_round_trips_independently_of_sessions() {
    let (db, _, _) = Store::open(Path::new(":memory:")).unwrap();
    let read = || db.assistant_layout().blocking_recv().unwrap().unwrap();
    assert_eq!(read(), AssistantLayout::default());
    let layout = AssistantLayout {
        detached: true,
        bounds: Some([-550., 30., 500., 720.]),
        display: Some("external".into()),
        dock_width: Some(417.),
        dock_height: Some(265.),
    };
    db.save_preference("assistant_layout", layout.clone())
        .blocking_recv()
        .unwrap()
        .unwrap();
    assert_eq!(read(), layout);
    db.save_preference("assistant_layout", "invalid")
        .blocking_recv()
        .unwrap()
        .unwrap();
    assert_eq!(read(), AssistantLayout::default());
}

/// 验证旧安装默认值、快速切换、跨重启恢复和未知主题回退。
#[test]
fn appearance_is_independent_and_survives_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("theme.sqlite");
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.appearance().blocking_recv()??.skin, Skin::Night);
    let mut choice = Appearance {
        skin: Skin::Snow,
        custom: None,
        density: Density::Compact,
        hide_avatars: true,
    };
    drop(db.save_appearance(choice));
    choice.skin = Skin::Violet;
    db.save_appearance(choice).blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.appearance().blocking_recv()??, choice);
    let legacy = serde_json::json!({"skin":"pine","density":"compact","hide_avatars":true});
    db.save_preference("appearance", legacy).blocking_recv()??;
    let migrated = db.appearance().blocking_recv()??;
    assert_eq!(
        migrated,
        Appearance {
            skin: Skin::Amber,
            ..choice
        }
    );
    assert_eq!(serde_json::to_value(migrated)?["skin"], "amber");
    db.save_preference(
        "appearance",
        serde_json::json!({"skin":"future","density":"compact"}),
    )
    .blocking_recv()??;
    assert_eq!(
        db.appearance().blocking_recv()??,
        Appearance {
            density: Density::Compact,
            ..Default::default()
        }
    );
    db.save_preference("appearance", "broken")
        .blocking_recv()??;
    assert_eq!(db.appearance().blocking_recv()??, Appearance::default());
    assert_eq!(db.main_layout().blocking_recv()??, MainLayout::default());
    Ok(())
}

/// 既有安装默认检查，选择关闭后重启仍须尊重该偏好。
#[test]
fn updates_opt_out_survives_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("updates.sqlite");
    let (db, _, _) = Store::open(&path)?;
    assert!(!db.updates_disabled().blocking_recv()??);
    db.save_preference("updates_disabled", true)
        .blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert!(db.updates_disabled().blocking_recv()??);
    Ok(())
}

/// 本地提醒与驻留设置，缺失的选项默认开启，保留明确关闭的选项。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopPreferences {
    /// 只拦截窗口关闭，不拦截显式退出或安装更新。
    pub close_to_tray: bool,
    /// 允许新邮件提醒。
    pub mail: bool,
    /// 允许已设提醒的待办发出系统通知。
    pub tasks: bool,
    /// 同时显示托盘和应用图标上的未读数字。
    pub badge: bool,
}

impl Default for DesktopPreferences {
    /// 只对新配置和老版本未保存的字段生效。
    fn default() -> Self {
        Self {
            close_to_tray: true,
            mail: true,
            tasks: true,
            badge: true,
        }
    }
}

impl Store {
    /// 读取与配色无关的桌面偏好。
    pub fn desktop_preferences(&self) -> oneshot::Receiver<Result<DesktopPreferences>> {
        self.read_layout("desktop_preferences")
    }

    /// 在串行数据库线程统计所有启用邮箱，与未读文件夹的过滤规则保持一致。
    /// 账号范围不变时传入上次版本，空闲轮询跳过邮件查询。
    pub fn desktop_unread(
        &self,
        keys: Vec<String>,
        previous: Option<u64>,
    ) -> oneshot::Receiver<Result<Option<(u64, usize)>>> {
        self.run(move |db| {
            let version = db.query_row("SELECT version FROM mail_revision",[],|r|r.get::<_,i64>(0))? as u64;
            if previous == Some(version) {
                return Ok(None);
            }
            let mut count = 0usize;
            let mut query = db.prepare(
                "SELECT (SELECT count(*) FROM mail_cards WHERE account=?1 AND unread=1 AND folder NOT IN ('Spam','Trash'))
                   + (SELECT count(*) FROM mail_delta d CROSS JOIN messages m ON m.account=d.account AND m.id=d.id
                    WHERE d.account=?1 AND json_extract(m.payload,'$.unread')=1
                    AND json_extract(m.payload,'$.folder') NOT IN ('Spam','Trash'))",
            )?;
            for key in keys {
                count += query.query_row([key], |row| row.get::<_, i64>(0))? as usize;
            }
            Ok(Some((version, count)))
        })
    }
}

/// 关闭驻留默认不影响原退出流程。偏好重启生效，统计不包含垃圾邮件和回收站。
#[test]
fn desktop_preferences_and_unread_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("desktop.sqlite");
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(
        db.desktop_preferences().blocking_recv()??,
        DesktopPreferences {
            close_to_tray: true,
            mail: true,
            tasks: true,
            badge: true
        }
    );
    let old: DesktopPreferences = serde_json::from_str(r#"{"mail":false}"#)?;
    assert!(!old.mail && old.tasks && old.badge && old.close_to_tray);
    let prefs = DesktopPreferences {
        close_to_tray: true,
        mail: true,
        tasks: false,
        badge: false,
    };
    db.save_preference("desktop_preferences", prefs)
        .blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.desktop_preferences().blocking_recv()??, prefs);
    db.run(|db| {
        for (key, folder, unread) in [
            ("a", "Inbox", true),
            ("a", "Archive", true),
            ("a", "Spam", true),
            ("a", "Trash", true),
            ("a", "Sent", false),
            ("b", "Inbox", true),
        ] {
            let payload = serde_json::json!({"unread":unread,"folder":folder}).to_string();
            db.execute(
                "INSERT INTO messages(account,id,payload) VALUES(?,?,?)",
                params![key, folder, payload],
            )?;
        }
        Ok(())
    })
    .blocking_recv()??;
    let (version, count) = db
        .desktop_unread(vec!["a".into()], None)
        .blocking_recv()??
        .unwrap();
    assert_eq!(count, 2);
    assert_eq!(
        db.desktop_unread(vec!["a".into()], Some(version))
            .blocking_recv()??,
        None
    );
    assert_eq!(
        db.desktop_unread(vec!["a".into(), "b".into()], None)
            .blocking_recv()??
            .unwrap()
            .1,
        3
    );
    db.run(|db| {
        db.execute(
            "UPDATE messages SET payload=json_set(payload,'$.unread',0) WHERE account='a'",
            [],
        )?;
        Ok(())
    })
    .blocking_recv()??;
    assert_eq!(
        db.desktop_unread(vec!["a".into()], Some(version))
            .blocking_recv()??
            .unwrap()
            .1,
        0
    );
    Ok(())
}

/// 选择其他主题不会清除自定义配色，含透明度的色值也能无损跨启动恢复。
#[test]
fn custom_colors_survive_preset_switch_and_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("colors.sqlite");
    let (db, _, _) = Store::open(&path)?;
    let mut choice = Appearance {
        skin: Skin::Custom,
        custom: Some(CustomColors {
            accent: 0xea70beff,
            side: 0x152136e2,
            list: 0x172232ff,
            page: 0x192537ff,
        }),
        density: Density::Comfortable,
        hide_avatars: true,
    };
    db.save_appearance(choice).blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.appearance().blocking_recv()??, choice);
    choice.skin = Skin::System;
    db.save_appearance(choice).blocking_recv()??;
    assert_eq!(db.appearance().blocking_recv()??, choice);
    Ok(())
}
