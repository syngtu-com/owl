//! 权限、保护、用量和审计的设置投影。只接受明确的局部变更。@author Andersen
use super::*;
use api::{arg, text};

/// 验证任务独立于会话和邮件。仅主窗口可凭本次短期标识取消。
#[derive(Default)]
pub(super) struct Checks(std::sync::Mutex<Option<Attempt>>);
/// 不保存 API Key 或任何请求内容。
struct Attempt {
    /// 本次前端随机标识。
    ticket: uuid::Uuid,
    /// 排队期间也能取消。
    stopped: bool,
    /// 网络调用的协作取消通道。
    stop: Option<tokio::sync::watch::Sender<bool>>,
}
/// 排队之前取得租约。校验失败、切页或异常退出也会自动释放。
pub(super) struct Check<'a>(&'a Checks);
impl Checks {
    /// 只允许单次验证，阻止同一旧响应覆盖新的设置。
    pub(super) fn begin(&self, ticket: uuid::Uuid) -> Result<Check<'_>> {
        let mut slot = self.0.lock().unwrap();
        ensure!(slot.is_none(), "已有验证任务，请等待完成");
        *slot = Some(Attempt {
            ticket,
            stopped: false,
            stop: None,
        });
        Ok(Check(self))
    }
    /// 无效或过时的令牌不影响后续任务。
    pub(super) fn cancel(&self, ticket: uuid::Uuid) {
        if let Some(a) = self
            .0
            .lock()
            .unwrap()
            .as_mut()
            .filter(|a| a.ticket == ticket)
        {
            a.stopped = true;
            if let Some(tx) = &a.stop {
                tx.send_replace(true);
            }
        }
    }
}
impl Check<'_> {
    /// 调用前挂接停止通道。排队中已取消时不再提交网络请求。
    pub(super) fn bind(&self, tx: tokio::sync::watch::Sender<bool>) -> Result<()> {
        let mut lock = (self.0).0.lock().unwrap();
        let a = lock.as_mut().context("验证已结束")?;
        ensure!(!a.stopped, alerts::Cancelled);
        a.stop = Some(tx);
        Ok(())
    }
    /// 在保存任何凭据之前检查迟到结果。结束后取消不影响正在提交的本地事务。
    pub(super) fn finish(self) -> Result<()> {
        let accepted = (self.0)
            .0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|a| !a.stopped);
        ensure!(accepted, alerts::Cancelled);
        Ok(())
    }
}
impl Drop for Check<'_> {
    fn drop(&mut self) {
        (self.0).0.lock().unwrap().take();
    }
}
/// 只允许重试提交前失败的远端任务；结果未知时只能由用户核对后结束。
pub(super) fn validate_resolution(
    remote: bool,
    current: &str,
    expected: &str,
    retry: bool,
) -> Result<()> {
    ensure!(
        remote
            && current == expected
            && (current == "failed" || (current == "uncertain" && !retry)),
        "任务状态已变化，请刷新核对"
    );
    Ok(())
}

/// 沿用旧版的累计口径，历史记录不按同名连接重新归属，绝不传递已删除连接的凭据或标识。
fn usage_totals(settings: &ai::Settings, stats: &ai::Stats) -> Value {
    let keys = settings
        .keys
        .iter()
        .map(|k| {
            json!({
              "id":k.id,"name":k.name,"model":k.model,"provider":k.provider,
              "active":settings.selected(k),"totals":stats.keys.get(k.usage_id()).map(|v|&v.totals)
            })
        })
        .collect::<Vec<_>>();
    let others = stats
        .keys
        .iter()
        .filter(|(id, _)| !settings.keys.iter().any(|k| k.usage_id() == id.as_str()))
        .map(|(_, v)| json!({"name":v.name,"provider":v.provider,"totals":v.totals}))
        .collect::<Vec<_>>();
    let legacy = stats
        .legacy
        .iter()
        .map(|(name, t)| json!({"name":name,"provider":name,"totals":t}))
        .collect::<Vec<_>>();
    json!({"total":stats.tokens(),"keys":keys,"others":others,"legacy":legacy})
}

