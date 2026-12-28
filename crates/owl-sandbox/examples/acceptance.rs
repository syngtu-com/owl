//! Windows 原生验收外层监控。即使被测程序退出码为 0，系统异常也会使验收失败。
//! @author Andersen
#[cfg(windows)]
mod windows {
    use anyhow::{Result, ensure};
    use std::{
        io,
        path::Path,
        process::Command,
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible},
    };

    /// 仅执行本文件内固定的只读系统查询。不输出窗口标题、命令行或原始事件内容。
    fn query(script: &str, values: &[(&str, String)]) -> Result<String> {
        let shell =
            std::env::var_os("SystemRoot").ok_or_else(|| anyhow::anyhow!("系统目录不可用"))?;
        let result =
            Command::new(Path::new(&shell).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .envs(values.iter().map(|(k, v)| (*k, v)))
                .output()?;
        ensure!(
            result.status.success(),
            "Windows 事件或进程查询失败，无法验收"
        );
        Ok(String::from_utf8(result.stdout)?.trim().to_owned())
    }

    /// 只取两个日志启动前的记录编号。避免把历史错误算到新构建。
    const BASELINE: &str = r#"
        $ErrorActionPreference='Stop'
        foreach ($log in 'System','Application') {
            (Get-WinEvent -LogName $log -MaxEvents 1).RecordId
        }
    "#;

    /// 只检查本轮新增的应用弹窗、异常、WER 和挂起记录。进程归属按父 PID 验证。
    const AUDIT: &str = r#"
        $ErrorActionPreference='Stop'
        $pattern='(?i)(?<![\w.-])(?:owl-sandbox\.exe|'+[regex]::Escape($env:OWL_QA_NAME)+')(?![\w.-])'
        $parent=[uint32]$env:OWL_QA_PARENT
        $left=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $parent" |
            Where-Object { $_.Name -eq $env:OWL_QA_NAME -or $_.Name -eq 'owl-sandbox.exe' })
        foreach ($p in $left) { Write-Output "residual PID=$($p.ProcessId)" }
        foreach ($log in 'System','Application') {
            $last=if ($log -eq 'System') {[long]$env:OWL_QA_SYS} else {[long]$env:OWL_QA_APP}
            if ((Get-WinEvent -LogName $log -MaxEvents 1).RecordId -lt $last) {throw 'log reset'}
            $ids=if ($log -eq 'System') {'EventID=26'} else {'EventID=1000 or EventID=1001 or EventID=1002'}
            try {
                Get-WinEvent -LogName $log -FilterXPath "*[System[EventRecordID > $last and ($ids)]]" |
                    ForEach-Object {
                        $event=$_
                        if (($event.Properties.Value -join ' ') -match $pattern -or $event.Message -match $pattern) {
                            Write-Output "$log event=$($event.Id) record=$($event.RecordId)"
                        }
                    }
            } catch {
                if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') {throw}
            }
        }
        Write-Output 'inspected'
    "#;

    /// 顶层错误框可能由系统进程托管，不能只检查 Owl 的主窗口。
    struct Monitor {
        /// 当前程序名，统一为小写。
        name: String,
        /// 窗口消失后也保留本轮见过的异常。
        popup: bool,
    }
    /// 同步枚举期间仅读取可见窗口标题，匹配后仅保留布尔值。
    unsafe extern "system" fn inspect(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: 参数是调用方在本次 EnumWindows 返回前独占的 Monitor 地址。
        let monitor = unsafe { &mut *(data as *mut Monitor) };
        if unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut buf = [0u16; 256];
            // SAFETY: 缓冲长度按 UTF-16 码元传递。
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if n > 0 {
                let title = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
                monitor.popup |= ["owl-sandbox.exe", &monitor.name].iter().any(|name| {
                    title
                        .strip_prefix(*name)
                        .is_some_and(|rest| rest.trim_start().starts_with('-'))
                });
            }
        }
        1
    }

    impl Monitor {
        /// 枚举失败也阻止放行。绝不点击、关闭或强制结束其他窗口。
        fn sample(&mut self) -> Result<()> {
            // SAFETY: 回调不持有跨调用的引用。
            if unsafe { EnumWindows(Some(inspect), self as *mut Self as LPARAM) } == 0 {
                return Err(io::Error::last_os_error().into());
            }
            Ok(())
        }
    }

    /// 只有固定验收模式可执行，正式程序仅允许无邮箱自检。
    pub(super) fn run() -> Result<()> {
        let exe = std::env::args_os()
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("缺少验收程序"))?;
        let path = Path::new(&exe).canonicalize()?;
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let mut command = Command::new(&path);
        match name.as_str() {
            "owl.exe" => {
                command.arg("--check-isolation");
            }
            "verify.exe" => {
                command.arg("--sandbox-only");
            }
            "isolation.exe" => {
                command.env("OWL_SANDBOX_SAMPLE", "1");
            }
            "startup_failure.exe" => {}
            _ => anyhow::bail!("未知验收程序"),
        }
        let markers = query(BASELINE, &[])?
            .lines()
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(markers.len() == 2, "缺少日志基准");
        let mut monitor = Monitor { name, popup: false };
        monitor.sample()?;
        ensure!(!monitor.popup, "已有相关错误窗口，请复核上次验收");
        let mut child = command.spawn()?;
        let started = Instant::now();
        let status = loop {
            if let Err(e) = monitor.sample() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            if let Some(status) = child.try_wait()? {
                break Some(status);
            }
            if started.elapsed() >= Duration::from_secs(40) || monitor.popup {
                // 仅终止由本测试启动的宿主，沙箱由 Job 关联释放。
                let _ = child.kill();
                child.wait()?;
                break None;
            }
            sleep(Duration::from_millis(100));
        };
        // 给 Job 退出和事件写入留出时间，期间仍检查迟到的弹窗。
        for _ in 0..20 {
            sleep(Duration::from_millis(100));
            monitor.sample()?;
        }
        let report = query(
            AUDIT,
            &[
                ("OWL_QA_PARENT", child.id().to_string()),
                ("OWL_QA_NAME", monitor.name),
                ("OWL_QA_SYS", markers[0].to_string()),
                ("OWL_QA_APP", markers[1].to_string()),
            ],
        )?;
        ensure!(
            report == "inspected" && !monitor.popup && status.is_some_and(|s| s.success()),
            "Windows 验收失败 exit={status:?} popup={} {report}",
            monitor.popup
        );
        println!("PASS Windows events, dialogs and worker cleanup");
        Ok(())
    }
}

/// macOS 共用沙箱样例，Windows 平台额外执行该监控程序。
fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    return windows::run();
    #[cfg(not(windows))]
    anyhow::bail!("此验收监控仅支持 Windows")
}
