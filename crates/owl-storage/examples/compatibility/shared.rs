//! 两端共用模拟账号、附件及受限的临时目录。@author Andersen
use owl_core::{
    model::{Account, Mail},
    safety::content::{Item, Kind as Resource, Rule},
};
/// 两份同名但内容不同的附件，可检测引用错位以及非文本字节丢失。
pub const ORIGINAL: &[u8] = &[0, 1, 128, 255];
/// 草稿附件使用独立的字节序列。
pub const ATTACHED: &[u8] = &[255, 10, 0, 1, 128];

/// 仅在一封模拟来信内阻止图片，不创建任何放行授权。
pub fn blocked(mail: &Mail) -> Rule {
    let mut rule = Rule::message(mail, &Item::new(Resource::Image, "cdn.example.org"));
    rule.block = true;
    rule
}

/// 仅接收验收脚本生成的临时目录名，不允许指向邮箱目录或传入路径。
pub fn context() -> anyhow::Result<(std::path::PathBuf, Account, String)> {
    let name = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("请通过 scripts/compatibility.py 运行"))?;
    anyhow::ensure!(
        name.starts_with("owl-compat-")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    );
    let dir = std::env::current_dir()?.join("target").join(name);
    anyhow::ensure!(!dir.is_symlink() && dir.join("fixture").is_file());
    let home = dir.join("database");
    anyhow::ensure!(!home.is_symlink());
    let a = Account {
        email: "work@example.com".into(),
        imap: "imap.example.invalid".into(),
        smtp: "smtp.example.invalid".into(),
    };
    let phase = std::env::args().nth(2).unwrap_or_default();
    Ok((home, a, phase))
}

/// 企业邮箱兼容性记忆从 2.0.4 起存在。更早的样本不应凭空产生该配置。
pub fn has_delivery(version: &str) -> bool {
    !matches!(version, "1.0.6" | "2.0.0" | "2.0.1" | "2.0.2" | "2.0.3")
}

/// 用固定内容检查读取结果，不依赖各版界面文案。
pub const RESULTS: [(owl_storage::results::Kind, &str); 2] = [
    (owl_storage::results::Kind::Translation, "旧版译文"),
    (owl_storage::results::Kind::Summary, "旧版摘要"),
];

/// 模拟收信偏好，仅检查存储回读，不连接邮件服务器。
pub fn delivery() -> serde_json::Value {
    serde_json::json!({"fixture":{"kind":"SYNC-203 IMAP 响应格式异常","count":3,"until":1900000000}})
}
