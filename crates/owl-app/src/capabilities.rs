//! 本地 AI 能力策略只能收紧功能范围，不能替代邮箱权限、审批或预算。
//! 策略只能看到能力标识，不接触邮件、邮箱、模型密钥或凭据。
//! @author Andersen
/// 本地能力判断的最小单位，独立于用户给出的邮箱授权。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiFeature {
    /// 处理用户主动发起的对话。
    Conversation,
    /// 取用当前阅读的邮件上下文。
    ReadCurrentMail,
    /// 概括来信要点。
    Summary,
    /// 生成待用户确认的回复草稿。
    DraftReply,
    /// 识别来信中的候选待办。
    ExtractTasks,
    /// 对来信进行垃圾邮件分类。
    SpamFilter,
    /// 评估邮件中的安全威胁。
    ThreatDetection,
    /// 预留组织风险检测接口，本地策略默认关闭。
    EnterpriseSecurity,
    /// 为任务判定紧急程度与重要程度。
    Quadrant,
    /// 在收件流程中自动识别任务。
    AutoTasks,
    /// 根据阅读偏好生成译文。
    Translate,
    /// 提取会议时间与相关事项。
    Meeting,
    /// 为客户来信准备回复建议。
    ClientReply,
    /// 按日汇总授权范围内的邮件。
    Daily,
    /// 按周汇总授权范围内的邮件。
    Weekly,
}

/// 只接收能力标识的同步判定接口，不能据此取得邮件读取权。
pub trait AiPolicy: Send + Sync {
    /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
    fn allows(&self, feature: AiFeature) -> bool;
}

/// 用户自备 API Key 和本地模型的现有能力全部开放。新增能力必须显式决定。
pub struct Local;
impl AiPolicy for Local {
    /// 判断当前策略是否开放该能力，实际操作还需通过用户授权。
    fn allows(&self, feature: AiFeature) -> bool {
        use AiFeature::*;
        match feature {
            Conversation | ReadCurrentMail | Summary | DraftReply | ExtractTasks | SpamFilter
            | ThreatDetection | Quadrant | AutoTasks | Translate | Meeting | ClientReply
            | Daily | Weekly => true,
            EnterpriseSecurity => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 验证既有个人功能可用，未配置的组织防护保持关闭。
    #[test]
    fn local_supports_existing_features_without_organization_policy() {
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
        assert!(!Local.allows(EnterpriseSecurity));
    }
}
