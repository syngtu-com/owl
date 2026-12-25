//! 主窗口自定义标题栏。保留 GPUI 的原生窗口按钮、空白区拖动及双击行为。
//! @author Andersen
use super::*;
use gpui_kit::base::TestSupportExt;

/// 按钮和搜索框占用整列高度，控件之间的留白继续交给系统。
/// Windows 按完整命中列表识别标题栏，必须屏蔽底层拖动区，包括滚轮命中。
/// 子控件先处理鼠标，随后截断按下和松开，防止系统移动循环吞掉点击。
fn title_control(child: impl IntoElement) -> Div {
    h_flex()
        .h_full()
        .occlude()
        .child(child)
        .on_mouse_down(MouseButton::Left, |_, w, cx| {
            w.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Owl {
    /// 构建应用标题及主要操作区。
    pub(super) fn title(&self, width: f32, cx: &Context<Self>) -> TitleBar {
        let editing = self.editor.is_some() || self.page.is_some();
        let keys = if cfg!(target_os = "macos") {
            "⌘ K"
        } else {
            "Ctrl K"
        };
        TitleBar::new()
            .bg(rgb(palette().bar))
            .h(px(TITLE_HEIGHT))
            .border_color(rgb(palette().edge))
            .child(
                h_flex()
                    .size_full()
                    .gap_2()
                    .pr_3()
                    .child(img("owl.png").size(px(25.)))
                    .child(
                        text(self.product.name, 16., palette().text).font_weight(FontWeight::BOLD),
                    )
                    .when(!editing, |el| {
                        el.child(title_control(self.tool(
                            "side",
                            G::PanelLeft,
                            if self.compact_sidebar(width) {
                                "展开侧边栏"
                            } else {
                                "收起侧边栏"
                            },
                            A::Sidebar,
                            cx,
                        )))
                    })
                    .child(spacer())
                    .when(!editing, |el| {
                        el.child(
                            title_control(
                                control(&self.search)
                                    .small()
                                    .prefix(icon(G::Search, 15.))
                                    .cleanable(true)
                                    .when(self.query.is_empty(), |e| {
                                        e.suffix(
                                            text(keys, 11., palette().sub)
                                                .rounded(px(4.))
                                                .px_1()
                                                .bg(rgb(palette().active)),
                                        )
                                    }),
                            )
                            .id("title-search")
                            .test_support()
                            .w(px((width * 0.36).min(500.))),
                        )
                    })
                    .child(spacer())
                    .when(self.page.is_none(), |el| {
                        el.child(title_control(
                            self.tool(
                                "ai-toggle",
                                G::Sparkles,
                                if self.ai.window.is_some() {
                                    "显示助手窗口"
                                } else if self.ai.chat.is_some() {
                                    "收起 AI 助手"
                                } else {
                                    "打开 AI 助手"
                                },
                                A::Ai(Op::Open),
                                cx,
                            )
                            .when(self.ai.chat.is_some(), |b| b.bg(rgb(palette().active))),
                        ))
                    })
                    .when(!editing, |el| {
                        el.child(title_control(self.skin_menu(cx)))
                            .child(title_control(self.tool(
                                "sync",
                                G::RefreshCw,
                                if self.only_simulated() {
                                    "离线模拟邮箱无需同步"
                                } else {
                                    "同步已启用并登录的邮箱"
                                },
                                A::Sync,
                                cx,
                            )))
                            .child(title_control(self.tool(
                                "settings",
                                G::Settings,
                                "设置",
                                A::ResumeSettings,
                                cx,
                            )))
                    }),
            )
    }
}
