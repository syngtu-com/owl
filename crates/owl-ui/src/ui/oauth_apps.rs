//! 应用模板不保存账号、密钥和授权。设备代码登录复用邮箱表单。
//! @author Andersen
use super::*;
use anyhow::{Context as _, ensure};
use owl_app::{
    oauth::{Applications, MicrosoftApp, Policy, Tenant},
    store::modules::ModulePreferences,
};

/// 登录表单和管理页面共用的操作。
#[derive(Clone, Copy)]
pub(super) enum Op {
    /// 打开管理页。
    Manage,
    /// 选择账号类型。
    Scope(Tenant),
    /// 将模板填入表单，仍需用户确认登录。
    Use(MicrosoftApp),
    /// 保存应用编号与账号范围。
    Remember,
    /// 仅移除模板。
    Forget(MicrosoftApp),
    /// 使用设备代码完成授权。
    Device,
}

impl OAuthForm {
    /// 只在选择组织目录时解析手填编号。
    pub(super) fn selected_tenant(&self, cx: &App) -> Result<Tenant> {
        match self.tenant {
            Tenant::Directory(_) => Tenant::directory(&self.directory.read(cx).value()),
            other => Ok(other),
        }
    }
}

impl Owl {
    /// 延用本机数据库的模块隔离，读取异常时不自动重置。
    pub(super) fn load_apps(&self, cx: &mut Context<Self>) {
        let prefs = ModulePreferences::new(&self.db, "owl.oauth").expect("固定模块名称");
        cx.spawn(async move |this, cx| {
            let result = prefs.load::<Applications>().await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(apps) => this.oauth_apps = Some(apps.unwrap_or_default()),
                    Err(_) => this.db.note(LogEvent::Preferences),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 仅当偏好写入成功时替换界面中显示的模板。
    pub(super) fn oauth_action(
        &mut self,
        op: Op,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if matches!(op, Op::Manage) {
            let mut form =
                OAuthForm::new(model::OUTLOOK, false, w, cx).context("未提供 Microsoft 登录")?;
            if Policy::current().is_ok_and(|policy| policy.managed.is_none()) {
                form.tenant = Tenant::Common;
                // 模板编辑器用于新增自有应用，不能把预置编号拼接到用户输入。
                form.id.update(cx, |s, cx| {
                    s.set_value("", w, cx);
                    s.focus(w, cx);
                });
            }
            self.page = Some(Page::OAuthApps(Box::new(form)));
            return Ok(());
        }
        if matches!(op, Op::Device) {
            return self.start_login(true, cx);
        }
        ensure!(Policy::current()?.managed.is_none(), "组织已锁定应用配置");
        let form = match &mut self.page {
            Some(Page::Edit(f)) => f.oauth.as_mut().context("请先选择 Microsoft 邮箱")?,
            Some(Page::OAuthApps(o)) => o.as_mut(),
            _ => return Ok(()),
        };
        form.error.clear();
        match op {
            Op::Scope(tenant) => form.tenant = tenant,
            Op::Use(app) => {
                form.tenant = app.tenant;
                form.id
                    .update(cx, |s, cx| s.set_value(app.id.to_string(), w, cx));
                let id = if let Tenant::Directory(id) = app.tenant {
                    id.to_string()
                } else {
                    String::new()
                };
                form.directory.update(cx, |s, cx| s.set_value(id, w, cx));
            }
            Op::Remember | Op::Forget(_) => {
                let mut apps = self.oauth_apps.clone().context("暂时无法读取应用配置")?;
                if let Op::Forget(app) = op {
                    apps.forget(app)
                } else {
                    apps.remember(MicrosoftApp::parse(
                        &form.id.read(cx).value(),
                        form.selected_tenant(cx)?,
                    )?)?;
                }
                let prefs = ModulePreferences::new(&self.db, "owl.oauth")?;
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let result = prefs.save(apps.clone()).await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        if result.is_ok() {
                            this.oauth_apps = Some(apps);
                            this.status = "已更新本机应用配置".into();
                        } else {
                            this.status = "应用配置写入失败，已保留原配置".into();
                            match &mut this.page {
                                Some(Page::Edit(f)) => f.setup.message = this.status.clone(),
                                Some(Page::OAuthApps(o)) => o.error = this.status.clone(),
                                _ => (),
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Op::Device | Op::Manage => unreachable!(),
        }
        Ok(())
    }
}
