//! 只在受限进程内解析原信或解码像素，禁止携带邮箱凭据和联网客户端。@author Andersen
use anyhow::Result;

/// 必须在宿主 main 最早阶段调用，子进程不会返回至桌面入口。
pub fn enter() {
    owl_sandbox::enter(process);
}

/// 受限进程仅识别固定的内存转换操作。
fn process(kind: u8, data: &[u8]) -> Result<Vec<u8>> {
    match kind {
        1 | 2 | 5 => crate::wire::process(kind, data),
        3 | 4 => crate::remote::decode_image(data, kind == 4),
        _ => anyhow::bail!("未知的隔离任务"),
    }
}

/// 仅本 crate 的单元测试直接核验编解码。所有产品及原生验收入口均走系统沙箱。
pub(crate) fn dispatch(kind: u8, bytes: &[u8]) -> Result<Vec<u8>> {
    #[cfg(test)]
    return process(kind, bytes);
    #[cfg(not(test))]
    owl_sandbox::request(kind, bytes)
}

/// 允许调试验收脚本用合成原信完整经过同步链路。未提供跳过隔离的接口。
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn verify_message(raw: &[u8]) -> Result<owl_core::model::Mail> {
    super::decode_indexed(raw).map(|(m, _)| m)
}

/// 发行包自检走真实的受限收件及图片通道，失败仅返回状态，不输出解析内容。
pub fn check(icon: &[u8]) -> Result<()> {
    let (mail, _) = super::decode_indexed(b"Content-Type: text/html\r\n\r\n<p>Owl</p>")?;
    anyhow::ensure!(
        mail.web.is_some() && mail.body.trim() == "Owl",
        "隔离排版自检失败"
    );
    super::remote::normalize(icon)?;
    Ok(())
}
