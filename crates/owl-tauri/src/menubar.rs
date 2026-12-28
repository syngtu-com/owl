//! macOS 菜单使用系统编辑命令，业务操作只交给主窗口。@author Andersen
use super::*;
use tauri::menu::{PredefinedMenuItem as Native, Submenu};

/// 退出走与托盘相同的保护流程。编辑操作由当前第一响应者处理。
pub(super) fn install(app: &AppHandle) -> tauri::Result<()> {
    let name = Product::CURRENT.name;
    let item = |id: &'static str, title: &str, key| MenuItem::with_id(app, id, title, true, key);
    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &item("owl.about", &format!("关于 {name}"), None)?,
            &Native::separator(app)?,
            &item("owl.settings", "设置…", Some("CmdOrCtrl+Comma"))?,
            &Native::separator(app)?,
            &Native::services(app, Some("服务"))?,
            &Native::separator(app)?,
            &Native::hide(app, Some(&format!("隐藏 {name}")))?,
            &Native::hide_others(app, Some("隐藏其他应用"))?,
            &Native::show_all(app, Some("全部显示"))?,
            &Native::separator(app)?,
            &item("owl.quit", &format!("退出 {name}"), Some("CmdOrCtrl+Q"))?,
        ],
    )?;
    let mail = Submenu::with_items(
        app,
        "邮件",
        true,
        &[
            &item("owl.compose", "写邮件", Some("CmdOrCtrl+N"))?,
            &item("owl.save", "保存草稿", Some("CmdOrCtrl+S"))?,
            &Native::separator(app)?,
            &item("owl.search", "搜索邮件、报告或待办", Some("CmdOrCtrl+K"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "编辑",
        true,
        &[
            &Native::undo(app, Some("撤销"))?,
            &Native::redo(app, Some("重做"))?,
            &Native::separator(app)?,
            &Native::cut(app, Some("剪切"))?,
            &Native::copy(app, Some("复制"))?,
            &Native::paste(app, Some("粘贴"))?,
            &Native::select_all(app, Some("全选"))?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "显示",
        true,
        &[&Native::fullscreen(app, Some("切换全屏"))?],
    )?;
    let windows = Submenu::with_items(
        app,
        "窗口",
        true,
        &[
            &Native::minimize(app, Some("最小化"))?,
            &Native::maximize(app, Some("缩放"))?,
            &Native::close_window(app, Some("关闭窗口"))?,
        ],
    )?;
    app.set_menu(Menu::with_items(
        app,
        &[&app_menu, &mail, &edit, &view, &windows],
    )?)?;
    windows.set_as_windows_menu_for_nsapp()?;
    app.on_menu_event(|a, e| match e.id().as_ref() {
        "owl.quit" => request(a, "quit"),
        "owl.about" | "owl.settings" | "owl.save" | "owl.compose" | "owl.search" => {
            let action = &e.id().as_ref()[4..];
            let state = a.state::<Session>();
            if state.windows.prompting() || (action == "save" && !state.protected()) {
                return;
            }
            if show(a).is_ok() {
                state.windows.menu_action(action);
            }
        }
        _ => {}
    });
    Ok(())
}
