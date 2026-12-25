//! 三栏邮箱与独立的写信、账号表单。窄窗口将文件夹收为图标栏。
//! @author Andersen
mod appearance;
mod assistant_view;
mod assistant_window;
mod automation;
mod chat_mail;
mod credentials_view;
mod dock;
use dock::Dock;
mod content;
pub(super) mod content_preview;
mod execution;
mod history;
mod link_settings;
mod mail_icons;
mod outputs;
#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use outputs::visual_bilingual;
mod permissions;
pub(super) use outputs::{OutputOp, Outputs};
mod protection;
mod runtime_logs;
mod security_center;
mod writing;
pub(super) use content_preview::Preview;
pub(super) use writing::translate::Preview as DraftTranslation;
mod settings;
mod storage;
mod tasks;
mod timing;
use super::Action as A;
use super::*;
use chrono::{DateTime, Days};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::menu::ContextMenuExt;

use crate::store::layout::Density;

/// 虚拟列表和实际渲染共用一份行高计算，单位为逻辑像素。
struct RowMetrics {
    /// 上下留白。
    padding: f32,
    /// 普通摘要可隐藏，安全提示必须保留。
    summary: bool,
    /// 账号和四象限共用标签行。
    labels: bool,
}

impl RowMetrics {
    /// 根据显示偏好和邮件属性计算可见行。
    fn new(density: Density, labels: bool, risk: bool) -> Self {
        let padding = match density {
            Density::Compact => 6.,
            Density::Standard => 9.,
            Density::Comfortable => 14.,
        };
        Self {
            padding,
            summary: risk || density != Density::Compact,
            labels,
        }
    }

    /// 两行标题，中间间距 2 像素。额外行各包含 16 像素文字与 2 像素间距。
    fn height(&self) -> Pixels {
        let lines = u8::from(self.summary) + u8::from(self.labels);
        px(2. * self.padding + 1. + 38. + 18. * f32::from(lines))
    }
}

/// 按统一样式生成界面图标。
fn icon(g: G, size: f32) -> Icon {
    Icon::new(g).size(px(size))
}
/// 构造指定字号与颜色的文本元素。
fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(value.into())
}
/// 工具按钮占用的像素高度。
const ACTION_HEIGHT: f32 = 30.;
/// 标题区域预留的像素高度。
const TITLE_HEIGHT: f32 = 42.;
/// 工具栏占用的像素高度。
const BAR_HEIGHT: f32 = 46.;
/// 提示条占用的像素高度。
const ALERT_HEIGHT: f32 = 46.;
/// 表单标签的统一宽度。
const FORM_LABEL: f32 = 95.;
/// 表单各列的默认间距。
const FORM_GAP: f32 = 12.;

/// 对齐表单标题和输入组件。
fn form_row(label: &'static str, label_width: f32, value: impl IntoElement) -> Div {
    h_flex()
        .gap(px(FORM_GAP))
        .min_h(px(ACTION_HEIGHT))
        .flex_shrink_0()
        .child(
            text(label, 13., palette().sub)
                .w(px(label_width))
                .flex_shrink_0(),
        )
        .child(div().flex_1().min_w_0().child(value))
}
/// 统一交互控件的可点击区域。
fn control(field: &Field) -> Input {
    // Input::h 只作用于多行编辑器，单行输入框要设置外框样式。
    Styled::h(Input::new(field), px(ACTION_HEIGHT))
        .rounded(px(6.))
        .bg(rgb(palette().field))
}

/// 应用面板背景与边界样式。
fn surface() -> Div {
    v_flex()
        .rounded(px(8.))
        .bg(rgb(palette().list))
        .border_1()
        .border_color(rgb(palette().edge))
}

/// 展示操作提示和补充说明。
fn hint_box(message: impl Into<SharedString>) -> Div {
    h_flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .bg(rgb(palette().hover))
        .child(
            icon(G::Info, 15.)
                .text_color(rgb(palette().accent))
                .mt(px(2.)),
        )
        .child(
            text(message, 12.5, palette().sub)
                .line_height(relative(1.55))
                .flex_1()
                .min_w_0(),
        )
}
/// 列表操作列不随按钮文案或相邻文本宽度变化。
fn action_cell(button: Button, width: f32) -> Button {
    button
        .w(px(width))
        .h(px(ACTION_HEIGHT))
        .flex_shrink_0()
        .px_1()
}

/// 按折叠状态确定侧栏所占宽度。
fn sidebar_width(compact: bool) -> f32 {
    if compact { 55. } else { 188. }
}

/// 邮件工作区的栏宽分配。
struct MailPanes {
    /// 邮件列表可用宽度。
    list: f32,
    /// 阅读正文可用宽度。
    reader: f32,
}

impl MailPanes {
    /// 按窗口可用空间约束列表与阅读区。
    fn fit(work_width: f32, compact: bool, preferred: Option<f32>) -> Self {
        let available = work_width - sidebar_width(compact);
        let auto = (work_width * 0.25).clamp(264., 360.);
        let list = preferred
            .filter(|n| n.is_finite())
            .unwrap_or(auto)
            .clamp(232., (available - 350.).clamp(232., 480.));
        Self {
            list,
            reader: available - list,
        }
    }
}

