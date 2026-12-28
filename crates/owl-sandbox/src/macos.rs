//! macOS 解析子进程。仅使用继承的匿名管道，收取原文前不可逆地应用纯计算策略。
//! @author Andersen
use std::{ffi::CStr, io, mem, ptr};

/// 由父进程按物理占用抽样执行的 384 MiB 上限。Darwin 的 RLIMIT_AS 不能替代此检查。
const MAX_FOOTPRINT: u64 = 384 * 1024 * 1024;

/// 只在父进程中读取它持有的子进程统计；无法计量时不允许继续处理。
pub(crate) fn within_budget(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    let mut info = mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: 使用与 RUSAGE_INFO_V0 完全匹配的可写缓冲区，成功才读取。
    unsafe {
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, info.as_mut_ptr().cast()) == 0
            && info.assume_init().ri_phys_footprint <= MAX_FOOTPRINT
    }
}

/// 只在解析子进程的单线程启动阶段调用。纯计算策略不撤销已打开文件的描述符。
fn pipes_only() -> io::Result<()> {
    // SAFETY: 表项只有整数。proc_pidinfo 返回字节数，表满时无法证明已完整枚举，直接退出。
    let mut entries: [libc::proc_fdinfo; 256] = unsafe { mem::zeroed() };
    let size = size_of_val(&entries) as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDLISTFDS,
            0,
            entries.as_mut_ptr().cast(),
            size,
        )
    };
    if n <= 0 || n >= size || n % libc::PROC_PIDLISTFD_SIZE != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut pipes = [false; 2];
    for fd in &entries[..(n / libc::PROC_PIDLISTFD_SIZE) as usize] {
        match fd.proc_fd {
            0 | 1 => pipes[fd.proc_fd as usize] = fd.proc_fdtype == libc::PROX_FDTYPE_PIPE as u32,
            // 宿主将标准错误定向至空设备，子进程不使用它。
            2 => {}
            // SAFETY: 尚未启动业务线程，除标准流以外不保留任何继承的文件或套接字。
            other => {
                if unsafe { libc::close(other) } != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
        }
    }
    if pipes != [true, true] {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// 延迟解析 macOS SDK sandbox.h 的已弃用符号，确保将来移除时仅拒绝工作进程握手。
fn symbol(name: &CStr) -> io::Result<*mut libc::c_void> {
    // SAFETY: 符号名是静态 C 字符串，查询当前系统运行库。
    let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if address.is_null() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(address)
}

/// 在接收任何不可信数据前禁止转储和系统服务。初始化失败绝不退回无隔离解析。
pub(crate) fn restrict() -> io::Result<()> {
    pipes_only()?;
    let no_dump = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: 仅下调当前子进程的硬、软上限。
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &no_dump) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SDK 定义的内置命名配置，拒绝文件、网络、派生进程与服务查询。无外部策略输入。
    const SANDBOX_NAMED: u64 = 1;
    let profile = symbol(c"kSBXProfilePureComputation")?;
    // SAFETY: 签名和 const char[] 与 sandbox.h 一致，不索取或传播系统错误详情。
    let apply: unsafe extern "C" fn(*const libc::c_char, u64, *mut *mut libc::c_char) -> i32 =
        unsafe { mem::transmute(symbol(c"sandbox_init")?) };
    if unsafe { apply(profile.cast(), SANDBOX_NAMED, ptr::null_mut()) } != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
