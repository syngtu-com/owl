use super::*;
use crate::ui::credentials::{Operation, Panel};
use owl_app::credentials::{Kind, Status};

fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Password => "邮箱授权码",
        Kind::OAuth => "OAuth 登录",
        Kind::ApiKey => "AI API Key",
    }
}

fn title(value: impl Into<SharedString>) -> Div {
    text(value, 14., TEXT).font_weight(FontWeight::MEDIUM)
}

impl Owl {
    pub(super) fn credential_page(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let system = if cfg!(target_os = "macos") {
            "macOS 钥匙串"
        } else if cfg!(windows) {
            "Windows 凭据管理器"
        } else {
            "系统凭据库"
        };
        let mut page = v_flex().gap_3().child(
            h_flex()
                .gap_2()
                .child(heading("凭据安全"))
                .child(spacer())
                .child(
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
            page = page.child(text("正在检查本机保存状态…", 13., SUB));
        } else if p.error {
            page = page.child(hint_box(
                "无法读取本机凭据状态。请检查存储目录和应用版本后刷新，切勿删除凭据库或主密钥。",
            ));
        } else {
            let total = p.items.len();
            let encrypted = p
                .states
                .iter()
                .filter(|s| matches!(s, Status::Encrypted | Status::Cleanup))
                .count();
            let mut overview=surface().px_4().py_3().gap_3()
                .child(h_flex().gap_2().flex_wrap()
                    .child(icon(G::KeyRound,16.).text_color(rgb(ACCENT)))
                    .child(title("本机加密凭据库"))
                    .child(spacer())
                    .child(text(if total==0 {"暂无已保存凭据".into()} else {format!("已加密 {encrypted} / {total}")},13.,if encrypted==total && total>0 {ACCENT}else{SUB})))
                .child(text(format!("主密钥由 {system} 保管。此页仅统计本机保存的凭据，刷新不会读取密钥或验证登录。"),12.5,SUB));
            for (kind, g) in [
                (Kind::Password, G::Mail),
                (Kind::OAuth, G::ShieldCheck),
                (Kind::ApiKey, G::Sparkles),
            ] {
                let count = p.items.iter().filter(|i| i.kind == kind).count();
                if count == 0 {
                    continue;
                }
                let (target, action) = if kind == Kind::ApiKey {
                    ("AI 助手", A::Ai(Op::Settings))
                } else {
                    ("邮箱管理", A::Settings)
                };
                overview = overview.child(line()).child(
                    h_flex()
                        .gap_2()
                        .child(icon(g, 15.))
                        .child(text(label(kind), 13., TEXT))
                        .child(text(format!("{count} 项"), 12., DIM))
                        .child(spacer())
                        .child(
                            self.button(
                                ("credential-owner", kind as usize),
                                G::ChevronRight,
                                target,
                                action,
                                cx,
                            )
                            .disabled(self.busy || p.current.is_some()),
                        ),
                );
            }
            page = page.child(overview);
            if p.completed {
                page = page.child(hint_box("迁移完成，旧凭据已清理。邮箱和 AI 设置保持不变。"));
            }
            let pending = p.states.iter().filter(|s| **s == Status::Pending).count();
            let cleanup = p.states.iter().filter(|s| **s == Status::Cleanup).count();
            if pending + cleanup > 0 {
                let mut migration=surface().p_4().gap_3().child(
                    h_flex().gap_2().flex_wrap().child(title("旧版凭据迁移")).child(spacer())
                        .child(text(format!("待迁移 {pending}  ·  旧项待清理 {cleanup}"),12.5,STAR)))
                    .child(text("系统可能逐项请求授权。Owl 会先加密保存并校验，再清理旧项。迁移不会同步邮件或调用 AI。",12.5,SUB));
                for (i, (item, status)) in p.items.iter().zip(&p.states).enumerate() {
                    if !matches!(status, Status::Pending | Status::Cleanup) {
                        continue;
                    }
                    let (source, suffix) = match item.kind {
                        Kind::Password => ("邮箱管理", "mail"),
                        Kind::OAuth => ("邮箱管理", "oauth"),
                        Kind::ApiKey => ("密钥列表", "ai"),
                    };
                    let state = if *status == Status::Cleanup {
                        "已加密，旧项待清理"
                    } else {
                        "待迁移"
                    };
                    let caption = if p.current == Some(i) {
                        "处理中…"
                    } else if *status == Status::Cleanup {
                        "清理旧项"
                    } else if p.failed == Some(i) {
                        "重试迁移"
                    } else {
                        "迁移"
                    };
                    migration = migration.child(line()).child(
                        h_flex()
                            .gap_3()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .child(text(
                                        format!(
                                            "{}  ·  {source}第 {} 项",
                                            label(item.kind),
                                            item.position + 1
                                        ),
                                        13.,
                                        TEXT,
                                    ))
                                    .child(
                                        text(
                                            format!(
                                                "{state}  ·  {}.{suffix}",
                                                self.product.identifier
                                            ),
                                            12.,
                                            DIM,
                                        )
                                        .truncate(),
                                    ),
                            )
                            .child(
                                self.button(
                                    ("migrate-item", i),
                                    G::KeyRound,
                                    caption,
                                    A::Credentials(Operation::Migrate(Some(i))),
                                    cx,
                                )
                                .outline()
                                .disabled(self.busy || p.current.is_some()),
                            ),
                    );
                    if p.failed == Some(i) {
                        migration=migration.child(hint_box(if *status==Status::Cleanup {
                            "凭据已加密保存，旧项尚未清理。请确认系统授权后重试清理，无需重新登录。"
                        } else {
                            "迁移已暂停。请确认当前系统账户、解锁凭据库并允许访问后重试。若旧凭据已丢失，请回到对应的管理页重新授权。"
                        }));
                    }
                }
                if pending + cleanup > 1 {
                    migration = migration.child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                self.button(
                                    "migrate-remaining",
                                    G::KeyRound,
                                    if pending == 0 {
                                        "清理全部旧项"
                                    } else {
                                        "全部迁移"
                                    },
                                    A::Credentials(Operation::Migrate(None)),
                                    cx,
                                )
                                .primary()
                                .disabled(self.busy || p.current.is_some()),
                            )
                            .child(text("逐项处理。失败或离开页面时暂停后续项。", 12., DIM)),
                    );
                }
                page = page.child(migration);
            }
            if p.states.contains(&Status::Invalid) {
                page = page.child(hint_box(
                    "部分凭据引用或 API 地址无效。请在「邮箱管理」或「AI 助手」核对原配置。",
                ));
            }
        }
        let mut help = surface().p_4().gap_3().child(title("凭据使用说明"));
        for (name,detail) in [
            ("系统授权",format!("首次使用或升级后，系统可能请求访问 {}.vault。读取本地邮件正文无需登录凭据。",self.product.identifier)),
            ("保留","停用邮箱、切换密钥、迁移邮件目录或清空本地邮件均保留凭据。换机后需重新授权。".into()),
            ("替换与清除","保存新凭据会替换旧凭据。移除邮箱、清除登录信息、修改邮箱地址或服务器配置后保存、删除 API Key，都会清除对应的本机凭据。".into()),
            ("撤销授权","如需让凭据在其他设备上也失效，请在邮箱或模型服务商处撤销。请勿手动删除主密钥，否则可能无法恢复已加密的凭据。".into()),
        ] {
            help=help.child(line()).child(h_flex().items_start().gap_3()
                .child(text(name,12.5,TEXT).w(px(78.)).flex_shrink_0())
                .child(text(detail,12.5,SUB).line_height(relative(1.55)).min_w_0().flex_1()));
        }
        page.child(help)
    }
}