/// 生成同一页面的分区导航。
fn section_tabs() -> Div {
    h_flex()
        .gap_1()
        .flex_wrap()
        .border_b_1()
        .border_color(rgb(palette().edge))
        .pb_2()
}
/// 占用剩余空间以分隔两侧操作。
fn spacer() -> Div {
    div().flex_1().min_w_0()
}
/// 应用页面标题层级样式。
fn heading(label: &str) -> Div {
    text(label.to_string(), 16., palette().text).font_weight(FontWeight::SEMIBOLD)
}
/// 构造带统一高度的工具栏。
fn bar() -> Div {
    h_flex()
        .h(px(BAR_HEIGHT))
        .bg(rgb(palette().side))
        .flex_shrink_0()
        .px_4()
        .gap_2()
        .border_b_1()
        .border_color(rgb(palette().edge))
}
/// 绘制内容分隔线。
fn line() -> Div {
    div().h(px(1.)).bg(rgb(palette().edge)).flex_shrink_0()
}
/// 按邮件时间生成列表日期。
fn date(time: i64, full: bool) -> String {
    let Some(date) = DateTime::from_timestamp(time, 0).map(|t| t.with_timezone(&Local)) else {
        return String::new();
    };
    let now = Local::now().date_naive();
    if full {
        return date.format("%Y年%-m月%-d日  %H:%M").to_string();
    }
    if date.date_naive() == now {
        date.format("%H:%M").to_string()
    } else if date.date_naive() == now - Days::new(1) {
        "昨天".into()
    } else {
        date.format("%m/%d").to_string()
    }
}
/// 展示邮箱服务商标识。
fn provider_badge(p: model::MailProvider, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .child(img(SharedString::from(format!("mail/{}.svg", p.id))).size(px(size)))
}
impl Owl {
    /// 按账号偏好选择头像。
    fn mailbox_avatar(&self, a: &Account, size: f32) -> Div {
        self.badge(a).render(a.address(), size)
    }
    /// 展示当前邮箱可识别的名称。
    fn mailbox_label(&self, m: &Mail, label: &str, size: f32) -> Div {
        let mut row = h_flex().gap_1().min_w_0();
        if let Some(a) = self.profiles.owner(m) {
            if !label.is_empty() {
                row = row.child(text(label.to_string(), size, palette().dim));
            }
            row = row.child(self.mailbox_avatar(a, size + 2.));
            row = row.child(
                text(a.email.clone(), size, palette().dim)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        }
        row
    }
}
/// 生成邮件列表中的发件人标记。
fn avatar(name: &str, size: f32) -> Div {
    let initial = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let (tone, ink) = if palette().dark {
        [
            (0x283c53, 0xbcdbff),
            (0x3a344f, 0xd6c8ff),
            (0x22433e, 0x9ce4d0),
            (0x493a32, 0xf1cfac),
            (0x323b49, 0xd6dfee),
        ]
    } else {
        [
            (0xdce9fb, 0x244e84),
            (0xe9e3fa, 0x574181),
            (0xd4ebe1, 0x1d5846),
            (0xf4e4d3, 0x704122),
            (0xe2e6ef, 0x3f4b63),
        ]
    }[initial.chars().next().unwrap() as usize % 5];
    h_flex()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .flex_shrink_0()
        .bg(rgb(tone))
        .child(text(initial, size * 0.44, ink).font_weight(FontWeight::MEDIUM))
}
/// 按文件夹类型选择图形。
fn folder_icon(f: Folder) -> G {
    match f {
        Folder::Inbox => G::Inbox,
        Folder::Drafts => G::FilePenLine,
        Folder::Sent => G::Send,
        Folder::Archive => G::Archive,
        Folder::Trash => G::Trash,
        Folder::Spam => G::MailWarning,
        Folder::Starred => G::Star,
        Folder::Unread => G::Mail,
        Folder::Files => G::Paperclip,
    }
}
impl Owl {
    /// 构造绑定窗口命令的按钮。
    fn button(
        &self,
        id: impl Into<ElementId>,
        g: G,
        label: &'static str,
        a: A,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .h(px(ACTION_HEIGHT))
            .px_2()
            .accessibility_label(label)
            .child(icon(g, 15.))
            .child(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
    }
    /// 生成带提示的工具操作。
    fn tool(
        &self,
        id: impl Into<ElementId>,
        g: G,
        label: &'static str,
        a: A,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .size(px(ACTION_HEIGHT))
            .rounded(px(6.))
            .p_0()
            .child(icon(g, 16.))
            .tooltip(label)
            .accessibility_label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, w, cx| this.act(a, w, cx)))
    }
    /// 构建应用标题及主要操作区。
    fn title(&self, width: f32, cx: &Context<Self>) -> TitleBar {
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
                    .w_full()
                    .gap_2()
                    .pr_3()
                    .child(img("owl.png").size(px(25.)))
                    .child(
                        text(self.product.name, 16., palette().text).font_weight(FontWeight::BOLD),
                    )
                    .when(!editing, |el| {
                        el.child(self.tool(
                            "side",
                            G::PanelLeft,
                            if self.compact_sidebar(width) {
                                "展开侧边栏"
                            } else {
                                "收起侧边栏"
                            },
                            A::Sidebar,
                            cx,
                        ))
                    })
                    .child(spacer())
                    .when(!editing, |el| {
                        el.child(
                            h_flex().w(px((width * 0.36).min(500.))).child(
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
                            ),
                        )
                    })
                    .child(spacer())
                    .when(self.page.is_none(), |el| {
                        el.child(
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
                        )
                    })
                    .when(!editing, |el| {
                        el.child(self.skin_menu(cx))
                            .child(self.tool(
                                "sync",
                                G::RefreshCw,
                                if self.only_simulated() {
                                    "离线模拟邮箱无需同步"
                                } else {
                                    "同步已启用并登录的邮箱"
                                },
                                A::Sync,
                                cx,
                            ))
                            .child(self.tool(
                                "settings",
                                G::Settings,
                                "设置",
                                A::ResumeSettings,
                                cx,
                            ))
                    }),
            )
    }
    /// 展示账号切换与邮件目录。
    fn sidebar(&self, compact: bool, short: bool, cx: &Context<Self>) -> Div {
        let folders = [
            Folder::Inbox,
            Folder::Drafts,
            Folder::Sent,
            Folder::Archive,
            Folder::Trash,
            Folder::Starred,
            Folder::Unread,
            Folder::Files,
            Folder::Spam,
        ];
        let mut nav = v_flex()
            .id("nav")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap(px(if short { 1. } else { 4. }))
            .px_2();
        for (i, f) in folders.into_iter().enumerate() {
            if i == 0 || i == 5 {
                if !compact && !short {
                    nav = nav.child(
                        text(
                            if i == 0 { "文件夹" } else { "智能邮箱" },
                            11.5,
                            palette().dim,
                        )
                        .pl_3()
                        .font_weight(FontWeight::MEDIUM)
                        .mt(px(if i == 0 { 8. } else { 15. }))
                        .mb_1(),
                    )
                } else if i == 5 {
                    nav = nav.child(div().my(px(if short { 2. } else { 8. })).child(line()))
                }
            }
            let count = self
                .mails
                .iter()
                .filter(|m| f.matches(m) && (f != Folder::Inbox || m.unread))
                .count();
            let active = f == self.folder && !self.planner.visible && !self.outputs.library;
            let item = h_flex()
                .id(("folder", i))
                .h(px(32.))
                .flex_shrink_0()
                .px_3()
                .gap_3()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(rgb(if active {
                    palette().accent
                } else {
                    palette().sub
                }))
                .when(active, |el| {
                    el.bg(rgb(palette().selected))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |el| el.hover(|el| el.bg(rgb(palette().hover))))
                .on_click(cx.listener(move |this, _, w, cx| this.act(A::Folder(f), w, cx)))
                .child(
                    icon(folder_icon(f), 16.)
                        .when(f == Folder::Starred, |e| e.text_color(rgb(palette().star)))
                        .when(f == Folder::Unread, |e| e.text_color(rgb(palette().unread))),
                )
                .when(!compact, |el| {
                    el.child(f.label()).child(spacer()).when(
                        count > 0 && !matches!(f, Folder::Sent | Folder::Trash | Folder::Archive),
                        |el| {
                            el.child(
                                text(
                                    count.to_string(),
                                    12.,
                                    match f {
                                        Folder::Starred => palette().star,
                                        Folder::Unread | Folder::Inbox => palette().unread,
                                        _ if active => palette().text,
                                        _ => palette().dim,
                                    },
                                )
                                .px(px(3.))
                                .font_weight(FontWeight::MEDIUM),
                            )
                        },
                    )
                })
                .when(compact, |el| {
                    el.tooltip(move |w, cx| tooltip::Tooltip::new(f.label()).build(w, cx))
                });
            nav = nav.child(item);
        }
        let pending = self
            .mails
            .iter()
            .filter(|m| m.needs_security_review())
            .count();
        nav = nav
            .child(
                div()
                    .my(px(if short { 2. } else { 8. }))
                    .mx_2()
                    .h(px(1.))
                    .bg(rgb(palette().edge))
                    .flex_shrink_0(),
            )
            .when(!compact && !short, |e| {
                e.child(text("工作区", 11.5, palette().dim).px_3().py_1())
            });
        nav = nav.child(
            h_flex()
                .id("security-nav")
                .h(px(32.))
                .flex_shrink_0()
                .px_3()
                .gap_3()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(rgb(palette().sub))
                .hover(|el| el.bg(rgb(palette().hover)))
                .on_click(
                    cx.listener(|this, _, w, cx| this.act(A::Guard(GuardAction::Open), w, cx)),
                )
                .child(
                    icon(G::ShieldAlert, 16.)
                        .when(pending > 0, |e| e.text_color(rgb(palette().warning))),
                )
                .when(!compact, |el| {
                    el.child("安全中心").child(spacer()).when(pending > 0, |e| {
                        e.child(text(pending.to_string(), 12., palette().warning))
                    })
                })
                .when(compact, |el| {
                    el.tooltip(|w, cx| tooltip::Tooltip::new("安全中心").build(w, cx))
                }),
        );
        nav = nav
            .child(self.todo_nav(compact, cx))
            .child(self.report_nav(compact, cx));
        let compose = if compact {
            self.tool("compose", G::SquarePen, "写邮件", A::New, cx)
        } else {
            self.button("compose", G::SquarePen, "写邮件", A::New, cx)
        };
        v_flex()
            .w(px(sidebar_width(compact)))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(rgb(palette().edge))
            .bg(rgb(palette().side))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_2()
                    .h(px(BAR_HEIGHT))
                    .child(compose.primary().rounded(px(9.)).h(px(32.)).w_full()),
            )
            .child(nav)
            .child(
                div()
                    .mx_2()
                    .my_3()
                    .flex_shrink_0()
                    .child(self.switcher(compact, cx)),
            )
    }
    /// 判断所选邮件是否支持任务操作。
    fn has_task_actions(&self, m: &Mail) -> bool {
        self.checked.is_none()
            && !m.restricted()
            && !matches!(m.folder, Folder::Drafts | Folder::Spam | Folder::Trash)
            && self.ai.settings.available(crate::ai::Kind::Summary)
            && self.ai.settings.available(crate::ai::Kind::Tasks)
    }
    /// 构造当前邮件可用的待办菜单。
    fn task_menu(&self, i: usize, m: &Mail, extract: bool, cx: &Context<Self>) -> impl IntoElement {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let entries = self
            .planner
            .data
            .todos
            .iter()
            .filter(|t| t.source.as_ref().is_some_and(|src| src.matches(m)))
            .map(|t| (t.id, t.title.clone()))
            .collect::<Vec<_>>();
        let count = entries.len();
        let target = cx.entity().downgrade();
        let key = crate::store::chats::mail_ref(m);
        Button::new("task-menu")
            .ghost()
            .small()
            .h(px(ACTION_HEIGHT))
            .px_1()
            .accessibility_label("邮件待办")
            .tooltip("新建或查看邮件待办")
            .child(icon(G::ListTodo, 15.))
            .when(extract, |b| b.child("待办"))
            .when(count > 0, |b| b.child(count.to_string()))
            .child(icon(G::ChevronDown, 12.))
            .dropdown_menu(move |mut menu, _, _| {
                let add = |label: String, a: A| {
                    let view = target.clone();
                    let key = key.clone();
                    PopupMenuItem::new(label).on_click(move |_, w, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if this.selected == Some(i)
                                && this
                                    .selected_mail()
                                    .is_some_and(|m| crate::store::chats::mail_ref(m) == key)
                            {
                                this.act(a, w, cx);
                            }
                        });
                    })
                };
                menu = menu
                    .min_w(px(160.))
                    .max_h(px(320.))
                    .item(add("新建待办".into(), A::Task(T::FromMail(i))));
                if extract {
                    menu = menu.item(add(
                        "AI 提取待办".into(),
                        A::Output(OutputOp::Run(crate::ai::Kind::Tasks, false)),
                    ))
                }
                if count > 0 {
                    menu = menu.separator()
                }
                for (id, name) in &entries {
                    menu = menu.item(add(name.chars().take(24).collect(), A::Task(T::Edit(*id))))
                }
                menu
            })
    }
    /// 判断列表行是否需要标出所属账号。
    fn show_account(&self) -> bool {
        self.profiles.unified && self.profiles.visible_count() > 1
    }
    /// 生成指定邮件的列表行。
    fn message_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let m = &self.mails[i];
        let choosing = self.checked.is_some();
        let chosen = self
            .checked
            .as_ref()
            .map_or(self.selected == Some(i), |keys| {
                keys.iter()
                    .any(|(owner, id)| m.owner == *owner && m.id == *id)
            });
        let priority = self.mail_priority(m);
        let metrics = RowMetrics::new(
            self.appearance.density,
            self.show_account() || priority.is_some(),
            m.needs_security_review(),
        );
        let preview = if !metrics.summary {
            String::new()
        } else if m.needs_security_review() {
            "安全提醒 · 已限制外链和自动处理".to_owned()
        } else {
            m.display_body()
                .trim()
                .chars()
                .take(100)
                .collect::<String>()
                .replace(['\r', '\n', '\t'], " ")
        };
        let weight = if m.unread {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        };
        let row = h_flex()
            .id(("mail", i))
            .relative()
            .items_start()
            .w_full()
            .h_full()
            .rounded(px(9.))
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(9.))
            .py(px(metrics.padding - 2.))
            .cursor_pointer()
            .when(chosen, |e| {
                e.bg(rgb(palette().selected)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(10.))
                        .bottom(px(10.))
                        .rounded_full()
                        .w(px(3.))
                        .bg(rgb(palette().accent)),
                )
            })
            .when(!chosen, |e| e.hover(|e| e.bg(rgb(palette().hover))))
            .on_click(cx.listener(move |this, ev: &ClickEvent, w, cx| {
                let action = if choosing || ev.modifiers().secondary(cx) {
                    A::Check(i)
                } else {
                    A::Select(i)
                };
                this.act(action, w, cx)
            }))
            .when(choosing || !self.appearance.hide_avatars, |e| {
                e.child(
                    h_flex()
                        .w(px(28.))
                        .flex_shrink_0()
                        .justify_center()
                        .pt(px(1.))
                        .child(if choosing {
                            chat_mail::check_mark(chosen)
                        } else {
                            avatar(m.contact(), 28.)
                        }),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .h(px(18.))
                            .gap(px(6.))
                            .child(
                                text(m.contact().to_owned(), 14., palette().text)
                                    .truncate()
                                    .min_w_0()
                                    .flex_1()
                                    .font_weight(if m.unread {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    }),
                            )
                            // 未读圆点与已读标签共用固定宽度，切换状态时发件人和日期不跳动。
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .justify_end()
                                    .w(px(if self.folder == Folder::Unread {
                                        24.
                                    } else {
                                        8.
                                    }))
                                    .when(self.folder == Folder::Unread && !m.unread, |e| {
                                        e.child(text("已读", 11., palette().sub).flex_shrink_0())
                                    })
                                    .when(m.unread, |e| {
                                        e.child(
                                            div()
                                                .size(px(8.))
                                                .rounded_full()
                                                .bg(rgb(palette().unread)),
                                        )
                                    }),
                            )
                            .child(
                                text(
                                    date(m.time, false),
                                    11.5,
                                    if m.unread {
                                        palette().accent
                                    } else {
                                        palette().dim
                                    },
                                )
                                .flex_shrink_0(),
                            ),
                    )
                    .child(
                        h_flex()
                            .h(px(18.))
                            .gap_1()
                            .child(
                                text(
                                    m.filtered(m.title()).into_owned(),
                                    13.,
                                    if chosen || m.unread {
                                        palette().text
                                    } else {
                                        palette().sub
                                    },
                                )
                                .font_weight(weight)
                                .truncate()
                                .min_w_0()
                                .flex_1(),
                            )
                            .when(!m.files.is_empty(), |e| {
                                e.child(icon(G::Paperclip, 13.).text_color(rgb(palette().sub)))
                            })
                            .when(m.starred, |e| {
                                e.child(text("★", 15., palette().star).flex_shrink_0())
                            }),
                    )
                    .when(metrics.summary, |e| {
                        e.child(
                            text(
                                if preview.is_empty() {
                                    "(无正文)".to_string()
                                } else {
                                    preview
                                },
                                12.,
                                if m.needs_security_review() {
                                    palette().warning
                                } else if chosen {
                                    palette().sub
                                } else {
                                    palette().dim
                                },
                            )
                            .line_height(px(16.))
                            .truncate(),
                        )
                    })
                    .when(metrics.labels, |e| {
                        e.child(
                            h_flex()
                                .h(px(16.))
                                .min_w_0()
                                .gap(px(8.))
                                .when_some(priority, |row, tag| row.child(tag))
                                .when(self.show_account(), |row| {
                                    row.child(self.mailbox_label(m, "", 11.).flex_1())
                                }),
                        )
                    }),
            );
        let target = cx.entity().downgrade();
        div()
            .w_full()
            .h(metrics.height())
            .px(px(6.))
            .py(px(2.))
            .child(
                row.context_menu(move |menu, _, _| Self::mail_task_menu(menu, i, target.clone())),
            )
            .into_any_element()
    }

    /// 只渲染当前可见的邮件范围。
    fn list(&self, width: f32, ids: &[usize], cx: &Context<Self>) -> Div {
        let count = if self.folder == Folder::Unread {
            ids.iter().filter(|&&i| self.mails[i].unread).count()
        } else {
            ids.len()
        };
        let list = if ids.is_empty() {
            v_flex()
                .flex_1()
                .min_h_0()
                .child(text("没有符合条件的邮件", 13., palette().dim).p_5())
                .into_any_element()
        } else {
            // 仅紧凑模式需要逐封区分安全提示；普通列表不扫描额外状态。
            let unified = self.show_account();
            let heights = ids
                .iter()
                .map(|&i| {
                    let tagged = !unified
                        && !self.planner.data.labels.is_empty()
                        && self
                            .planner
                            .data
                            .analysis(&self.mails[i])
                            .quadrant
                            .is_some();
                    size(
                        px(0.),
                        RowMetrics::new(
                            self.appearance.density,
                            unified || tagged,
                            self.appearance.density == Density::Compact
                                && self.mails[i].needs_security_review(),
                        )
                        .height(),
                    )
                })
                .collect();
            let ids = ids.to_vec();
            v_virtual_list(
                cx.entity(),
                "messages",
                std::rc::Rc::new(heights),
                move |this, range, _, cx| range.map(|pos| this.message_row(ids[pos], cx)).collect(),
            )
            .track_scroll(&self.list_scroll)
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };
        v_flex()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(palette().list))
            .when_some(self.checked.as_ref(),|e,keys|e.child(bar().px_2().gap_1()
                .child(self.tool("end-multi",G::X,"取消多选",A::Multi,cx))
                .child(text(format!("已选 {} 封",keys.len()),13.,palette().text)).child(spacer())
                .child(self.button("batch-ai",G::Sparkles,"AI 分析",A::Ai(Op::Batch),cx).primary().disabled(self.busy||keys.is_empty()).tooltip(if self.ai.chat.is_some() {"将所选邮件添加到当前会话"} else {"在新会话中附带所选邮件"}))))
            .when(self.checked.is_none(),|el|el.child(
                bar()
                    .bg(rgb(palette().list))
                    .when(width < 328., |e| e.px_2().gap_1())
                    .child(heading(
                        if self.show_account() && self.folder == Folder::Inbox {
                            "统一收件箱"
                        } else {
                            self.folder.label()
                        },
                    ))
                    .child(text(count.to_string(), 12., palette().dim).ml_1().truncate().min_w_0())
                    .child(spacer())
                    .when(self.folder==Folder::Drafts&&(self.review_drafts||self.mails.iter().any(|m|m.folder==Folder::Drafts&&m.awaiting_confirmation)),|e|e.child(self.button("filter-drafts",G::FilePenLine,if self.review_drafts{"全部"}else{"待核对"},A::FilterDrafts,cx).when(self.review_drafts,|b|b.bg(rgb(palette().selected)).text_color(rgb(palette().accent)))))
                    .child(self.tool("multi",G::ListChecks,"多选邮件", A::Multi,cx))
                    .when(matches!(self.folder, Folder::Unread|Folder::Inbox),|e|e.child(
                        if width < 306. {
                            self.tool("mail-board", G::Grid2x2, "切换到邮件四象限", A::Task(T::Board(true)), cx)
                        } else {
                            self.button("mail-board",G::Grid2x2,"四象限",A::Task(T::Board(true)),cx).tooltip("切换到邮件四象限")
                        }))
                    .child(self.tool(
                        "sort",
                        if self.ascending {
                            G::ArrowUpWideNarrow
                        } else {
                            G::ArrowDownWideNarrow
                        },
                        if self.ascending {
                            "最早在前，切换为最新在前"
                        } else {
                            "最新在前，切换为最早在前"
                        },
                        A::Sort,
                        cx,
                    )),
            ))
            .when(self.folder==Folder::Spam,|e|{
                let on=self.ai.settings.available(crate::ai::Kind::Spam);
                e.child(v_flex().p_3().gap_2().bg(rgb(palette().side)).child(text(if on{
                    "仅分析规则范围内的新收件。手动扫描同时受当前视图限制，每次最多 50 封。"
                }else{"手动标记的邮件会保留在这里。可在邮件自动化中开启垃圾邮件过滤。"},12.,palette().sub))
                .child(h_flex().child(if self.ai.schedule.running(){self.button("stop-scan",G::X,"停止分析",A::Ai(Op::Stop),cx)}
                    else if on {self.button("scan",G::ShieldCheck,"扫描收件箱",A::Ai(Op::Scan),cx)}
                    else {self.button("scan-settings",G::Settings,"邮件自动化",A::Ai(Op::Automation),cx)})))
            })
            .child(list)
    }
    /// 展示原信附件与下载操作。
    fn attachments(&self, files: &[File], draft: bool, cx: &Context<Self>) -> Div {
        let mut box_ = h_flex().gap_2().flex_wrap();
        for (i, f) in files.iter().enumerate() {
            let action = if draft { A::Remove(i) } else { A::Download(i) };
            let size = if f.len < 1024 {
                format!("{} B", f.len)
            } else if f.len < 1024 * 1024 {
                format!("{:.1} KB", f.len as f64 / 1024.)
            } else {
                format!("{:.1} MB", f.len as f64 / 1048576.)
            };
            box_ = box_.child(
                h_flex()
                    .id(("file", i))
                    .cursor_pointer()
                    .bg(rgb(palette().hover))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(palette().edge))
                    .p_3()
                    .w(px(215.))
                    .gap_3()
                    .hover(|e| e.bg(rgb(palette().active)))
                    .on_click(cx.listener(move |this, _, w, cx| this.act(action, w, cx)))
                    .child(icon(
                        if f.name.ends_with(".csv") {
                            G::FileSpreadsheet
                        } else {
                            G::FileText
                        },
                        22.,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(text(f.name.clone(), 12.5, palette().text).truncate())
                            .child(text(size, 11., palette().dim)),
                    )
                    .child(
                        icon(if draft { G::X } else { G::Download }, 15.)
                            .text_color(rgb(palette().sub)),
                    ),
            )
        }
        box_
    }
    /// 收件箱低频操作合并到菜单。若后台同步改变选中项，拒绝将旧菜单用于其他邮件。
    fn inbox_more(&self, m: &Mail, cx: &Context<Self>) -> impl IntoElement + use<> {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let owner = cx.weak_entity();
        let key = crate::store::chats::mail_ref(m);
        Button::new("inbox-more")
            .ghost()
            .small()
            .size(px(ACTION_HEIGHT))
            .p_0()
            .child(icon(G::Ellipsis, 16.))
            .accessibility_label("更多邮件操作")
            .tooltip("复制正文、标为垃圾邮件")
            .disabled(self.busy)
            .dropdown_menu(move |mut menu, _, _| {
                for (name, glyph, action) in [
                    ("复制正文", G::Copy, A::Copy),
                    ("标为垃圾邮件", G::MailWarning, A::Spam),
                ] {
                    let handle = owner.clone();
                    let expected = key.clone();
                    menu = menu.item(PopupMenuItem::new(name).icon(icon(glyph, 16.)).on_click(
                        move |_, w, cx| {
                            let _ = handle.update(cx, |this, cx| {
                                if this.selected_mail().is_some_and(|mail| {
                                    mail.folder == Folder::Inbox
                                        && crate::store::chats::mail_ref(mail) == expected
                                }) {
                                    this.act(action, w, cx);
                                }
                            });
                        },
                    ));
                }
                menu
            })
    }

    /// 组合原信信息、阅读区和安全提示。
    fn reader(
        &self,
        ids: &[usize],
        width: f32,
        short: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let compact = width < 560. || short;
        let narrow = width < 460.;
        let pane = v_flex().flex_1().min_w_0().h_full().bg(rgb(palette().page));
        let Some(i) = self.selected else {
            if self.profiles.current().is_none() {
                let empty = self.profiles.accounts.is_empty();
                let (title, note, label, action) = if empty {
                    (
                        "添加你的第一个邮箱",
                        "选择邮箱服务商，或使用 IMAP 和 SMTP 手动配置。",
                        "添加邮箱",
                        A::Configure(None),
                    )
                } else {
                    (
                        "邮箱已全部停用",
                        "启用邮箱后即可查看本地邮件并继续收发。",
                        "管理邮箱",
                        A::Settings,
                    )
                };
                return pane
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .px_5()
                    .child(icon(G::Mail, 36.).text_color(rgb(palette().dim)))
                    .child(heading(title))
                    .child(text(note, 13., palette().sub))
                    .child(
                        self.button("setup-account", G::Plus, label, action, cx)
                            .primary(),
                    );
            }
            return pane
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(rgb(palette().dim))
                .child(icon(G::MailOpen, 40.))
                .child(if self.folder == Folder::Unread && !ids.is_empty() {
                    "请选择一封未读邮件"
                } else {
                    "暂无邮件"
                });
        };
        let m = &self.mails[i];
        let pos = ids.iter().position(|id| *id == i).unwrap_or_default();
        let draft = m.folder == Folder::Drafts;
        let trash = m.folder == Folder::Trash;
        let archive = m.folder == Folder::Archive;
        let back = self
            .outputs
            .back
            .as_ref()
            .filter(|(_, _, key)| *key == crate::store::chats::mail_ref(m));
        let mut tools = bar()
            .bg(rgb(palette().page))
            .when_some(back, |e, (id, _, _)| {
                e.child(self.tool(
                    "return-view",
                    G::ChevronLeft,
                    if id.is_some() {
                        "返回报告"
                    } else {
                        "返回四象限"
                    },
                    A::Output(OutputOp::Return),
                    cx,
                ))
            })
            .gap_2()
            .when(compact, |e| e.px_2().gap(px(2.)))
            .when(!draft && !trash && narrow, |e| {
                e.child(self.tool("reply", G::Reply, "回复", A::Reply, cx))
                    .child(self.tool("forward", G::Forward, "转发", A::Forward, cx))
            })
            .when(!draft && !trash && !narrow, |e| {
                e.child(self.button("reply", G::Reply, "回复", A::Reply, cx))
                    .child(self.button("forward", G::Forward, "转发", A::Forward, cx))
            })
            .when(draft, |e| {
                e.child(self.button(
                    "edit",
                    G::SquarePen,
                    if m.awaiting_confirmation {
                        "核对草稿"
                    } else {
                        "继续编辑"
                    },
                    A::Edit,
                    cx,
                ))
            })
            .when(!trash, |e| {
                e.child(div().h(px(16.)).w(px(1.)).mx_1().bg(rgb(palette().edge)))
            })
            .child(self.tool(
                "mark",
                if m.unread { G::MailOpen } else { G::Mail },
                if m.unread {
                    "标为已读"
                } else {
                    "标为未读"
                },
                A::Mark,
                cx,
            ))
            .when(archive || m.folder == Folder::Inbox, |e| {
                e.child(self.tool(
                    "archive",
                    if archive {
                        G::ArchiveRestore
                    } else {
                        G::Archive
                    },
                    if archive { "移回收件箱" } else { "归档" },
                    A::Archive,
                    cx,
                ))
            })
            .child(self.tool(
                "trash",
                if trash { G::RotateCcw } else { G::Trash },
                if trash {
                    "恢复邮件"
                } else {
                    "移至已删除"
                },
                A::Trash,
                cx,
            ))
            .map(|e| {
                if m.folder == Folder::Inbox {
                    e.child(self.inbox_more(m, cx))
                } else {
                    e.child(self.tool("copy", G::Copy, "复制正文", A::Copy, cx))
                }
            })
            .child(spacer());
        if !compact && self.folder != Folder::Unread {
            tools = tools.child(text(
                format!("{} / {}", pos + 1, ids.len()),
                12.,
                palette().dim,
            ))
        }
        tools = tools
            .child(
                self.tool("prev", G::ChevronUp, "上一封", A::Move(-1), cx)
                    .disabled(pos == 0),
            )
            .child(
                self.tool("next", G::ChevronDown, "下一封", A::Move(1), cx)
                    .disabled(pos + 1 >= ids.len()),
            );
        let star = if m.starred {
            Button::new("unstar")
                .small()
                .ghost()
                .size(px(ACTION_HEIGHT))
                .p_0()
                .accessibility_label("取消星标")
                .child(text("★", 19., palette().star).line_height(px(20.)))
                .tooltip("取消星标")
                .on_click(cx.listener(|this, _, w, cx| this.act(A::Star, w, cx)))
        } else {
            self.tool("star", G::Star, "添加星标", A::Star, cx)
        };
        let details = h_flex()
            .gap_3()
            .child(avatar(m.sender(), 40.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                text(m.sender().to_string(), 14., palette().text)
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .when(!compact && m.sender() != m.from, |e| {
                                e.child(
                                    text(format!("<{}>", m.from), 12., palette().dim)
                                        .truncate()
                                        .flex_1(),
                                )
                            }),
                    )
                    .when(compact && m.sender() != m.from, |e| {
                        e.child(text(m.from.clone(), 12., palette().dim).truncate())
                    })
                    .child(text(format!("收件人  {}", m.to), 12., palette().sub))
                    .when(self.show_account(), |e| {
                        e.child(self.mailbox_label(m, "所属邮箱", 12.))
                    })
                    .when(!m.cc.is_empty(), |e| {
                        e.child(text(format!("抄送  {}", m.cc), 12., palette().sub))
                    })
                    .when(compact, |e| {
                        e.child(text(date(m.time, true), 11., palette().dim))
                    }),
            )
            .when(!compact, |e| {
                e.child(text(date(m.time, true), 12., palette().dim))
            });
        let inset = if short {
            12.
        } else if compact {
            14.
        } else {
            24.
        };
        let body_width = (width - 2. * inset).max(1.);
        let mut content = v_flex()
            .w_full()
            .flex_shrink_0()
            .px(px(inset)).py_4()
            .gap_3()
            .when(compact, |e| e.py_3().gap_2())
            .when(short, |e| e.py_2().gap_1())
            .child(
                h_flex()
                    .items_start()
                    .gap_1()
                    .child(
                        text(
                            m.filtered(m.title()).into_owned(),
                            if narrow || short { 18. } else { 23. },
                            palette().text,
                        )
                        .line_height(px(ACTION_HEIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0(),
                    )
                    .when(!self.has_task_actions(m),|row|row.child(self.task_menu(i,m,false,cx)))
                    .child(
                        if self.checked.as_ref().is_some_and(|keys| !keys.is_empty()) {
                            self.tool(
                                "ai-batch",
                                G::Sparkles,
                                "用 AI 助手分析勾选的邮件",
                                A::Ai(Op::Batch),
                                cx,
                            )
                        } else {
                            self.tool(
                                "ai-mail",
                                G::Sparkles,
                                if self.ai.chat.is_some() { "添加到当前会话" } else { "用 AI 助手处理邮件" },
                                A::Ai(Op::MailChat),
                                cx,
                            )
                        },
                    )
                    .child(star),
            )
            .when_some(self.mail_priority(m), |e, tag| e.child(tag))
            .child({
                let detail = gpui_kit::component::popover::Popover::new(("mail-details", i))
                    .w(px(340.))
                    .p_3()
                    .bg(rgb(palette().list))
                    .trigger(
                        Button::new(("mail-info", i))
                            .ghost()
                            .size(px(ACTION_HEIGHT))
                            .p_0()
                            .accessibility_label("查看收发件详情")
                            .tooltip("查看收发件详情")
                            .child(icon(G::ChevronDown, 15.)),
                    )
                    .child(
                        div()
                            .id(("mail-detail-scroll", i))
                            .max_h(px(190.))
                            .overflow_y_scroll()
                            .child(details),
                    );
                h_flex()
                    .gap_2()
                    .child(avatar(m.sender(), 26.))
                    .child(
                        text(
                            if m.from.is_empty() || m.sender() == m.from {
                                m.sender().to_string()
                            } else {
                                format!("{}  <{}>", m.sender(), m.from)
                            },
                            12.5,
                            palette().sub,
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    )
                    .child(text(date(m.time, !compact), 11., palette().dim).flex_shrink_0())
                    .child(detail)
            })
            .when_some(self.reader_actions(m,narrow,body_width,cx),|e,row|e.child(row))
            .when(m.folder == Folder::Spam, |e| {
                e.child(
                    h_flex()
                        .bg(rgb(palette().list))
                        .rounded_md()
                        .p_3()
                        .gap_2()
                        .child(icon(G::ShieldAlert, 16.))
                        .child(text(
                            if m.ai_spam {
                                "AI 判为垃圾邮件"
                            } else {
                                "已标为垃圾邮件"
                            },
                            12.,
                            palette().sub,
                        ))
                        .child(spacer())
                        .child(self.button("restore-spam", G::Inbox, "移回收件箱", A::Spam, cx)),
                )
            })
            .when_some(m.security.as_ref().filter(|f| f.blocked()), |e, f| {
                let color = if f.needs_review() { palette().warning } else { palette().sub };
                let note = if !f.needs_review() {
                    "已知晓 · 仍屏蔽外链并暂停自动处理。".to_owned()
                } else {
                    format!("安全提醒 · {}。已屏蔽正文外链并停止后续收件规则。请先核实发件人，勿打开可疑附件。", f.reason())
                };
                e.child(v_flex().p_3().gap_2().rounded_md().bg(rgb(palette().list))
                    .child(h_flex().items_start().gap_2()
                        .child(icon(G::ShieldAlert, 16.).text_color(rgb(color)))
                        .child(text(note, 12.5, color).line_height(px(18.)).flex_1().min_w_0()))
                    .child(h_flex().flex_wrap().justify_end().gap_1()
                        .child(self.button("manage-risk",G::ShieldAlert,"安全中心",A::Guard(GuardAction::Open),cx))
                        .child(self.acknowledge_button("reader-ack",m,cx))))
            })
            .when_some(self.analysis_panel(body_width,cx),|e,p|e.child(p))
            .when(!self.text_translation_only(),|e|e
                .when_some(self.reader_content(i,m,cx),|e,bar|e.child(bar))
                .child(line())
                .child(self.reader_body(m, body_width, w,cx).contain_text_selection(("reading-body",i))));
        if !m.files.is_empty() {
            content = content.child(line()).child(
                v_flex()
                    .gap_3()
                    .child(h_flex().gap_2().child(icon(G::Paperclip, 14.)).child(text(
                        format!("{} 个附件", m.files.len()),
                        13.,
                        palette().sub,
                    )))
                    .child(self.attachments(&m.files, false, cx)),
            )
        }
        pane.child(tools)
            .when_some(self.translation_bar(body_width, cx), |e, bar| e.child(bar))
            .child(
                div()
                    .id(("reader", i))
                    .track_scroll(&self.outputs.reader_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
    /// 标准表单文本输入行。
    fn input_row(&self, label: &'static str, field: &Field) -> Div {
        form_row(label, FORM_LABEL, control(field).disabled(self.busy))
    }
    /// 构造写信地址输入区。
    fn address_row(&self, label: &'static str, field: &Field, subject: bool) -> Div {
        let input = Styled::h(
            Input::new(field).appearance(false).disabled(self.busy),
            px(34.),
        )
        .px_2()
        .when(subject, |el| {
            el.text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
        });
        form_row(label, 58., input)
    }
    /// 组合收件人、正文和发送操作。
    fn compose(&self, editor: &Editor, width: f32, cx: &Context<Self>) -> Div {
        v_flex()
            .size_full()
            .child(
                bar()
                    .child(heading("写邮件"))
                    .child(self.writer_modes(&editor.rich, cx))
                    .child(spacer())
                    .child(if width < 900. {
                        self.tool("add", G::Paperclip, "添加附件", A::Attach, cx)
                    } else {
                        self.button("add", G::Paperclip, "添加附件", A::Attach, cx)
                    })
                    .child(if width < 900. {
                        self.tool("save", G::Save, "存草稿", A::Save, cx)
                    } else {
                        self.button("save", G::Save, "存草稿", A::Save, cx)
                    })
                    .child(
                        self.button(
                            "send",
                            G::Send,
                            if self
                                .profiles
                                .sender(editor.sender)
                                .is_some_and(protocol::simulated)
                            {
                                "模拟发送"
                            } else {
                                "发送"
                            },
                            A::Send,
                            cx,
                        )
                        .primary(),
                    )
                    .child(if width < 900. {
                        self.tool("discard", G::X, "放弃更改", A::Close, cx)
                    } else {
                        self.button("discard", G::X, "放弃更改", A::Close, cx)
                    }),
            )
            .child(
                div()
                    .id("compose-form")
                    .track_scroll(&editor.rich.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex().w_full().items_center().px_5().py_4().child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .max_w(px(1040.))
                                .gap_3()
                                .child(
                                    surface()
                                        .px_4()
                                        .py_1()
                                        .child(self.sender_menu(editor, cx))
                                        .child(line())
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .child(
                                                    self.address_row("收件人", &editor.to, false)
                                                        .flex_1()
                                                        .min_w_0(),
                                                )
                                                .when(!editor.show_cc, |e| {
                                                    e.child(self.button(
                                                        "cc",
                                                        G::Plus,
                                                        "抄送",
                                                        A::ShowCc,
                                                        cx,
                                                    ))
                                                }),
                                        )
                                        .child(line())
                                        .when(editor.show_cc, |e| {
                                            e.child(self.address_row("抄送", &editor.cc, false))
                                                .child(line())
                                        })
                                        .child(self.address_row("主题", &editor.subject, true)),
                                )
                                .when(!editor.mail.files.is_empty(), |e| {
                                    e.child(self.attachments(&editor.mail.files, true, cx))
                                })
                                .child(self.writing(editor, width, cx)),
                        ),
                    ),
            )
    }
}
impl Render for Owl {
    /// 根据主窗口状态绘制当前页面。
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.retain_content_preview();
        self.load_outputs(cx);
        if !self.outputs.library && !self.text_translation_only() {
            self.prepare_layout();
            self.prepare_inline(cx);
            self.prepare_embedded(cx);
        }
        let width = f32::from(w.viewport_size().width);
        let chat = self
            .ai
            .chat
            .as_ref()
            .filter(|_| self.page.is_none() && self.ai.window.is_none());
        let compact = self.compact_sidebar(width);
        let alerts =
            !self.planner.alerts.is_empty() && self.page.is_none() && self.editor.is_none();
        let available_height = f32::from(w.viewport_size().height)
            - TITLE_HEIGHT
            - ACTION_HEIGHT
            - if alerts { ALERT_HEIGHT } else { 0. };
        let dock = chat.map(|chat| {
            if chat.minimized {
                return Dock::Bottom(42.);
            }
            Dock::fit(
                width,
                available_height,
                compact,
                self.ai.layout.dock_width,
                self.ai.layout.dock_height,
            )
        });
        let work_width = width - dock.map_or(0., Dock::occupied_width);
        let work_height = available_height - dock.map_or(0., Dock::occupied_height);
        let failures = self.reports.values().filter(|r| r.is_err()).count();
        let work = if let Some(e) = &self.editor {
            self.compose(e, work_width, cx)
        } else if let Some(page) = &self.page {
            self.settings(page, width, cx)
        } else if self.outputs.library {
            h_flex()
                .size_full()
                .child(self.sidebar(compact, work_height < 640., cx))
                .child(self.report_library(cx))
        } else if self.planner.visible || self.planner.mail_board {
            h_flex()
                .size_full()
                .child(self.sidebar(compact, work_height < 640., cx))
                .child(self.todo_board(work_width - sidebar_width(compact), cx))
        } else {
            let ids = self.visible();
            let panes = MailPanes::fit(work_width, compact, self.layout.list_width);
            h_flex()
                .size_full()
                .child(self.sidebar(compact, work_height < 640., cx))
                .child(
                    self.list(panes.list, &ids, cx)
                        .relative()
                        .child(self.list_edge(panes.list, work_width, compact, cx)),
                )
                .child(self.reader(&ids, panes.reader, work_height < 640., w, cx))
        };
        let workspace = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(work);
        let split = if matches!(dock, Some(Dock::Bottom(_))) {
            v_flex()
        } else {
            h_flex()
        };
        let split = split
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(workspace)
            .when_some(dock.zip(chat), |e, (dock, chat)| {
                e.child(self.dock_panel(dock, chat, cx))
            });
        v_flex()
            .id("owl")
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(palette().page))
            .text_color(rgb(palette().text))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(relative(1.45))
            .on_action(cx.listener(|this, _: &Compose, w, cx| this.act(A::New, w, cx)))
            .on_action(cx.listener(|this, _: &FindMail, w, cx| this.act(A::Find, w, cx)))
            .on_action(cx.listener(|this, _: &AboutOwl, w, cx| this.act(A::About, w, cx)))
            .on_action(cx.listener(|this, _: &Settings, w, cx| this.act(A::ResumeSettings, w, cx)))
            .on_action(cx.listener(|this, _: &SaveDraft, w, cx| this.act(A::Save, w, cx)))
            .on_action(cx.listener(|this, _: &Quit, w, cx| this.act(A::Quit, w, cx)))
            .child(self.title(width, cx))
            .when(alerts, |e| e.child(self.alert_bar(cx)))
            .child(split)
            .child(
                h_flex()
                    .px_3()
                    .gap_2()
                    .h(px(ACTION_HEIGHT))
                    .flex_shrink_0()
                    .bg(rgb(palette().bar))
                    .border_t_1()
                    .border_color(rgb(palette().edge))
                    .text_color(rgb(palette().dim))
                    .child(icon(
                        if self.busy || !self.jobs.is_empty() {
                            G::Clock
                        } else {
                            G::HardDrive
                        },
                        13.,
                    ))
                    .child(
                        text(self.status.clone(), 11.5, palette().sub)
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                    )
                    .when(!self.writers.is_empty(), |e| {
                        e.child(text("正在同步本地操作…", 11.5, palette().sub))
                    })
                    .when(
                        self.writers.is_empty() && !self.link_errors.is_empty(),
                        |e| {
                            e.child(text(
                                format!(
                                    "{} 个邮箱联动异常 · 请查看邮箱管理",
                                    self.link_errors.len()
                                ),
                                11.5,
                                palette().text,
                            ))
                        },
                    )
                    .when(!self.ai.pending.is_empty(), |e| {
                        e.child(
                            self.button(
                                "review-link",
                                G::ShieldCheck,
                                "待审批",
                                A::Ai(Op::AuditPage),
                                cx,
                            )
                            .text_color(rgb(palette().star))
                            .disabled(self.busy || self.editor.is_some()),
                        )
                    })
                    .when(self.ai.schedule.running(), |e| {
                        e.child(text(
                            format!("AI 分析中 · 等待 {}", self.ai.schedule.waiting()),
                            11.5,
                            palette().sub,
                        ))
                        .child(self.tool(
                            "stop-ai",
                            G::X,
                            "停止分析",
                            A::Ai(Op::Stop),
                            cx,
                        ))
                    })
                    .when(failures > 0 && self.jobs.is_empty(), |e| {
                        e.child(text(
                            format!("{failures} 个邮箱同步失败 · 请查看邮箱管理"),
                            11.5,
                            palette().text,
                        ))
                    })
                    .when(!self.jobs.is_empty(), |e| {
                        e.child(text(
                            format!("正在同步 {} 个邮箱", self.jobs.len()),
                            11.5,
                            palette().sub,
                        ))
                    })
                    .when(self.cancel_sync.is_some() || !self.jobs.is_empty(), |e| {
                        e.child(
                            self.button("stop-sync", G::X, "取消同步", A::CancelSync, cx)
                                .disabled(false),
                        )
                    })
                    .child(text(
                        format!(
                            "{} 封未读",
                            self.mails
                                .iter()
                                .filter(|m| Folder::Unread.matches(m))
                                .count()
                        ),
                        11.5,
                        palette().dim,
                    )),
            )
            .when_some(self.planner.form.as_ref(), |e, f| {
                e.child(self.task_dialog(f, f32::from(w.viewport_size().height) < 540., cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Dock, MailPanes, sidebar_width};

    /// 多个邮件标签共用一行且不引起跳动。
    #[test]
    fn message_rows_use_one_shared_tag_line() {
        use super::{Density::*, RowMetrics, px};
        for (density, base) in [(Compact, 51.), (Standard, 75.), (Comfortable, 85.)] {
            for labels in [false, true] {
                let normal = RowMetrics::new(density, labels, false);
                let restricted = RowMetrics::new(density, labels, true);
                let expected = base + if labels { 18. } else { 0. };
                assert_eq!(normal.height(), px(expected));
                assert!(restricted.summary);
                assert_eq!(
                    restricted.height(),
                    px(expected + if density == Compact { 18. } else { 0. })
                );
            }
        }
    }

    /// 窄窗口保留正文与工具栏必需空间。
    #[test]
    fn mail_layout_reserves_reader_and_action_space() {
        for width in [800., 920., 1024., 1080., 1200., 1240., 1380., 1920.] {
            for compact in [true, false] {
                for dock in [
                    None,
                    Some(Dock::fit(width, 424., compact, Some(620.), None)),
                ] {
                    let work = width - dock.map_or(0., Dock::occupied_width);
                    let panes = MailPanes::fit(work, compact, None);
                    for target in [0., 330., 999., f32::NAN] {
                        let custom = MailPanes::fit(work, compact, Some(target));
                        assert!(custom.reader >= 350. && (232. ..=480.).contains(&custom.list));
                    }
                    assert!(panes.reader >= 350.);
                    assert!((230. ..=380.).contains(&panes.list));
                    assert!(
                        (panes.list + panes.reader + sidebar_width(compact) - work).abs() < 0.01
                    );
                }
            }
        }
    }
}
