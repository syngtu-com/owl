//! 展示本机凭据状态和用户主动触发的迁移进度。
//! @author Andersen
use super::*;
use crate::ui::credentials::{Operation, Panel};
use owl_app::credentials::{Kind, Status};

/// 凭据行操作区预留宽度。
const ACTION_WIDTH: f32 = 100.;
/// 分类图标使用的固定尺寸。
const SYMBOL: f32 = 32.;
/// 凭据类型列的参考宽度。
const CATEGORY_WIDTH: f32 = 106.;

/// 按认证用途区分记录类别。
fn category(kind: Kind) -> (&'static str, G, &'static str) {
    match kind {
        Kind::Password => ("邮箱授权码", G::Mail, "mail"),
        Kind::OAuth => ("OAuth 登录", G::ShieldCheck, "oauth"),
        Kind::ApiKey => ("AI API Key", G::Sparkles, "ai"),
    }
}

/// 生成不包含密钥明文的项目标题。
fn title(value: impl Into<SharedString>) -> Div {
    text(value, 14., palette().text)
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(20.))
}

/// 为凭据类别选择可辨认的图形。
fn symbol(g: G, color: u32, background: u32) -> Div {
    h_flex()
        .size(px(SYMBOL))
        .justify_center()
        .flex_shrink_0()
        .rounded(px(8.))
        .bg(rgb(background))
        .child(icon(g, 16.).text_color(rgb(color)))
}

/// 展示单个凭据的状态和可用操作。
fn row() -> Div {
    h_flex()
        .w_full()
        .items_center()
        .px_4()
        .gap_3()
        .flex_shrink_0()
}

/// 说明当前凭据使用方式。
fn caption(value: impl Into<SharedString>) -> Div {
    text(value, 12.5, palette().dim).line_height(px(19.))
}

/// 根据检查结果显示状态标记。
fn badge(value: impl Into<SharedString>, color: u32, background: u32) -> Div {
    h_flex()
        .flex_shrink_0()
        .rounded(px(6.))
        .h(px(24.))
        .px_2()
        .gap_2()
        .bg(rgb(background))
        .child(div().rounded_full().size(px(6.)).bg(rgb(color)))
        .child(
            text(value, 12., color)
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM),
        )
}

