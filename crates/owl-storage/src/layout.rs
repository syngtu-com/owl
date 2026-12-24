//! 主窗口和助手独立存储布局。损坏或缺失的偏好按首次启动处理。
//! @author Andersen
use super::*;
use serde::{Deserialize, Serialize};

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
