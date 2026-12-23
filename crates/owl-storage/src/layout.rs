//! 主窗口和助手独立存储布局。损坏或缺失的偏好按首次启动处理。
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MainLayout {
    pub display: Option<String>,
    pub bounds: Option<[f32; 4]>,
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
    pub detached: bool,
    pub display: Option<String>,
    pub bounds: Option<[f32; 4]>,
    pub dock_width: Option<f32>,
    pub dock_height: Option<f32>,
}

impl Store {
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

    pub fn main_layout(&self) -> oneshot::Receiver<Result<MainLayout>> {
        self.read_layout("main_layout")
    }
    pub fn assistant_layout(&self) -> oneshot::Receiver<Result<AssistantLayout>> {
        self.read_layout("assistant_layout")
    }
}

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
