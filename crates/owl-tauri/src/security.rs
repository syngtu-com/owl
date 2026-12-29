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
fn scoped_rows<'a>(d: &Application, p: &Value, mails: &'a [Mail]) -> Vec<&'a Mail> {
    let query = text(p, "query").to_lowercase();
    let owner = text(p, "owner");
    let mut rows = mails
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
fn batch_remaining(
    rows: &[(String, String)],
    selection: &[&Mail],
    expected: usize,
    total: usize,
) -> Result<usize> {
    ensure!(
        (1..=REVIEW_LIMIT).contains(&selection.len()),
        "请选择 1 至 100 封邮件"
    );
    let page = rows
        .iter()
        .take(REVIEW_LIMIT)
        .map(|m| (&m.0, &m.1))
        .collect::<std::collections::HashSet<_>>();
    ensure!(
        total == expected
            && rows.len() == total.min(REVIEW_LIMIT)
            && selection.iter().all(|m| page.contains(&(&m.owner, &m.id))),
        "复核范围已变化，请刷新后重新选择"
    );
    expected
        .checked_sub(selection.len())
        .context("复核数量已变化")
}

/// 复核只收起提醒，单独解除拦截必须经原生确认。
pub(super) async fn handle(app: &AppHandle, s: &Session, p: &Value) -> Result<Value> {
    // 只读视图不占用写策略锁；批量提交仍在锁内按最新范围重新复核。
    if text(p, "action") == "list" {
        let revision = s
            .security_query
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let d = s.data.lock().await;
        let db = d.db.clone();
        if text(p, "tab") == "trust" {
            return Ok(
                json!({"counts":[0,0,0,0,0,0,0,0],"rows":[],"history":[],"total":0,"senders":db.sender_rules().await??}),
            );
        }
        let profiles = d.profiles.clone();
        drop(d);
        let batch = p["batch"] == true;
        ensure!(
            !batch
                || (arg::<usize>(p, "offset").unwrap_or_default() == 0
                    && matches!(text(p, "tab"), "review" | "ack")),
            "只有风险提醒支持跨页复核"
        );
        let mut result = db
            .security_page(
                &profiles,
                p.clone(),
                if batch { REVIEW_LIMIT } else { PAGE_SIZE },
                || s.security_query.load(Ordering::Acquire) == revision,
            )
            .await?;
        ensure!(
            api::visible_keys(&profiles) == api::visible_keys(&s.data.lock().await.profiles),
            "邮箱范围已变化，请刷新"
        );
        let lang = i18n::locale(app);
        if let Some(rows) = result["rows"].as_array_mut() {
            lang.cards(rows)?;
        }
        if let Some(history) = result["history"].as_array_mut() {
            lang.cards(history)?;
            for event in history {
                if let Some(stage) = event["stage"].as_str() {
                    event["stage"] = json!(lang.run_text(stage));
                }
            }
        }
        return Ok(result);
    }
    let lang = i18n::locale(app);
    let _policy = s.policy.write().await;
    let mut d = s.data.lock().await;
    let db = d.db.clone();
    match text(p, "action") {
        "open" => {
            let mail = &api::fetch(&d, p).await?;
            return Ok(api::row(mail, &db.planner().await??));
        }
        "senders" => {
            let key = SenderRules::normalize(text(p, "key"))?;
            let mut rules = db.sender_rules().await??;
            let (change, accept) = match text(p, "rule") {
                "Block" => {
                    rules.0.insert(key.clone(), SenderRule::Block);
                    (lang.security_block_body(&key), lang.security_block())
                }
                "Trust" => {
                    rules.0.insert(key.clone(), SenderRule::Trust);
                    (lang.security_trust_body(&key), lang.security_trust())
                }
                "remove" => {
                    rules.0.remove(&key).context("规则已变化")?;
                    (lang.security_remove_body(&key), lang.security_remove())
                }
                _ => anyhow::bail!("未知操作"),
            };
            alerts::require(app, lang, lang.security_sender(), change, accept).await?;
            db.save_preference("security_senders", rules).await??;
        }
        "review" => {
            let keys = p["keys"].as_array().context("请选择邮件")?;
            ensure!(
                (1..=REVIEW_LIMIT).contains(&keys.len()),
                "请选择 1 至 100 封邮件"
            );
            let mut selected = vec![];
            for key in keys {
                selected.push(api::fetch(&d, key).await?);
            }
            let mails = selected.iter().collect::<Vec<_>>();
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
                let subject = lang.filtered(
                    m,
                    if m.subject.trim().is_empty() {
                        lang.send_empty()
                    } else {
                        &m.subject
                    },
                );
                let (body, action_label) = if action == RiskReview::Release {
                    (
                        lang.security_release_body(&subject),
                        lang.security_release(),
                    )
                } else {
                    (
                        lang.security_reinstate_body(&subject),
                        lang.security_reinstate(),
                    )
                };
                alerts::require(app, lang, lang.security_restriction(), body, action_label).await?;
                let f = db.review_security(m, action).await??;
                if let Ok((i, _, _)) = find(&d, &keys[0]) {
                    d.mails[i].security = Some(f);
                }
            } else {
                if p["group"] == true || p["batch"] == true || mails.len() > 1 {
                    let (status, verb) = if action == RiskReview::Acknowledge {
                        ("review", lang.security_ack())
                    } else {
                        ("ack", lang.security_remind())
                    };
                    // 重新计算当前筛选的总数和前一百个双键，选中的原件已单独读取并将在写事务中再核查。
                    let check =
                        json!({"owner":p["owner"],"query":p["query"],"tab":status,"keysOnly":true});
                    let snapshot = db
                        .security_page(&d.profiles, check, REVIEW_LIMIT, || true)
                        .await?;
                    let total: usize = arg(&snapshot, "total")?;
                    let remaining = if p["batch"] == true {
                        let rows: Vec<(String, String)> = arg(&snapshot, "rows")?;
                        batch_remaining(&rows, &mails, arg(p, "total")?, total)?
                    } else {
                        ensure!(
                            scoped_rows(&d, p, &selected).len() == mails.len()
                                && mails.iter().all(|m| risk_status(m) == status),
                            "复核范围已变化，请刷新后重新选择"
                        );
                        total.checked_sub(mails.len()).context("复核数量已变化")?
                    };
                    let count = mails.len();
                    let accounts = api::mailbox_scope(
                        lang,
                        &d.profiles,
                        mails.iter().map(|m| m.owner.as_str()),
                    );
                    let message =
                        lang.security_batch_body(&accounts, count as u64, verb, remaining as u64);
                    alerts::require(app, lang, lang.security_batch(), message, verb).await?;
                }
                let mut results = db.review_security_batch(&mails, action).await??;
                for key in keys {
                    let Ok((i, _, _)) = find(&d, key) else {
                        continue;
                    };
                    let m = &mut d.mails[i];
                    m.security = results
                        .remove(&(m.owner.clone(), m.id.clone()))
                        .context("复核状态已变化")?
                        .into();
                }
            }
        }
        "rule" => {
            api::load_mail(&mut d, p).await?;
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
                "message" => (Rule::message(m, item), lang.security_message()),
                "domain" => (
                    Rule {
                        scope: content::Scope::Domain,
                        ..Rule::message(m, item)
                    },
                    lang.security_domain(),
                ),
                "sender" => (Rule::sender(m, item).context("无法识别发件人")?, ""),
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
            let target = if let content::Scope::Sender(sender) = &rule.scope {
                sender.as_str()
            } else {
                scope
            };
            let accounts = if rule.owner.is_none() {
                lang.security_all().to_owned()
            } else {
                lang.security_only(&account.email)
            };
            let (message, accept) = if rule.block {
                (
                    lang.security_stop_body(lang.content(kind), &item.host, &accounts, target),
                    lang.security_stop(),
                )
            } else {
                (
                    lang.security_allow_body(lang.content(kind), &item.host, &accounts, target),
                    lang.security_allow(),
                )
            };
            alerts::require(app, lang, lang.security_origin(), message, accept).await?;
            db.set_content_rule(old, Some(rule)).await??;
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
        let keys = rows
            .iter()
            .map(|m| (m.owner.clone(), m.id.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            batch_remaining(&keys[..100], &all[..100], 123, 123).unwrap(),
            23
        );
        assert_eq!(
            batch_remaining(&keys[..100], &all[..51], 123, 123).unwrap(),
            72
        );
        assert!(batch_remaining(&keys[..100], &all[..101], 123, 123).is_err());
        assert!(batch_remaining(&keys[..100], &all[..100], 122, 123).is_err());
        assert!(batch_remaining(&keys[..100], &all[1..101], 123, 123).is_err());
        assert!(batch_remaining(&keys[..100], &[], 123, 123).is_err());
        let other = Mail {
            owner: "other".into(),
            id: "1".into(),
            ..Default::default()
        };
        assert!(batch_remaining(&keys[..100], &[&other], 123, 123).is_err());
    }
}