impl Owl {
    /// 给出凭据存储与迁移的注意事项。
    fn credential_notes(&self) -> Div {
        let topics = [
            (
                "系统授权",
                G::LockKeyhole,
                palette().accent,
                format!(
                    "首次使用或升级后，系统可能请求访问 {}.vault。阅读本地邮件无需登录凭据。",
                    self.product.identifier
                ),
            ),
            (
                "凭据保留",
                G::ShieldCheck,
                palette().success,
                "停用邮箱、切换密钥、迁移邮件目录或清空本地邮件时，凭据仍会保留。换机后需重新授权。".into(),
            ),
            (
                "替换与清除",
                G::ArrowRightLeft,
                palette().warning,
                "保存新凭据会替换旧凭据。移除邮箱、清除登录信息、修改邮箱地址或服务器后保存、删除 API Key，都会清除对应的本机凭据。".into(),
            ),
            (
                "撤销授权",
                G::Unplug,
                palette().accent,
                "如需彻底撤销授权，请前往服务商的安全设置。请勿手动删除主密钥，以免凭据无法恢复。".into(),
            ),
        ];
        let mut notes = v_flex()
            .w_full()
            .flex_shrink_0()
            .child(title("凭据使用说明"));
        for (i, (name, glyph, color, detail)) in topics.into_iter().enumerate() {
            if i > 0 {
                notes = notes.child(line());
            }
            notes = notes.child(
                row()
                    .items_start()
                    .py_3()
                    .child(
                        h_flex()
                            .w(px(SYMBOL))
                            .h(px(20.))
                            .flex_shrink_0()
                            .justify_center()
                            .child(icon(glyph, 15.).text_color(rgb(color))),
                    )
                    .child(
                        text(name, 13., palette().text)
                            .w(px(80.))
                            .flex_shrink_0()
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(20.)),
                    )
                    .child(
                        text(detail, 13., palette().sub)
                            .line_height(px(20.))
                            .flex_1()
                            .min_w_0(),
                    ),
            );
        }
        notes
    }

    /// 按钮内容独立居中，导航箭头单独占用固定宽度，避免字形宽度改变对齐位置。
    fn credential_button(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        action: A,
        cx: &Context<Self>,
    ) -> Button {
        action_cell(
            Button::new(id)
                .small()
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _, w, cx| this.act(action, w, cx)))
                .disabled(self.busy),
            ACTION_WIDTH,
        )
    }

    /// 合计不同类型的本地凭据状态。
    fn credential_overview(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let system = if cfg!(target_os = "macos") {
            "macOS 钥匙串"
        } else if cfg!(windows) {
            "Windows 凭据管理器"
        } else {
            "系统凭据库"
        };
        let access = owl_app::vault_status();
        let total = p.items.len();
        let encrypted = p
            .states
            .iter()
            .filter(|s| matches!(s, Status::Encrypted | Status::Cleanup))
            .count();
        let state = if total == 0 {
            badge("暂无凭据", palette().sub, palette().hover)
        } else if encrypted == total {
            badge(
                format!("已加密 {total} 项"),
                palette().success,
                palette().hover,
            )
        } else {
            v_flex()
                .w(px(ACTION_WIDTH))
                .gap_2()
                .child(
                    text(
                        format!("已加密 {encrypted} / {total}"),
                        12.,
                        palette().accent,
                    )
                    .text_center()
                    .line_height(px(18.)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(palette().active))
                        .when(encrypted > 0, |bar| {
                            bar.child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(palette().accent))
                                    .w(relative(encrypted as f32 / total as f32)),
                            )
                        }),
                )
        };
        let mut card = surface().overflow_hidden().child(
            row()
                .py_4()
                .bg(rgb(palette().hover))
                .child(symbol(G::KeyRound, palette().accent, palette().selected))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(title("本机加密凭据库"))
                        .child(caption(format!(
                            "主密钥由 {system} 保管，刷新不会读取密钥。"
                        )))
                        .child(caption(format!(
                            "本次运行 · 主密钥读取 {} 次 · 旧凭据读取 {} 次 · 旧项清理 {} 次",
                            access.master_reads, access.legacy_reads, access.cleanup_attempts
                        ))),
                )
                .child(state),
        );
        for kind in [Kind::Password, Kind::OAuth, Kind::ApiKey] {
            let (name, g, _) = category(kind);
            let count = p.items.iter().filter(|i| i.kind == kind).count();
            if count == 0 {
                continue;
            }
            let (label, action) = if kind == Kind::ApiKey {
                ("密钥管理", A::Ai(Op::Settings))
            } else {
                ("邮箱管理", A::Settings)
            };
            let link = self
                .credential_button(("credential-owner", kind as usize), label, action, cx)
                .ghost()
                .disabled(self.busy || p.current.is_some())
                .child(
                    h_flex()
                        .w(px(78.))
                        .items_center()
                        .justify_between()
                        .child(
                            text(label, 12.5, palette().sub)
                                .text_center()
                                .w(px(58.))
                                .line_height(px(18.)),
                        )
                        .child(icon(G::ChevronRight, 14.).text_color(rgb(palette().dim))),
                );
            card = card.child(line()).child(
                row()
                    .h(px(50.))
                    .child(
                        h_flex()
                            .w(px(SYMBOL))
                            .justify_center()
                            .child(icon(g, 16.).text_color(rgb(palette().sub))),
                    )
                    .child(
                        text(name, 13., palette().text)
                            .line_height(px(20.))
                            .w(px(CATEGORY_WIDTH)),
                    )
                    .child(caption(format!("{count} 项")))
                    .child(spacer())
                    .child(link),
            );
        }
        card
    }

    /// 展示仍可迁移或需要重试的条目。
    fn migration_card(&self, p: &Panel, remaining: usize, cx: &Context<Self>) -> Div {
        let locked = self.busy || p.current.is_some();
        let cleanup_only = !p.states.contains(&Status::Pending);
        let bulk = if cleanup_only {
            "清理全部旧项"
        } else {
            "全部迁移"
        };
        let mut card = surface().child(
            row()
                .py_4()
                .child(symbol(G::RefreshCw, palette().warning, palette().hover))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex().gap_2().child(title("旧版凭据迁移")).child(
                                text(format!("{remaining} 项待处理"), 12., palette().warning)
                                    .line_height(px(18.)),
                            ),
                        )
                        .child(caption(if cleanup_only {
                            "凭据已加密保存，可以继续清理系统中的旧项。"
                        } else {
                            "逐项授权，加密校验通过后清理旧凭据。"
                        })),
                )
                .when(remaining > 1, |r| {
                    r.child(
                        self.credential_button(
                            "migrate-remaining",
                            bulk,
                            A::Credentials(Operation::Migrate(None)),
                            cx,
                        )
                        .primary()
                        .label(bulk)
                        .disabled(locked),
                    )
                }),
        );
        for (i, (item, status)) in p.items.iter().zip(&p.states).enumerate() {
            if !matches!(status, Status::Pending | Status::Cleanup) {
                continue;
            }
            let (name, g, suffix) = category(item.kind);
            let source = if item.kind == Kind::ApiKey {
                "密钥"
            } else {
                "邮箱"
            };
            let (state, action) = if p.current == Some(i) {
                (
                    badge("处理中", palette().accent, palette().selected),
                    "请稍候",
                )
            } else if *status == Status::Cleanup {
                (badge("待清理", palette().sub, palette().hover), "清理旧项")
            } else if p.failed == Some(i) {
                (
                    badge("已暂停", palette().warning, palette().hover),
                    "重试迁移",
                )
            } else {
                (
                    badge("待迁移", palette().warning, palette().hover),
                    "立即迁移",
                )
            };
            card = card.child(line()).child(
                row()
                    .min_h(px(64.))
                    .py_2()
                    .child(symbol(g, palette().sub, palette().hover))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .child(
                                        text(name, 13., palette().text)
                                            .w(px(CATEGORY_WIDTH))
                                            .line_height(px(20.)),
                                    )
                                    .child(caption(format!("{source} {}", item.position + 1))),
                            )
                            .child(
                                text(
                                    format!("{}.{suffix}", self.product.identifier),
                                    12.,
                                    palette().dim,
                                )
                                .line_height(px(18.))
                                .truncate(),
                            ),
                    )
                    .child(state)
                    .child(
                        self.credential_button(
                            ("migrate-item", i),
                            action,
                            A::Credentials(Operation::Migrate(Some(i))),
                            cx,
                        )
                        .label(action)
                        .disabled(locked),
                    ),
            );
            if p.failed == Some(i) {
                let detail = if *status == Status::Cleanup {
                    "凭据已加密保存，旧项尚未清理。请确认系统授权后重试清理，无需重新登录。"
                } else {
                    "迁移已暂停。请确认当前系统账户、解锁凭据库并允许访问后重试。若旧凭据已丢失，请回到对应的管理页重新授权。"
                };
                card = card.child(div().px_4().pb_3().child(hint_box(detail)));
            }
        }
        card.child(line()).child(
            row()
                .py_3()
                .child(icon(G::CloudOff, 14.).text_color(rgb(palette().dim)))
                .child(
                    caption("迁移仅在本机进行。遇到错误或离开页面时暂停。")
                        .flex_1()
                        .min_w_0(),
                ),
        )
    }

    /// 组合安全概览、迁移进度与常驻说明。
    pub(super) fn credential_page(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let mut page = v_flex().gap_4().child(
            h_flex().child(heading("凭据安全")).child(spacer()).child(
                self.button(
                    "refresh-credentials",
                    G::RefreshCw,
                    "刷新状态",
                    A::Credentials(Operation::Show),
                    cx,
                )
                .disabled(self.busy || p.loading || p.current.is_some()),
            ),
        );
        if p.loading {
            page = page.child(caption("正在检查本机保存状态…"));
        } else if p.error {
            page = page.child(hint_box(
                "无法读取本机凭据状态。请检查存储目录和应用版本后刷新，切勿删除凭据库或主密钥。",
            ));
        } else {
            page = page.child(self.credential_overview(p, cx));
            let remaining = p
                .states
                .iter()
                .filter(|s| matches!(s, Status::Pending | Status::Cleanup))
                .count();
            if remaining > 0 {
                page = page.child(self.migration_card(p, remaining, cx));
            } else if p.completed {
                page = page.child(hint_box("迁移完成，旧凭据已清理。邮箱和 AI 设置保持不变。"));
            }
            if p.states.contains(&Status::Invalid) {
                page = page.child(hint_box(
                    "部分凭据引用或 API 地址无效。请在「邮箱管理」或「AI 助手」核对原配置。",
                ));
            }
        }
        page.child(self.credential_notes())
    }
}
