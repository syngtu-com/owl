//! 助手运行状态仅驻留在宿主内存中，不能从历史记录推断待处理授权。
//! @author Andersen
use super::*;
use std::collections::HashMap;
use store::chats::MailRef;
use tokio::sync::watch;
use uuid::Uuid;

/// 会话的单次请求。续译同时排他占用对应原信，防止进度互相覆盖。
struct Run {
    /// 每轮独立，迟到的按需读取不能借用后续轮次。
    ticket: Uuid,
    /// 仅翻译占用原信，其他任务不受影响。
    origin: Option<MailRef>,
    /// 设置指南的独立请求标识，不能借用会话或翻译的标识。
    guide: Option<(Uuid, bool)>,
    /// 用户发起的翻译和指南请求可取消。
    stop: Option<watch::Sender<bool>>,
}
/// 不保存正文、问题或模型凭据。
#[derive(Default)]
pub(super) struct Active(std::sync::Mutex<HashMap<Uuid, Run>>);
/// 所有结束路径（包含调用被取消）均回收运行状态。
pub(super) struct Lease<'a> {
    /// 当前进程的任务表。
    active: &'a Active,
    /// SQLite 会话标识。
    id: Uuid,
    /// 本次授权标识。
    pub(super) ticket: Uuid,
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.active.0.lock().unwrap().remove(&self.id);
    }
}
impl Active {
    /// 阻止同会话重复提交，同一封原信只能有一个翻译任务。
    pub(super) fn enter(&self, id: Uuid, origin: Option<MailRef>) -> Result<Lease<'_>> {
        let mut runs = self.0.lock().unwrap();
        ensure!(!runs.contains_key(&id), "请等待本次请求结束");
        ensure!(
            origin.is_none() || !runs.values().any(|r| r.origin == origin),
            "该邮件正在翻译"
        );
        let ticket = Uuid::new_v4();
        runs.insert(
            id,
            Run {
                ticket,
                origin,
                guide: None,
                stop: None,
            },
        );
        Ok(Lease {
            active: self,
            id,
            ticket,
        })
    }
    /// 只在本次请求仍有效时允许二次读取。
    pub(super) fn matches(&self, id: Uuid, ticket: Uuid) -> bool {
        self.0
            .lock()
            .unwrap()
            .get(&id)
            .is_some_and(|r| r.ticket == ticket)
    }
    /// 历史列表标记运行状态。
    pub(super) fn contains(&self, id: Uuid) -> bool {
        self.0.lock().unwrap().contains_key(&id)
    }
    /// 返回当前翻译的标识。旧窗口不能取消已经重新开始的下一次任务。
    pub(super) fn translation(&self, origin: &MailRef) -> Option<Uuid> {
        self.0
            .lock()
            .unwrap()
            .values()
            .find(|r| r.origin.as_ref() == Some(origin) && r.stop.is_some())
            .map(|r| r.ticket)
    }
    /// 确认框尚未关闭时也要记住停止请求。
    pub(super) fn stop_guide(&self, key: Uuid) {
        let mut runs = self.0.lock().unwrap();
        for run in runs.values_mut() {
            if let Some((id, cancelled)) = &mut run.guide
                && *id == key
            {
                *cancelled = true;
                if let Some(tx) = &run.stop {
                    tx.send_replace(true);
                }
            }
        }
    }
    /// 请求停止，不移除已确认完成的批次。
    pub(super) fn stop(&self, ticket: Uuid) -> Result<()> {
        let runs = self.0.lock().unwrap();
        let tx = runs
            .values()
            .find(|r| r.ticket == ticket)
            .and_then(|r| r.stop.as_ref())
            .context("翻译已结束")?;
        tx.send_replace(true);
        Ok(())
    }
}
impl Lease<'_> {
    /// 在授权前绑定，退出时和请求一同销毁。
    pub(super) fn guide(&self, key: Uuid) {
        if let Some(r) = self.active.0.lock().unwrap().get_mut(&self.id) {
            r.guide = Some((key, false))
        }
    }
    /// 识别用户取消，避免将主动暂停显示成网络错误。
    pub(super) fn stopped(&self) -> bool {
        self.active
            .0
            .lock()
            .unwrap()
            .get(&self.id)
            .and_then(|r| r.stop.as_ref())
            .is_some_and(|tx| *tx.borrow())
    }
    /// 挂接模型层的协作取消通道。
    pub(super) fn cancel_with(&self, stop: watch::Sender<bool>) {
        if let Some(run) = self.active.0.lock().unwrap().get_mut(&self.id) {
            if matches!(run.guide, Some((_, true))) {
                stop.send_replace(true);
            }
            run.stop = Some(stop)
        }
    }
}
/// 使用原生翻译计划。每批通过相同的能力检查、预算与计量，仅缓存已验证的连续段落。
pub(super) async fn translate(
    s: &Session,
    job: &mut ai::TranslationJob,
    mut item: store::results::Artifact,
    persist: bool,
) -> Result<String> {
    item.title.clear();
    let origin = json!({"owner":item.owner,"id":item.sources.first()});
    loop {
        let (assistant, db) = {
            let d = s.data.lock().await;
            let m = &api::fetch(&d, &origin).await?;
            ensure!(
                item.matches(m)
                    && !m.restricted()
                    && !matches!(m.folder, Folder::Spam | Folder::Trash | Folder::Drafts),
                "原信已变化"
            );
            (d.assistant.clone(), d.db.clone())
        };
        let raw = assistant.call(job.next_batch(), None).await.result?;
        if let Some(body) = job.append(&raw)? {
            return Ok(body);
        }
        if persist {
            item.progress = Some(job.progress());
            if !matches!(db.save_mail_result(item.clone()).await, Ok(Ok(()))) {
                s.status(Status::Progress);
            }
            s.changed();
        }
    }
}
/// 会话临时授权只驻留内存。既不缓存正文和问题，也不跨窗口复用。
#[derive(Default)]
pub(super) struct Grants {
    /// 每次撤销都会推进代次，避免旧窗口返回的异步结果恢复授权。
    state: std::sync::Mutex<(u64, Option<Permit>)>,
}
/// 助手一次请求所绑定的范围，任何一项变化都需重新确认。
#[derive(PartialEq)]
struct Scope {
    /// 经宿主验证的窗口标签。
    window: String,
    /// 本地会话标识。
    id: Uuid,
    /// 保留来源邮箱、邮件标识和顺序。
    mails: Vec<MailRef>,
    /// 任务类型，翻译、回复等不得互相借用。
    kind: ai::Kind,
    /// 模型连接与权限策略的当前版本。
    revision: String,
}
/// 随机标识仅交给发起请求的助手，不随历史和窗口快照保存。
struct Permit {
    /// 撤销时废弃的随机标识。
    token: Uuid,
    /// 用户批准的范围。
    scope: Scope,
    /// 单调时钟过期点，复用时不续期。
    until: std::time::Instant,
    /// 系统休眠期间也计入授权时间。
    deadline: std::time::SystemTime,
}
impl Grants {
    /// 关闭窗口、离开助手或修改配置后，已发放和正在确认的授权同时失效。
    pub(super) fn revoke(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = state.0.wrapping_add(1);
        state.1 = None;
    }
    /// 只接受当前组件持有的标识，且所有约束必须同时成立。
    fn current(&self, scope: &Scope, token: Option<Uuid>) -> (u64, bool) {
        let state = self.state.lock().unwrap();
        (
            state.0,
            state
                .1
                .as_ref()
                .is_some_and(|g| Some(g.token) == token && g.scope == *scope && g.remaining() > 0),
        )
    }
    /// 将选项提交给原生对话框，不能由前端指定是否授予临时权限。
    pub(super) async fn check(
        &self,
        app: &AppHandle,
        id: Uuid,
        mails: &[MailRef],
        kind: ai::Kind,
        settings: &ai::Settings,
        p: &Value,
    ) -> Result<Option<Uuid>> {
        let window = windows::ORIGIN
            .try_with(Clone::clone)
            .map_err(|_| anyhow::anyhow!("窗口已关闭"))?;
        let key = settings.current().context("请先启用模型")?;
        let scope = Scope {
            window: window.clone(),
            id,
            mails: mails.to_vec(),
            kind,
            revision: format!("{}:{}", key.id, settings.context_revision()),
        };
        let (epoch, allowed) = self.current(&scope, text_token(p));
        if allowed {
            return Ok(text_token(p));
        }
        let needs = kind.assistant_needs(mails.len(), &settings.access);
        let lang = i18n::locale(app);
        let result = alerts::choose(
            app,
            lang.access_mail(),
            lang.access_mail_body(
                lang.kind(kind),
                mails.len() as u64,
                &key.provider,
                &key.model,
                &lang.requested(&settings.access, needs),
            ),
            (
                lang.access_once(),
                Some(lang.access_session()),
                lang.access_deny(),
            ),
        )
        .await?;
        let mut state = self.state.lock().unwrap();
        ensure!(state.0 == epoch, "会话已变化，请重新确认");
        match result {
            Some(0) => Ok(None),
            Some(1) => {
                let token = Uuid::new_v4();
                let duration = std::time::Duration::from_secs(900);
                state.1 = Some(Permit {
                    scope,
                    token,
                    until: std::time::Instant::now() + duration,
                    deadline: std::time::SystemTime::now() + duration,
                });
                Ok(Some(token))
            }
            _ => anyhow::bail!(alerts::Cancelled),
        }
    }
    /// 返回成功请求仍然有效的剩余秒数，避免异步返回恢复过期标记。
    pub(super) fn receipt(&self, token: Option<Uuid>) -> Value {
        let state = self.state.lock().unwrap();
        let Some(g) = state.1.as_ref().filter(|g| Some(g.token) == token) else {
            return Value::Null;
        };
        let seconds = g.remaining();
        if seconds == 0 {
            return Value::Null;
        }
        json!({"token":g.token,"seconds":seconds,"kind":g.scope.kind.label()})
    }
}
impl Permit {
    /// 两个时钟任一到期均不可继续使用。
    fn remaining(&self) -> u64 {
        self.until
            .saturating_duration_since(std::time::Instant::now())
            .min(
                self.deadline
                    .duration_since(std::time::SystemTime::now())
                    .unwrap_or_default(),
            )
            .as_secs()
    }
}
/// 缺少或伪造的凭据一律按未授权处理。
fn text_token(p: &Value) -> Option<Uuid> {
    p["permit"].as_str()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 确认期间停止指南请求不能影响另一会话或新问题。
    #[test]
    fn guide_stop_is_scoped_and_survives_confirmation() -> Result<()> {
        let runs = Active::default();
        let guide = runs.enter(Uuid::new_v4(), None)?;
        let other = runs.enter(Uuid::new_v4(), None)?;
        let key = Uuid::new_v4();
        guide.guide(key);
        other.guide(Uuid::new_v4());
        runs.stop_guide(key);
        let (first, rx) = watch::channel(false);
        let (second, rx2) = watch::channel(false);
        guide.cancel_with(first);
        other.cancel_with(second);
        assert!(*rx.borrow() && !*rx2.borrow());
        drop(guide);
        runs.stop_guide(key);
        assert!(!other.stopped());
        Ok(())
    }
    /// 即使同一会话再次开始，已释放的授权也不能重用。
    #[test]
    fn independent_chats_reject_stale_read_and_cancel() -> Result<()> {
        let runs = Active::default();
        let id = Uuid::new_v4();
        let mail = ("work".to_owned(), "42".to_owned());
        let run = runs.enter(id, Some(mail.clone()))?;
        let _other = runs.enter(Uuid::new_v4(), None)?;
        assert!(runs.enter(id, None).is_err());
        assert!(runs.enter(Uuid::new_v4(), Some(mail.clone())).is_err());
        let (tx, rx) = watch::channel(false);
        run.cancel_with(tx);
        let ticket = runs.translation(&mail).unwrap();
        assert!(runs.matches(id, ticket));
        runs.stop(ticket)?;
        assert!(*rx.borrow());
        drop(run);
        assert!(!runs.contains(id));
        let _next = runs.enter(id, Some(mail))?;
        assert!(!runs.matches(id, ticket));
        assert!(runs.stop(ticket).is_err());
        Ok(())
    }

    /// 同一操作只有在窗口、会话、邮件、策略、凭据和期限全部匹配时才可复用。
    #[test]
    fn scoped_session_permit() {
        let grants = Grants::default();
        let id = Uuid::new_v4();
        let token = Uuid::new_v4();
        let scope = || Scope {
            window: "main".into(),
            id,
            mails: vec![("owner".into(), "mail".into())],
            kind: ai::Kind::Chat,
            revision: "model1".into(),
        };
        let ttl = std::time::Duration::from_secs(900);
        grants.state.lock().unwrap().1 = Some(Permit {
            scope: scope(),
            token,
            until: std::time::Instant::now() + ttl,
            deadline: std::time::SystemTime::now() + ttl,
        });
        let allowed = |s| grants.current(&s, Some(token)).1;
        assert!(allowed(scope()));
        assert!(!grants.current(&scope(), None).1);
        assert!(!grants.current(&scope(), Some(Uuid::new_v4())).1);
        assert!(!allowed(Scope {
            window: "assistant".into(),
            ..scope()
        }));
        assert!(!allowed(Scope {
            id: Uuid::new_v4(),
            ..scope()
        }));
        assert!(!allowed(Scope {
            mails: vec![],
            ..scope()
        }));
        assert!(!allowed(Scope {
            kind: ai::Kind::Reply,
            ..scope()
        }));
        assert!(!allowed(Scope {
            revision: "model2".into(),
            ..scope()
        }));
        assert!(!grants.receipt(Some(token)).is_null());
        grants.state.lock().unwrap().1.as_mut().unwrap().deadline = std::time::SystemTime::now();
        assert!(!allowed(scope()));
        assert!(grants.receipt(Some(token)).is_null());
        grants.revoke();
        assert_eq!(grants.current(&scope(), Some(token)), (1, false));
    }
}
