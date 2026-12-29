//! 原生 WebView 验收。独立临时库、假邮箱，无凭据且禁止真实模型。
//! @author Andersen
#[cfg(windows)]
#[path = "verify/browser.rs"]
mod browser;
#[path = "verify/native.rs"]
mod native;
#[path = "verify/other.rs"]
mod other;
#[path = "verify/services.rs"]
mod services;
use anyhow::{Context, Result, ensure};
use owl_app::{
    Application, Product, ai,
    assistant::AssistantService,
    capabilities::Local,
    model::{Account, Mail, Profiles, reading::WebDocument},
};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
/// 外部服务不可用于离线验收。
struct Offline;
impl ai::Backend for Offline {
    fn models(&self, config: ai::Config, key: Option<String>) -> ai::ModelsFuture {
        assert!(key.is_none() && config.secret.is_none());
        assert!(config.endpoint.starts_with("http://127.0.0.1:"));
        Box::pin(async { Ok(vec!["offline-demo".into(), "offline-review".into()]) })
    }
    fn execute(&self, input: ai::Input, key: Option<String>) -> ai::ResponseFuture {
        assert!(key.is_none());
        Box::pin(async move {
            let result = match input.kind {
                ai::Kind::Test => Ok("OK".into()),
                ai::Kind::Chat => {
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    input
                        .recheck
                        .expect("缺少按需授权")
                        .send(tx)
                        .expect("授权通道关闭");
                    assert_eq!(rx.await, Ok(true));
                    Ok("QA on demand".to_string())
                }
                ai::Kind::TranslateMail => {
                    let data = input.body.to_string();
                    if data.contains("第1段")
                        && data.contains("第2段")
                        && std::env::args().any(|s| s == "--reader-ui")
                    {
                        Ok((1..=32)
                            .map(|i| format!("[[{i}]] translated-{i}"))
                            .collect::<Vec<_>>()
                            .join("\n"))
                    } else if data.contains("第1段") {
                        assert!(
                            !data.contains("第2段")
                                && !data.contains("第33段")
                                && !data.contains("translated-")
                        );
                        Ok("[[1]] revised-first".to_string())
                    } else {
                        assert!(data.contains("第33段"));
                        Ok("[[1]] translated-33\n[[2]] translated-34".to_string())
                    }
                }
                ai::Kind::Prioritize => Ok(r#"{"quadrant":"Q1"}"#.to_string()),
                ai::Kind::AutoTasks => {
                    Ok(r#"{"tasks":[{"title":"QA task","quadrant":"Q2"}]}"#.to_string())
                }
                ai::Kind::Weekly => Ok("## QA report\n\nOffline report body".into()),
                _ => panic!("禁止其他模型调用"),
            };
            ai::Outcome {
                result,
                logs: vec![],
            }
        })
    }
}
/// 单个界面断言等待至多约十秒，记录操作名，不输出正文。
fn check(app: &AppHandle, label: &str, script: &str) -> Result<()> {
    check_until(app, label, script, None)
}
/// 托盘恢复时原生建窗与页面就绪共用一次限时，不让慢回调掩盖超时。
fn check_until(
    app: &AppHandle,
    label: &str,
    script: &str,
    deadline: Option<Instant>,
) -> Result<()> {
    let remaining = |limit: Duration| {
        deadline.map_or(limit, |t| {
            limit.min(t.saturating_duration_since(Instant::now()))
        })
    };
    let window = if label.starts_with("floating-") {
        "assistant"
    } else {
        "main"
    };
    for _ in 0..80 {
        if deadline.is_some_and(|t| Instant::now() >= t) {
            break;
        }
        let (tx, rx) = mpsc::channel();
        if let Some(w) = app.get_webview_window(window) {
            w.eval_with_callback(
                format!("(()=>{{try{{{script}}}catch{{return false}}}})()"),
                move |v| {
                    let _ = tx.send(v);
                },
            )?;
            if rx
                .recv_timeout(remaining(Duration::from_secs(2)))
                .as_deref()
                == Ok("true")
                && deadline.is_none_or(|t| Instant::now() <= t)
            {
                println!("PASS {label}");
                return Ok(());
            }
        }
        thread::sleep(remaining(Duration::from_millis(125)))
    }
    if let Some(w) = app.get_webview_window(window) {
        let (tx, rx) = mpsc::channel();
        w.eval_with_callback("JSON.stringify({ready:document.readyState,focused:document.hasFocus(),active:document.activeElement?.tagName,field:document.activeElement?.getAttribute('type'),panel:document.querySelector('.ai-tabs [aria-pressed=true]')?.dataset.panel,historyInput:!!document.querySelector('.assistant input[type=search]'),disabled:document.querySelector('.ai-tabs [data-panel=chat]')?.disabled,mounted:!!document.querySelector('#app[data-v-app]'),rows:document.querySelectorAll('.list .row').length,section:document.querySelector('[data-section].active')?.dataset.section,heading:document.querySelectorAll('.settings h3').length,alert:document.querySelector('[role=alert]')?.innerText.slice(0,100)})",move |v|{let _=tx.send(v);})?;
        eprintln!("UI {:?}", rx.recv_timeout(Duration::from_secs(2)));
    } else {
        eprintln!("UI {window} 未登记");
    }
    anyhow::bail!("超时 {label}")
}
/// 主线程只发一次恢复请求，区分请求未送达、原生建窗失败和 WebView 首屏超时。
fn restore_main(app: &AppHandle, label: &str, script: &str) -> Result<()> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(10);
    let handle = app.clone();
    let (tx, rx) = mpsc::channel();
    #[cfg(windows)]
    let previous = browser::take_previous();
    app.run_on_main_thread(move || {
        println!("METRIC restore_dispatch_ms={}", start.elapsed().as_millis());
        #[cfg(windows)]
        let result = browser::measure(previous, || owl_tauri::show(&handle));
        #[cfg(not(windows))]
        let result = owl_tauri::show(&handle);
        let _ = tx.send(result);
    })?;
    let result = rx
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|error| {
            anyhow::anyhow!(
                "{label} 原生恢复未完成，已登记 {}，{error}",
                app.get_webview_window("main").is_some()
            )
        })?;
    #[cfg(windows)]
    let (result, timing) = result;
    result.map_err(|error| anyhow::anyhow!("{label} 原生恢复失败，{error:#}"))?;
    let native_ms = start.elapsed().as_millis();
    ensure!(
        app.get_webview_window("main").is_some(),
        "{label} 原生恢复未登记窗口"
    );
    check_until(app, label, script, Some(deadline))?;
    println!(
        "METRIC restore={label} native_ms={native_ms} ready_ms={}",
        start.elapsed().as_millis()
    );
    #[cfg(windows)]
    browser::observe(app, label, Some(timing));
    Ok(())
}
/// 读取真实系统状态，不能只用页面图标判断最大化和最小化。
#[cfg(windows)]
fn wait_window(w: &tauri::WebviewWindow, maximized: bool, minimized: bool) -> Result<()> {
    for _ in 0..60 {
        if w.is_minimized()? == minimized && (minimized || w.is_maximized()? == maximized) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(80));
    }
    anyhow::bail!("窗口状态未更新")
}
/// 同一条标题栏容纳业务控件和系统按钮，核对宿主动作、搜索焦点和设置关闭。
#[cfg(windows)]
fn windows_title(a: &AppHandle) -> Result<()> {
    let main = a.get_webview_window("main").context("缺少窗口")?;
    ensure!(!main.is_decorated()?);
    check(
        a,
        "win-single-title",
        "return document.querySelectorAll('.top.windows .caption button').length===3",
    )?;
    check(
        a,
        "win-search",
        "const e=document.querySelector('.top .search input');e.focus();return document.activeElement===e",
    )?;
    check(
        a,
        "win-settings",
        "document.querySelector('.top > button .lucide-settings').parentElement.click();return true",
    )?;
    check(
        a,
        "win-close-settings",
        "if(!document.querySelector('.settings-frame')||document.querySelectorAll('.caption button').length!==3)return false;document.querySelector('.settings-frame .tools button').click();return true",
    )?;
    check(
        a,
        "win-maximize",
        "document.querySelector('[data-caption=toggle]').click();return true",
    )?;
    wait_window(&main, true, false)?;
    check(
        a,
        "win-double-click",
        "if(document.querySelector('[data-caption=toggle]').title!=='还原')return false;document.querySelector('.top>.grow').dispatchEvent(new MouseEvent('dblclick',{bubbles:true,button:0}));return true",
    )?;
    wait_window(&main, false, false)?;
    check(
        a,
        "win-minimize",
        "document.querySelector('[data-caption=minimize]').click();return true",
    )?;
    wait_window(&main, false, true)?;
    main.unminimize()?;
    main.set_focus()?;
    wait_window(&main, false, false)?;
    println!("PASS win-unminimize");
    // 走实际 WebView2 和窗口管理器。合并的前两个坐标也应产生位移。
    thread::sleep(Duration::from_millis(250));
    let origin = main.outer_position()?;
    let size = main.outer_size()?;
    // WebView2 的不可见调整边框也占外框宽度。向空间较大的一边拖动，核对取整后的实际位移。
    let monitor = main.current_monitor()?.context("未找到窗口所在的屏幕")?;
    let area = monitor.work_area();
    let left = origin.x - area.position.x;
    let right = area.size.width as i32 - size.width as i32 - left;
    let sign = if right >= left { 1 } else { -1 };
    let space = left.max(right);
    ensure!(space > 0, "窗口外框没有可用的拖动空间");
    let expected = sign * ((27. * main.scale_factor()?).round() as i32).min(space);
    check(
        a,
        "win-drag-input",
        &format!(
            "const el=document.querySelector('.top>.grow');for(const [type,x] of [['mousedown',130],['mousemove',{x}],['mouseup',{x}]])el.dispatchEvent(new MouseEvent(type,{{bubbles:true,button:0,buttons:type==='mouseup'?0:1,clientX:x,clientY:12}}));return true",
            x = 130 + sign * 27,
        ),
    )?;
    for _ in 0..40 {
        if main.outer_position()?.x != origin.x {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let delta = main.outer_position()?.x - origin.x;
    println!("METRIC drag_expected={expected} drag_actual={delta}");
    ensure!(
        delta != 0
            && delta.abs_diff(expected) <= 1
            && main.outer_size()? == size
            && !main.is_maximized()?,
        "标题栏拖动位移或窗口大小不符"
    );
    println!("PASS win-drag-position");
    // 手动验收模式只等待系统位置改变，不模拟输入；默认回归无需人工操作。
    if std::env::args().any(|arg| arg == "--inspect-title") {
        thread::sleep(Duration::from_millis(500));
        let before = main.outer_position()?;
        let size = main.outer_size()?;
        let mut moved = false;
        println!("WINDOW waiting");
        for _ in 0..600 {
            thread::sleep(Duration::from_millis(100));
            if main.is_maximized()? || main.is_minimized()? || main.outer_size()? != size {
                continue;
            }
            let now = main.outer_position()?;
            if before.x.abs_diff(now.x) > 10 || before.y.abs_diff(now.y) > 10 {
                moved = true;
                println!("WINDOW normal-position-changed");
                thread::sleep(Duration::from_secs(2));
                break;
            }
        }
        ensure!(moved, "未检测到非最大化窗口的实际拖动");
    }
    Ok(())
}
/// Windows 测试实际点击自定义关闭键，macOS 走系统关闭事件。
fn click_close(a: &AppHandle, w: &tauri::WebviewWindow, label: &str) -> Result<()> {
    if cfg!(windows) {
        // 销毁 WebView 会取消尚未送达的 JS 回执。只轮询按钮就绪，再发出唯一一次点击。
        // 由调用处核对宿主销毁、后台资源，或草稿和规则保护提示，不以点击回执判定成功。
        check(
            a,
            &format!("{label}-ready"),
            "return !!document.querySelector('[data-caption=close]:enabled')",
        )?;
        w.eval("document.querySelector('[data-caption=close]').click()")?;
    } else {
        w.close()?;
    }
    Ok(())
}
/// 主窗口只能由内部面板滚动，滚轮到顶和程序滚动都不应推走标题栏。
fn fixed_shell(a: &AppHandle) -> Result<()> {
    check(
        a,
        "fixed-window-shell",
        r#"
      window.scrollTo(0, 9999);
      return window.scrollY===0 && getComputedStyle(document.documentElement).overscrollBehaviorY==='none'
        && document.querySelector('.top').getBoundingClientRect().top===0
        && Math.abs(document.querySelector('footer.bar').getBoundingClientRect().bottom-innerHeight)<1;
    "#,
    )
}

/// 使用 v1.0.6 写出的离线库核对跨版本 UI，旧库本身始终不改写。
fn legacy_ui(a: &AppHandle, db: &owl_app::store::Store) -> Result<()> {
    fixed_shell(a)?;
    for (name, script) in [
        (
            "legacy-inbox",
            "const r=document.querySelector('.list .row'); if(!r?.innerText.includes('旧版'))return false;r.click();return true",
        ),
        (
            "legacy-read",
            "if(!document.querySelector('.reader')?.innerText.includes('测试消息'))return false;document.querySelector('[data-folder=Drafts]').click();return true",
        ),
        (
            "legacy-draft",
            "if(!document.querySelector('.list .row')?.innerText.includes('未完成'))return false;document.querySelector('.top > button .lucide-settings').parentElement.click();return true",
        ),
        (
            "legacy-settings",
            "document.querySelector('[data-section=accounts]').click();return true",
        ),
        (
            "legacy-account",
            "if(!document.querySelector('.settings')?.innerText.includes('work@example.com'))return false;document.querySelector('[data-section=ai]').click();return true",
        ),
        (
            "legacy-models",
            "const keys=document.querySelectorAll('.key-row');if(keys.length!==2||!Array.from(keys).some(e=>e.innerText.includes('工作')))return false;document.querySelector('[data-subpage=usage]').click();return true",
        ),
        (
            "legacy-usage",
            "if(document.querySelector('[data-total-tokens]')?.innerText.trim()!=='209')return false;document.querySelector('[data-subpage=calls]').click();return true",
        ),
        (
            "legacy-calls",
            "const rows=document.querySelectorAll('.activity .call-row');if(rows.length!==2)return false;const q=document.querySelector('.activity input');q.value='DeepSeek';q.dispatchEvent(new Event('input'));return true",
        ),
        (
            "legacy-call-detail",
            "if(document.querySelectorAll('.activity .call-row').length!==1||!document.querySelector('.call-row .trace')?.innerText.includes('513'))return false;document.querySelector('[data-subpage=translation]').click();return true",
        ),
        (
            "legacy-terms",
            "if(document.querySelector('#glossary')?.value!=='工单中心=Support Center')return false;document.querySelector('[data-section=activity]').click();return true",
        ),
        (
            "legacy-activity",
            "if(!document.querySelector('.activity [data-activity=logs]'))return false;document.querySelector('.settings-frame .tools button').click();return true",
        ),
        (
            "legacy-reports",
            "document.querySelector('[data-folder=Reports]').click();return true",
        ),
        (
            "legacy-report-data",
            "const rows=document.querySelectorAll('.report-card');if(rows.length!==2)return false;rows[0].querySelector('button').click();return true",
        ),
        (
            "legacy-report-detail",
            "return !!document.querySelector('.report-detail')?.innerText.includes('旧版摘要')",
        ),
    ] {
        check(a, name, script)?;
    }
    let (settings, stats) = db.ai_preferences().blocking_recv()??;
    ensure!(settings.keys.len() == 2 && stats.tokens() == 209 && stats.logs.len() == 2);
    ensure!(settings.translation.terms == "工单中心=Support Center");
    ensure!(db.results(None).blocking_recv()??.len() == 2);
    println!("PASS legacy-readback");
    Ok(())
}
/// 对照原生窗口、屏幕工作区的物理像素和 WebView 的实际缩放，禁止以网页缩放替代系统 DPI。
fn native_geometry(w: &tauri::WebviewWindow, stage: &str) -> Result<()> {
    let m = w.current_monitor()?.context("未找到窗口所在的屏幕")?;
    let area = m.work_area();
    let origin = w.outer_position()?;
    let client = w.inner_position()?;
    let outer = w.outer_size()?;
    let inner = w.inner_size()?;
    let scale = w.scale_factor()?;
    let (tx, rx) = mpsc::channel();
    w.eval_with_callback("window.devicePixelRatio", move |value| {
        let _ = tx.send(value);
    })?;
    let dpr: f64 = rx.recv_timeout(Duration::from_secs(3))?.parse()?;
    println!(
        "METRIC native_scale={scale} physical={}x{} stage={stage} dpr={dpr} work_area={},{},{}x{} outer={},{},{}x{} client_origin={},{}",
        inner.width,
        inner.height,
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
        origin.x,
        origin.y,
        outer.width,
        outer.height,
        client.x,
        client.y
    );
    ensure!(
        (scale - dpr).abs() < 0.01 && (scale - m.scale_factor()).abs() < 0.01,
        "WebView、窗口与屏幕缩放不一致"
    );
    if let Some(value) =
        std::env::args().find_map(|s| s.strip_prefix("--expect-scale=").map(str::to_owned))
    {
        let expected = value.parse::<f64>()?;
        ensure!(
            (scale - expected).abs() < 0.01,
            "系统缩放应为 {expected}，实际为 {scale}"
        );
    }
    // 逻辑像素转为物理像素时允许两侧各有一次取整，不能按原点为零假设副屏位置。
    // Windows 的不可见阴影边框可以超出，标题栏和正文必须完整可见。
    let left = i64::from(client.x) - i64::from(area.position.x);
    let top = i64::from(client.y) - i64::from(area.position.y);
    ensure!(
        left >= -2
            && top >= -2
            && left + i64::from(inner.width) <= i64::from(area.size.width) + 2
            && top + i64::from(inner.height) <= i64::from(area.size.height) + 2,
        "窗口超出当前屏幕工作区 {stage}"
    );
    Ok(())
}
/// 检查标题栏、搜索和窗口按钮的实际命中位置。只在收件箱中运行。
fn viewport_controls(a: &AppHandle, stage: &str, width: f64, height: f64) -> Result<()> {
    check(
        a,
        &format!("viewport-{stage}"),
        &format!(
            r#"
          if(Math.abs(innerWidth-{width})>2||Math.abs(innerHeight-{height})>2)return false;
          if(!document.querySelector('.top .brand')?.naturalWidth)return false;
          const controls = [...document.querySelectorAll('.top > button, .top .caption button, .top summary')];
          if(document.querySelector('.top.windows') && document.querySelectorAll('.caption button').length!==3)return false;
          controls.push(...['.top .search input','.mailbox-switch .account','.list .row'].map(s=>document.querySelector(s)));
          return controls.every(el=>{{
            const r=el.getBoundingClientRect();
            return r.width>1&&r.height>1&&r.left>=-1&&r.right<=innerWidth+1&&r.top>=0&&r.bottom<=innerHeight+1
              &&el.contains(document.elementFromPoint(r.left+r.width/2,r.top+r.height/2));
          }}) && document.querySelector('.list > .scroll').clientHeight>0;"#
        ),
    )?;
    fixed_shell(a)
}
/// 在系统当前 DPI 下调整实际的测试窗口。小屏也必须检查原始尺寸，避免所有档位被跳过。
fn verify_viewports(a: &AppHandle) -> Result<()> {
    let w = a.get_webview_window("main").context("缺少测试窗口")?;
    let original = w.inner_size()?;
    let scale = w.scale_factor()?;
    let width = original.width as f64 / scale;
    let height = original.height as f64 / scale;
    native_geometry(&w, "startup")?;
    viewport_controls(a, "startup", width, height)?;
    for (x, y) in [(800., 500.), (1024., 600.), (1280., 720.)] {
        if x > width + 0.5 || y > height + 0.5 {
            println!("SKIP viewport-{x}-{y} 工作区不足");
            continue;
        }
        w.set_size(tauri::LogicalSize::new(x, y))?;
        viewport_controls(a, &format!("{x}-{y}"), x, y)?;
    }
    w.set_size(original)?;
    viewport_controls(a, "restored", width, height)?;
    native_geometry(&w, "resized")
}
/// 每个实际缩放档位的短回归。只操作离线临时窗口，不改系统显示设置。
fn verify_dpi(a: &AppHandle) -> Result<()> {
    #[cfg(windows)]
    windows_title(a)?;
    check(
        a,
        "dpi-open-ai",
        "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
    )?;
    check(
        a,
        "dpi-ai-controls",
        r#"
        const items = document.querySelectorAll('.assistant .ai-tabs button,.assistant .ask-form button,.assistant .ask-form input');
        return items.length>=5&&Array.from(items).every(b=>{
            const r=b.getBoundingClientRect();
            return b.contains(document.elementFromPoint(r.left+r.width/2,r.top+r.height/2));
        })"#,
    )?;
    check(
        a,
        "dpi-close-ai",
        "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
    )?;
    check(
        a,
        "dpi-settings",
        "if(document.querySelector('.work-area>.assistant'))return false;document.querySelector('[data-settings-button]').click();return true",
    )?;
    check(
        a,
        "dpi-open-settings-ai",
        "document.querySelector('[data-section=ai]').click();return true",
    )?;
    check(
        a,
        "dpi-translation",
        r#"
        const button=document.querySelector('button[data-subpage=translation]');
        const r=button.getBoundingClientRect();
        if(!button.contains(document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)))return false;
        button.click();return true"#,
    )?;
    check(
        a,
        "dpi-translation-active",
        "if(!document.querySelector('#glossary'))return false;document.querySelector('.settings-frame > .tools button').click();return true",
    )?;
    let w = a.get_webview_window("main").context("缺少测试窗口")?;
    let size = w.inner_size()?;
    let pos = w.outer_position()?;
    let scale = w.scale_factor()?;
    viewport_controls(
        a,
        "before-tray",
        size.width as f64 / scale,
        size.height as f64 / scale,
    )?;
    native_geometry(&w, "before-tray")?;
    click_close(a, &w, "win-dpi-close")?;
    drop(w);
    thread::sleep(Duration::from_secs(2));
    #[cfg(debug_assertions)]
    owl_tauri::verify_idle(a)?;
    restore_main(
        a,
        "dpi-restore",
        "return !!document.querySelector('.list .row')&&!document.querySelector('[role=alert]')",
    )?;
    viewport_controls(
        a,
        "after-tray",
        size.width as f64 / scale,
        size.height as f64 / scale,
    )?;
    let w = a.get_webview_window("main").context("未恢复测试窗口")?;
    native_geometry(&w, "after-tray")?;
    let restored = w.outer_position()?;
    ensure!(
        restored.x.abs_diff(pos.x) <= 2 && restored.y.abs_diff(pos.y) <= 2,
        "托盘还原后窗口位置漂移"
    );
    println!("PASS complete");
    Ok(())
}
/// 在两种原生 WebView 中核对主视图、局部选择、统计结果和单邮箱回退。
fn verify_mailbox_scope(a: &AppHandle) -> Result<()> {
    for (label, step) in [
        (
            "all",
            "if(!trigger.textContent.includes('全部邮箱（3）'))return false; q('[data-folder=Security]').click();return true",
        ),
        (
            "stats",
            "if(filter?.options.length!==4 || filter.options[0].text!=='全部邮箱（3）')return false;q('[data-security=stats]').click();return true",
        ),
        (
            "enabled",
            "if(count!=='3')return false;trigger.click();return true",
        ),
        (
            "subset",
            "if(ticks.length!==3)return false;ticks[2].click();return true",
        ),
        (
            "subset-count",
            "if(count!=='2'||filter?.options.length!==3||filter.options[0].text!=='已选邮箱（2）')return false;trigger.click();return true",
        ),
        (
            "local",
            "filter.selectedIndex=1;filter.dispatchEvent(new Event('change',{bubbles:true}));return true",
        ),
        (
            "local-count",
            "if(count!=='1'||!trigger.textContent.includes('已选邮箱（2）'))return false;trigger.click();return true",
        ),
        ("single", "ticks[1].click();return true"),
        (
            "address",
            "if(filter||q('.scope-address .ellipsis')?.textContent.trim()!=='work@example.com'||count!=='1'||!ticks[0].disabled)return false;ticks[1].click();return true",
        ),
        (
            "restore",
            "if(filter?.value!==''||count!=='2')return false;q('.mailbox-switch .popover > button').click();return true",
        ),
        (
            "restored-all",
            "return count==='3'&&filter?.value===''&&filter.options.length===4&&filter.options[0].text==='全部邮箱（3）'",
        ),
    ] {
        check(
            a,
            &format!("mailbox-{label}"),
            &format!(
                "const q=s=>document.querySelector(s),trigger=q('.mailbox-switch .account'),ticks=document.querySelectorAll('.mailbox-rows input'),filter=q('.security-filters select'),count=q('.metrics strong')?.textContent.trim();{step}"
            ),
        )?;
    }
    Ok(())
}

/// 在独立测试库中通过真实菜单排序，核对界面、已读状态、磁盘及托盘恢复。
fn verify_mail_sort(a: &AppHandle, db: &owl_app::store::Store, profiles: Profiles) -> Result<()> {
    use owl_app::store::layout::MailSort;
    let rows = "Array.from(document.querySelectorAll('.list .row .subject'),e=>e.title).join(',')";
    check(
        a,
        "sort-initial",
        &format!(
            "return !!document.querySelector('[data-mail-sort=newest]') && {rows}==='F,E,D,C,B,A'"
        ),
    )?;
    for (name, order) in [
        ("oldest", "A,B,C,D,E,F"),
        ("priority", "D,A,C,E,B,F"),
        ("newest", "F,E,D,C,B,A"),
        ("unread", "C,A,F,E,D,B"),
    ] {
        check(
            a,
            "sort-menu",
            "document.querySelector('[data-mail-sort]').click();return true",
        )?;
        check(
            a,
            name,
            &format!(
                "if(document.querySelectorAll('[data-sort-option][aria-checked=true]').length!==1)return false;document.querySelector('[data-sort-option={name}]').click();return true"
            ),
        )?;
        check(
            a,
            "sort-order",
            &format!(
                "return !!document.querySelector('[data-mail-sort={name}]') && {rows}==='{order}'"
            ),
        )?;
    }
    ensure!(
        db.visible(profiles.clone())
            .blocking_recv()??
            .iter()
            .filter(|m| m.unread)
            .count()
            == 2
    );
    check(
        a,
        "sort-read-first",
        "document.querySelector('.list .row').click();return true",
    )?;
    check(
        a,
        "sort-unread-hold",
        &format!(
            "return !!document.querySelector('.reader') && !document.querySelector('.list .row').classList.contains('unread') && {rows}==='C,A,F,E,D,B'"
        ),
    )?;
    ensure!(db.mail_sort().blocking_recv()?? == MailSort::Unread);
    ensure!(
        db.visible(profiles)
            .blocking_recv()??
            .iter()
            .filter(|m| m.unread)
            .count()
            == 1
    );
    let w = a.get_webview_window("main").context("缺少测试窗口")?;
    click_close(a, &w, "sort-tray")?;
    drop(w);
    thread::sleep(Duration::from_secs(2));
    #[cfg(debug_assertions)]
    owl_tauri::verify_idle(a)?;
    restore_main(
        a,
        "sort-restored",
        &format!(
            "return !!document.querySelector('[data-mail-sort=unread]') && {rows}==='A,F,E,D,C,B'"
        ),
    )?;
    println!("PASS complete");
    Ok(())
}

/// 与外部副作用隔离，逐项验证真实宿主回执。测试工具没有代替用户批准的产品接口。
#[cfg(debug_assertions)]
fn external_prompts(a: &AppHandle) -> Result<()> {
    for (id, upgrade, primary) in [
        ("jobs647", true, "下载并安装"),
        ("svc05", false, "更新授权"),
    ] {
        for button in ["取消", primary] {
            let handle = a.clone();
            let (tx, rx) = mpsc::channel();
            tauri::async_runtime::spawn(async move {
                let _ = tx.send(owl_tauri::verify_external_prompt(&handle, upgrade).await);
            });
            native::expect(a, &format!("{id}-{button}"), button, primary)?;
            let result = rx.recv_timeout(Duration::from_secs(4))?;
            if button == primary {
                result?;
            } else {
                ensure!(result.unwrap_err().to_string() == "操作已取消");
            }
            println!("PASS {id}-{button}-response");
        }
    }
    Ok(())
}
/// 在验收临时库写线程持有事务时关闭窗口。完成前不允许第二次点击，也不占用 UI 线程。
struct SlowPreference(mpsc::Sender<()>, mpsc::Receiver<()>);
impl serde::Serialize for SlowPreference {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let _ = self.0.send(());
        let _ = self.1.recv_timeout(Duration::from_secs(6));
        s.serialize_bool(true)
    }
}

