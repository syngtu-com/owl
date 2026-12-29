//! 所有业务确认只由宿主发起和接收原生按钮结果。@author Andersen
use super::*;
use owl_app::palette::{AMBER, NIGHT, OCEAN, Palette, SNOW, VIOLET};
use store::layout::{Appearance, Skin};

/// 与前端系统、预设和自定义分支保持一致。没有自定义值时沿用夜枭黑。
fn palette(a: Appearance) -> Option<Palette> {
    Some(match a.skin {
        Skin::System => return None,
        Skin::Snow => SNOW,
        Skin::Night => NIGHT,
        Skin::Violet => VIOLET,
        Skin::Ocean => OCEAN,
        Skin::Amber => AMBER,
        Skin::Custom => a.custom.map(Palette::custom).unwrap_or(NIGHT),
    })
}

/// 只缓存已保存的外观。弹窗可能从持有业务锁的操作中发出，不能重入数据库。
pub(super) fn sync(app: &AppHandle, s: &Session, a: Appearance) {
    {
        let mut last = s.dialog_skin.lock().unwrap();
        if last.is_some_and(|old| old.skin == a.skin && old.custom == a.custom) {
            return;
        }
        *last = Some(a);
    }
    app.set_theme(palette(a).map(|p| {
        if p.dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        }
    }));
}

#[cfg(windows)]
mod win;

/// 原生取消与授权失败分别处理，Display 仅用于兼容旧命令。
#[derive(Debug)]
pub(super) struct Cancelled;
impl std::fmt::Display for Cancelled {
    /// 保持尚未迁移的错误展示和日志行为。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("操作已取消")
    }
}
impl std::error::Error for Cancelled {}

/// 文案来自具体业务操作，绝不接收 WebView 指定的按钮和批准结果。
pub(super) async fn confirm(
    app: &AppHandle,
    lang: i18n::Locale,
    title: &str,
    text: String,
    accept: &str,
    danger: bool,
) -> Result<()> {
    ensure!(
        show(
            app,
            title,
            text,
            (accept, None, lang.dialog_cancel()),
            danger
        )
        .await?
            == Some(0),
        Cancelled
    );
    Ok(())
}

/// 同一弹窗的标题、后果和按钮全部来自创建时的语言快照，关闭或取消绝不删除。
pub(super) async fn confirm_task_delete(app: &AppHandle, lang: i18n::Locale) -> Result<()> {
    destructive(
        app,
        lang,
        lang.task_delete_title(),
        lang.task_delete_body().into(),
        lang.task_delete_action(),
    )
    .await
}
/// 常规确认与危险操作共用相同的取消语义。
pub(super) async fn require(
    app: &AppHandle,
    lang: i18n::Locale,
    title: &str,
    text: String,
    accept: &str,
) -> Result<()> {
    confirm(app, lang, title, text, accept, false).await
}

pub(super) async fn destructive(
    app: &AppHandle,
    lang: i18n::Locale,
    title: &str,
    text: String,
    accept: &str,
) -> Result<()> {
    confirm(app, lang, title, text, accept, true).await
}

/// 临时许可和单次许可只通过不同的原生按钮产生。
pub(super) async fn choose(
    app: &AppHandle,
    title: &str,
    text: String,
    buttons: (&str, Option<&str>, &str),
) -> Result<Option<usize>> {
    show(app, title, text, buttons, false).await
}

/// 原生回调未执行、窗口已关闭、投递失败时，释放登记并默认取消。
struct Completion {
    app: AppHandle,
    label: String,
    id: u64,
    answer: Option<usize>,
}
impl Drop for Completion {
    fn drop(&mut self) {
        self.app
            .state::<Session>()
            .windows
            .finish(&self.label, self.id, self.answer);
    }
}
impl Completion {
    fn complete(mut self, choice: Option<usize>) {
        self.answer = choice;
    }
}

/// 系统模式每次按发起窗口的外观取色。危险动作还需文字明确其后果。
async fn show(
    app: &AppHandle,
    title: &str,
    text: String,
    buttons: (&str, Option<&str>, &str),
    danger: bool,
) -> Result<Option<usize>> {
    let label = windows::ORIGIN
        .try_with(Clone::clone)
        .map_err(|_| anyhow::anyhow!("请在窗口内确认"))?;
    let parent = app.get_webview_window(&label).context("窗口已关闭")?;
    let session = app.state::<Session>();
    let saved = (*session.dialog_skin.lock().unwrap()).and_then(palette);
    let colors = saved.unwrap_or_else(|| {
        if matches!(parent.theme(), Ok(tauri::Theme::Dark)) {
            NIGHT
        } else {
            SNOW
        }
    });
    let title = title.replace('\0', "�");
    let text = text.replace('\0', "�");
    let labels = [Some(buttons.0), buttons.1, Some(buttons.2)]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let (id, rx) = session.windows.begin(&label)?;
    let done = Completion {
        app: app.clone(),
        label: label.clone(),
        id,
        answer: None,
    };
    app.run_on_main_thread(move || {
        if !done
            .app
            .state::<Session>()
            .windows
            .current(&done.label, done.id)
        {
            return;
        }
        let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
        #[cfg(target_os = "macos")]
        if let Ok(handle) = parent.ns_window() {
            let colors = owl_platform::mac_alert::Colors {
                dark: colors.dark,
                accent: if danger { colors.error } else { colors.accent },
                page: colors.page,
                danger,
            };
            // SAFETY: 句柄只在主线程从发起窗口取得，调用期间保留父窗口。
            unsafe {
                owl_platform::mac_alert::present(
                    handle,
                    colors,
                    &title,
                    &text,
                    &labels,
                    move |choice| done.complete(choice),
                )
            };
        }
        #[cfg(windows)]
        if let Ok(hwnd) = parent.hwnd() {
            // SAFETY: 只使用当前 UI 线程上的宿主窗口句柄，模态循环结束前所有引用保持有效。
            let result = unsafe { win::present(hwnd.0, &title, &text, &labels, colors, danger) };
            done.complete(result);
        }
    })?;
    let answer = rx.await.unwrap_or(None);
    ensure!(app.get_webview_window(&label).is_some(), "窗口已关闭");
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 跟随系统时必须能解除之前固定的颜色，自定义模式复用页面的对比度计算。
    #[test]
    fn native_palette_tracks_saved_appearance() {
        let mut a = Appearance {
            skin: Skin::System,
            ..Default::default()
        };
        assert!(palette(a).is_none());
        for (skin, expected) in [
            (Skin::Night, NIGHT),
            (Skin::Ocean, OCEAN),
            (Skin::Amber, AMBER),
            (Skin::Violet, VIOLET),
            (Skin::Snow, SNOW),
            (Skin::Custom, NIGHT),
        ] {
            a.skin = skin;
            let p = palette(a).unwrap();
            assert_eq!(
                (p.dark, p.page, p.accent),
                (expected.dark, expected.page, expected.accent)
            );
        }
        for colors in [SNOW.editable(), VIOLET.editable()] {
            a.custom = Some(colors);
            let p = palette(a).unwrap();
            let expected = Palette::custom(colors);
            assert_eq!(
                (p.dark, p.page, p.accent),
                (expected.dark, expected.page, expected.accent)
            );
        }
    }
}
