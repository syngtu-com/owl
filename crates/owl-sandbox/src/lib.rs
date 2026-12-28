//! owl-sandbox v1。仅经匿名管道收发定长帧头和有限字节，不接受命令、路径或环境配置。
//! @author Andersen
use anyhow::{Result, ensure};
use std::io::{self, Read, Write};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", windows))]
mod pool;
#[cfg(windows)]
mod windows;

/// 宿主可区分隔离启动故障与不支持的邮件。不得因任一故障改为在宿主解析。
#[derive(Debug, PartialEq, Eq)]
pub enum StartupError {
    /// 本次启动或握手失败。
    Failed,
    /// 尚未到下一次允许尝试的时间，没有创建子进程。
    CoolingDown,
}
impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Failed => "邮件沙箱启动失败，已暂停解析",
            Self::CoolingDown => "邮件沙箱暂不可用，请稍后重试",
        })
    }
}
impl std::error::Error for StartupError {}

/// 同一已安装可执行文件的内部入口，在单实例、凭据、数据库、离线样本及 UI 初始化前调用。
const ARG: &str = "--owl-sandbox-v1";
/// 只在操作系统隔离成功后发送此协议版本。
const READY: &[u8; 8] = b"OWL-SB01";
/// 以实际长度为准，图片和 MIME 的进出预算分别核验。
fn limits(kind: u8) -> Result<(usize, usize)> {
    const MIB: usize = 1024 * 1024;
    match kind {
        1 | 2 => Ok((16 * MIB, 48 * MIB)),
        // 用户按封补同步，响应上限和进程资源限额与普通邮件相同。
        5 => Ok((32 * MIB, 48 * MIB)),
        3 | 4 => Ok((4 * MIB, 6 * MIB)),
        _ => anyhow::bail!("未知的隔离任务"),
    }
}

/// 先检查长度再分配，截断和异常关闭都不得返回部分结果。
fn read_frame(reader: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let size = u32::from_le_bytes(header) as usize;
    ensure!(size <= max, "隔离任务超出预算");
    let mut data = vec![0; size];
    reader.read_exact(&mut data)?;
    Ok(data)
}

/// 只写入当前帧，无临时文件。序号避免复用时错误接收旧响应。
fn write_frame(writer: &mut impl Write, seq: u8, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let len = (bytes.len() as u32).to_le_bytes();
    writer.write_all(&[seq, kind, len[0], len[1], len[2], len[3]])?;
    writer.write_all(bytes)?;
    writer.flush()
}

/// 子进程只处理内存中的任务，不把错误、原文或堆栈写到诊断流。
fn serve(process: fn(u8, &[u8]) -> Result<Vec<u8>>) -> Result<()> {
    #[cfg(target_os = "macos")]
    macos::restrict()?;
    #[cfg(windows)]
    windows::restrict()?;
    ensure!(
        cfg!(any(target_os = "macos", windows)),
        "当前平台未提供隔离"
    );
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    output.write_all(READY)?;
    output.flush()?;
    loop {
        let mut header = [0; 2];
        if input.read(&mut header[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut header[1..])?;
        let [seq, kind] = header;
        let (max_in, max_out) = limits(kind)?;
        let body = read_frame(&mut input, max_in)?;
        let result = process(kind, &body);
        drop(body);
        match result {
            Ok(data) if data.len() <= max_out => write_frame(&mut output, seq, kind, &data)?,
            _ => write_frame(&mut output, seq, 0, &[])?,
        }
    }
}

/// 只有专用模式才进入受限进程。降权、协议或运行时异常直接退出，绝不继续启动桌面。
pub fn enter(process: fn(u8, &[u8]) -> Result<Vec<u8>>) {
    // DLL 加载早于子进程入口，因此由宿主在创建任何线程前设置可继承的错误模式。
    #[cfg(windows)]
    windows::init_error_mode();
    if std::env::args_os().nth(1).is_some_and(|arg| arg == ARG) {
        std::panic::set_hook(Box::new(|_| std::process::exit(71)));
        std::process::exit(if serve(process).is_ok() { 0 } else { 70 });
    }
}

/// 同步阻塞接口，调用方在后台线程调用。只接收原文字节，严禁传输账户或凭据。
pub fn request(kind: u8, payload: &[u8]) -> Result<Vec<u8>> {
    let (max_in, max_out) = limits(kind)?;
    ensure!(payload.len() <= max_in, "隔离任务输入过大");
    #[cfg(any(target_os = "macos", windows))]
    return pool::exchange(kind, payload, max_out);
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = max_out;
        anyhow::bail!("当前平台未提供隔离")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 对损坏或未完整写入的结果绝不做部分解析。
    #[test]
    fn bounded_protocol() {
        assert!(read_frame(&mut &u32::MAX.to_le_bytes()[..], 16).is_err());
        assert!(read_frame(&mut &[2, 0, 0, 0, 1][..], 16).is_err());
        assert!(request(0, &[]).is_err());
        assert_eq!(limits(1).unwrap().0, 16 * 1024 * 1024);
        assert_eq!(limits(2).unwrap().0, 16 * 1024 * 1024);
        assert_eq!(limits(5).unwrap(), (32 * 1024 * 1024, 48 * 1024 * 1024));
        assert!(request(3, &vec![0; 4 * 1024 * 1024 + 1]).is_err());
        let mut buf = Vec::new();
        write_frame(&mut buf, 9, 3, &[0, 10, 255]).unwrap();
        assert_eq!(buf, [9, 3, 3, 0, 0, 0, 0, 10, 255]);
    }
}
