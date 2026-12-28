//! 安全中心只投影可见邮箱的检查状态，不向页面下发正文、附件或外部 URL。@author Andersen
use super::*;
use api::{arg, find, text};
use owl_app::automation::Dispatcher;
use owl_app::safety::{
    RiskReview, SenderRule, SenderRules,
    content::{self, Kind, Rule},
};

const PAGE_SIZE: usize = 50;
const REVIEW_LIMIT: usize = 100;

/// 预览和提交都从同一可见范围重新取数，不能由客户端扩大邮箱授权。
fn scoped_rows<'a>(d: &'a Application, p: &Value) -> Vec<&'a Mail> {
    let query = text(p, "query").to_lowercase();
    let owner = text(p, "owner");
    let mut rows = d
        .mails
        .iter()
        .filter(|m| {
            (owner.is_empty() || m.owner == owner)
                && d.profiles
                    .owner(m)
                    .is_some_and(|a| d.profiles.includes(a) && d.profiles.can_process(&m.owner))
                && (query.is_empty() || m.contains(&query))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|m| std::cmp::Reverse(m.time));
    rows
}

fn risk_status(m: &Mail) -> &'static str {
    if m.needs_security_review() {
        "review"
    } else if m.restricted() {
        "ack"
    } else if m.security.as_ref().is_some_and(|v| v.released) {
        "released"
    } else {
        "normal"
    }
}

/// 核对本批预览过的邮件；用户可取消其中几封，但新到邮件不能替换原选择。
fn batch_remaining(rows: &[&Mail], selection: &[&Mail], expected: usize) -> Result<usize> {
    ensure!(
        (1..=REVIEW_LIMIT).contains(&selection.len()),
        "请选择 1 至 100 封邮件"
    );
    let page = rows
        .iter()
        .take(REVIEW_LIMIT)
        .map(|m| (&m.owner, &m.id))
        .collect::<std::collections::HashSet<_>>();
    ensure!(
        rows.len() == expected && selection.iter().all(|m| page.contains(&(&m.owner, &m.id))),
        "复核范围已变化，请刷新后重新选择"
    );
    expected
        .checked_sub(selection.len())
        .context("复核数量已变化")
}

