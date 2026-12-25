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
    /// 邮件列表纵向密度。
    pub density: Density,
    /// 隐藏列表发件人头像，多选框仍然可用。
    pub hide_avatars: bool,
}

/// 只接受内置配色标识，忽略未知的新版本主题。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skin {
    /// 跟随操作系统浅色或深色外观。
    System,
    /// 中性浅色与蓝色操作。
    Snow,
    /// 浅松绿与暖白阅读面。
    Pine,
    /// 延续旧版深色。
    #[default]
    #[serde(other)]
    Night,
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

impl Store {
    /// 读取可恢复的窗口偏好。
    fn read_layout<T: serde::de::DeserializeOwned + Default + Send + 'static>(
        &self,
        key: &'static str,
    ) -> oneshot::Receiver<Result<T>> {
        self.run(move |db| {
            let value: Option<String> = db
                .query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
                    r.get(0)
                })
                .optional()?;
            Ok(value
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default())
        })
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

    /// 查询主窗口上次布局。
    pub fn main_layout(&self) -> oneshot::Receiver<Result<MainLayout>> {
        self.read_layout("main_layout")
    }
    /// 查询与会话独立的助手布局。
    pub fn assistant_layout(&self) -> oneshot::Receiver<Result<AssistantLayout>> {
        self.read_layout("assistant_layout")
    }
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
        density: Density::Compact,
        hide_avatars: true,
    };
    drop(db.save_appearance(choice));
    choice.skin = Skin::Pine;
    db.save_appearance(choice).blocking_recv()??;
    drop(db);
    let (db, _, _) = Store::open(&path)?;
    assert_eq!(db.appearance().blocking_recv()??, choice);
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