/// 每轮分别核对原生销毁、通道与阅读快照回收、后台同步、窗口恢复。
fn tray_pressure(a: &AppHandle, db: &owl_app::store::Store) -> Result<()> {
    for round in 0..12 {
        let w = a.get_webview_window("main").context("主窗口未创建")?;
        let (started, ready) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let blocked = round % 3 == 0;
        let write = if blocked {
            let reply = db.save_preference("verify_queue", SlowPreference(started, gate));
            ready.recv_timeout(Duration::from_secs(3))?;
            Some(reply)
        } else {
            None
        };
        let start = Instant::now();
        click_close(a, &w, "tray-pressure")?;
        drop(w);
        while !a.webview_windows().is_empty() && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        let removed = a.webview_windows().is_empty();
        let elapsed = start.elapsed();
        println!(
            "METRIC pressure={round} blocked={blocked} close_ms={} removed={removed}",
            elapsed.as_millis()
        );
        let _ = resume.send(());
        ensure!(
            removed && elapsed < Duration::from_secs(2),
            "写入排队时窗口未在两秒内释放"
        );
        #[cfg(debug_assertions)]
        {
            while !owl_tauri::verify_released(a) && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(5));
            }
            let released = start.elapsed();
            ensure!(released < Duration::from_secs(2), "窗口注销后资源仍未释放");
            println!(
                "METRIC pressure={round} released_ms={}",
                released.as_millis()
            );
        }
        if let Some(rx) = write {
            rx.blocking_recv()??;
        }
        #[cfg(debug_assertions)]
        owl_tauri::verify_idle(a)?;
        restore_main(
            a,
            "tray-pressure-restored",
            "return !!document.querySelector('.list .row')",
        )?;
    }
    println!("PASS tray-pressure");
    Ok(())
}
/// 从历史搜索框轻点回对话。只模拟一次按放，等待期间不重试手势。
fn assistant_tap(a: &AppHandle) -> Result<()> {
    check(
        a,
        "tap-history",
        "const b=document.querySelector('.ai-tabs [data-panel=history]');if(!b||b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "tap-chat",
        r#"const b=document.querySelector('.ai-tabs [data-panel=chat]');
        if(!b || b.disabled || !document.querySelector('.assistant input[type=search]:focus'))return false;
        const opts={pointerType:'mouse',isPrimary:true,pointerId:7,button:0,bubbles:true,cancelable:true};
        b.dispatchEvent(new PointerEvent('pointerdown',opts));
        b.dispatchEvent(new MouseEvent('mousedown',opts));
        b.dispatchEvent(new PointerEvent('pointerup',opts));
        return true"#,
    )?;
    check(
        a,
        "assistant-tap-selected",
        r#"return !!document.querySelector('.ai-tabs [data-panel=chat][aria-pressed=true]') && !document.querySelector('.assistant input[type=search]')"#,
    )?;
    // 用两个原生宿主核对取消后的迟到点击和输入边界，不能反复调度手势。
    check(
        a,
        "tap-cancel-and-late-click",
        r#"
        const b=document.querySelector('.ai-tabs [data-panel=tools]');
        if (!b || b.disabled) return false;
        const args={bubbles:true,cancelable:true,pointerType:'mouse',isPrimary:true,pointerId:12,button:0,detail:1};
        for (const type of ['pointerdown','pointercancel','pointerup']) b.dispatchEvent(new PointerEvent(type,args));
        b.dispatchEvent(new MouseEvent('click',args));
        return true"#,
    )?;
    check(
        a,
        "tap-cancel-preserves-chat",
        r#"
        const b=document.querySelector('.ai-tabs [data-panel=tools]');
        const input=document.querySelector('.top .search input');
        if (!b || !input || !document.querySelector('.ai-tabs [data-panel=chat][aria-pressed=true]')) return false;
        const init={bubbles:true,cancelable:true};
        const key=(el,k,opts={})=>el.dispatchEvent(new KeyboardEvent('keydown',{...init,key:k,...opts}));
        const mod=navigator.platform.includes('Mac') ? {metaKey:true} : {ctrlKey:true};
        return !key(b,'Enter',{repeat:true}) && key(b,'ArrowLeft',{isComposing:true}) &&
            !key(input,'r',mod) && key(input,'c',mod) &&
            input.dispatchEvent(new MouseEvent('contextmenu',init)) &&
            !b.dispatchEvent(new MouseEvent('contextmenu',init)) &&
            !b.dispatchEvent(new WheelEvent('wheel',{...init,ctrlKey:true})) &&
            b.dispatchEvent(new WheelEvent('wheel',init)) &&
            !b.dispatchEvent(new Event('drop',init))"#,
    )
}
/// 在独立临时库切换语言，检查两个真实窗口、菜单标题和持久化，不调用外部服务。
fn verify_language(a: &AppHandle, db: &owl_app::store::Store, owner: String) -> Result<()> {
    use owl_app::todo::{Change, Quadrant, Source, Todo};
    let original = db
        .message(owner.clone(), "probe".into())
        .blocking_recv()??
        .context("缺少本次临时库的原信")?;
    let mut task = Todo::new(Quadrant::Q2, Some(Source::of(&original)));
    task.title = "QA linked task".into();
    db.save_todos(Change {
        put: vec![task.clone()],
        ..Default::default()
    })
    .blocking_recv()??;
    let delete = serde_json::json!({"action":"delete","id":task.id});

    let prefs = owl_app::store::modules::ModulePreferences::new(db, "owl.language")?;
    check(
        a,
        "language-settings",
        "document.querySelector('[data-settings-button]').click();return true",
    )?;
    check(
        a,
        "language-appearance",
        "document.querySelector('[data-section=appearance]').click();return true",
    )?;
    check(
        a,
        "language-guide",
        "if(!document.querySelector('[data-interface-language]'))return false;document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
    )?;
    check(
        a,
        "language-detach",
        "const input=document.querySelector('.guide-form input');if(!input)return false;input.value='QA draft';input.dispatchEvent(new Event('input'));document.querySelector('.assistant .tools .lucide-external-link').parentElement.click();return true",
    )?;
    check(
        a,
        "floating-original",
        "return document.querySelector('.guide-form input')?.value==='QA draft'",
    )?;
    for (value, tag, caption, title, article) in [
        (
            "en",
            "en",
            "Compose",
            "AI assistant",
            "How do I change the theme and list layout?",
        ),
        (
            "zh",
            "zh-Hans",
            "写邮件",
            "AI 助手",
            "怎么切换皮肤和调整列表？",
        ),
        (
            "en",
            "en",
            "Compose",
            "AI assistant",
            "How do I change the theme and list layout?",
        ),
    ] {
        check(
            a,
            "language-change",
            &format!(
                "const el=document.querySelector('[data-interface-language]');el.value='{value}';el.dispatchEvent(new Event('change',{{bubbles:true}}));return true"
            ),
        )?;
        check(
            a,
            "language-primary",
            &format!(
                "return document.documentElement.lang==='{tag}'&&!document.querySelector('[role=alert]')"
            ),
        )?;
        check(
            a,
            "floating-language",
            &format!(
                "return document.documentElement.lang==='{tag}'&&document.querySelector('.guide-title')?.textContent.includes('{article}')&&document.querySelector('.guide-form input')?.value==='QA draft'"
            ),
        )?;
        ensure!(
            a.get_webview_window("assistant")
                .context("助手未打开")?
                .title()?
                .ends_with(title)
        );
        ensure!(tauri::async_runtime::block_on(prefs.load::<String>())?.as_deref() == Some(value));
        #[cfg(target_os = "macos")]
        {
            let groups = a.menu().context("缺少菜单")?.items()?;
            let item = groups
                .iter()
                .find_map(|g| g.as_submenu()?.get("owl.compose"))
                .context("写信命令缺失")?;
            ensure!(item.as_menuitem().context("写信菜单类型错误")?.text()? == caption);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = caption;
        let labels = if value == "en" {
            ("Cancel", "Delete task")
        } else {
            ("取消", "删除待办")
        };
        native::request(
            a,
            "language-delete-cancel",
            "tasks",
            &delete,
            Some(labels),
            "action.cancelled",
        )?;
        ensure!(
            db.planner()
                .blocking_recv()??
                .task(task.id)?
                .source
                .is_some()
        );
    }
    native::request(
        a,
        "language-delete-task",
        "tasks",
        &delete,
        Some(("Delete task", "Delete task")),
        "",
    )?;
    ensure!(db.planner().blocking_recv()??.task(task.id).is_err());
    ensure!(
        db.message(owner, "probe".into())
            .blocking_recv()??
            .is_some_and(|m| m.body == original.body)
    );
    println!("PASS language-persistence-and-menus");
    Ok(())
}
/// 真正点击本地页面并核对 SQLite 写入，关闭后重建同一 WebView。
fn test(a: &AppHandle, db: owl_app::store::Store, profiles: Profiles) -> Result<()> {
    // 确保应用初始化结束后才执行窗口操作。
    check(
        a,
        "startup-complete",
        "return !!document.querySelector('.top .search input') && !!document.querySelector('main footer')",
    )?;
    fixed_shell(a)?;
    if std::env::args().any(|arg| arg == "--junk-ui") {
        // 真实窗口查看同主题的两封服务器垃圾邮件。打开不触发已读或远程内容。
        check(
            a,
            "junk-unread",
            r#"const b=document.querySelector('[data-folder="Spam"]');if(b?.querySelector('small')?.textContent.trim()!=='2')return false;b.click();return true"#,
        )?;
        check(
            a,
            "junk-two",
            r#"const r=[...document.querySelectorAll('.list .row')];if(r.length!==2||!r.every(el=>el.innerText.includes('QA duplicate subject')))return false;r[0].click();return true"#,
        )?;
        check(
            a,
            "junk-restricted",
            r#"const n=document.querySelector('.safety-notice');return !!n && /来自邮箱服务商|From your email provider/.test(n.innerText) && /移到本机收件箱|Move to local inbox/.test(n.innerText) && !document.querySelector('.message iframe,.remote-images,.message .quick') && document.querySelectorAll('.list .row.unread').length===2"#,
        )?;
        check(
            a,
            "junk-explicit-read",
            "document.querySelector('.read-state').click();return true",
        )?;
        check(
            a,
            "junk-count-after",
            r#"return document.querySelector('[data-folder="Spam"] small')?.textContent.trim()==='1'"#,
        )?;
        let all = db.visible(profiles).blocking_recv()??;
        ensure!(all.iter().filter(|m| m.server_spam && m.unread).count() == 1);
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--language-ui") {
        return verify_language(a, &db, profiles.accounts[0].key());
    }
    // 使用原生窗口和离线库，在首批及后续批次选中邮件，往返设置并核对实际可见区域。
    if std::env::args().any(|arg| arg == "--list-restore-ui") {
        for index in [52, 124] {
            check(
                a,
                "scroll-inbox",
                &format!(
                    r#"const s=document.querySelector('.list .scroll');s.scrollTop=({index}-2)*s.querySelector('.row').offsetHeight+7;return true"#
                ),
            )?;
            check(
                a,
                "select-deep-row",
                &format!(
                    r#"const b=document.querySelector('[data-mail-index="{index}"]');if(!b)return false;b.click();return true"#
                ),
            )?;
            check(
                a,
                "settings-from-reader",
                r#"if(!document.querySelector('.reader iframe'))return false;window.savedListTop=document.querySelector('.list .scroll').scrollTop;document.querySelector('[data-settings-button]').click();return true"#,
            )?;
            check(
                a,
                "close-settings",
                r#"if(!document.querySelector('.settingsNav'))return false;document.querySelector('.settings-frame .tools button').click();return true"#,
            )?;
            check(
                a,
                "restore-active-row",
                &format!(
                    r#"const s=document.querySelector('.list .scroll'),b=s?.querySelector('.active[data-mail-index="{index}"]');if(!b||s.scrollTop!==window.savedListTop)return false;const p=s.getBoundingClientRect(),r=b.getBoundingClientRect();return r.top>=p.top && r.bottom<=p.bottom"#
                ),
            )?;
            check(
                a,
                "show-saved-newsletter",
                r#"const b=[...document.querySelectorAll('.reader button')].find(el=>el.textContent.includes('查看译文'));if(!b)return false;b.click();return true"#,
            )?;
            check(
                a,
                "masked-newsletter-markup",
                r#"const html=document.querySelector('.reader .report-output iframe')?.srcdoc;return html?.includes('行业动态') && html.includes('<table') && html.includes('Footer')"#,
            )?;
            check(
                a,
                "show-bilingual-newsletter",
                r#"const b=[...document.querySelectorAll('.reader button')].find(el=>el.textContent.includes('双语对照'));if(!b)return false;b.click();return true"#,
            )?;
            check(
                a,
                "masked-newsletter-pair",
                r#"const html=document.querySelector('.reader .report-output iframe')?.srcdoc;return html?.includes('行业动态') && html.includes('Industry news') && html.includes('data-owl-pair')"#,
            )?;
        }
        return Ok(());
    }
    // 离线账户无凭据，经过真实窗口和命令通道检查默认值、切换以及偏好持久化。
    if std::env::args().any(|arg| arg == "--delivery-ui") {
        check(
            a,
            "delivery-settings",
            r#"const b=document.querySelector('.top > button .lucide-settings');if(!b)return false;b.parentElement.click();return true"#,
        )?;
        check(
            a,
            "delivery-default-smart",
            r#"const el=document.querySelector('[data-delivery-mode]');if(el?.value!=='smart')return false;document.querySelector('[data-delivery-options]').click();return true"#,
        )?;
        check(
            a,
            "delivery-switch",
            r#"const rows=document.querySelectorAll('.delivery [role=switch]');if(rows.length!==4||![...rows].every(e=>e.checked))return false;rows[2].click();return true"#,
        )?;
        check(
            a,
            "delivery-manual",
            r#"const el=document.querySelector('[data-delivery-mode]');if(!el || el.disabled||document.querySelectorAll('.delivery [role=switch]')[2]?.checked!==false)return false;el.value='manual';el.dispatchEvent(new Event('change',{bubbles:true}));return true"#,
        )?;
        check(
            a,
            "delivery-persisted",
            r#"const el=document.querySelector('[data-delivery-mode]');return el?.value==='manual'&&!el.disabled&&!document.querySelector('[data-delivery-options]')"#,
        )?;
        let store = owl_app::store::modules::ModulePreferences::new(&db, "owl.delivery")?;
        let prefs = tauri::async_runtime::block_on(store.load::<serde_json::Value>())?
            .context("缺少同步设置")?;
        ensure!(
            prefs["mode"] == "manual" && prefs["boost"] == false && prefs["background"] == true
        );
        println!("PASS delivery-database");
        return Ok(());
    }
    // 真实 WebView 和本机数据库，全部使用临时邮箱、缓存 PNG 和离线模型。
    if std::env::args().any(|arg| arg == "--reader-ui") {
        let before = db.sessions().blocking_recv()??.len();
        check(
            a,
            "select-message",
            "document.querySelector('.list .row').click(); return true",
        )?;
        check(
            a,
            "authorized-cached-image",
            r#"return document.querySelector('.reader iframe')?.srcdoc.split('data:image/png;base64,').length === 3"#,
        )?;
        check(
            a,
            "reader-languages",
            "const b=document.querySelector('.reader .language-picker');if(!b||b.disabled)return false;b.click();return true",
        )?;
        check(
            a,
            "reader-translate",
            "const list=document.querySelectorAll('[role=menuitemradio]');if(list.length!==7)return false;[...list].find(b=>b.textContent.includes('English')).click();return true",
        )?;
        check(
            a,
            "reader-translation",
            "const panel=document.querySelector('.reader .report-output');return panel?.textContent.includes('translated-34')&&!document.querySelector('.assistant')",
        )?;
        check(
            a,
            "reader-summary",
            "const b=[...document.querySelectorAll('.reader button')].find(b=>b.textContent.includes('查看摘要'));if(!b||b.disabled)return false;b.click();return true",
        )?;
        check(
            a,
            "reader-pair-from-summary",
            "if(!document.querySelector('.reader .versions option:checked')?.textContent.includes('AI 摘要'))return false;const b=[...document.querySelectorAll('.reader button')].find(b=>b.textContent.includes('双语对照'));if(!b||b.disabled)return false;b.click();return true",
        )?;
        check(
            a,
            "reader-alignment",
            "const pairs=document.querySelectorAll('.reader .parallel[tabindex]');return pairs.length===34&&pairs[0].textContent.includes('第1段')&&pairs[0].textContent.includes('translated-1')",
        )?;
        // 老缓存和已有译文不含 HTML。按需回读后应原位展示，不再请求离线模型。
        check(
            a,
            "reader-legacy-select",
            "document.querySelectorAll('.list .row')[1].click();return true",
        )?;
        check(
            a,
            "reader-restore-layout",
            "const b=document.querySelector('.reader .layout-notice button');if(!b)return false;b.click();return true",
        )?;
        check(
            a,
            "reader-restored-table",
            "const html=document.querySelector('.reader iframe')?.srcdoc;if(!html?.includes('<table')||!html.includes('Order ready')||html.includes('private-token'))return false;const b=[...document.querySelectorAll('.reader button')].find(b=>b.textContent.includes('查看译文'));if(!b)return false;b.click();return true",
        )?;
        check(
            a,
            "reader-in-place",
            "const html=document.querySelector('.report-output iframe')?.srcdoc;if(!html?.includes('订单已就绪')||html.includes('Order ready')||!html.includes('<table'))return false;document.querySelector('.reader .versions button:last-of-type').click();return true",
        )?;
        check(
            a,
            "reader-rich-pair",
            "const html=document.querySelector('.report-output iframe')?.srcdoc;return html?.includes('订单已就绪')&&html.includes('Order ready')&&html.includes('data-owl-pair=')&&html.includes('Unmatched')&&!html.includes('private-token')",
        )?;
        let restored = db
            .visible(profiles.clone())
            .blocking_recv()??
            .into_iter()
            .find(|m| m.id == "legacy")
            .context("缺少历史邮件")?;
        ensure!(restored.web.is_some() && restored.body == "Order ready" && restored.starred);
        ensure!(
            db.sessions().blocking_recv()??.len() == before,
            "阅读操作不应新增会话"
        );
        println!("PASS reader-no-chat");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--assistant-tap") {
        check(
            a,
            "tap-open-assistant",
            "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
        )?;
        return assistant_tap(a);
    }
    if std::env::args().any(|arg| arg == "--services-ui") {
        return services::run(a, db, profiles);
    }
    if std::env::args().any(|arg| arg == "--other-ui") {
        #[cfg(debug_assertions)]
        external_prompts(a)?;
        return other::run(a, db, profiles);
    }
    if std::env::args().any(|arg| arg == "--tray-pressure") {
        return tray_pressure(a, &db);
    }
    if std::env::args().any(|arg| arg == "--scope-ui") {
        return verify_mailbox_scope(a);
    }
    if std::env::args().any(|arg| arg == "--sort-ui") {
        return verify_mail_sort(a, &db, profiles);
    }
    verify_viewports(a)?;
    if std::env::args().any(|arg| arg == "--dpi-only") {
        return verify_dpi(a);
    }
    // 原生菜单项必须实际注册，避免快捷键解析失败时回退到默认网页菜单。
    #[cfg(target_os = "macos")]
    {
        let menu = a.menu().context("缺少应用菜单")?;
        let groups = menu.items()?;
        for id in [
            "owl.about",
            "owl.settings",
            "owl.compose",
            "owl.save",
            "owl.search",
            "owl.quit",
        ] {
            ensure!(
                groups
                    .iter()
                    .any(|item| item.as_submenu().is_some_and(|m| m.get(id).is_some())),
                "未注册菜单 {id}"
            );
        }
        println!("PASS macos-application-menu");
    }
    check(
        a,
        "desktop-events",
        r#"
      const input=document.querySelector(".top .search input"), bar=document.querySelector(".top");
      const fire=(el,ev)=>!el.dispatchEvent(ev), init={bubbles:true,cancelable:true};
      if(!input || !bar) return false;
      const mac=navigator.platform.includes("Mac");
      const primary={metaKey:mac,ctrlKey:!mac};
      return fire(bar,new MouseEvent("contextmenu",init))
         && !fire(input,new MouseEvent("contextmenu",init))
         && fire(bar,new KeyboardEvent("keydown",{...init,key:"F5"}))
         && fire(bar,new KeyboardEvent("keydown",{...init,key:"r",...primary}))
         && (!mac || !fire(input,new KeyboardEvent("keydown",{...init,key:"r",ctrlKey:true})))
         && !fire(input,new KeyboardEvent("keydown",{...init,key:"c",...primary}))
         && fire(bar,new Event("drop",init))
         && !fire(bar,new WheelEvent("wheel",{...init,deltaY:50}))
         && fire(bar,new WheelEvent("wheel",{...init,ctrlKey:true,deltaY:50}));
    "#,
    )?;
    check(
        a,
        "desktop-search-shortcut",
        r#"
      const input=document.querySelector(".top .search input");
      const mac=navigator.platform.includes("Mac");
      document.body.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,cancelable:true,key:"k",metaKey:mac,ctrlKey:!mac}));
      return input===document.activeElement;
    "#,
    )?;
    // 首次异步加载设置，退出时搜索输入框已经重建，焦点不能落在 body 上。
    check(
        a,
        "focus-open-preferences",
        r#"
      const mac=navigator.platform.includes("Mac");
      const field=document.querySelector(".top .search input");
      if(!field || document.activeElement!==field) return false;
      return !field.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,cancelable:true,key:",",metaKey:mac,ctrlKey:!mac}));
    "#,
    )?;
    check(
        a,
        "focus-settings-navigation",
        r#"
      const current=document.querySelector(".settingsNav [aria-current=page]:focus");
      if(!current)return false;
      current.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,cancelable:true,key:"Escape"}));
      return true;
    "#,
    )?;
    check(
        a,
        "focus-return-to-search",
        "return !!document.querySelector('.top .search input:focus')",
    )?;
    #[cfg(windows)]
    windows_title(a)?;
    check(
        a,
        "inbox",
        "const r=document.querySelector('.row');if(!r)return false;r.click();return true",
    )?;
    check(
        a,
        "sandbox",
        "const f=document.querySelector('iframe');return !!f&&f.getAttribute('sandbox')===''&&f.referrerPolicy==='no-referrer'&&f.srcdoc.includes(\"script-src 'none'\")&&f.srcdoc.includes(\"connect-src 'none'\")&&f.srcdoc.includes('SAMPLE')&&!f.srcdoc.includes('onerror')&&!f.srcdoc.includes('https://')",
    )?;
    // 仅操作临时库中的摘要，取消、关闭、最终删除分别核对。
    check(
        a,
        "analysis-version",
        "const e=document.querySelector('.reader select[aria-label=历史版本]');e.dispatchEvent(new Event('change'));return true",
    )?;
    check(
        a,
        "analysis-delete",
        "const e=document.querySelector('.report-output');if(!e.innerText.includes('QA local summary'))return false;e.querySelector('.lucide-trash-2').parentElement.click();return true",
    )?;
    native::check(a, "prompt-focus", "取消")?;
    check(
        a,
        "prompt-cancel",
        "if(document.querySelector('dialog[open]')||document.querySelector('[role=alert]'))return false;document.querySelector('.report-output .lucide-trash-2').parentElement.click();return true",
    )?;
    native::check(a, "prompt-close", "取消")?;
    check(
        a,
        "prompt-reopen",
        "if(document.querySelector('dialog[open]'))return false;document.querySelector('.report-output .lucide-trash-2').parentElement.click();return true",
    )?;
    native::check(a, "prompt-accept", "删除分析结果")?;
    check(
        a,
        "result-removed",
        "return !document.querySelector('dialog[open],.reader select[aria-label=历史版本],[role=alert]')&&!!document.querySelector('iframe')",
    )?;
    check(
        a,
        "open-assistant",
        r#"document.querySelector('.top .lucide-sparkles').parentElement.click();return true"#,
    )?;
    assistant_tap(a)?;
    // 专门复测连续原生确认框退出后，历史搜索框能否取得焦点并一次切回对话。
    if std::env::args().any(|arg| arg == "--post-modal-tap") {
        return Ok(());
    }
    // 每一项只触发一次，等待所选面板变化时不再重发点击。
    for (i, panel) in ["history", "tools", "chat"].iter().enumerate() {
        check(
            a,
            &format!("assistant-select-{i}"),
            &format!(
                "const b=document.querySelector('.ai-tabs [data-panel={panel}]');if(!b||b.disabled)return false;if('{panel}'==='tools'){{for(const type of ['mousedown','mouseup']) b.dispatchEvent(new MouseEvent(type,{{bubbles:true,cancelable:true,button:0}}))}}else b.click();return true"
            ),
        )?;
        check(
            a,
            &format!("assistant-selected-{panel}"),
            &format!(
                "return document.querySelector('.ai-tabs [data-panel={panel}]').ariaPressed==='true'"
            ),
        )?;
    }
    check(
        a,
        "chat-history",
        "document.querySelectorAll('.assistant .ai-tabs button')[1].click();return true",
    )?;
    check(
        a,
        "chat-search",
        r#"const e=document.querySelector('.assistant input[type=search]');if(!e||!document.querySelector('.assistant [title="Owl QA history"]'))return false;e.value='QA';e.dispatchEvent(new Event('input'));return true"#,
    )?;
    check(
        a,
        "chat-pin",
        r#"document.querySelector('.assistant [title="置顶"]').click();return true"#,
    )?;
    check(
        a,
        "chat-rename",
        r#"if(!document.querySelector('.assistant [title="取消置顶"]'))return false;document.querySelector('.assistant [title="重命名"]').click();return true"#,
    )?;
    check(
        a,
        "chat-save-title",
        r#"const e=document.querySelector('.assistant [aria-label="会话标题"]');e.value='QA renamed';e.dispatchEvent(new Event('input'));document.querySelector('.assistant [title="保存标题"]').click();return true"#,
    )?;
    check(
        a,
        "chat-resume",
        r#"document.querySelector('.assistant [title="QA renamed"]').click();return true"#,
    )?;
    ensure!(
        db.sessions()
            .blocking_recv()??
            .iter()
            .any(|v| v.pinned && v.title == "QA renamed")
    );
    check(
        a,
        "detach-assistant",
        r#"const e=document.querySelector('.assistant form input');if(!e)return false;e.value='probe';e.dispatchEvent(new Event('input'));document.querySelector('.assistant .tools .lucide-external-link').parentElement.click();return true"#,
    )?;
    #[cfg(windows)]
    {
        check(
            a,
            "floating-win-title",
            "return document.querySelectorAll('.floating .top.windows .caption button').length===3",
        )?;
        ensure!(
            !a.get_webview_window("assistant")
                .context("缺少独立窗口")?
                .is_decorated()?
        );
    }
    for (name, script) in [
        (
            "floating-remove",
            "document.querySelector('.attached-mail button:not(:disabled)').click();return true",
        ),
        (
            "floating-picker",
            "if(document.querySelector('.attached-mail'))return false;document.querySelector('.bindings .lucide-paperclip').parentElement.click();return true",
        ),
        (
            "floating-bind",
            r#"const e=[...document.querySelectorAll('.pick-mail')].find(e=>e.textContent.includes('Example'));if(!e||e.disabled||e.ariaPressed!=='false')return false;e.click();return true"#,
        ),
        (
            "floating-complete",
            r#"const toggle=document.querySelector('.chat-picker input[role=switch]');if(toggle?.offsetHeight!==20||toggle.offsetWidth!==35||!document.querySelector('.pick-mail[aria-pressed=true]'))return false;document.querySelector('.chat-picker .primary').click();return true"#,
        ),
        (
            "floating-bound",
            "return document.querySelector('.attached-mail')?.textContent.includes('Example')===true",
        ),
    ] {
        check(a, name, script)?;
    }
    ensure!(
        db.sessions()
            .blocking_recv()??
            .iter()
            .any(|v| v.title == "QA renamed" && v.mails.len() == 1 && v.mails[0].1 == "probe")
    );
    check(
        a,
        "floating-input",
        r#"const e=document.querySelector('.floating .assistant form input');if(e?.value!=='probe')return false;e.value='after-dock';e.dispatchEvent(new Event('input'));document.querySelector('.assistant .tools .lucide-panel-right').parentElement.click();return true"#,
    )?;
    check(
        a,
        "dock-assistant",
        r#"const e=document.querySelector('.assistant form input');if(e?.value!=='after-dock'||!e.offsetWidth)return false;document.querySelector('.assistant .tools button:last-child').click();return true"#,
    )?;
    check(
        a,
        "mail-matrix",
        r#"document.querySelector('.show-matrix').click();return true"#,
    )?;
    check(
        a,
        "unclassified",
        r#"const b=document.querySelector('.planner .tools .outline');if(!b||document.querySelectorAll('.bucket').length!==4||!b.textContent.includes('1'))return false;b.click();return true"#,
    )?;
    check(
        a,
        "mail-to-task",
        r#"const b=document.querySelector('.entry button:nth-child(2)');if(!b)return false;b.click();return true"#,
    )?;
    check(
        a,
        "save-task",
        r#"const b=document.querySelector('.task-dialog .primary');if(!b||b.disabled)return false;document.querySelector('.task-dialog [data-q=Q3]').click();b.click();return true"#,
    )?;
    check(
        a,
        "task-home",
        r#"if(document.querySelector('.task-dialog'))return false;document.querySelector('[data-folder=Tasks]').click();return true"#,
    )?;
    check(
        a,
        "task-list-default",
        r#"if(!document.querySelector('.matrix.single .entry[data-q=Q3] .task-tag'))return false;document.querySelector('.seg button:last-child').click();return true"#,
    )?;
    check(
        a,
        "task-matrix",
        r#"const r=document.querySelector('.bucket[data-q=Q3] .entry');if(!r||document.querySelectorAll('.filters button').length!==6)return false;document.querySelector('.seg button').click();return true"#,
    )?;
    check(
        a,
        "task-list",
        r#"const r=document.querySelector('.matrix.single .entry .lucide-mail');if(!r)return false;r.parentElement.click();return true"#,
    )?;
    check(
        a,
        "task-source",
        r#"return !!document.querySelector('.reader iframe')"#,
    )?;
    check(
        a,
        "compose",
        "document.querySelector('.sidebar .primary').click();return true",
    )?;
    check(
        a,
        "compose-fields",
        r#"const box=document.querySelector('.envelope');if(!box||!box.querySelector('.mail-badge'))return false;box.querySelector('button').click();return true"#,
    )?;
    check(
        a,
        "aligned-fields",
        r#"const fields=[...document.querySelectorAll('.envelope .sender,.envelope input')];return fields.length===4&&new Set(fields.map(x=>x.getBoundingClientRect().left)).size===1"#,
    )?;
    check(
        a,
        "formatting",
        r#"const b=[...document.querySelectorAll('.format button')].find(b=>b.innerText.includes('更多格式'));if(!b)return false;b.click();return true"#,
    )?;
    check(
        a,
        "format-actions",
        r#"return !!document.querySelector('.format .lucide-table')&&!!document.querySelector('.format .lucide-signature')&&!!document.querySelector('.format .lucide-image')"#,
    )?;
    check(
        a,
        "write",
        "const e=document.querySelector('.tiptap');if(!e)return false;e.focus();document.execCommand('insertText',false,'owl-probe');return e.innerText.includes('owl-probe')",
    )?;
    check(
        a,
        "templates",
        "const b=[...document.querySelectorAll('.composer button')].find(x=>x.textContent.trim()==='模板');if(!b||b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "template-name",
        "const el=document.querySelector('.composer .panel input');if(!el)return false;el.value='qa';el.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "template-save",
        "const b=[...document.querySelectorAll('.composer button')].find(x=>x.textContent.trim()==='保存模板');if(!b||b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "template-persisted",
        "return document.querySelector('.composer .panel').innerText.includes('qa')",
    )?;
    check(
        a,
        "markdown",
        "const b=[...document.querySelectorAll('.composer button')].find(x=>x.textContent.trim()==='Markdown');if(!b||b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "markdown-source",
        "return document.querySelector('.composer textarea').value.includes('owl-probe')",
    )?;
    // 预览、不同设备宽度和两种输入模式都需要一次点击生效，正文必须保留。
    for (i, target) in [
        ".composer .tools > button[aria-pressed]",
        ".composer .format button:last-child",
        ".composer .format button:first-of-type",
        ".composer .modes button:first-child",
        ".composer .modes button:last-child",
    ]
    .iter()
    .enumerate()
    {
        check(
            a,
            &format!("compose-select-{i}"),
            &format!(
                "const b=document.querySelector('{target}');if(!b||b.disabled)return false;b.click();return true"
            ),
        )?;
        check(
            a,
            &format!("compose-selected-{i}"),
            &format!("return document.querySelector('{target}').ariaPressed==='true'"),
        )?;
    }
    check(
        a,
        "markdown-roundtrip",
        "return document.querySelector('.composer textarea').value.includes('owl-probe')",
    )?;
    let w = a.get_webview_window("main").context("缺少窗口")?;
    click_close(a, &w, "win-draft-close")?;
    // 等待本次 Markdown 变更的保存回执，随后独立核对数据库和重载结果。
    check(
        a,
        "draft-autosave-ack",
        "return [...document.querySelectorAll('.composer small')].some(s=>['草稿已保存','Saved'].includes(s.textContent.trim()))",
    )?;
    check(
        a,
        "draft-close-guard",
        "return !!document.querySelector('.composer')",
    )?;
    ensure!(
        db.visible(profiles.clone())
            .blocking_recv()??
            .iter()
            .any(|m| m.body.contains("owl-probe")
                && m.markdown.is_some()
                && m.folder == owl_app::model::Folder::Drafts),
        "未自动保存"
    );
    println!("PASS persisted");
    // 模拟 WebView 重载；页面标记消失才能确认旧 DOM 已被销毁。
    w.eval("window.oldDocument=true; location.reload()")?;
    check(
        a,
        "draft-recovery",
        "return !window.oldDocument && document.querySelector('.composer textarea').value.includes('owl-probe')&&!!document.querySelector('.composer .banner')",
    )?;
    check(
        a,
        "save",
        "const b=document.querySelector('.composer .tools > button:last-child');if(!b||b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "close-warning-cleared",
        "return !document.querySelector('.composer')&&!document.querySelector('footer').textContent.includes('请先保存或关闭草稿')",
    )?;
    check(
        a,
        "palette",
        "if(document.querySelector('.composer'))return false;document.querySelector('.top .lucide-palette').parentElement.click();return true",
    )?;
    check(
        a,
        "quick-theme",
        "document.querySelector('[data-skin=violet]').click();return true",
    )?;
    check(
        a,
        "quick-theme-active",
        "if(document.querySelector('[data-skin=violet]').getAttribute('aria-pressed')!=='true'||document.querySelector('.settings-frame'))return false;document.querySelector('.skin-menu summary').click();return true",
    )?;
    check(
        a,
        "appearance-settings",
        "const menu=document.querySelector('.skin-menu[open]');if(!menu||menu.querySelectorAll('.skin-sample').length<6||!menu.querySelector('[data-skin=violet][aria-pressed=true] .skin-sample')?.offsetWidth)return false;menu.querySelector('.skin-settings').click();return true",
    )?;
    check(
        a,
        "skin",
        "document.querySelectorAll('.skin')[3].click();return true",
    )?;
    check(
        a,
        "settings",
        "return document.querySelectorAll('.skin')[3].classList.contains('chosen')",
    )?;
    // 通过设置切换全部预设及跟随系统，核验真实 Rust 色板映射。
    for (i, skin) in ["system", "snow", "night", "violet", "ocean", "amber"]
        .iter()
        .enumerate()
    {
        check(
            a,
            &format!("choose-{skin}"),
            &format!("document.querySelectorAll('.skin')[{i}].click();return true"),
        )?;
        check(
            a,
            &format!("palette-{skin}"),
            &format!(
                "const b=document.querySelectorAll('.skin')[{i}];return b.ariaPressed==='true'&&getComputedStyle(document.querySelector('main')).getPropertyValue('--page').trim()===getComputedStyle(b.querySelector('.mini-owl')).getPropertyValue('--mini-page').trim()"
            ),
        )?;
        native::theme(a, skin)?;
    }
    check(
        a,
        "edit-palette",
        "document.querySelector('.settings button.outline .lucide-palette').parentElement.click();return true",
    )?;
    check(
        a,
        "color-alpha",
        "const sliders=document.querySelectorAll('.hsla input');if(sliders.length!==4)return false;const a=sliders[3];a.value='128';a.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "color-preview",
        "return document.querySelector('.hsla').innerText.includes('50%')&&!!document.querySelector('.draft-colors')",
    )?;
    check(
        a,
        "hex",
        "const input=document.querySelector('.hex');input.value='#xy';input.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "reject-invalid-color",
        "return document.querySelectorAll('.hex').length===4&&document.querySelector('.settings .primary').disabled",
    )?;
    check(
        a,
        "valid-custom-color",
        "const e=document.querySelector('.hex');e.value='#713fb7';e.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "apply-custom-color",
        "const e=document.querySelector('.palette-actions button.primary');if(e.disabled)return false;e.click();return true",
    )?;
    check(
        a,
        "custom-color-active",
        "return !document.querySelector('.palette-editor') && document.querySelectorAll('.skin')[6].ariaPressed==='true'",
    )?;
    native::theme(a, "custom")?;
    // 后续托盘重建明确对照曜夜紫，保留独立的自定义色板。
    check(
        a,
        "restore-violet",
        "document.querySelectorAll('.skin')[3].click();return true",
    )?;
    check(
        a,
        "restore-violet-active",
        "return document.querySelectorAll('.skin')[3].ariaPressed==='true' && document.querySelectorAll('.skin')[6].offsetWidth>0",
    )?;
    check(
        a,
        "settings-nav",
        r#"if(document.querySelectorAll('[data-section]').length!==12)return false;document.querySelector('[data-section=ai]').click();return true"#,
    )?;
    for (name, script) in [
        (
            "guide-open",
            "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
        ),
        (
            "guide-tabs",
            "const tabs=Array.from(document.querySelectorAll('.ai-tabs button'));if(tabs.length!==4||!tabs.every(b=>b.querySelector('svg')&&b.offsetTop===tabs[0].offsetTop)||tabs[3].ariaPressed!=='true'||document.querySelector('.ai-tabs').scrollWidth>document.querySelector('.ai-tabs').clientWidth+1)return false;const g=document.querySelector('.guide-form input');g.value='local-guide';g.dispatchEvent(new Event('input'));tabs[0].click();return true",
        ),
        (
            "settings-chat-input",
            "const field=document.querySelector('.assistant form:not(.guide-form) input');if(!field?.offsetWidth)return false;field.value='mail-draft';field.dispatchEvent(new Event('input'));document.querySelector('[data-panel=history]').click();return true",
        ),
        (
            "settings-history",
            "if(!document.querySelector('.assistant input[type=search]'))return false;document.querySelector('[data-panel=tools]').click();return true",
        ),
        (
            "settings-toolbox",
            "if(!document.querySelector('.toolbox')||document.querySelector('.assistant form:not(.guide-form)'))return false;document.querySelector('[data-panel=chat]').click();return true",
        ),
        (
            "settings-chat-restore",
            "if(document.querySelector('.assistant form:not(.guide-form) input')?.value!=='mail-draft')return false;document.querySelector('[data-panel=guide]').click();return true",
        ),
        (
            "settings-guide-detach",
            "const field=document.querySelector('.guide-form input');if(!field?.offsetWidth||field.value!=='local-guide')return false;document.querySelector('.assistant .tools .lucide-external-link').parentElement.click();return true",
        ),
        (
            "floating-guide",
            "const field=document.querySelector('.guide-form input');if(!field?.offsetWidth||field.value!=='local-guide'||document.querySelectorAll('.ai-tabs button').length!==4)return false;field.value='after-guide-dock';field.dispatchEvent(new Event('input'));document.querySelector('.assistant .tools .lucide-panel-right').parentElement.click();return true",
        ),
        (
            "guide-docked",
            "const field=document.querySelector('.guide-form input');return !!field?.offsetWidth&&field.value==='after-guide-dock'",
        ),
        (
            "guide-recommend",
            "if(!document.querySelector('.guide-body p'))return false;const field=document.querySelector('.guide-form input');field.value='draft-topic';field.dispatchEvent(new Event('input'));document.querySelector('[data-subpage=translation]').click();return true",
        ),
        (
            "guide-translation",
            "if(document.querySelector('.guide-form input')?.value!=='draft-topic'||!document.querySelector('.guide-body')?.textContent.includes('本地指南 · 翻译'))return false;document.querySelector('.guide-title').click();return true",
        ),
        (
            "guide-search",
            "if(!document.querySelector('.guide-form input').value)return false;document.querySelector('.guide-body button').click();return true",
        ),
        (
            "guide-clear",
            "if(document.querySelector('.guide-form input').value)return false;document.querySelector('.top .lucide-sparkles').parentElement.click();document.querySelector('[data-subpage=ai]').click();return true",
        ),
    ] {
        check(a, name, script)?;
    }
    for (name, script) in [
        (
            "key-editor",
            "document.querySelector('.settings .primary').click();return true",
        ),
        (
            "provider-open",
            "const s=document.querySelector('[data-providers]');if(!s)return false;s.click();return true",
        ),
        (
            "provider-options",
            "const p=document.querySelector('#owl-choices'); if(!p||p.querySelectorAll('[role=option]').length!==5||p.querySelectorAll('.provider-mark').length!==4||!p.querySelector('[aria-selected=true] .lucide-check'))return false;const b=p.getBoundingClientRect();return b.left>=0&&b.bottom<=innerHeight&&Math.abs(b.width-217)<1",
        ),
        (
            "provider-cancel",
            "const s=document.querySelector('[data-providers]');s.dispatchEvent(new KeyboardEvent('keydown',{key:'End',bubbles:true}));s.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));return s.selectedIndex===0",
        ),
        (
            "provider-closed",
            "return !document.querySelector('#owl-choices')&&!!document.querySelector('.model-editor')",
        ),
        (
            "key-preset",
            "const e=document.querySelector('.settings input[type=password]');e.value='offline-fake';e.dispatchEvent(new Event('input'));const s=e.closest('fieldset').querySelector('select');if(s.options.length<2)return false;s.selectedIndex=1;s.dispatchEvent(new Event('change'));return true",
        ),
        (
            "key-cleared",
            "const e=document.querySelector('.settings input[type=password]');if(e.value)return false;e.value='offline-fake';e.dispatchEvent(new Event('input'));document.querySelector('[data-subpage=translation]').click();return true",
        ),
        (
            "key-return",
            "document.querySelector('[data-subpage=ai]').click();return true",
        ),
        (
            "key-dismissed",
            "return !!document.querySelector('.settings .primary')&&!document.querySelector('.settings input[type=password]')",
        ),
    ] {
        check(a, name, script)?;
    }
    let original = db.ai_preferences().blocking_recv()??.0;
    for (name, script) in [
        (
            "standby-add",
            "document.querySelector('.settings .primary').click();return true",
        ),
        (
            "standby-local",
            "const s=document.querySelector('.model-editor select');s.selectedIndex=s.options.length-1;s.dispatchEvent(new Event('change'));return true",
        ),
        (
            "standby-catalog",
            "document.querySelector('[data-catalog]').click();return true",
        ),
        (
            "standby-select",
            "const rows=document.querySelectorAll('.catalog-item');if(rows.length!==2)return false;rows[1].click();return true",
        ),
        (
            "standby-test",
            "const b=document.querySelector('[data-test-key]');if(b.disabled)return false;b.click();return true",
        ),
        (
            "standby-test-response",
            "return document.querySelector('.model-editor [role=status]')?.innerText.includes('连接成功')",
        ),
    ] {
        check(a, name, script)?;
    }
    ensure!(db.ai_preferences().blocking_recv()??.0.keys.len() == original.keys.len());
    check(
        a,
        "standby-save",
        "document.querySelector('[data-standby]').click();return true",
    )?;
    check(
        a,
        "standby-list",
        "return document.querySelector('.key-list')?.innerText.includes('offline-review')",
    )?;
    let saved = db.ai_preferences().blocking_recv()??.0;
    ensure!(
        saved.active == original.active
            && saved.keys.len() == original.keys.len() + 1
            && saved
                .keys
                .last()
                .is_some_and(|k| k.secret.is_none() && k.model == "offline-review")
    );
    db.save_preference("ai_config", original)
        .blocking_recv()??;
    println!("PASS standby-sqlite");
    check(
        a,
        "usage-tab",
        r#"const tabs=document.querySelectorAll('.subnav button');if(tabs.length!==4||!document.querySelector('.settings .primary'))return false;tabs[2].click();return true"#,
    )?;
    for (name, script) in [
        (
            "budget-invalid",
            "const e=document.querySelector('[data-limit]');if(!e)return false;e.value='-1';e.dispatchEvent(new Event('input'));return true",
        ),
        (
            "budget-gated",
            "if(!document.querySelector('[data-budget]').disabled)return false;const e=document.querySelector('[data-limit]');e.value='100';e.dispatchEvent(new Event('input'));return true",
        ),
        (
            "budget-valid",
            "if(document.querySelector('[data-budget]').disabled)return false;document.querySelector('[data-budget-undo]').click();return true",
        ),
    ] {
        check(a, name, script)?;
    }
    check(
        a,
        "usage-ledger",
        r#"const e=document.querySelectorAll('[data-limit]');if(e.length!==4||e[0].offsetWidth!==148||document.querySelector('[data-budget]')||!document.querySelector('[data-total-tokens]')||!document.querySelector('[data-warning]'))return false;document.querySelector('[data-section=permissions]').click();return true"#,
    )?;
    check(
        a,
        "permissions",
        r#"if(document.querySelectorAll('.control .rows select').length<5)return false;const e=document.querySelector('.permission-card select:not(:disabled)');e.value=e.value==='deny'?'ask':'deny';e.dispatchEvent(new Event('change'));return true"#,
    )?;
    check(
        a,
        "decision-staged",
        "if(document.querySelector('[data-save-decisions]').disabled)return false;document.querySelector('[data-discard-decisions]').click();return true",
    )?;
    check(
        a,
        "decision-reset",
        "if(!document.querySelector('[data-save-decisions]').disabled)return false;document.querySelectorAll('.subnav button')[2].click();return true",
    )?;
    check(
        a,
        "privacy",
        r#"if(document.querySelectorAll('.control input[role=switch]').length<4)return false;document.querySelector('[data-section=storage]').click();return true"#,
    )?;
    check(
        a,
        "storage",
        r#"if(document.querySelectorAll('.usage-row').length!==13 || document.querySelectorAll('.settings .subnav button').length!==4 || !document.querySelector('[data-disposable]').disabled)return false;document.querySelector('[data-section=rules]').click();return true"#,
    )?;
    check(
        a,
        "rules",
        r#"if(document.querySelectorAll('.rule-line').length!==6||document.querySelector('[data-rule=spam]'))return false;document.querySelectorAll('.subnav button')[1].click();return true"#,
    )?;
    check(
        a,
        "schedules",
        r#"return document.querySelectorAll('input[data-time]').length===2&&!document.querySelector('[role=alert]')"#,
    )?;
    check(
        a,
        "weekday-preset",
        "const e=document.querySelector('.rule-line select');e.value='1';e.dispatchEvent(new Event('change'));return true",
    )?;
    check(
        a,
        "schedule-custom",
        "const e=document.querySelector('.rule-line select');if(e.value!=='1')return false;e.value='-2';e.dispatchEvent(new Event('change'));return true",
    )?;
    check(
        a,
        "schedule-cancel",
        "const el=document.querySelector('.weekdays');if(el.querySelectorAll('[aria-pressed=true]').length!==5)return false;el.querySelector('button').click();el.querySelector('button:nth-last-child(2)').click();return true",
    )?;
    // 在编辑中的规则页直接关闭原生窗口，核实拦截生效且不会提前保存。
    click_close(a, &w, "win-rules-close")?;
    check(
        a,
        "rules-close-guard",
        "return document.body.innerText.includes('请先保存或撤销设置更改') && !document.querySelector('[data-save-rules]').disabled",
    )?;
    ensure!(
        db.ai_preferences()
            .blocking_recv()??
            .0
            .automation
            .daily
            .days
            == [true; 7]
    );
    check(
        a,
        "schedule-unsaved",
        "if(document.querySelector('.weekdays')||document.querySelector('[data-save-rules]').disabled)return false;document.querySelector('.settings-frame .tools button').click();return true",
    )?;
    native::check(a, "discard-cancel", "取消")?;
    check(
        a,
        "policy-tab",
        "if(document.querySelector('dialog[open]')||document.querySelector('.rule-line select').value!=='1')return false;document.querySelectorAll('.subnav button')[2].click();return true",
    )?;
    check(
        a,
        "policy-options",
        "if(document.querySelectorAll('.rule-line [role=switch]').length!==2||document.querySelector('input[data-time]'))return false;document.querySelector('.subnav button').click();return true",
    )?;
    check(
        a,
        "customer-input",
        "const e=document.querySelector('.customers textarea');e.closest('details').open=true;e.value='customer@example.invalid';e.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "customer-save",
        "const b=document.querySelector('[data-save-rules]');if(b.disabled)return false;b.click();return true",
    )?;
    check(
        a,
        "customer-count",
        "return document.querySelector('[data-save-rules]').disabled&&document.querySelector('.rule-save').textContent.includes('设置已保存')&&document.querySelector('.customers summary').innerText.includes('1')&&!document.querySelector('.rule-line [aria-label=重要客户回复草稿]').disabled",
    )?;
    let saved = db.ai_preferences().blocking_recv()??.0;
    ensure!(
        saved.customers == "customer@example.invalid"
            && saved.automation.daily.days == [true, true, true, true, true, false, false]
    );
    println!("PASS rules-sqlite");
    for (page, tab, marker) in [
        ("ai", "translation", "#glossary"),
        ("ai", "calls", ".activity input"),
        ("permissions", "data", ".control input[type=checkbox]"),
        ("permissions", "check", ".simulation select"),
        ("permissions", "approvals", ".control"),
        ("permissions", "execution", ".activity input"),
        ("storage", "mailboxes", "h3"),
        ("storage", "location", ".storage-paths code"),
        ("storage", "retention", ".control input[type=number]"),
        ("storage", "manual", "details.panel"),
        ("storage", "auto", "input[role=switch]"),
        ("activity", "all", ".activity input"),
        ("activity", "runs", ".activity select"),
        ("activity", "audit", ".activity select"),
        ("activity", "calls", ".activity select"),
        ("activity", "logs", ".activity details"),
    ] {
        check(
            a,
            &format!("nav-{page}-{tab}"),
            &format!("document.querySelector('[data-section={page}]').click();return true"),
        )?;
        check(
            a,
            &format!("tab-{page}-{tab}"),
            &format!(
                "if('{tab}'==='manual')document.querySelector('[data-subpage=mailboxes]').click();document.querySelector('[data-subpage={tab}]')?.click();return !!document.querySelector('[data-subpage={tab}]')"
            ),
        )?;
        check(
            a,
            &format!("content-{page}-{tab}"),
            &format!(
                "return !!document.querySelector('[data-subpage={tab}].active')&&!!document.querySelector('.settings {marker}')&&!document.querySelector('[role=alert]')"
            ),
        )?;
        check(
            a,
            &format!("layout-{page}-{tab}"),
            "const s=document.querySelector('.settings'),p=s.parentElement;return p.scrollWidth<=p.clientWidth+1 && s.clientWidth<=868 && [...s.querySelectorAll('.subnav button')].every(b=>b.offsetHeight>=30) && [...document.querySelectorAll('[data-section]')].every(b=>b.querySelector('svg')?.offsetWidth===16||b.querySelector('svg')?.getBoundingClientRect().width===16)",
        )?;
        if tab == "data" {
            check(
                a,
                "data-only-model",
                "return document.querySelectorAll('.permission-card').length===1 && document.querySelectorAll('.permission-card select').length===2 && !!document.querySelector('.demand-row')",
            )?;
        }
        if tab == "translation" {
            check(
                a,
                "glossary-save",
                "document.querySelector('[data-style=Technical]').click();const e=document.querySelector('#glossary');e.value='猫头鹰=Owl';e.dispatchEvent(new Event('input'));document.querySelector('.settings .primary').click();return true",
            )?;
            check(
                a,
                "glossary-confirm",
                "return document.querySelector('.settings').innerText.includes('设置已更新')",
            )?;
            let mut ai = db.ai_preferences().blocking_recv()??.0;
            ensure!(
                ai.translation.terms == "猫头鹰=Owl"
                    && ai.translation.style == ai::TranslationStyle::Technical
            );
            ai.translation = Default::default();
            db.save_preference("ai_config", ai).blocking_recv()??;
            println!("PASS glossary-sqlite");
        }
        if tab == "retention" {
            check(
                a,
                "retention-overflow",
                "const e=document.querySelector('.control input[type=number]');e.value='3651';e.dispatchEvent(new Event('input'));return true",
            )?;
            check(
                a,
                "retention-gated",
                "return document.querySelector('[data-retention]').disabled",
            )?;
            check(
                a,
                "retention-undo",
                "document.querySelector('[data-undo-retention]').click();return true",
            )?;
            check(
                a,
                "retention-clean",
                "const b=document.querySelector('[data-clear-finished]');if(b.disabled)return false;b.click();return true",
            )?;
            native::check(a, "retention-cancel", "取消")?;
        }
        if tab == "manual" {
            check(
                a,
                "erase-lock",
                "const e=document.querySelector('details.panel input');if(!e.nextElementSibling.disabled)return false;e.value='DELETE OWL';e.dispatchEvent(new Event('input'));return true",
            )?;
            check(
                a,
                "erase-unlock",
                "if(document.querySelector('details.panel input').nextElementSibling.disabled)return false;document.querySelector('[data-subpage=location]').click();return true",
            )?;
            check(
                a,
                "erase-mailboxes",
                "document.querySelector('[data-subpage=mailboxes]').click();return true",
            )?;
            check(
                a,
                "erase-return",
                "document.querySelector('[data-subpage=manual]').click();return true",
            )?;
            check(
                a,
                "erase-relock",
                "const e=document.querySelector('details.panel input');return !e.value&&e.nextElementSibling.disabled",
            )?;
        }
        if tab == "auto" {
            check(
                a,
                "maintenance-open",
                "const b=document.querySelector('.settings input[role=switch]');if(!b.checked)b.click();return true",
            )?;
            check(
                a,
                "valid-maintenance",
                "return document.querySelectorAll('.settings label select').length===8&&document.querySelectorAll('.settings input[type=number]').length===0",
            )?;
            check(
                a,
                "maintenance-reset",
                "document.querySelector('[data-maintenance-reset]').click();return true",
            )?;
            check(
                a,
                "independent-image-cache",
                "const e=document.querySelector('[data-picture-cap]');if(!document.querySelector('[data-maintenance-save]').disabled)return false;e.value='0';e.dispatchEvent(new Event('change'));return true",
            )?;
            check(
                a,
                "disable-cache-not-unlimited",
                "if(document.querySelector('[data-picture-days]')||!document.querySelector('[data-picture-cap] option:checked').textContent.includes('关闭'))return false;document.querySelector('[data-maintenance-reset]').click();return true",
            )?;
            check(
                a,
                "restore-picture-cache",
                "return !!document.querySelector('[data-picture-days]')&&document.querySelector('[data-maintenance-save]').disabled",
            )?;
        }
        if tab == "check" {
            check(
                a,
                "simulation-switch",
                "const e=document.querySelector('.simulation select');if(e.options.length!==6)return false;e.selectedIndex=3;e.dispatchEvent(new Event('change'));return true",
            )?;
            check(
                a,
                "simulation-send-protected",
                "return document.querySelector('.simulation').innerText.includes('写信窗口')",
            )?;
        }
    }
    check(
        a,
        "filter-log",
        "const e=document.querySelector('.activity input');e.value='unmatched-QA';e.dispatchEvent(new Event('input'));return true",
    )?;
    check(
        a,
        "empty-export-disabled",
        "return !document.querySelector('.activity details')&&document.querySelector('.activity button.outline').disabled",
    )?;
    check(
        a,
        "log-filters-reset",
        "document.querySelector('[data-reset-filters]').click();return true",
    )?;
    check(
        a,
        "log-restored",
        "return !!document.querySelector('.activity details')&&!document.querySelector('.activity input').value&&document.querySelector('[data-reset-filters]').disabled",
    )?;
    for (page, marker) in [
        ("notifications", ".notice-group [data-notice]"),
        ("proxy", "[data-proxy-mode]"),
        ("accounts", ".mail-badge"),
        ("activity", ".subnav button"),
        ("about", ".welcome"),
        ("credentials", ".no-credentials"),
        ("safety", "[data-review-security]"),
    ] {
        check(
            a,
            &format!("open-{page}"),
            &format!("document.querySelector('[data-section={page}]').click();return true"),
        )?;
        check(
            a,
            page,
            &format!(
                "return !!document.querySelector('[data-section={page}].active')&&!!document.querySelector('.settings {marker}')&&!document.querySelector('[role=alert]')"
            ),
        )?;
        if page == "credentials" {
            check(
                a,
                "vault-help",
                "const group=document.querySelector('.vault-notes');if(!group)return false;const card=group.getBoundingClientRect();const rows=Array.from(group.querySelectorAll('.bar'));return rows.length===4&&rows.every(r=>r.querySelector('svg').getBoundingClientRect().left>=card.left+12&&r.getBoundingClientRect().right<=card.right-12)&&!!document.querySelector('.vault .lucide-key-round')",
            )?;
        }
        if page == "notifications" {
            check(
                a,
                "notification-groups",
                "return document.querySelectorAll('.notice-group').length===2&&document.querySelectorAll('.notice-group label small').length===4",
            )?;
            check(
                a,
                "disable-mail-alert",
                "document.querySelector('[data-notice=mail]').click();return true",
            )?;
            for _ in 0..60 {
                if !db.desktop_preferences().blocking_recv()??.mail {
                    break;
                }
                thread::sleep(Duration::from_millis(30));
            }
            let preferences = db.desktop_preferences().blocking_recv()??;
            ensure!(
                !preferences.mail
                    && preferences.tasks
                    && preferences.badge
                    && preferences.close_to_tray
            );
            println!("PASS notification-isolation");
            for enabled in [false, true] {
                check(
                    a,
                    &format!("notice-burst-{enabled}"),
                    "for(const k of ['tasks','badge'])document.querySelector('[data-notice='+k+']').click();return true",
                )?;
                let mut ok = false;
                for _ in 0..100 {
                    let saved = db.desktop_preferences().blocking_recv()??;
                    if saved.tasks == enabled
                        && saved.badge == enabled
                        && !saved.mail
                        && saved.close_to_tray
                    {
                        ok = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(40));
                }
                ensure!(ok, "通知连续切换丢失");
                check(
                    a,
                    &format!("notice-reloaded-{enabled}"),
                    &format!(
                        "return ['tasks','badge'].every(k=>document.querySelector('[data-notice='+k+']').checked==={enabled})"
                    ),
                )?;
            }
        }
        if page == "accounts" {
            check(
                a,
                "account-more",
                "document.querySelector('.settings .lucide-ellipsis').parentElement.click();return true",
            )?;
            check(
                a,
                "link-settings",
                "const b=[...document.querySelectorAll('.settings button')].find(b=>b.textContent.trim()==='操作联动');b.click();return true",
            )?;
            check(
                a,
                "link-master",
                "if(!document.querySelector('[data-save-links]').disabled)return false;document.querySelector('[data-link-master]').click();return true",
            )?;
            check(
                a,
                "link-cancel",
                "const save=document.querySelector('[data-save-links]');if(save.disabled||save.offsetWidth<75||save.offsetHeight>34||document.querySelectorAll('.link-rows input[role=switch]').length!==5)return false;document.querySelector('[data-link-master]').click();document.querySelector('[data-close-links]').click();return true",
            )?;
            for (label, script) in [
                (
                    "account-start",
                    "document.querySelector('.settings .primary').click();return true",
                ),
                (
                    "provider-grid",
                    "const items=[...document.querySelectorAll('[data-provider]')];return items.length===12&&items.every(b=>b.offsetHeight===58&&b.querySelector('img').naturalWidth>0&&b.querySelector('img').offsetWidth===28)&&document.activeElement===document.querySelector('.address-probe input')",
                ),
                (
                    "provider-detect",
                    "const e=document.querySelector('.address-probe input');e.value='qa@msn.com';e.dispatchEvent(new Event('input'));return true",
                ),
                (
                    "provider-continue",
                    "if(!document.querySelector('.address-probe img'))return false;document.querySelector('.address-probe button').click();return true",
                ),
                (
                    "provider-msa",
                    "if(!document.querySelector('.settings').innerText.includes('使用 Microsoft 登录'))return false;document.querySelector('.account-heading button').click();return true",
                ),
                (
                    "provider-preserve",
                    "return document.querySelector('.address-probe input').value==='qa@msn.com'",
                ),
                (
                    "provider-enterprise",
                    "document.querySelector('[data-provider=m365]').click();return true",
                ),
                (
                    "provider-m365",
                    "if(!document.querySelector('.settings').innerText.includes('设备码登录'))return false;document.querySelector('.account-heading button').click();return true",
                ),
                (
                    "provider-icloud",
                    "document.querySelector('[data-provider=icloud]').click();return true",
                ),
                (
                    "provider-icloud-compact",
                    "const e=document.querySelectorAll('.login-field input');if(e.length!==2||document.activeElement!==e[0]||e[1].type!=='password'||e[0].offsetLeft!==e[1].offsetLeft||!document.querySelector('[data-paste-secret]'))return false;document.querySelector('[data-edit-servers]').click();return true",
                ),
                (
                    "provider-icloud-guide-open",
                    "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
                ),
                (
                    "provider-icloud-guide",
                    "if(!document.querySelector('.guide-title')?.textContent.includes('iCloud')||document.querySelectorAll('.guide-title').length!==3)return false;document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
                ),
                (
                    "provider-icloud-servers",
                    "if(!document.querySelector('input[placeholder*=imap]')?.value.includes('imap.mail.me.com')||!document.querySelector('input[placeholder*=smtp]')?.value.includes('smtp.mail.me.com'))return false;document.querySelector('[data-change-provider]').click();return true",
                ),
                (
                    "provider-manual",
                    "document.querySelector('.picker-help button').click();return true",
                ),
                (
                    "provider-servers",
                    "return !!document.querySelector('input[placeholder*=imap]')&&!!document.querySelector('input[placeholder*=smtp]')",
                ),
            ] {
                check(a, label, script)?;
            }
        }
        if page == "about" {
            check(
                a,
                "about-layout",
                "return document.querySelector('.welcome img').offsetWidth===92&&document.querySelectorAll('.version-check button').length===2&&document.querySelectorAll('.about-links button').length===5&&document.querySelectorAll('.about-panel .rows label').length===4",
            )?;
            let was = db.updates_disabled().blocking_recv()??;
            for disabled in [!was, was] {
                check(
                    a,
                    &format!("check-update-{disabled}"),
                    "document.querySelector('.settings input[type=checkbox]').click();return true",
                )?;
                for _ in 0..100 {
                    if db.updates_disabled().blocking_recv()?? == disabled {
                        break;
                    }
                    thread::sleep(Duration::from_millis(40));
                }
                ensure!(db.updates_disabled().blocking_recv()?? == disabled);
            }
            println!("PASS update-preference-restored");
        }
        if page == "proxy" {
            check(
                a,
                "proxy-four-modes",
                "if(document.querySelectorAll('[data-proxy-mode]').length!==4)return false;document.querySelector('[data-proxy-mode=Vpn]').click();return true",
            )?;
            check(
                a,
                "vpn-route-scope",
                "return document.querySelector('[data-proxy-account]').disabled && !document.querySelector('.proxy-form input[placeholder]')",
            )?;
            check(
                a,
                "select-proxy",
                "document.querySelector('[data-proxy-mode=Socks5]').click();return true",
            )?;
            check(
                a,
                "proxy-scope",
                "const el=document.querySelector('.settings input[placeholder]');el.value='127.0.0.1:1080';el.dispatchEvent(new Event('input'));document.querySelector('[data-proxy-account]').click();return true",
            )?;
            check(
                a,
                "proxy-save",
                "if(!document.querySelector('[data-proxy-account]').checked)return false;document.querySelector('[data-proxy-save]').click();return true",
            )?;
            check(
                a,
                "proxy-confirm",
                "return document.querySelector('.settings')?.innerText.includes('已保存')&&!document.querySelector('[role=alert]')",
            )?;
        }
    }
    let guard_before = db.ai_preferences().blocking_recv()??.0.automation;
    let security_before = guard_before.enabled.contains(&ai::RuleId::Security);
    check(
        a,
        "protection-rules",
        "const a=document.querySelector('.settings');return [...a.querySelectorAll('.rule-line')].map(el=>el.dataset.rule).join()==='security,image_safety,threat,spam' && a.querySelectorAll('[role=switch]').length===4 && a.querySelector('.rule-count')?.innerText.includes('/ 4')&&!/来源规则|访问记录/.test(a.innerText)&&!a.querySelector('[data-save-rules]')&&a.querySelector('[data-review-security]').getBoundingClientRect().bottom<innerHeight",
    )?;
    check(
        a,
        "sender-list-link",
        "document.querySelector('[data-sender-rules]').click();return true",
    )?;
    check(
        a,
        "sender-list-direct",
        "if(!document.querySelector('[data-security=trust].active'))return false;[...document.querySelectorAll('.security-center button')].find(b=>b.textContent.includes('安全防护')).click();return true",
    )?;
    // 可选的双平台截图窗口。只停留在无真实邮箱的安全设置，不读取桌面或键盘。
    if std::env::args().any(|arg| arg == "--visual-checkpoint") {
        println!("VISUAL safety");
        thread::sleep(Duration::from_secs(5));
    }
    check(
        a,
        "scope-menu",
        "document.querySelector('[data-rule=threat] .rule-scope').click();return true",
    )?;
    check(
        a,
        "scope-select",
        "const b=document.querySelector('.scope-list [data-scope-account]');if(!b)return false;b.click();return true",
    )?;
    check(
        a,
        "scope-staged",
        "const b=document.querySelector('.scope-list [data-scope-account]');if(b?.getAttribute('aria-pressed')!=='true'||!document.querySelector('[data-review-security]').disabled)return false;b.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));return true",
    )?;
    check(
        a,
        "scope-return",
        "if(document.querySelector('.scope-list')||document.querySelector('[data-save-rules]').disabled)return false;document.querySelector('[data-save-rules]').click();return true",
    )?;
    check(
        a,
        "scope-saved",
        "const b=document.querySelector('[data-review-security]');if(!b||b.disabled||document.querySelector('[data-save-rules]')||!document.querySelector('[data-rule=threat] .specified'))return false;b.click();return true",
    )?;
    check(
        a,
        "protection-review",
        "if(!document.querySelector('[data-security=review].active'))return false;[...document.querySelectorAll('.security-center button')].find(b=>b.textContent.includes('安全防护')).click();return true",
    )?;
    check(
        a,
        "scope-persisted",
        "const b=document.querySelector('[data-rule=threat] .specified'); if(!b)return false;document.querySelector('[data-rule=security] [role=switch]').click();return true",
    )?;
    check(
        a,
        "protection-revert",
        "const b=document.querySelector('.rule-save button');if(!b||!b.textContent.includes('撤销更改'))return false;b.click();return true",
    )?;
    check(
        a,
        "protection-restored",
        &format!(
            "return !document.querySelector('.rule-save') && document.querySelector('[data-rule=security] [role=switch]').checked==={security_before}"
        ),
    )?;
    let guard_after = db.ai_preferences().blocking_recv()??.0.automation;
    ensure!(
        guard_after.enabled == guard_before.enabled
            && guard_after
                .scopes
                .get(&ai::RuleId::Threat)
                .is_some_and(|s| s.len() == 1)
    );
    println!("PASS protection-sqlite");
    check(
        a,
        "close-settings",
        "document.querySelector('.settings-frame .tools button').click();return true",
    )?;
    check(
        a,
        "review-drafts",
        "document.querySelector('[data-folder=Drafts]').click();return true",
    )?;
    check(
        a,
        "review-filter",
        "const b=[...document.querySelectorAll('.list .tools button')].find(e=>e.textContent.includes('待核对'));if(!b)return false;b.click();return true",
    )?;
    check(
        a,
        "review-only",
        "const rows=document.querySelectorAll('.list .row');return rows.length===1&&rows[0].innerText.includes('QA review')",
    )?;
    check(
        a,
        "reports",
        "document.querySelector('[data-folder=Reports]').click();return true",
    )?;
    for (label, script) in [
        (
            "report-library",
            "return document.querySelector('.report-empty')?.textContent.includes('当前筛选范围内暂无报告')&&document.querySelectorAll('.report-filters button').length===6&&!document.querySelector('.graph')",
        ),
        (
            "report-daily",
            "document.querySelector('[data-kind=daily]').click();document.querySelector('[data-range=\"7\"]').click();return true",
        ),
        (
            "report-schedule",
            "document.querySelector('[data-schedule]').click();return true",
        ),
        (
            "report-schedule-page",
            "if(!document.querySelector('[data-section=rules].active')||document.querySelector('.subnav .active')?.textContent.trim()!=='定时报告'||document.querySelectorAll('.rule-line').length!==2)return false;document.querySelector('.settings-frame .tools button').click();return true",
        ),
        (
            "report-retained",
            r#"if(!document.querySelector('.reports [data-kind=daily].primary')||!document.querySelector('.reports [data-range="7"].primary'))return false;document.querySelector('[data-generate]').click();return true"#,
        ),
        (
            "report-no-model",
            "const p=document.querySelector('.report-plan');if(!p||!p.querySelector('[data-confirm]').disabled||p.querySelectorAll('[role=checkbox]:disabled').length!==1||!p.querySelector('.primary').textContent.includes('本周')||document.querySelector('dialog[open],[role=alert]'))return false;p.querySelector('.chips button:last-child').click();return true",
        ),
        (
            "report-change-period",
            "if(!document.querySelector('.report-plan .primary')?.textContent.includes('昨日'))return false;document.querySelector('.report-plan .lucide-chevron-left').parentElement.click();return true",
        ),
        (
            "report-back",
            "if(!document.querySelector('.report-filters'))return false;document.querySelector('[data-folder=Security]').click();return true",
        ),
    ] {
        check(a, label, script)?;
    }
    for (tab, marker) in [
        ("review", ".review-tabs button.active"),
        ("content", ".content-ready"),
        ("history", "h3"),
        ("trust", "input"),
        ("stats", ".metrics strong"),
    ] {
        check(
            a,
            &format!("open-{tab}"),
            &format!("document.querySelector('[data-security={tab}]').click();return true"),
        )?;
        check(
            a,
            &format!("security-{tab}"),
            &format!(
                "return !!document.querySelector('[data-security={tab}].active')&&!!document.querySelector('.security-center {marker}')&&!document.querySelector('[role=alert]')"
            ),
        )?;
    }
    check(
        a,
        "back-to-inbox",
        "document.querySelector('[data-folder=Inbox]').click();return true",
    )?;
    check(
        a,
        "inbox-returned",
        "return !!document.querySelector('.list .row')&&!document.querySelector('[role=alert]')",
    )?;
    click_close(a, &w, "win-tray-close")?;
    drop(w);
    let close_start = Instant::now();
    while a.get_webview_window("main").is_some() && close_start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(20));
    }
    println!("METRIC tray_close_ms={}", close_start.elapsed().as_millis());
    ensure!(a.get_webview_window("main").is_none(), "窗口未释放");
    thread::sleep(Duration::from_secs(2).saturating_sub(close_start.elapsed()));
    #[cfg(debug_assertions)]
    owl_tauri::verify_idle(a)?;
    println!("PASS tray");
    restore_main(
        a,
        "restore",
        "return !!document.querySelector('.row')&&document.querySelector('main').style.getPropertyValue('--page').trim()==='#211e2c'",
    )?;
    ensure!(
        db.visible(profiles.clone())
            .blocking_recv()??
            .iter()
            .any(|m| m.body.contains("owl-probe"))
    );
    #[cfg(windows)]
    {
        ensure!(
            !a.get_webview_window("main")
                .context("未恢复窗口")?
                .is_decorated()?
        );
        check(
            a,
            "win-restored-title",
            "return document.querySelectorAll('.top.windows .caption button').length===3",
        )?;
    }
    // 只在临时库中启用无凭据、无网络的测试后端。模拟上次已完成前 32 段。
    let key = ai::Config::preset(0);
    let mut settings = ai::Settings {
        active: Some(key.id.clone()),
        keys: vec![key.clone()],
        ..Default::default()
    };
    settings.access.allowed.extend([
        ai::Capability::Read,
        ai::Capability::MailRead,
        ai::Capability::Analyze,
        ai::Capability::Tasks,
        ai::Capability::Archive,
    ]);
    settings.access.on_demand = true;
    db.save_preference("ai_config", settings.clone())
        .blocking_recv()??;
    let messages = db.visible(profiles.clone()).blocking_recv()??;
    let original = messages
        .iter()
        .find(|m| m.id == "probe")
        .context("原信丢失")?;
    let scope = settings.scoped([original.owner.as_str()], ai::Source::Assistant);
    let mut request = scope.conversation_request(ai::Kind::TranslateMail, &[original], &[], "")?;
    request.translate_to(ai::Language::English)?;
    let mut job = ai::TranslationJob::begin(&request, None).context("缺少翻译计划")?;
    let _first = job.next_batch();
    let reply = (1..=32)
        .map(|i| format!("[[{i}]] translated-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    ensure!(job.append(&reply)?.is_none());
    let mut progress = owl_app::store::results::Artifact::new(
        owl_app::store::results::Kind::Translation,
        original,
        String::new(),
        ai::Source::Assistant,
        &key,
    );
    progress.progress = Some(job.progress());
    db.save_mail_result(progress).blocking_recv()??;
    check(
        a,
        "reopen-source",
        "document.querySelector('.list .row').click();return true",
    )?;
    check(
        a,
        "resume-translation",
        "const b=[...document.querySelectorAll('.reader button')].find(v=>v.textContent.includes('继续翻译'));if(!b)return false;b.click();return true",
    )?;
    check(
        a,
        "translated-last-batch",
        "const e=document.querySelector('.reader .report-output');return e?.textContent.includes('translated-34')&&e.textContent.includes('translated-1')&&!document.querySelector('[role=alert]')",
    )?;
    let versions = db
        .reader_results(Some(owl_app::store::chats::mail_ref(original)))
        .blocking_recv()??;
    ensure!(versions.iter().all(|v| v.progress.is_none()));
    println!("PASS translation-committed");
    check(
        a,
        "bilingual-open",
        "[...document.querySelectorAll('.reader button')].find(b=>b.textContent.includes('双语对照')).click();return true",
    )?;
    check(
        a,
        "bilingual-context",
        "const e=document.querySelector('.parallel[tabindex]');if(!e?.textContent.includes('translated-1'))return false;e.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,clientX:320,clientY:230}));return true",
    )?;
    check(
        a,
        "bilingual-revise",
        "document.querySelector('[data-retranslate]').click();return true",
    )?;
    check(
        a,
        "bilingual-version",
        "const text=document.querySelector('.report-output')?.textContent;return !!text&&text.includes('revised-first')&&text.includes('translated-34')",
    )?;
    let updated = db
        .reader_results(Some(owl_app::store::chats::mail_ref(original)))
        .blocking_recv()??;
    ensure!(
        updated.iter().any(|item| item
            .revises
            .is_some_and(|id| versions.iter().any(|v| v.id == id))
            && item.body.contains("revised-first"))
            && updated.len() > versions.len()
    );
    println!("PASS bilingual-preserve-prior");
    check(
        a,
        "on-demand-open",
        "document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
    )?;
    // 离线模型实际走三按钮授权，拒绝后保留输入，再确认单次与限时许可互不混淆。
    let mut asking = settings.clone();
    asking
        .access
        .set(ai::Capability::MailRead, ai::Decision::Ask);
    db.save_preference("ai_config", asking).blocking_recv()??;
    check(
        a,
        "on-demand-submit",
        "const e=document.querySelector('.assistant form input');e.value='probe';e.dispatchEvent(new Event('input'));document.querySelector('.assistant form button').click();return true",
    )?;
    native::check(a, "deny-ai", "拒绝")?;
    check(
        a,
        "denied-keeps-text",
        "const input=document.querySelector('.assistant form input');const b=document.querySelector('.assistant form button');if(input.value!=='probe'||b.disabled||document.querySelector('.assistant article'))return false;b.click();return true",
    )?;
    native::check(a, "allow-once", "仅本次允许")?;
    check(
        a,
        "on-demand-authorized",
        "return document.querySelector('.assistant article')?.textContent.includes('QA on demand')===true",
    )?;
    check(
        a,
        "ask-again",
        "if(document.querySelector('.bindings').innerText.includes('撤销授权'))return false;const e=document.querySelector('.assistant form input');e.value='probe';e.dispatchEvent(new Event('input'));document.querySelector('.assistant form button').click();return true",
    )?;
    native::check(a, "allow-session", "本会话允许 15 分钟")?;
    check(
        a,
        "revoke-session",
        "const b=[...document.querySelectorAll('.bindings button')].find(b=>b.innerText.includes('撤销授权'));if(!b)return false;b.click();return true",
    )?;
    check(
        a,
        "session-revoked",
        "return !document.querySelector('.bindings').innerText.includes('撤销授权')",
    )?;
    db.save_preference("ai_config", settings.clone())
        .blocking_recv()??;
    // 工具箱中的一次性分类必须经过确认，不能修改自动化规则。
    for (label, script) in [
        (
            "toolbox-open",
            "document.querySelector('.ai-tabs button:last-child').click();return true",
        ),
        (
            "toolbox-history",
            "document.querySelector('[data-tool=quadrant]').click();return true",
        ),
        (
            "history-denied",
            "const b=document.querySelector('[role=alert] button');if(!b||document.querySelector('dialog[open]'))return false;b.click();return true",
        ),
    ] {
        check(a, label, script)?;
    }
    ensure!(
        db.planner()
            .blocking_recv()??
            .analysis(original)
            .quadrant
            .is_none()
    );
    settings.access.allowed.insert(ai::Capability::Organize);
    db.save_preference("ai_config", settings.clone())
        .blocking_recv()??;
    for (label, script) in [
        (
            "history-granted",
            "document.querySelector('[data-tool=quadrant]:enabled').click();return true",
        ),
        ("history-review", "确认处理"),
        (
            "history-saved",
            "return document.querySelector('.toolbox [role=status]')?.innerText.includes('已处理 1')",
        ),
        (
            "history-extract",
            "document.querySelector('[data-tool=extract]:enabled').click();return true",
        ),
        ("history-extract-review", "确认处理"),
        (
            "history-extract-saved",
            "return document.querySelector('.toolbox [role=status]')?.innerText.includes('已处理 1')",
        ),
        (
            "toolbox-daily",
            "document.querySelector('[data-tool=daily]').click();return true",
        ),
        (
            "toolbox-plan",
            "if(!document.querySelector('.report-plan .primary')?.innerText.includes('昨日'))return false;document.querySelector('.report-plan .lucide-chevron-left').parentElement.click();return true",
        ),
    ] {
        if matches!(label, "history-review" | "history-extract-review") {
            native::check(a, label, script)?;
        } else {
            check(a, label, script)?;
        }
    }
    ensure!(
        db.planner()
            .blocking_recv()??
            .analysis(original)
            .quadrant
            .is_some()
    );
    ensure!(
        !db.ai_preferences()
            .blocking_recv()??
            .0
            .automation
            .enabled
            .contains(&ai::RuleId::Quadrant)
    );
    ensure!(db.planner().blocking_recv()??.analysis(original).extracted);
    println!("PASS history-isolated");
    // 在无网络模型上走完整手动生成、回到原信、删除和持久化流程。
    for (label, script) in [
        (
            "report-enabled",
            "document.querySelector('[data-folder=Reports]').click();return true",
        ),
        (
            "report-generate",
            "document.querySelector('[data-generate]').click();return true",
        ),
        (
            "report-deselect",
            "const e=document.querySelector('.report-plan [role=checkbox]');if(e?.getAttribute('aria-checked')!=='true'||e.disabled)return false;e.click();return true",
        ),
        (
            "report-reselect",
            "if(!document.querySelector('[data-confirm]').disabled)return false;document.querySelector('.report-plan [role=checkbox]').click();return true",
        ),
        (
            "report-submit",
            "const e=document.querySelector('[data-confirm]');if(e.disabled)return false;e.click();return true",
        ),
        (
            "report-generated",
            "return document.querySelector('.report-detail .report-output')?.innerText.includes('Offline report body')&&!!document.querySelector('[data-source]:enabled')",
        ),
        (
            "report-source",
            "document.querySelector('[data-source]').click();return true",
        ),
        (
            "report-source-open",
            "if(!document.querySelector('.reader'))return false;document.querySelector('[title=返回报告]').click();return true",
        ),
        (
            "report-source-return",
            "if(!document.querySelector('.report-detail')||document.querySelector('.reader,.planner'))return false;document.querySelector('[title=返回报告列表]').click();return true",
        ),
        (
            "report-preview",
            "const c=document.querySelector('.report-card');if(!c?.innerText.includes('QA report')||!c.innerText.includes('手动报告'))return false;c.querySelector('button').click();return true",
        ),
        (
            "report-delete",
            "document.querySelector('.report-detail [title=删除报告]').click();return true",
        ),
        ("report-confirm", "删除智能报告"),
        (
            "report-removed",
            "return !!document.querySelector('.report-empty')&&!document.querySelector('dialog[open],.report-card,[role=alert]')",
        ),
    ] {
        if label == "report-confirm" {
            native::check(a, label, script)?;
        } else {
            check(a, label, script)?;
        }
    }
    ensure!(db.results(None).blocking_recv()??.is_empty());
    ensure!(
        db.visible(profiles.clone())
            .blocking_recv()??
            .iter()
            .any(|m| m.id == "probe")
    );
    ensure!(
        !db.ai_preferences()
            .blocking_recv()??
            .0
            .automation
            .enabled
            .contains(&ai::RuleId::Weekly)
    );
    println!("PASS report-preserves-mail-and-schedule");
    // 不发任何系统通知，验证待办开关关闭时应用内仍能查看和关闭到期提醒。
    let mut notices = db.desktop_preferences().blocking_recv()??;
    notices.tasks = false;
    db.save_preference("desktop_preferences", notices)
        .blocking_recv()??;
    let mut due = owl_app::todo::Todo::new(owl_app::todo::Quadrant::Q2, None);
    due.title = "QA task alert".into();
    due.due = Some(chrono::Local::now().timestamp() - 5);
    db.save_todos(owl_app::todo::Change {
        put: vec![due.clone()],
        ..Default::default()
    })
    .blocking_recv()??;
    for _ in 0..90 {
        if db.planner().blocking_recv()??.task(due.id)?.notified {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    check(
        a,
        "reminder-banner",
        "const b=document.querySelector('.due-banner'); if(!b?.innerText.includes('QA task alert'))return false;b.querySelector('.primary').click();return true",
    )?;
    check(
        a,
        "reminder-view",
        "const b=document.querySelector('.due-banner dialog[open]');if(!b?.innerText.includes('QA task alert'))return false;b.querySelector('button').click();return true",
    )?;
    check(
        a,
        "reminder-dismiss",
        "return !document.querySelector('.due-banner')",
    )?;
    let after = db.planner().blocking_recv()??.task(due.id)?;
    ensure!(after.notified && !after.done);
    // 可选压力回归只操作本次临时库，固定上限防止误开启长时间循环。
    let cycles = if std::env::args().any(|arg| arg == "--long-tray") {
        48
    } else if std::env::args().any(|arg| arg == "--stress-tray") {
        12
    } else {
        3
    };
    for i in 1..=cycles {
        check(
            a,
            &format!("cycle-inbox-{i}"),
            "document.querySelector('[data-folder=Inbox]').click();return true",
        )?;
        if i == cycles {
            // 最后一轮保持助手独立打开，仍只关闭一次主窗口，检查两个窗口联动回收。
            check(
                a,
                "cycle-open-assistant",
                "if(!document.querySelector('.assistant'))document.querySelector('.top .lucide-sparkles').parentElement.click();return true",
            )?;
            check(
                a,
                "cycle-detach-assistant",
                "document.querySelector('.assistant .tools .lucide-external-link').parentElement.click();return true",
            )?;
            check(
                a,
                "floating-cycle-ready",
                "return !!document.querySelector('.floating .ai-tabs')",
            )?;
        }
        let main = a.get_webview_window("main").context("缺少窗口")?;
        let started = std::time::Instant::now();
        click_close(a, &main, &format!("win-cycle-close-{i}"))?;
        drop(main);
        // 不补点关闭按钮。记录宿主移除窗口的延迟，保留原来的两秒资源核对。
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while a.get_webview_window("main").is_some() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        println!(
            "METRIC cycle={i} window_close_ms={} removed={}",
            started.elapsed().as_millis(),
            a.get_webview_window("main").is_none()
        );
        thread::sleep(deadline.saturating_duration_since(std::time::Instant::now()));
        #[cfg(debug_assertions)]
        owl_tauri::verify_idle(a)?;
        println!("PASS idle-sync-{i}");
        // Windows 长测最后一轮跨过创建环境的空闲期限，覆盖冷启动及助手联动销毁。
        #[cfg(windows)]
        if i == 48 {
            thread::sleep(Duration::from_secs(30));
            #[cfg(debug_assertions)]
            ensure!(
                owl_tauri::verify_released(a),
                "长时间退到托盘后持有界面资源"
            );
        }
        restore_main(
            a,
            &format!("cycle-restored-{i}"),
            "return !!document.querySelector('.list .row')&&!document.querySelector('[role=alert]')",
        )?;
        let rows = db.visible(profiles.clone()).blocking_recv()??;
        ensure!(
            rows.iter().any(|m| m.id == "probe")
                && rows
                    .iter()
                    .any(|m| m.body.contains("owl-probe") && m.markdown.is_some())
        );
        println!("PASS cycle-draft-{i}");
    }
    println!("PASS complete");
    Ok(())
}
/// 显式验收不接入服务器，实际启动与产品同入口的沙箱，分开统计冷启动和热批次。
#[cfg(debug_assertions)]
fn verify_sandbox() -> Result<()> {
    use owl_app::mail::{Sources, inline_png, sandbox};
    let raw = concat!(
        "From: Owl <test@example.invalid>\r\nSubject: Isolated\r\n",
        "Message-ID: <id@example.invalid>\r\nContent-Type: multipart/mixed; boundary=owl\r\n\r\n",
        "--owl\r\nContent-Type: text/html; charset=utf-8\r\n\r\n",
        "<table><tr><td>示例</td></tr></table><img src='https://img.example.invalid/a.png'>",
        "<a href='https://example.invalid/page'>Link</a>\r\n",
        "--owl\r\nContent-Type: application/octet-stream\r\n",
        "Content-Disposition: attachment; filename=sample.bin\r\n\r\n",
        "ABC\r\n--owl--\r\n"
    )
    .as_bytes();
    let start = Instant::now();
    let m = sandbox::verify_message(raw)?;
    ensure!(m.subject == "Isolated" && m.body.contains("示例") && m.files.len() == 1);
    ensure!(m.files[0].bytes.as_deref().is_some_and(|v| v == b"ABC"));
    let web = m.web.context("缺少邮件排版")?;
    ensure!(web.markup.contains("示例") && !web.markup.contains("https://"));
    println!(
        "METRIC sandbox_mail_cold_us={}",
        start.elapsed().as_micros()
    );
    let start = Instant::now();
    for _ in 0..50 {
        let next = sandbox::verify_message(raw)?;
        ensure!(next.web.as_ref().is_some_and(|w| w.markup == web.markup));
        ensure!(next.files[0].id != m.files[0].id);
    }
    println!("METRIC sandbox_batch_50_us={}", start.elapsed().as_micros());
    let sources = Sources::local(raw, "id@example.invalid", |_| None)?;
    ensure!(
        sources.links.len() == 1 && sources.web.as_ref().is_some_and(|w| w.markup == web.markup)
    );
    ensure!(Sources::local(raw, "wrong", |_| None).is_err());
    let png = include_bytes!("../../../assets/owl.png");
    let start = Instant::now();
    ensure!(inline_png(png)?.starts_with(b"\x89PNG"));
    println!(
        "METRIC sandbox_image_cold_us={}",
        start.elapsed().as_micros()
    );
    ensure!(inline_png(b"not an image").is_err());
    ensure!(inline_png(png)?.starts_with(b"\x89PNG"));
    println!("PASS isolated-mail-and-images");
    // 同一封模拟原信自动同步拒绝，只有单选通道允许超过 16 MiB。
    owl_app::sync::Skipped::decode_sample()?;
    println!("PASS isolated-selected-mail");
    // 可选的进程观测窗口。保留宿主，便于独立核对两个通道的空闲回收与内存占用。
    if std::env::args().any(|arg| arg == "--measure-idle") {
        std::thread::sleep(std::time::Duration::from_millis(6500));
    }
    Ok(())
}

/// 所有数据都创建在本次进程私有的临时目录。
fn main() -> Result<()> {
    owl_app::mail::sandbox::enter();
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| arg == "--sandbox-only") {
        return verify_sandbox();
    }
    let started = std::time::Instant::now();
    ensure!(cfg!(debug_assertions), "仅允许调试构建");
    let tmp = tempfile::tempdir()?;
    // 只读入验收脚本生成的单个合成库，目录指针、凭据与配置文件均不导入。
    let legacy = std::env::args().any(|arg| arg == "--legacy-ui");
    if legacy {
        let fixture = std::env::current_dir()?.join("legacy-106.sqlite");
        ensure!(
            fixture.is_file()
                && !fixture.is_symlink()
                && fixture.metadata()?.len() < 16 * 1024 * 1024
        );
        std::fs::copy(fixture, tmp.path().join("mail.sqlite"))?;
    }
    let mut data = Application::open_at(
        tmp.path(),
        AssistantService::new(Arc::new(Offline), Arc::new(Local)),
    )?;
    let product = Product {
        identifier: "com.owl.desktop.verification",
        name: "Owl QA",
        ..Product::DEVELOPMENT
    };
    data.product = product;
    if legacy {
        ensure!(
            data.profiles.vault.is_empty()
                && data.profiles.accounts.len() == 1
                && data.profiles.accounts[0].email == "work@example.com"
                && data.mails.len() == 2
                && data.mails.iter().any(|m| m.id == "old-test")
        );
        let db = data.db.clone();
        return owl_tauri::launch(
            product,
            move || Ok((data, tmp)),
            move |app| {
                thread::spawn(move || {
                    if let Err(e) = legacy_ui(&app, &db) {
                        eprintln!("FAIL {e}");
                        std::process::exit(1)
                    }
                    println!("PASS complete");
                    app.exit(0);
                });
            },
        );
    }
    let a = Account {
        email: "work@example.com".into(),
        imap: "imap.example.invalid".into(),
        smtp: "smtp.example.invalid".into(),
    };
    let mut profiles = Profiles::from_legacy(a.clone());
    let m=Mail{id:"probe".into(),owner:a.key(),subject:"Example".into(),from:"test@example.invalid".into(),body:"Fallback".into(),web:Some(Arc::new(WebDocument{version:2,markup:r#"<table><tr><td>SAMPLE</td></tr></table><img src="https://example.invalid" onerror="alert(1)">"#.into(),images:vec![]})),..Default::default()};
    use owl_app::model::reading::{Body, Node, Run};
    let mut m = m;
    m.time = chrono::Local::now().timestamp();
    m.body = (1..=34)
        .map(|i| format!("第{i}段"))
        .collect::<Vec<_>>()
        .join("\n");
    m.reading = Some(Arc::new(Body::Html(
        m.body
            .lines()
            .map(|line| {
                Node::Line(vec![Run {
                    text: line.into(),
                    anchor: None,
                    href: None,
                    font: Default::default(),
                }])
            })
            .collect(),
    )));
    let db = data.db.clone();
    let mut chat = owl_app::store::chats::Session::new(Some(&m));
    chat.title = "Owl QA history".into();
    db.save_session(&chat, false).blocking_recv()??;
    if std::env::args().any(|arg| arg == "--scope-ui") {
        // 四个隔离邮箱各有一封已检查邮件，编号相同，末个停用。
        for name in ["studio", "archive", "paused"] {
            profiles.upsert(
                None,
                Account {
                    email: format!("{name}@example.invalid"),
                    ..a.clone()
                },
            )?;
        }
        for index in 0..4 {
            profiles.select(index)?;
            let sample = Mail {
                id: "scope".into(),
                subject: format!("Sample {index}"),
                owner: profiles.accounts[index].key(),
                security: Some(Default::default()),
                folder: owl_app::model::Folder::Inbox,
                time: 1760000000,
                ..Default::default()
            };
            db.activate(profiles.clone(), vec![sample])
                .blocking_recv()??;
        }
        profiles.toggle(3)?;
        profiles.all();
        data.mails = db.activate(profiles.clone(), vec![]).blocking_recv()??;
        ensure!(data.mails.len() == 3);
    } else if std::env::args().any(|arg| arg == "--list-restore-ui") {
        // 每一行只含合成内容。带脱敏链接的正文与模型输入不同，存储的局部译文仍能匹配。
        let samples=(0..160).map(|i|Mail{
            id:format!("row-{i}"),owner:a.key(),time:1760000000-i,
            folder:owl_app::model::Folder::Inbox,subject:format!("Newsletter {i}"),
            from:"sample@example.invalid".into(),body:"Industry news\nhttps://example.invalid/verify".into(),
            reading:Some(Arc::new(Body::Html(vec![Node::Line(vec![Run{text:"Industry news".into(),anchor:None,href:None,font:Default::default()}])]))),
            web:Some(Arc::new(WebDocument{version:WebDocument::VERSION,markup:"<table><tr><td><strong>Industry news</strong></td></tr></table><p>Footer</p>".into(),images:vec![]})),
            ..Default::default()
        }).collect();
        data.mails = db.activate(profiles.clone(), samples).blocking_recv()??;
        for i in [52, 124] {
            let mail = &data.mails[i];
            let source = ai::Privacy::default().protect(mail).body;
            ensure!(source != mail.body);
            let mut result = owl_app::store::results::Artifact::new(
                owl_app::store::results::Kind::Translation,
                mail,
                String::new(),
                ai::Source::Assistant,
                &ai::Config::preset(0),
            );
            result.set_translation(
                ai::TranslationPlan::for_mail(mail, &source, ai::Language::Chinese, false),
                "[[1]] 行业动态",
            );
            result.translation.as_mut().unwrap().partial = true;
            db.save_mail_result(result).blocking_recv()??;
        }
    } else if std::env::args().any(|arg| arg == "--sort-ui") {
        // 专用排序样本覆盖同象限两封邮件、已读与未读交错、最新邮件未分类。
        use owl_app::todo::{Analysis, Change, Quadrant::*};
        let mut samples = vec![];
        for (i, quadrant) in [Some(Q1), Some(Q4), Some(Q2), Some(Q1), Some(Q3), None]
            .into_iter()
            .enumerate()
        {
            let id = ((b'A' + i as u8) as char).to_string();
            samples.push(Mail {
                id: id.clone(),
                subject: id.clone(),
                owner: a.key(),
                time: 1760000000 + i as i64,
                from: "sort@example.invalid".into(),
                body: "Offline sort sample".into(),
                unread: matches!(i, 0 | 2),
                folder: owl_app::model::Folder::Inbox,
                ..Default::default()
            });
            db.save_todos(Change {
                label: Some((
                    a.key(),
                    id,
                    Analysis {
                        quadrant,
                        ..Default::default()
                    },
                )),
                ..Default::default()
            })
            .blocking_recv()??;
        }
        data.mails = db.activate(profiles.clone(), samples).blocking_recv()??;
    } else {
        let draft = Mail {
            id: "qa-review".into(),
            owner: a.key(),
            folder: owl_app::model::Folder::Drafts,
            awaiting_confirmation: true,
            subject: "QA review".into(),
            ..Default::default()
        };
        if std::env::args().any(|arg| arg == "--reader-ui") {
            use owl_app::safety::content::{Item, Kind};
            // 首个来源只存在于缓存，第二个只通过旧排版和原信回读匹配。禁止外联。
            #[cfg(debug_assertions)]
            owl_app::mail::register_offline(owl_app::mail::OfflineMail {
                matches: |email, imap, smtp| {
                    email == "work@example.com"
                        && imap == "imap.example.invalid"
                        && smtp == "smtp.example.invalid"
                },
                original: |_, id, mid| {
                    if id == "legacy" && mid == "legacy@example.invalid" {
                        return Some(b"Message-ID: <legacy@example.invalid>\r\nContent-Type: text/html\r\n\r\n<table><tr><td><b>Order ready</b></td><td><a href='https://example.org/private-token'>Unmatched</a></td></tr></table>");
                    }
                    (id == "probe" && mid == "cached@example.invalid").then_some(
                    b"Message-ID: <cached@example.invalid>\r\nContent-Type: text/html\r\n\r\n<p>Hi<img width='16px' src='https://img.example.invalid/x.png'><img alt='ok' height='18' src='https://old.example.invalid/y.png'></p>"
                )
                },
                image: |url| {
                    (url == "https://old.example.invalid/y.png")
                        .then_some(include_bytes!("../../../assets/owl.png"))
                },
            });
            m.message_id = "cached@example.invalid".into();
            m.html_signals = Some(owl_app::safety::Findings {
                remote_images: true,
                resources: vec![
                    Item::new(Kind::Image, "img.example.invalid"),
                    Item::new(Kind::Image, "old.example.invalid"),
                ],
                ..Default::default()
            });
            m.web = Some(Arc::new(WebDocument {
                version: WebDocument::VERSION,
                markup: r#"<p>Hi<img width="16px" alt="图片未加载"><img alt="ok" height="18"></p>"#
                    .into(),
                images: vec![
                    (
                        9,
                        owl_app::model::reading::ImageSource::Remote("img.example.invalid".into()),
                        0,
                    ),
                    (
                        r#"<p>Hi<img width="16px" alt="图片未加载"><img"#.len(),
                        owl_app::model::reading::ImageSource::Remote("old.example.invalid".into()),
                        0,
                    ),
                ],
            }));
        }
        let mut samples = vec![m, draft];
        if std::env::args().any(|arg| arg == "--reader-ui") {
            let old = Mail {
                id: "legacy".into(),
                owner: a.key(),
                folder: owl_app::model::Folder::Inbox,
                subject: "Old notification".into(),
                message_id: "legacy@example.invalid".into(),
                body: "Order ready".into(),
                from: "orders@example.invalid".into(),
                starred: true,
                time: samples[0].time - 60,
                ..Default::default()
            };
            samples.push(old);
        }
        data.mails = db.activate(profiles.clone(), samples).blocking_recv()??;
        if let Some(old) = data.mails.iter().find(|m| m.id == "legacy") {
            let mut item = owl_app::store::results::Artifact::new(
                owl_app::store::results::Kind::Translation,
                old,
                String::new(),
                ai::Source::Assistant,
                &ai::Config::preset(0),
            );
            item.set_translation(
                ai::TranslationPlan::new(&old.body, ai::Language::Chinese, false),
                "[[1]] 订单已就绪",
            );
            db.save_mail_result(item).blocking_recv()??;
        }
        let summary = owl_app::store::results::Artifact::new(
            owl_app::store::results::Kind::Summary,
            data.mails.iter().find(|m| m.id == "probe").unwrap(),
            "QA local summary".into(),
            ai::Source::Assistant,
            &ai::Config::preset(0),
        );
        db.save_mail_result(summary).blocking_recv()??;
        if std::env::args().any(|arg| arg == "--reader-ui") {
            use owl_app::safety::content::{Item, Kind, Rule};
            let mail = data
                .mails
                .iter()
                .find(|m| m.id == "probe")
                .context("没有测试原信")?;
            let old = Item::new(Kind::Image, "old.example.invalid");
            db.set_content_rule(
                None,
                Some(Rule::sender(mail, &old).context("缺少旧版图片来源")?),
            )
            .blocking_recv()??;
            let item = Item::new(Kind::Image, "img.example.invalid");
            let doc = owl_app::store::pictures::Document::new(mail).context("缺少排版")?;
            db.set_content_rule(None, Some(Rule::sender(mail, &item).context("缺少来源")?))
                .blocking_recv()??;
            db.put_pictures(
                doc,
                item,
                vec![None],
                vec![(0, include_bytes!("../../../assets/owl.png").to_vec())],
            )
            .blocking_recv()??;
            let key = ai::Config::preset(0);
            let mut settings = ai::Settings {
                active: Some(key.id.clone()),
                keys: vec![key],
                ..Default::default()
            };
            settings.access.allowed.extend([
                ai::Capability::MailRead,
                ai::Capability::Read,
                ai::Capability::Archive,
            ]);
            db.save_preference("ai_config", settings)
                .blocking_recv()??;
        }
    }
    // 只在隔离的无凭据库通过正常收取事务生成两封同主题来信。
    if std::env::args().any(|arg| arg == "--junk-ui") {
        let incoming = (1..=2)
            .map(|uid| Mail {
                id: format!("sent-Junk-7-{uid}"),
                message_id: format!("item{uid}@example.invalid"),
                folder: owl_app::model::Folder::Spam,
                server_spam: true,
                server_read_only: true,
                unread: true,
                spam_checked: true,
                subject: "QA duplicate subject".into(),
                from: "test@example.invalid".into(),
                body: format!("Test message {uid}"),
                time: chrono::Local::now().timestamp() - uid,
                ..Mail::default()
            })
            .collect();
        let (added, _) = db
            .ingest_snapshot(a.clone(), incoming, None, vec![])
            .blocking_recv()??;
        ensure!(added.len() == 2 && profiles.vault.is_empty());
        data.mails = db.visible(profiles.clone()).blocking_recv()??;
    }
    data.profiles = profiles.clone();
    if std::env::args().any(|arg| arg == "--services-ui") {
        services::seed(&mut data)?;
    } else if std::env::args().any(|arg| arg == "--other-ui") {
        other::seed(&mut data)?;
    }
    // 仅独立验收程序的合成库允许预置英文，覆盖菜单和首个弹窗的启动语言。
    if std::env::args().any(|v| v == "--english") {
        ensure!(
            std::env::args()
                .any(|v| matches!(v.as_str(), "--other-ui" | "--services-ui" | "--junk-ui"))
        );
        let prefs = owl_app::store::modules::ModulePreferences::new(&data.db, "owl.language")?;
        tauri::async_runtime::block_on(prefs.save("en".to_owned()))?;
    }
    owl_tauri::launch(
        product,
        move || Ok((data, tmp)),
        move |a| {
            thread::spawn(move || {
                // 统计从进程入口（含生成测试库）到首条邮件可用的总毫秒数。
                let ready = check(
                    &a,
                    "first-visible-message",
                    "const row=document.querySelector('.list .row');return !!row && row.getBoundingClientRect().height>0",
                );
                if ready.is_ok() {
                    println!(
                        "METRIC startup_fixture_ms={}",
                        started.elapsed().as_millis()
                    );
                    #[cfg(windows)]
                    browser::observe(&a, "startup", None);
                }
                if let Err(e) = ready.and_then(|()| test(&a, db, profiles)) {
                    eprintln!("FAIL {e}");
                    std::process::exit(1)
                }
                a.exit(0);
            });
        },
    )
}
