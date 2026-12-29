//! macOS 菜单使用系统编辑命令，业务操作只交给主窗口。@author Andersen
use super::*;
use tauri::menu::{PredefinedMenuItem as Native, Submenu};

/// 退出走与托盘相同的保护流程。编辑操作由当前第一响应者处理。
pub(super) fn install(app: &AppHandle) -> tauri::Result<()> {
    refresh(app, app.state::<Session>().language.snapshot().locale)?;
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

/// 替换菜单内容时不再注册回调，保留原生命令、窗口角色和所有快捷键。
pub(super) fn refresh(app: &AppHandle, lang: i18n::Locale) -> tauri::Result<()> {
    let name = Product::CURRENT.name;
    let item = |id: &'static str, title: &str, key| MenuItem::with_id(app, id, title, true, key);
    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &item("owl.about", &lang.menu_about(name), None)?,
            &Native::separator(app)?,
            &item(
                "owl.settings",
                lang.menu_settings(),
                Some("CmdOrCtrl+Comma"),
            )?,
            &Native::separator(app)?,
            &Native::services(app, Some(lang.menu_services()))?,
            &Native::separator(app)?,
            &Native::hide(app, Some(&lang.menu_hide(name)))?,
            &Native::hide_others(app, Some(lang.menu_hide_others()))?,
            &Native::show_all(app, Some(lang.menu_show_all()))?,
            &Native::separator(app)?,
            &item("owl.quit", &lang.menu_quit(name), Some("CmdOrCtrl+Q"))?,
        ],
    )?;
    let mail = Submenu::with_items(
        app,
        lang.menu_mail(),
        true,
        &[
            &item("owl.compose", lang.menu_compose(), Some("CmdOrCtrl+N"))?,
            &item("owl.save", lang.menu_save(), Some("CmdOrCtrl+S"))?,
            &Native::separator(app)?,
            &item("owl.search", lang.menu_search(), Some("CmdOrCtrl+K"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        lang.menu_edit(),
        true,
        &[
            &Native::undo(app, Some(lang.menu_undo()))?,
            &Native::redo(app, Some(lang.menu_redo()))?,
            &Native::separator(app)?,
            &Native::cut(app, Some(lang.menu_cut()))?,
            &Native::copy(app, Some(lang.menu_copy()))?,
            &Native::paste(app, Some(lang.menu_paste()))?,
            &Native::select_all(app, Some(lang.menu_select_all()))?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        lang.menu_view(),
        true,
        &[&Native::fullscreen(app, Some(lang.menu_fullscreen()))?],
    )?;
    let windows = Submenu::with_items(
        app,
        lang.menu_window(),
        true,
        &[
            &Native::minimize(app, Some(lang.menu_minimize()))?,
            &Native::maximize(app, Some(lang.menu_zoom()))?,
            &Native::close_window(app, Some(lang.menu_close()))?,
        ],
    )?;
    app.set_menu(Menu::with_items(
        app,
        &[&app_menu, &mail, &edit, &view, &windows],
    )?)?;
    windows.set_as_windows_menu_for_nsapp()?;
    Ok(())
}
