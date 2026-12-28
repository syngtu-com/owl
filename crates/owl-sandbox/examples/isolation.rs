//! 仅在验收进程执行无凭据样本，验证拒绝权限、冷启动、热复用、超时和空闲回收。@author Andersen
use anyhow::{Result, ensure};
use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process, thread,
    time::{Duration, Instant},
};

/// 只检查本测试写入的临时文件和本机回环权限，不接触用户数据。
fn probe(_kind: u8, data: &[u8]) -> Result<Vec<u8>> {
    match data {
        b"stop" => process::exit(2),
        b"slow" => thread::sleep(Duration::from_secs(30)),
        b"pid" => {}
        _ if data.len() == 8 * 1024 * 1024 => {}
        _ => {
            let (port, path) = data
                .split_at_checked(2)
                .ok_or_else(|| anyhow::anyhow!("无测试端口"))?;
            let sample = std::str::from_utf8(path)?;
            let addr =
                SocketAddr::from((Ipv4Addr::LOCALHOST, u16::from_le_bytes(port.try_into()?)));
            return Ok(vec![
                std::fs::read(sample).is_err() as u8,
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(sample)
                    .is_err() as u8,
                // Windows 可能允许分配本地端口，验证真正的连接而非 bind 是否成功。
                TcpStream::connect_timeout(&addr, Duration::from_millis(750)).is_err() as u8,
                std::env::var_os("OWL_SANDBOX_SAMPLE").is_none() as u8,
            ]);
        }
    }
    Ok(process::id().to_le_bytes().to_vec())
}

/// 查询真实的受限进程编号，验证两个通道之间的隔离。
fn pid(kind: u8) -> Result<u32> {
    Ok(u32::from_le_bytes(
        owl_sandbox::request(kind, b"pid")?.try_into().unwrap(),
    ))
}

/// 整个验收流程只创建一次随机临时文件。
fn main() -> Result<()> {
    owl_sandbox::enter(probe);
    let sample = tempfile::NamedTempFile::new()?;
    let start = Instant::now();
    let first = pid(1)?;
    println!("cold_ms={} pid={first}", start.elapsed().as_millis());
    let start = Instant::now();
    for _ in 0..100 {
        ensure!(pid(2)? == first);
    }
    println!("100 warm requests us={}", start.elapsed().as_micros());
    // 父端仅监听本机随机端口，先证明测试地址对正常进程可用。
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let addr = listener.local_addr()?;
    let control = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    drop(listener.accept()?);
    drop(control);
    let mut payload = addr.port().to_le_bytes().to_vec();
    payload.extend_from_slice(sample.path().to_str().unwrap().as_bytes());
    let checks = owl_sandbox::request(1, &payload)?;
    listener.set_nonblocking(true)?;
    ensure!(
        listener
            .accept()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    );
    println!("read/write/loopback/environment denied = {checks:?}");
    ensure!(checks == [1, 1, 1, 1]);
    // 前面共调用 102 次。第 128 次仍完整返回，第 129 次使用新的进程。
    for _ in 102..128 {
        ensure!(pid(1)? == first);
    }
    let second = pid(1)?;
    ensure!(second != first);
    // 连续传输大帧，达到 32 MiB 后轮换，避免批量同步时长时间保留大缓冲。
    let bulk = vec![0u8; 8 * 1024 * 1024];
    for _ in 0..4 {
        ensure!(owl_sandbox::request(1, &bulk)? == second.to_le_bytes());
    }
    drop(bulk);
    let third = pid(1)?;
    ensure!(third != second);
    println!("PASS task and byte rotation");
    let image = pid(3)?;
    ensure!(image != third);
    thread::sleep(Duration::from_millis(5600));
    ensure!(pid(1)? != third);
    ensure!(pid(3)? != image);
    ensure!(owl_sandbox::request(1, b"stop").is_err());
    let recovered = pid(1)?;
    let start = Instant::now();
    ensure!(owl_sandbox::request(1, b"slow").is_err());
    ensure!(start.elapsed() < Duration::from_secs(18));
    ensure!(pid(1)? != recovered);
    println!("PASS idle, crash recovery, timeout recovery");
    Ok(())
}
