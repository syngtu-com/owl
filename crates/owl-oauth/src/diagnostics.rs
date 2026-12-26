//! 只按已知错误标识输出本地文案，避免连接日志包含邮箱、授权码和服务端描述。
//! @author Andersen

/// 回调和令牌请求共享的纠正措施。
pub(super) fn message(kind: &str) -> &'static str {
    match kind {
        "access_denied" | "authorization_declined" => "未同意授权。请确认应用名称与所需权限后重试",
        "invalid_client" | "unauthorized_client" => {
            "应用不可用。请核对客户端 ID、支持的账户类型和公共客户端设置"
        }
        "invalid_grant" | "interaction_required" | "login_required" => {
            "登录已失效，请在邮箱管理中重新授权"
        }
        "consent_required" => "组织要求审批，请联系管理员允许此应用访问邮箱",
        "invalid_scope" => "请检查应用是否获得 IMAP 收件、SMTP 发件和离线访问权限",
        "expired_token" | "code_expired" => "设备代码已过期，请重新获取",
        "bad_verification_code" => "设备代码无效，请重新发起授权",
        "temporarily_unavailable" | "server_error" => "授权服务暂不可用，请稍后重试",
        _ => "未能授权，请检查应用配置、账户和组织策略",
    }
}

/// 优先使用微软的结构化数字错误码，未知内容不透传。
pub(super) fn response(status: u16, bytes: &[u8]) -> String {
    let data = serde_json::from_slice::<serde_json::Value>(bytes).unwrap_or_default();
    match data["error_codes"][0].as_i64() {
        Some(50020 | 16000 | 50194 | 90002) => {
            "账户与目录不匹配，请核对登录范围、租户 ID 和浏览器中的账号"
        }
        Some(50011) => "回调地址不匹配，请在移动和桌面应用中登记 http://localhost",
        Some(700016) => "当前目录找不到应用，请核对客户端 ID 和租户",
        Some(7000218) => "请为桌面应用启用公共客户端，使用设备代码时需允许公共客户端流",
        Some(65001 | 90094) => message("consent_required"),
        Some(53003) => "组织访问策略阻止了登录，请联系管理员",
        _ if status == 429 => "授权请求过于频繁，请稍后重试",
        _ if status >= 500 => message("server_error"),
        _ => message(data["error"].as_str().unwrap_or_default()),
    }
    .into()
}
