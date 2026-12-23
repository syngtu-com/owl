use super::*;
use crate::ui::credentials::{Operation, Panel};
use owl_app::credentials::{Kind, Status};

const ACTION_WIDTH: f32 = 100.;
const SYMBOL: f32 = 32.;
const CATEGORY_WIDTH: f32 = 106.;

fn category(kind: Kind) -> (&'static str, G, &'static str) {
    match kind {
        Kind::Password => ("邮箱授权码", G::Mail, "mail"),
        Kind::OAuth => ("OAuth 登录", G::ShieldCheck, "oauth"),
        Kind::ApiKey => ("AI API Key", G::Sparkles, "ai"),
    }
}

fn title(value: impl Into<SharedString>) -> Div {
    text(value, 14., TEXT)
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(20.))
}

fn symbol(g: G, color: u32, background: u32) -> Div {
    h_flex()
        .size(px(SYMBOL))
        .justify_center()
        .flex_shrink_0()
        .rounded(px(8.))
        .bg(rgb(background))
        .child(icon(g, 16.).text_color(rgb(color)))
}

fn row() -> Div {
    h_flex()
        .w_full()
        .items_center()
        .px_4()
        .gap_3()
        .flex_shrink_0()
}

fn caption(value: impl Into<SharedString>) -> Div {
    text(value, 12.5, DIM).line_height(px(19.))
}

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
    fn credential_tips(&self, panel: &Panel, cx: &Context<Self>) -> Div {
        let topics = [
            ("系统授权", G::LockKeyhole, ACCENT, SELECTED,
             format!("首次使用或升级后，系统可能请求访问 {}.vault。阅读本地邮件无需登录凭据。",self.product.identifier)),
            ("凭据保留", G::ShieldCheck, 0x85d8be, 0x1c3833,
             "停用邮箱、切换密钥、迁移邮件目录和清空本地邮件都会保留凭据。换机后需重新授权。".into()),
            ("替换与清除", G::ArrowRightLeft, 0xeac178, 0x3a3023,
             "新凭据会替换旧凭据。移除邮箱、清除登录信息、更改邮箱地址或服务器后保存、删除 API Key，都会清除对应的本机凭据。".into()),
            ("撤销授权", G::Unplug, 0xd2b9fb, 0x302941,
             "如需彻底撤销授权，请前往服务商的安全设置。请勿手动删除主密钥，以免凭据无法恢复。".into()),
        ];
        let mut strip = h_flex().w_full().gap_2();
        for (i, (name, g, fg, bg, _)) in topics.iter().enumerate() {
            let active = panel.tip == Some(i);
            let tile = Button::new(("credential-tip", i))
                .ghost()
                .w_full()
                .h(px(58.))
                .px_2()
                .accessibility_label(*name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Page::Credentials(p)) = &mut this.page {
                        p.toggle_tip(i);
                        cx.notify();
                    }
                }))
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(symbol(*g, *fg, *bg))
                        .child(
                            text(*name, 13., if active { *fg } else { TEXT }).line_height(px(20.)),
                        )
                        .child(spacer())
                        .child(
                            icon(if active { G::ChevronUp } else { G::ChevronDown }, 14.)
                                .text_color(rgb(DIM)),
                        ),
                );
            strip = strip.child(
                surface()
                    .flex_1()
                    .min_w_0()
                    .when(active, |v| v.border_color(rgb(*fg)))
                    .child(tile),
            );
        }
        let mut block = v_flex().gap_2().child(title("凭据使用说明")).child(strip);
        if let Some((_, _, fg, _, detail)) = panel.tip.and_then(|i| topics.get(i)) {
            block = block.child(
                surface().px_4().py_3().child(
                    h_flex()
                        .items_start()
                        .gap_3()
                        .child(icon(G::Info, 15.).mt(px(2.)).text_color(rgb(*fg)))
                        .child(
                            text(detail.clone(), 13., SUB)
                                .line_height(px(20.))
                                .min_w_0()
                                .flex_1(),
                        ),
                ),
            );
        }
        block
    }

    // Keep button content centered independently of glyph widths. A trailing
    // chevron occupies a separate fixed slot on navigation controls.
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

    fn credential_overview(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let system = if cfg!(target_os = "macos") {
            "macOS 钥匙串"
        } else if cfg!(windows) {
            "Windows 凭据管理器"
        } else {
            "系统凭据库"
        };
        let total = p.items.len();
        let encrypted = p
            .states
            .iter()
            .filter(|s| matches!(s, Status::Encrypted | Status::Cleanup))
            .count();
        let state = if total == 0 {
            badge("暂无凭据", SUB, HOVER)
        } else if encrypted == total {
            badge(format!("已加密 {total} 项"), 0x86daba, 0x18342f)
        } else {
            v_flex()
                .w(px(ACTION_WIDTH))
                .gap_2()
                .child(
                    text(format!("已加密 {encrypted} / {total}"), 12., ACCENT)
                        .text_center()
                        .line_height(px(18.)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(0x384858))
                        .when(encrypted > 0, |bar| {
                            bar.child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(ACCENT))
                                    .w(relative(encrypted as f32 / total as f32)),
                            )
                        }),
                )
        };
        let mut card = surface().overflow_hidden().child(
            row()
                .py_4()
                .bg(rgb(0x1e262f))
                .child(symbol(G::KeyRound, ACCENT, 0x293e54))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(title("本机加密凭据库"))
                        .child(caption(format!(
                            "主密钥由 {system} 保管，刷新不会读取密钥。"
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
                            text(label, 12.5, SUB)
                                .text_center()
                                .w(px(58.))
                                .line_height(px(18.)),
                        )
                        .child(icon(G::ChevronRight, 14.).text_color(rgb(DIM))),
                );
            card = card.child(line()).child(
                row()
                    .h(px(50.))
                    .child(
                        h_flex()
                            .w(px(SYMBOL))
                            .justify_center()
                            .child(icon(g, 16.).text_color(rgb(SUB))),
                    )
                    .child(
                        text(name, 13., TEXT)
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
                .child(symbol(G::RefreshCw, 0xeac178, 0x3a3023))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex().gap_2().child(title("旧版凭据迁移")).child(
                                text(format!("{remaining} 项待处理"), 12., 0xeac178)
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
                (badge("处理中", ACCENT, SELECTED), "请稍候")
            } else if *status == Status::Cleanup {
                (badge("待清理", SUB, HOVER), "清理旧项")
            } else if p.failed == Some(i) {
                (badge("已暂停", 0xeac178, 0x3a3023), "重试迁移")
            } else {
                (badge("待迁移", 0xeac178, 0x3a3023), "立即迁移")
            };
            card = card.child(line()).child(
                row()
                    .min_h(px(64.))
                    .py_2()
                    .child(symbol(g, SUB, HOVER))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .child(
                                        text(name, 13., TEXT)
                                            .w(px(CATEGORY_WIDTH))
                                            .line_height(px(20.)),
                                    )
                                    .child(caption(format!("{source} {}", item.position + 1))),
                            )
                            .child(
                                text(format!("{}.{suffix}", self.product.identifier), 12., DIM)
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
                .child(icon(G::CloudOff, 14.).text_color(rgb(DIM)))
                .child(
                    caption("迁移仅在本机进行。遇到错误或离开页面时暂停。")
                        .flex_1()
                        .min_w_0(),
                ),
        )
    }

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
        page.child(self.credential_tips(p, cx))
    }
}
