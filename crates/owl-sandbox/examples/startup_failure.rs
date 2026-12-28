//! 在专用验收程序中模拟子进程未能握手。不读取输入，不向产品加入故障开关。
//! @author Andersen
use anyhow::{Result, ensure};
use owl_sandbox::StartupError;

/// 两条通道并发请求，仅允许一次真实启动，随后所有请求立即返回等待状态。
fn main() -> Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--owl-sandbox-v1")
    {
        std::process::exit(70);
    }
    owl_sandbox::enter(|_, _| unreachable!());
    let workers = [1, 3].map(|kind| {
        std::thread::spawn(move || -> Result<usize> {
            let mut attempts = 0;
            for _ in 0..100 {
                let err = owl_sandbox::request(kind, b"sample").unwrap_err();
                match err.downcast_ref::<StartupError>() {
                    Some(StartupError::Failed) => {
                        ensure!(
                            err.chain()
                                .any(|cause| cause.to_string().contains("未就绪"))
                        );
                        attempts += 1;
                    }
                    Some(StartupError::CoolingDown) => {}
                    None => return Err(err),
                }
            }
            Ok(attempts)
        })
    });
    let [mail, image] = workers.map(|worker| worker.join().unwrap());
    ensure!(mail? + image? == 1);
    println!("PASS 200 requests, one failed handshake, 199 suppressed launches");
    Ok(())
}