/// 复核只收起提醒，单独解除拦截必须经原生确认。
pub(super) async fn handle(app: &AppHandle, s: &Session, p: &Value) -> Result<Value> {
    let _policy = s.policy.write().await;
    let mut d = s.data.lock().await;
    let db = d.db.clone();
    match text(p, "action") {
        "open" => {
            let (_, mail, _) = find(&d, p)?;
            return Ok(api::row(mail, &db.planner().await??));
        }
        "senders" => {
            let key = SenderRules::normalize(text(p, "key"))?;
            let mut rules = db.sender_rules().await??;
            let (change, accept) = match text(p, "rule") {
                "Block" => {
                    rules.0.insert(key.clone(), SenderRule::Block);
                    ("加入黑名单", "加入黑名单")
                }
                "Trust" => {
                    rules.0.insert(key.clone(), SenderRule::Trust);
                    (
                        "加入白名单，仅跳过垃圾邮件分类，仍执行风险检测",
                        "加入白名单",
                    )
                }
                "remove" => {
                    rules.0.remove(&key).context("规则已变化")?;
                    ("移出名单", "移出名单")
                }
                _ => anyhow::bail!("未知操作"),
            };
            alerts::require(
                app,
                "更改发件人规则？",
                format!("将 {key} {change}？适用于本机所有邮箱。"),
                accept,
            )
            .await?;
            db.save_preference("security_senders", rules).await??;
        }
        "review" => {
            let keys = p["keys"].as_array().context("请选择邮件")?;
            ensure!(
                (1..=REVIEW_LIMIT).contains(&keys.len()),
                "请选择 1 至 100 封邮件"
            );
            let mails = keys
                .iter()
                .map(|v| find(&d, v).map(|(_, m, _)| m))
                .collect::<Result<Vec<_>>>()?;
            let unique = mails
                .iter()
                .map(|m| (&m.owner, &m.id))
                .collect::<std::collections::HashSet<_>>();
            ensure!(unique.len() == mails.len(), "复核列表包含重复邮件");
            let action = match text(p, "mode") {
                "ack" => RiskReview::Acknowledge,
                "reopen" => RiskReview::Reopen,
                "release" => RiskReview::Release,
                "restore" => RiskReview::Reinstate,
                _ => anyhow::bail!("未知操作"),
            };
            if matches!(action, RiskReview::Release | RiskReview::Reinstate) {
                ensure!(mails.len() == 1 && p["batch"] != true, "只能单独恢复邮件");
                let m = mails[0];
                let verb = if matches!(action, RiskReview::Release) {
                    "解除本封邮件限制，恢复正文及相关操作"
                } else {
                    "重新拦截这封邮件"
                };
                alerts::require(
                    app,
                    "更改邮件限制？",
                    format!("{verb}？\n{}", m.filtered(m.title())),
                    if action == RiskReview::Release {
                        "解除限制"
                    } else {
                        "重新拦截"
                    },
                )
                .await?;
                let f = db.review_security(m, action).await??;
                let i = find(&d, &keys[0])?.0;
                d.mails[i].security = Some(f);
            } else {
                if p["group"] == true || p["batch"] == true || mails.len() > 1 {
                    let (status, verb) = if action == RiskReview::Acknowledge {
                        ("review", "标记已知晓")
                    } else {
                        ("ack", "重新提醒")
                    };
                    let rows = scoped_rows(&d, p)
                        .into_iter()
                        .filter(|m| risk_status(m) == status)
                        .collect::<Vec<_>>();
                    let remaining = if p["batch"] == true {
                        batch_remaining(&rows, &mails, arg(p, "total")?)?
                    } else {
                        ensure!(
                            mails
                                .iter()
                                .all(|m| rows.iter().any(|r| r.owner == m.owner && r.id == m.id)),
                            "复核范围已变化，请刷新后重新选择"
                        );
                        rows.len()
                            .checked_sub(mails.len())
                            .context("复核数量已变化")?
                    };
                    let count = mails.len();
                    let accounts =
                        api::mailbox_scope(&d.profiles, mails.iter().map(|m| m.owner.as_str()));
                    let message = format!(
                        "范围：{accounts}。将其中的 {count} 封邮件{verb}？\n仅调整提醒，仍保留风险拦截。本次筛选中另有 {remaining} 封不会变更。"
                    );
                    alerts::require(app, "批量更改风险提醒？", message, verb).await?;
                }
                let mut results = db.review_security_batch(&mails, action).await??;
                for key in keys {
                    let i = find(&d, key)?.0;
                    let m = &mut d.mails[i];
                    m.security = results
                        .remove(&(m.owner.clone(), m.id.clone()))
                        .context("复核状态已变化")?
                        .into();
                }
            }
        }
        "rule" => {
            let (_, m, account) = find(&d, p)?;
            let items = content::inventory(m);
            let kind = if p["resource"].is_null() {
                Kind::Image
            } else {
                arg(p, "resource")?
            };
            ensure!(
                matches!(
                    kind,
                    Kind::Image | Kind::Link | Kind::Attachment | Kind::Tracker
                ),
                "不支持此内容类型"
            );
            let item = items
                .iter()
                .find(|v| v.kind == kind && v.host == text(p, "host"))
                .context("来源已变化")?;
            let (mut rule, scope) = match text(p, "scope") {
                "message" => (Rule::message(m, item), "此邮件"),
                "domain" => (
                    Rule {
                        scope: content::Scope::Domain,
                        ..Rule::message(m, item)
                    },
                    "所有邮件（精确域名）",
                ),
                "sender" => (Rule::sender(m, item).context("无法识别发件人")?, "此发件人"),
                _ => anyhow::bail!("请选择有效范围"),
            };
            rule.block = p["block"].as_bool().context("请选择授权方式")?;
            // 仅允许将精确来源或发件人扩展到全部邮箱，不跨邮箱匹配邮件编号。
            if p["all"] == true {
                rule.owner = None;
            }
            ensure!(
                kind == Kind::Image || rule.block,
                "只能为普通图片设置自动加载"
            );
            ensure!(rule.valid(), "无效的来源规则");
            let rules = db.content_book().await??.rules;
            let old = rules.iter().find(|r| r.same_target(&rule)).cloned();
            if !rule.block {
                ensure!(
                    !m.restricted()
                        && m.folder != Folder::Spam
                        && item.can_allow()
                        && !d
                            .assistant
                            .enterprise_protection()
                            .is_some_and(|v| v.blocks_content(Kind::Image)),
                    "无法授权此来源"
                );
            }
            let verb = if rule.block {
                "阻止"
            } else {
                "阅读时自动加载"
            };
            let target = if let content::Scope::Sender(sender) = &rule.scope {
                sender.as_str()
            } else {
                scope
            };
            let accounts = if rule.owner.is_none() {
                "本机全部邮箱（含新增）".to_owned()
            } else {
                format!("仅 {}", account.email)
            };
            let risk = if rule.block {
                ""
            } else {
                "\n加载图片可能透露 IP 地址和阅读时间。"
            };
            alerts::require(
                app,
                "保存来源访问规则？",
                format!(
                    "{verb}{} {}？\n适用范围：{accounts} · {target}{risk}",
                    kind.label(),
                    item.host
                ),
                if rule.block {
                    "阻止访问"
                } else {
                    "允许自动加载"
                },
            )
            .await?;
            db.set_content_rule(old, Some(rule)).await??;
        }
        "list" => {
            let mut counts = [0usize; 8];
            let mut recent = vec![];
            let mut history = vec![];
            let mut total = 0usize;
            let start: usize = arg(p, "offset").unwrap_or_default();
            let tab = text(p, "tab");
            let batch = p["batch"] == true;
            ensure!(
                !batch || (start == 0 && matches!(tab, "review" | "ack")),
                "只有风险提醒支持跨页复核"
            );
            let limit = if batch { REVIEW_LIMIT } else { PAGE_SIZE };
            for m in scoped_rows(&d, p) {
                let f = m.security.as_ref();
                let items = content::inventory(m);
                let status = risk_status(m);
                for (i, yes) in [
                    f.is_some(),
                    status == "review",
                    !items.is_empty(),
                    status == "released",
                    status == "ack",
                    f.is_some_and(|v| v.images),
                    f.is_some_and(|v| v.qr),
                    f.is_some_and(|v| v.ai_score.is_some()),
                ]
                .into_iter()
                .enumerate()
                {
                    counts[i] += usize::from(yes)
                }
                if tab == "history"
                    && let Some(f) = f
                {
                    for e in &f.history {
                        if e.stopped || f.released {
                            history.push((e.at, m, e.stage.label(), e.stopped))
                        }
                    }
                }
                if if tab == "content" {
                    items.is_empty()
                } else {
                    tab != status || status == "normal"
                } {
                    continue;
                }
                total += 1;
                if total <= start || recent.len() >= limit {
                    continue;
                }
                recent.push(json!({"owner":m.owner,"id":m.id,"status":status,"title":m.filtered(m.title()),"from":m.filtered(m.sender()),"reason":f.map(|f|f.reason()),"time":m.time,
 "items":items.iter().map(|v|json!({"kind":v.kind.label(),"resource":v.kind,"image":v.kind==Kind::Image,"host":v.host,"count":v.count})).collect::<Vec<_>>() }));
            }
            history.sort_by_key(|v| std::cmp::Reverse(v.0));
            let mut senders = Value::Null;
            if tab == "trust" {
                senders = json!(db.sender_rules().await??);
            }
            return Ok(
                json!({"counts":counts,"rows":recent,"total":total,"senders":senders,"history":history.into_iter().take(100).map(|(time,m,stage,blocked)|json!({"time":time,"title":m.filtered(m.title()),"stage":stage,"blocked":blocked})).collect::<Vec<_>>()}),
            );
        }
        _ => anyhow::bail!("未知安全操作"),
    }
    s.changed();
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_review_checks_scope_and_boundaries() {
        let rows = (0..123)
            .map(|n| Mail {
                owner: "box".into(),
                id: n.to_string(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let all = rows.iter().collect::<Vec<_>>();
        assert_eq!(batch_remaining(&all, &all[..100], 123).unwrap(), 23);
        assert_eq!(batch_remaining(&all, &all[..51], 123).unwrap(), 72);
        assert!(batch_remaining(&all, &all[..101], 123).is_err());
        assert!(batch_remaining(&all, &all[..100], 122).is_err());
        assert!(batch_remaining(&all, &all[1..101], 123).is_err());
        assert!(batch_remaining(&all, &[], 123).is_err());
        let other = Mail {
            owner: "other".into(),
            id: "1".into(),
            ..Default::default()
        };
        assert!(batch_remaining(&all, &[&other], 123).is_err());
    }
}
