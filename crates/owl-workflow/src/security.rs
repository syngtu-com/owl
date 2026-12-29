//! 收件防护顺序固定。恢复审批时复用已完成的检测，每次仅批准当前步骤。
//! @author Andersen
use super::*;
use owl_ai::{Permissions, RuleId};
use owl_core::safety::{Findings, Risk, SenderRule, Stage};
use owl_skills::vision;

/// 来信安全检查的阶段顺序。
const ORDER: [RuleId; 3] = [RuleId::Security, RuleId::ImageSafety, RuleId::Threat];

/// 根据已完成记录决定是否重新检测。
fn due(rule: RuleId, p: Permissions, model: bool, mail: &Mail) -> bool {
    let old = mail.security.as_ref();
    if old.is_some_and(|v| v.blocked() || v.released) {
        return false;
    }
    match rule {
        RuleId::Security => p.security && !old.is_some_and(|v| v.local),
        RuleId::ImageSafety => {
            p.images && !old.is_some_and(|v| v.images) && mail.files.iter().any(vision::supported)
        }
        RuleId::Threat => p.threat && model && old.is_none_or(|v| v.ai_score.is_none()),
        _ => false,
    }
}
/// 判断当前风险检查是否适用。
pub(super) fn needed(p: Permissions, model: bool, mail: &Mail) -> bool {
    ORDER.into_iter().any(|r| due(r, p, model, mail))
}

/// 检查允许在本机读取的图片信号。
async fn images(
    settings: &Settings,
    db: &Store,
    rt: &Runtime,
    mail: &Mail,
    result: &mut Findings,
) -> Result<()> {
    for (i, file) in mail
        .files
        .iter()
        .filter(|f| vision::supported(f))
        .enumerate()
    {
        if i >= 4 || file.len > 5 * 1024 * 1024 {
            result.risks.insert(Risk::Incomplete);
            break;
        }
        let bytes = settings
            .run_tool(owl_ai::Tool::Attachments, || {
                owl_tools::read_attachment(mail, file, |f| db.data(f))
            })?
            .await?;
        let observed = rt.spawn_blocking(move || vision::inspect(&bytes)).await?;
        result.risks.extend(observed.risks);
        result.qr |= observed.qr;
    }
    result.images = true;
    Ok(())
}

/// 依次执行安全步骤并阻止不适合的后续处理。
pub(super) async fn check(
    runner: &runner::Runner<'_, impl Dispatcher>,
    step: &Step<'_>,
    grants: Permissions,
    emit: &mut impl FnMut(Event<'_>) -> Result<bool>,
) -> Result<bool> {
    let settings = runner.settings;
    let model = settings.current().is_some();
    if !(grants.security || grants.images || (grants.threat && model)) {
        return Ok(true);
    }
    let db = step.db;
    let owner = &step.ticket.owner;
    let Some(mut mail) = runner::read(settings, db, owner, &step.ticket.source, emit).await? else {
        return Ok(false);
    };
    for rule in ORDER {
        if !due(rule, grants, model, &mail) {
            continue;
        }
        let Gate::Approved(granted) = step
            .authorize(
                runner.service,
                settings,
                Some(rule),
                false,
                mail.title(),
                emit,
            )
            .await?
        else {
            return Ok(false);
        };
        // 本机检查和附件解码也可能等待授权；模型步骤在实际派发前统一复核。
        if rule != RuleId::Threat
            && !runner
                .with_settings(&granted)
                .current_inbox(&mail, emit)
                .await?
        {
            return Ok(false);
        }
        let mut next = mail.security.clone().unwrap_or_default();
        let stage = match rule {
            RuleId::Security => {
                let policy = db.sender_rules().await??.lookup(&mail.from);
                let (original, local) = granted
                    .run_tool(owl_ai::Tool::MailRead, || {
                        runner.rt.spawn_blocking(move || {
                            let result = skills::security(&mail);
                            (mail, result)
                        })
                    })?
                    .await?;
                mail = original;
                next.local = true;
                next.remote_images = local.remote_images;
                next.risks.extend(local.risks);
                if policy == Some(SenderRule::Block) {
                    next.risks.insert(Risk::DeniedSender);
                }
                next.trusted = policy == Some(SenderRule::Trust);
                Stage::Local
            }
            RuleId::ImageSafety => {
                images(&granted, db, runner.rt, &mail, &mut next).await?;
                Stage::Images
            }
            RuleId::Threat => {
                if !runner.service.allows(Kind::Threat) {
                    db.trace(runner.run, "skipped", "AI 增强防护未获产品授权")
                        .await??;
                    return Ok(false);
                }
                let outcome = runner
                    .with_settings(&granted)
                    .model(&mail, Kind::Threat, None, emit)
                    .await;
                let parsed = match outcome {
                    Ok(Some(answer)) => owl_ai::threat(&answer),
                    Ok(None) => return Ok(false),
                    Err(e) => Err(e),
                };
                let Ok((risk, score)) = parsed else {
                    db.trace(
                        runner.run,
                        "failed",
                        "AI 增强防护未完成，已暂停此邮件后续处理，可重试",
                    )
                    .await??;
                    emit(Event::SecurityFailed)?;
                    return Ok(false);
                };
                next.ai_score = Some(score);
                next.risks.extend(risk);
                Stage::Model
            }
            _ => unreachable!(),
        };
        if runner
            .service
            .enterprise_protection()
            .is_some_and(|policy| policy.restrict(&next))
        {
            next.risks.insert(Risk::Organization);
        }
        next.record(stage);
        if !emit(Event::Access(owner))? || !db.record_security(&mail, &next, runner.run).await?? {
            return Ok(false);
        }
        mail.security = Some(next);
        if !emit(Event::Security(&mail))? || mail.restricted() {
            return Ok(false);
        }
    }
    Ok(true)
}
