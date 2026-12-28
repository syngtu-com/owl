//! 用真实 GPUI 后端和匿名原信生成截图。仅在人工核对新图时显式更新基准。
//! @author Andersen
/// 视觉回归依赖调试接口，在发行构建中明确拒绝运行。
#[cfg(not(debug_assertions))]
fn main() {
    panic!("Mail visual tests require a debug build");
}
#[cfg(debug_assertions)]
#[path = "visual/appearance.rs"]
mod appearance;
/// 组织邮件模板在不同阅读宽度下的视觉回归。
#[cfg(debug_assertions)]
fn main() {
    owl_app::mail::sandbox::enter();
    regression::run();
}

#[cfg(debug_assertions)]
mod regression {
    use gpui_kit::{test::TestWindowExt, *};
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    /// 测试面板依次绑定样例 HTML、栏宽（像素）和共享点击计数。
    struct Panel(&'static str, f32, Arc<AtomicUsize>);
    impl Render for Panel {
        /// 绘制指定模板并记录交互结果。
        fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            if self.0 == "assistant" {
                use owl_render::markdown;
                let source = r#"### 同步检查

- [x] 校验邮箱
- [ ] 回复邮件

| 来源 | 数量 |
| --- | ---: |
| 通知 | 12 |

```rust
let count = 12;
```

$$
x^2 + \alpha = \frac{1}{2}
$$

```mermaid
flowchart LR
A[收件] --> B[归档]
```
"#;
                let chart = match self.1 as u32 {
                    360 => "pie title 处理状态\n\"未读\" : 2\n\"已读\" : 6",
                    600 => "xychart-beta\nx-axis [一,二,三]\nbar [3,8,5]",
                    _ => "xychart-beta\nx-axis [一,二,三]\nline [3,8,5]",
                };
                let source = &format!("{source}\n```mermaid\n{chart}\n```\n");
                let prepared = markdown::prepare(source).unwrap();
                let colors = owl_ui::theme::visual_document_colors();
                return div().size_full().bg(rgb(colors.page)).child(markdown::view(
                    colors,
                    "sample",
                    0,
                    source,
                    Some(&prepared),
                ));
            }
            if self.0.is_empty() {
                return div().size_full().child(owl_ui::visual_bilingual(self.1));
            }
            div()
                .size_full()
                .bg(rgb(0xffffff))
                .text_color(rgb(0x202124))
                .child(owl_ui::visual_mail(self.0, self.1, w, self.2.clone()))
        }
    }