/// 不将配置、鉴权信息、日志调用上下文或正文返回给界面。
pub(super) async fn view(
    lang: i18n::Locale,
    d: &Application,
    settings: &ai::Settings,
    stats: &ai::Stats,
    p: &Value,
) -> Result<Value> {
    let a = &settings.access;
    let db = &d.db;
    let owner = text(p, "owner");
    let source = if p["source"].is_string() {
        Some(arg::<ai::Source>(p, "source")?)
    } else {
        None
    };
    let key = text(p, "key");
    let id = if key.is_empty() {
        None
    } else {
        Some(
            settings
                .keys
                .iter()
                .find(|k| k.id == key)
                .context("连接已移除")?
                .usage_id(),
        )
    };
    let result=match text(p,"page"){
 "usage"=>{
 let ledger=db.ledger().await??;
 let today=chrono::Local::now().format("%Y-%m-%d").to_string();
 let budget=id.map_or(a.controls.budget,|k|a.controls.keys.get(k).copied().unwrap_or_default());
 let mut summary=usage_totals(settings,stats);
 summary["budget"]=json!(budget);
 summary["used"]=json!(ledger.totals(id,&today));
 summary
 }
 "calls"=>json!(stats.logs.iter().take(100).map(|l|{
 let trace=&l.trace;
 json!({
 "name":l.key_name,"provider":l.provider,"model":l.model,"task":lang.task_name(&l.task),
 "time":l.time,"ms":l.ms,"input":l.input,"output":l.output,
 "failed":l.error.is_some()||trace.blocked,"error":l.error,
 "run":trace.run,"source":trace.source.map(|source|lang.source(source)),"attempt":trace.attempt,
 "notice":trace.notice,"preparation":trace.preparation_ms,"reuse":trace.reused_segments,
 "sync":trace.sync_active,"timing":trace.timing.filter(|_|trace.blocked||trace.preparation_ms.is_some_and(|n|n>=500))
 })
 }).collect::<Vec<_>>()),
 "audit"=>lang.audit(db.permission_history().await??),
 "control"=>{
 use ai::Resource::*;
 let limits=if let Some(s)=source{a.sources.get(&s)}else{a.mailboxes.get(owner)};
 let scoped=a.scoped([owner],source.unwrap_or(ai::Source::Assistant));
 let privacy=if owner.is_empty(){a.controls.privacy.clone()}else{a.controls.owners.get(owner).cloned().unwrap_or_default()};
 let rows=[(Provider,"provider"),(Mail,"mail"),(Attachment,"attachment"),(Todo,"todo"),(Model,"model")].into_iter().flat_map(|(r,label)|ai::Capability::group(r).iter().map(move|c|(label,c))).map(|(group,c)|json!({"id":c,"label":lang.cap(*c),"detail":lang.detail(*c),"group":group,"fixed":c.fixed().is_some(),"decision":a.decision(*c),"limit":limits.and_then(|m|m.get(c)),"effective":scoped.decision(*c)})).collect::<Vec<_>>();
 let simulation=if p["simulate"]==true && !owner.is_empty(){
    ensure!(d.profiles.accounts.iter().any(|v|v.key()==owner),"邮箱不存在");
    let mut next=settings.clone();
    if !key.is_empty(){next.active=Some(key.into());}
    let src=source.unwrap_or(ai::Source::Assistant);
    let (view,notice)=owl_app::simulation::preview_with_notice(&d.profiles,&next,&d.assistant,&db.ledger().await??,owner.to_owned(),src,p["index"].as_u64().unwrap_or(0) as usize);
    let policy=&scoped.controls.privacy;
    let mut hidden=policy.hidden.iter().map(|f|lang.field(*f)).collect::<Vec<_>>();
    if policy.mask_email{hidden.push(lang.field_address());}
    if policy.mask_phone{hidden.push(lang.field_phone());}
    let uses_model=view.needs.iter().any(|c|matches!(c,ai::Capability::Read|ai::Capability::Analyze));
    let actions=view.actions.iter().map(|name|lang.preview_action(*name)).collect::<Vec<_>>();
    let mut reasons=view.result.reasons.iter().map(|reason|lang.preview_reason(reason)).collect::<Vec<_>>();
    if let Some((i,v))=notice{
        let effect=match v.effect{
            None=>lang.preview_warning(),
            Some(ai::Overflow::Alert)=>lang.preview_alert(),
            Some(ai::Overflow::Automation)=>lang.preview_automation(),
            Some(ai::Overflow::All)=>lang.preview_all(),
        };
        let metrics=[lang.preview_day(),lang.preview_month(),lang.preview_day_tokens(),lang.preview_month_tokens()];
        reasons[i]=lang.preview_limit(if v.per_key{lang.preview_key()}else{lang.preview_global()},metrics[v.metric],v.used,&v.maximum.to_string(),effect);
    }
    json!({"actions":actions,"index":view.index,"decision":lang.decision(view.result.decision),"reasons":reasons,"hidden":hidden,"model":uses_model,"send":view.needs.contains(&ai::Capability::Send)})
 }else{Value::Null};
 // 仅在日志保留页估计记录占用，不影响权限检查和其他设置的加载。
 let log_bytes = if p["retention"] == true { Some(db.log_bytes().await??) } else { None };
 // 与请求侧共用 Privacy::permits 判定地址和本机范围；界面只预览草稿，不能修改实际鉴权。
 let global=if owner.is_empty(){ai::Privacy::default()}else{a.controls.privacy.clone()};
 let mut local=global.clone();
 local.local=true;
 let configured=a.mailboxes.values().filter(|limits|!limits.is_empty()).count();
 json!({"configured":configured,"globalHidden":global.hidden,"logBytes":log_bytes,"simulation":simulation,"models":settings.keys.iter().map(|v|json!({"name":format!("{} · {}",v.name,v.model),"id":v.id})).collect::<Vec<_>>(),"inherited":!a.controls.owners.contains_key(owner),"rows":rows,"privacy":privacy,"days":a.controls.days,"demand":a.on_demand,
 "targets":settings.keys.iter().map(|k|json!({
    "id":k.target(),"name":format!("{} · {} · {}",k.name,k.provider,k.model),
    "host":k.url().ok().and_then(|u|u.host_str().map(str::to_owned)),
    "active":settings.selected(k),"allowed":global.permits(k),"localAllowed":local.permits(k)
 })).collect::<Vec<_>>(),
 "fields":ai::Field::ALL.map(|f|json!({"id":f,"name":lang.field(f)})),
 "sources":ai::Source::ALL.map(|s|json!({"id":s,"name":lang.source(s)})),
 "presets":ai::Preset::ALL.map(|preset|json!({"name":lang.preset(preset),"active":Some(preset)==a.preset()}))})
 }
 _=>anyhow::bail!("未知页面")
 };
    Ok(result)
}

