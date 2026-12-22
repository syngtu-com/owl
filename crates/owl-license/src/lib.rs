//! 仅定义 AI 产品权益。它不授予商业许可，也不替代用户的邮箱和模型权限。
//! 策略只能看到能力标识，不接触邮件、邮箱、模型密钥或凭据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiFeature {
    Conversation,
    ReadCurrentMail,
    Summary,
    DraftReply,
    ExtractTasks,
    SpamFilter,
    ThreatDetection,
    EnterpriseSecurity,
    Quadrant,
    AutoTasks,
    Translate,
    Meeting,
    ClientReply,
    Daily,
    Weekly,
    HostedInference,
    CustomSkills,
    AdvancedWorkflow,
}

pub trait AiPolicy: Send + Sync {
    fn allows(&self, feature: AiFeature) -> bool;
}

/// 用户自备 API Key 和本地模型的现有能力全部开放。新增权益必须显式决定。
pub struct Local;
impl AiPolicy for Local {
    fn allows(&self, feature: AiFeature) -> bool {
        use AiFeature::*;
        match feature {
            Conversation | ReadCurrentMail | Summary | DraftReply | ExtractTasks | SpamFilter
            | ThreatDetection | Quadrant | AutoTasks | Translate | Meeting | ClientReply
            | Daily | Weekly => true,
            HostedInference | CustomSkills | AdvancedWorkflow | EnterpriseSecurity => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_preserves_current_features_without_enabling_hosted_services() {
        use AiFeature::*;
        for f in [
            Conversation,
            ReadCurrentMail,
            Summary,
            DraftReply,
            ExtractTasks,
            SpamFilter,
            ThreatDetection,
            Quadrant,
            AutoTasks,
            Translate,
            Meeting,
            ClientReply,
            Daily,
            Weekly,
        ] {
            assert!(Local.allows(f));
        }
        for f in [
            EnterpriseSecurity,
            HostedInference,
            CustomSkills,
            AdvancedWorkflow,
        ] {
            assert!(!Local.allows(f));
        }
    }
}