    /// 在测试窗口中逐项执行视觉检查。
    pub(super) fn run() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = dir.join("../../target/mail-visual");
        std::fs::create_dir_all(&out).unwrap();
        super::appearance::run(&out);
        let mut app = HeadlessAppContext::with_platform(
            platform::current_platform(true).text_system(),
            std::sync::Arc::new(assets::Assets),
            platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        app.update(owl_ui::theme::apply);
        let workflow = include_str!("templates/workflow.html");
        for (name, html) in [
            ("workflow", workflow),
            (
                "offline",
                concat!("<!-- blocked -->", include_str!("templates/workflow.html")),
            ),
            ("security", include_str!("templates/security.html")),
            ("delivery", include_str!("templates/delivery.html")),
            ("meeting", include_str!("templates/meeting.html")),
            ("digest", include_str!("templates/digest.html")),
            ("thread", include_str!("templates/thread.html")),
            ("invoice", include_str!("templates/invoice.html")),
            ("notice", include_str!("templates/notice.html")),
            ("report", include_str!("templates/report.html")),
            ("card", include_str!("templates/card.html")),
            ("assistant", "assistant"),
            ("bilingual", ""),
            ("paired", include_str!("templates/paired.html")),
        ] {
            for width in [360, 480, 600, 768, 960, 1200] {
                if !matches!(name, "workflow" | "offline") && !matches!(width, 360 | 600 | 960) {
                    continue;
                }
                if matches!(name, "workflow" | "offline") {
                    // 宽度分组交叉覆盖三套皮肤，基准图保持原信配色。
                    app.update(|cx| {
                        owl_ui::theme::visual_mail_skin(
                            match width {
                                360 | 768 => 1,
                                480 | 960 => 2,
                                _ => 0,
                            },
                            cx,
                        )
                    });
                }
                if name == "assistant" {
                    app.update(|cx| {
                        owl_ui::theme::visual_mail_skin(
                            match width {
                                360 => 1,
                                600 => 0,
                                _ => 2,
                            },
                            cx,
                        )
                    });
                }
                if matches!(name, "bilingual" | "paired") {
                    app.update(|cx| owl_ui::theme::visual_mail_skin(0, cx));
                }
                let height = if name == "assistant" {
                    580.
                } else if matches!(
                    name,
                    "delivery" | "meeting" | "digest" | "thread" | "security"
                ) {
                    560.
                } else {
                    440.
                };
                let click = Arc::new(AtomicUsize::new(0));
                let observed = click.clone();
                let task = app.update(|cx| {
                    gpui_kit::open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(Bounds {
                                origin: Default::default(),
                                size: size(px(width as f32), px(height)),
                            })),
                            show: false,
                            focus: false,
                            ..Default::default()
                        },
                        cx,
                        move |_, cx| cx.new(|_| Panel(html, width as f32, observed)),
                    )
                });
                app.run_until_parked();
                let mut task = std::pin::pin!(task);
                let std::task::Poll::Ready(Ok((handle, _))) = task
                    .as_mut()
                    .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
                else {
                    panic!("open")
                };
                for _ in 0..3 {
                    app.update_window(handle, |_, w, cx| w.render_frame(cx))
                        .unwrap();
                    app.run_until_parked();
                }
                let shot = app.capture_screenshot(handle).unwrap();
                let file = format!("{name}-{width}");
                shot.save(out.join(format!("{file}.png"))).unwrap();
                let (sw, sh) = shot.dimensions();
                let step = 16 * sw / width;
                let mut sample = Vec::new();
                for y in (0..sh).step_by(step as usize) {
                    for x in (0..sw).step_by(step as usize) {
                        let mut ink = [0u32; 3];
                        for j in y..(y + step).min(sh) {
                            for i in x..(x + step).min(sw) {
                                for (v, p) in ink.iter_mut().zip(shot.get_pixel(i, j).0) {
                                    *v += u32::from(255 - p);
                                }
                            }
                        }
                        sample.extend(ink.map(|v| (v / (step * step)) as u8));
                    }
                }
                assert!(sample.iter().any(|v| *v > 22), "{file} blank");
                if name == "assistant" && width == 360 {
                    // 饼图要能区分两项，不能退回单色圆盘或源码。
                    for [r, g, b] in [[56u8, 124, 235], [22, 160, 132]] {
                        assert!(
                            shot.pixels()
                                .filter(|p| p[0].abs_diff(r) < 5
                                    && p[1].abs_diff(g) < 5
                                    && p[2].abs_diff(b) < 5)
                                .take(100)
                                .count()
                                >= 100
                        );
                    }
                }
                let path = dir.join(format!("tests/templates/{file}.rgb"));
                if std::env::var("OWL_BLESS_VISUAL")
                    .is_ok_and(|v| v == "1" || v == name || v == file)
                {
                    std::fs::write(&path, &sample).unwrap();
                } else {
                    let baseline = std::fs::read(&path).unwrap();
                    assert_eq!(baseline.len(), sample.len());
                    let diff: Vec<_> = sample
                        .iter()
                        .zip(baseline)
                        .map(|(a, b)| a.abs_diff(b))
                        .collect();
                    let mean = diff.iter().map(|n| f32::from(*n)).sum::<f32>() / diff.len() as f32;
                    let peak = diff.iter().max().unwrap();
                    assert!(
                        mean <= 1.25 && *peak <= 32,
                        "{file} mean={mean}, peak={peak}"
                    );
                }
                if width == 360 && matches!(name, "notice" | "report") {
                    let points = if name == "notice" {
                        [(88., 32.), (152., 285.)]
                    } else {
                        [(108., 16.), (200., 227.)]
                    };
                    let mut first = None;
                    for [a, b] in [points, [points[1], points[0]]] {
                        let start = point(px(a.0), px(a.1));
                        let end = point(px(b.0), px(b.1));
                        for event in [
                            PlatformInput::MouseDown(MouseDownEvent {
                                position: start,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position: end,
                                pressed_button: Some(MouseButton::Left),
                                ..Default::default()
                            }),
                            PlatformInput::MouseUp(MouseUpEvent {
                                position: end,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                        ] {
                            app.update_window(handle, |_, w, cx| {
                                w.dispatch_event(event, cx);
                                w.render_frame(cx);
                            })
                            .unwrap();
                            app.run_until_parked();
                        }
                        app.update_window(handle, |_, w, cx| w.render_frame(cx))
                            .unwrap();
                        let copied = app
                            .update_window(handle, |_, w, cx| {
                                base::TextSelection::selected_text(w, cx)
                            })
                            .unwrap();
                        if let Some(previous) = first.as_ref() {
                            assert_eq!(previous, &copied);
                        }
                        let normalized = copied.split_whitespace().collect::<Vec<_>>().join(" ");
                        if name == "notice" {
                            assert!(normalized.starts_with("通知中心 Monthly digest 本月已处理 128 封邮件（含 12 封重要邮件），请核对《本月服务报告》。"),"{copied:?}");
                            assert!(normalized.ends_with("查看完整说明，或打开 https://example.invalid/monthly/archive。 附注说明"),"{copied:?}");
                        } else {
                            assert!(normalized.starts_with("项目进度 Project 开发组 邮件阅读 已完成 任务 数量 回归测试 18 项 下周计划 发布检查 这里是表格后的正文"),"{copied:?}");
                        }
                        first = Some(copied);
                        app.capture_screenshot(handle)
                            .unwrap()
                            .save(out.join(format!("{file}-selection.png")))
                            .unwrap();
                        app.update_window(handle, |_, w, cx| base::TextSelection::clear(w, cx))
                            .unwrap();
                    }
                }
                assert_eq!(
                    click.load(Ordering::Relaxed),
                    0,
                    "selection must never open a link"
                );
                let positions: &[(f32, f32)] = match (name, width) {
                    ("meeting", 360) => &[(36., 247.), (36., 303.)],
                    ("invoice", 360) => &[(31., 302.)],
                    ("delivery", 360) => &[(28., 360.)],
                    ("notice", 360) => &[(206., 211.)],
                    // 中央文字与左侧内边距都应只激活一次同一原信槽位。
                    ("workflow" | "offline", 360) => &[(180., 215.), (96., 215.)],
                    _ => &[],
                };
                for (n, &(x, y)) in positions.iter().enumerate() {
                    let position = point(px(x), px(y));
                    app.update_window(handle, |_, w, cx| {
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                    })
                    .unwrap();
                    app.run_until_parked();
                    assert_eq!(
                        click.load(Ordering::Relaxed),
                        n + 1,
                        "click did not reach the verified label"
                    );
                }
                println!("ok {file}");
            }
        }
    }
}