/// 限制项只能收紧全局策略。跨账号复用配置时仍需再次解析收件人范围。
pub(super) fn change(profiles: &Profiles, next: &mut ai::Settings, p: &Value) -> Result<()> {
    let a = &mut next.access;
    let owner = text(p, "owner");
    ensure!(
        owner.is_empty() || profiles.accounts.iter().any(|v| v.key() == owner),
        "邮箱不存在"
    );
    match text(p, "action") {
        "decisions" => {
            // 只接受当前范围内发生变化的权限。全部校验通过后才修改副本。
            let source = p
                .get("source")
                .map(|_| arg::<ai::Source>(p, "source"))
                .transpose()?;
            ensure!(owner.is_empty() || source.is_none(), "一次只能修改一个范围");
            let scoped = !owner.is_empty() || source.is_some();
            let rows: Vec<Value> = arg(p, "value")?;
            ensure!(!rows.is_empty() && rows.len() <= 64, "权限数量无效");
            let mut edits = std::collections::BTreeMap::new();
            for row in rows {
                let c: ai::Capability = arg(&row, "id")?;
                ensure!(c.fixed().is_none(), "该权限不可更改");
                let current = if let Some(s) = source {
                    a.sources.get(&s).and_then(|v| v.get(&c)).copied()
                } else if !owner.is_empty() {
                    a.mailboxes.get(owner).and_then(|v| v.get(&c)).copied()
                } else {
                    Some(a.decision(c))
                };
                ensure!(
                    row.get("before").is_some() && current == arg(&row, "before")?,
                    "权限已改变，请刷新后重试"
                );
                let value: Option<ai::Decision> = arg(&row, "next")?;
                ensure!(
                    row.get("next").is_some()
                        && (scoped || value.is_some())
                        && edits.insert(c, value).is_none(),
                    "权限值无效"
                );
            }
            for (c, value) in edits {
                let limits = if let Some(s) = source {
                    a.sources.entry(s).or_default()
                } else if !owner.is_empty() {
                    a.mailboxes.entry(owner.to_owned()).or_default()
                } else {
                    a.set(c, value.context("缺少全局权限")?);
                    continue;
                };
                if let Some(d) = value {
                    limits.insert(c, d);
                } else {
                    limits.remove(&c);
                }
            }
        }
        "preset" => a.apply(
            *ai::Preset::ALL
                .get(arg::<usize>(p, "index")?)
                .context("未知预设")?,
        ),
        "demand" => a.on_demand = arg(p, "value")?,
        "limit" => {
            let c: ai::Capability = arg(p, "id")?;
            ensure!(c.fixed().is_none(), "该权限不可更改");
            let m = if !owner.is_empty() {
                a.mailboxes.entry(owner.to_string()).or_default()
            } else {
                a.sources.entry(arg(p, "source")?).or_default()
            };
            if let Some(value) = arg::<Option<ai::Decision>>(p, "value")? {
                m.insert(c, value);
            } else {
                m.remove(&c);
            }
        }
        "inheritPrivacy" => {
            ensure!(!owner.is_empty(), "请先选择邮箱");
            a.controls.owners.remove(owner);
        }
        "privacy" => {
            let v: ai::Privacy = arg(p, "value")?;
            if owner.is_empty() {
                a.controls.privacy = v;
            } else {
                a.controls.owners.insert(owner.to_string(), v);
            }
        }
        "retention" => {
            let days: u16 = arg(p, "value")?;
            ensure!(days <= 3650, "天数超出范围");
            a.controls.days = days;
        }
        "budget" => {
            let v: ai::Budget = arg(p, "value")?;
            ensure!(
                v.limits.iter().all(|n| *n < 1_000_000_000_000) && (1..=100).contains(&v.warning),
                "限额或预警比例无效"
            );
            let key = text(p, "key");
            if key.is_empty() {
                a.controls.budget = v;
            } else {
                let k = next
                    .keys
                    .iter()
                    .find(|k| k.id == key)
                    .context("连接已移除")?;
                a.controls.keys.insert(k.usage_id().into(), v);
            }
        }
        _ => anyhow::bail!("未知设置"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_ignore_stale_tickets_and_discard_late_results() -> Result<()> {
        let slot = Checks::default();
        let old = uuid::Uuid::new_v4();
        let queued = slot.begin(old)?;
        slot.cancel(old);
        assert!(queued.bind(tokio::sync::watch::channel(false).0).is_err());
        drop(queued);
        let id = uuid::Uuid::new_v4();
        let active = slot.begin(id)?;
        let (tx, rx) = tokio::sync::watch::channel(false);
        active.bind(tx)?;
        slot.cancel(old);
        assert!(!*rx.borrow());
        slot.cancel(id);
        assert!(*rx.borrow());
        assert!(active.finish().is_err());
        slot.begin(uuid::Uuid::new_v4())?.finish()
    }
    #[test]
    fn only_failed_remote_submissions_can_retry() {
        for state in ["failed", "uncertain", "waiting", "queued", "done"] {
            for retry in [true, false] {
                assert!(validate_resolution(false, state, state, retry).is_err());
                assert!(validate_resolution(true, state, "stale", retry).is_err());
                assert_eq!(
                    validate_resolution(true, state, state, retry).is_ok(),
                    state == "failed" || (state == "uncertain" && !retry)
                );
            }
        }
    }
    #[test]
    fn usage_groups_count_each_identity_once() {
        let mut key = ai::Config::preset(0);
        key.name = "project".into();
        let settings = ai::Settings {
            active: Some(key.id.clone()),
            keys: vec![key],
            ..Default::default()
        };
        let key = &settings.keys[0];
        let totals = |n: u64| json!({"input":n,"output":1,"errors":0,"calls":2,"missing":0});
        let stats: ai::Stats = serde_json::from_value(json!({
            "keys":{
                (key.usage_id()):{"name":"project","provider":key.provider,"totals":totals(100)},
                "retired-reference":{"name":"project","provider":key.provider,"totals":totals(20)}
            },
            "legacy":{"vendor":totals(3)},"logs":[]
        }))
        .unwrap();
        let result = usage_totals(&settings, &stats);
        assert_eq!(result["total"], 126);
        assert_eq!(result["keys"][0]["active"], true);
        for (group, n) in [("keys", 100), ("others", 20), ("legacy", 3)] {
            assert_eq!(result[group].as_array().unwrap().len(), 1);
            assert_eq!(result[group][0]["totals"]["input"], n);
        }
        let raw = result.to_string();
        assert!(
            !raw.contains("retired-reference")
                && !raw.contains("secret")
                && !raw.contains("endpoint")
        );
    }
}
