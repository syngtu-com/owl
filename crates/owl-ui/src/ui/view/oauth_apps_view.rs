//! Microsoft 应用公共参数的管理与复用。
//! @author Andersen
use super::*;
use crate::ui::oauth_apps::Op;
use owl_app::oauth::{Policy, Tenant};

impl Owl {
    /// 从邮箱管理打开，不影响任何已登录的邮箱。
    pub(super) fn oauth_manager(&self, o: &OAuthForm, cx: &Context<Self>) -> Div {
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .child(heading("Microsoft 应用配置"))
                    .child(spacer())
                    .child(self.button("oauth-back", G::ChevronLeft, "邮箱管理", A::Settings, cx)),
            )
            .when(o.provider.configured(), |v| {
                v.child(text(
                    "已配置 Microsoft 登录。可直接添加邮箱，仅在需要其他应用时填写模板。",
                    13.,
                    palette().sub,
                ))
            })
            .child(text(
                "本机模板仅保存客户端 ID 和登录范围。移除模板会保留所有邮箱及授权。",
                13.,
                palette().sub,
            ))
            .child(
                surface()
                    .p_4()
                    .gap_3()
                    .child(self.microsoft_apps(o, true, cx))
                    .when(!o.error.is_empty(), |r| {
                        r.child(text(o.error.clone(), 12.5, palette().star))
                    }),
            )
    }
    /// 复用同一套表单，在组织托管时只显示锁定身份。
    pub(super) fn microsoft_apps(&self, o: &OAuthForm, manage: bool, cx: &Context<Self>) -> Div {
        let mut form = v_flex().gap_2();
        let policy = match Policy::current() {
            Ok(value) => value,
            Err(e) => return form.child(text(e.to_string(), 13., palette().star)),
        };
        if let Some(app) = policy.managed
            && let Tenant::Directory(id) = app.tenant
        {
            return form.child(text(
                format!("由组织管理 · 应用 {} · 租户 {id}", app.id),
                13.,
                palette().sub,
            ));
        }
        let mut scopes = h_flex().gap_1().flex_wrap();
        for (i, tenant) in [
            Tenant::Common,
            Tenant::Personal,
            Tenant::Organizations,
            Tenant::Directory(uuid::Uuid::nil()),
        ]
        .into_iter()
        .enumerate()
        {
            let active = std::mem::discriminant(&o.tenant) == std::mem::discriminant(&tenant);
            scopes = scopes.child(
                self.button(
                    ("oauth-scope", i),
                    if active { G::Check } else { G::ChevronRight },
                    tenant.label(),
                    A::OAuth(Op::Scope(tenant)),
                    cx,
                )
                .when(active, |b| b.primary()),
            );
        }
        form=form.child(self.input_row("客户端 ID",&o.id))
            .child(scopes)
            .when(matches!(o.tenant,Tenant::Directory(_)),|r|r.child(self.input_row("租户 ID",&o.directory)))
            .child(text("MSN、Hotmail 和 Outlook.com 可选择「仅个人」。工作或学校邮箱请按组织要求选择。浏览器登录需登记 http://localhost，设备代码需允许公共客户端流。",12.,palette().dim));
        let Some(apps) = &self.oauth_apps else {
            return form.child(text(
                "暂时无法读取模板，仍可手动填写应用。",
                12.,
                palette().star,
            ));
        };
        form = form.child(
            h_flex().child(
                self.button(
                    "oauth-remember",
                    G::Save,
                    "保存为本机模板",
                    A::OAuth(Op::Remember),
                    cx,
                )
                .disabled(self.busy || o.id.read(cx).value().trim().is_empty()),
            ),
        );
        for (i, app) in apps.entries().iter().enumerate() {
            let scope = match app.tenant {
                Tenant::Directory(id) => format!("租户 {id}"),
                other => other.label().to_string(),
            };
            form = form.child(line()).child(
                h_flex()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(text(app.id.to_string(), 12.5, palette().text))
                            .child(text(scope, 12., palette().dim)),
                    )
                    .child(self.button(
                        ("oauth-use", i),
                        G::Check,
                        "填入",
                        A::OAuth(Op::Use(*app)),
                        cx,
                    ))
                    .when(manage, |r| {
                        r.child(self.button(
                            ("oauth-forget", i),
                            G::Trash,
                            "移除模板",
                            A::OAuth(Op::Forget(*app)),
                            cx,
                        ))
                    }),
            );
        }
        form
    }
}
