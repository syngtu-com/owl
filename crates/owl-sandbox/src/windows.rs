//! Windows 在进程创建时原子应用无能力 AppContainer、单进程 Job 和句柄白名单。
//! @author Andersen
use std::{
    ffi::OsStr,
    fs::File,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::Path,
    process::ExitStatus,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Isolation::*, *},
    Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
    System::{
        Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        JobObjects::*,
        Pipes::CreatePipe,
        Threading::*,
    },
};

/// 保留现有错误模式，让系统关键错误返回调用方。不修改系统设置或禁用 WER 记录。
pub(crate) fn init_error_mode() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        GetErrorMode, SEM_FAILCRITICALERRORS, SetErrorMode,
    };
    // SAFETY: 仅在进程入口调用一次，避免多线程运行期间切换整个进程的错误模式。
    unsafe {
        SetErrorMode(GetErrorMode() | SEM_FAILCRITICALERRORS);
    }
}

/// 单进程提交内存上限，包含解码缓冲、解析树和序列化副本，不预分配。
const MAX_COMMIT: usize = 512 * 1024 * 1024;

/// 将 Windows 失败状态转换为系统错误，不在日志中回显命令或数据。
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// 只编码由调用端控制的本机路径及启动参数。
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// 系统分配的 AppContainer SID，启动后可释放。
struct Identity(PSID);
impl Identity {
    /// 沿用本用户的固定配置文件，调试和正式版不共享。能力列表始终为空。
    fn open() -> io::Result<Self> {
        let name = wide(if cfg!(debug_assertions) {
            "Owl.Sandbox.Development.v1"
        } else {
            "Owl.Sandbox.v1"
        });
        let mut sid = null_mut();
        // SAFETY: UTF-16 名称在调用期间有效，无能力数组，系统写入 SID。
        let mut hr = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            )
        };
        if hr as u32 == 0x80070000 | ERROR_ALREADY_EXISTS {
            // SAFETY: 配置文件已存在，重新派生同一 SID。
            hr = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
        }
        if hr < 0 || sid.is_null() {
            return Err(io::Error::from_raw_os_error(hr));
        }
        Ok(Self(sid))
    }
}
impl Drop for Identity {
    fn drop(&mut self) {
        // SAFETY: 创建和派生接口均约定以 FreeSid 释放。
        unsafe {
            FreeSid(self.0);
        }
    }
}

/// 建立单向管道。默认两端均不继承，只在创建进程时指定子端。
fn pipe() -> io::Result<(File, File)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    // SAFETY: 成功时管道两端均为独立拥有的文件句柄。
    unsafe {
        check(CreatePipe(&mut r, &mut w, null(), 0))?;
        Ok((File::from_raw_handle(r), File::from_raw_handle(w)))
    }
}

/// 父进程独占 Job。即使父进程异常退出，内核也会结束子进程。
fn job() -> io::Result<OwnedHandle> {
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
            ActiveProcessLimit: 1,
            ..Default::default()
        },
        ProcessMemoryLimit: MAX_COMMIT,
        ..Default::default()
    };
    // SAFETY: 匿名 Job 不允许继承，限制结构在调用结束前存活。
    unsafe {
        let raw = CreateJobObjectW(null(), null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let owner = OwnedHandle::from_raw_handle(raw);
        check(SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        Ok(owner)
    }
}

/// 子进程的约束和生命周期由父进程管理。仅保留独占的进程和 Job 句柄。
pub(crate) struct Process {
    /// 受限进程。
    handle: OwnedHandle,
    /// 最后一个 Job 句柄关闭时系统终止组内进程。
    _job: OwnedHandle,
}

impl Process {
    /// 超时后终止子进程，避免阻塞父端收发。
    pub(crate) fn kill(&self) -> io::Result<()> {
        // SAFETY: 进程句柄由本实例独占，终止不关闭句柄。
        unsafe { check(TerminateProcess(self.handle.as_raw_handle(), 1)) }
    }
    /// 等待退出，确保看门狗回收子进程后才能清理临时资源。
    pub(crate) fn wait(&self) -> io::Result<ExitStatus> {
        let handle = self.handle.as_raw_handle();
        // SAFETY: 句柄存活到等待和读取结束。
        unsafe {
            if WaitForSingleObject(handle, INFINITE) != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            let mut code = 0;
            check(GetExitCodeProcess(handle, &mut code))?;
            Ok(ExitStatus::from_raw(code))
        }
    }
}

/// 创建受限进程，返回进程句柄、父端写、父端读。无任何普通进程回退。
pub(crate) fn spawn(exe: &Path, arg: &str) -> io::Result<(Process, File, File)> {
    let identity = Identity::open()?;
    let owner = job()?;
    let (input, write) = pipe()?;
    let (read, output) = pipe()?;
    let stderr = File::options().write(true).open("NUL")?;
    let handles = [
        input.as_raw_handle(),
        output.as_raw_handle(),
        stderr.as_raw_handle(),
    ];
    let jobs = [owner.as_raw_handle()];
    // Windows SDK 的 PROCESS_CREATION_CHILD_PROCESS_RESTRICTED，禁止创建后继进程。
    let child_policy = 1u32;
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: identity.0,
        ..Default::default()
    };
    let path = wide(exe);
    let mut command = wide(format!("\"owl-sandbox.exe\" {arg}"));
    // Windows 创建 AppContainer 时需要按 LOCALAPPDATA 重定向容器本地目录。
    // 只保留启动必需的两个变量，不传递用户配置、工作目录、PATH 或令牌。
    let mut env = Vec::new();
    for key in ["LOCALAPPDATA", "SystemRoot"] {
        let value = std::env::var_os(key).ok_or(io::ErrorKind::NotFound)?;
        env.extend(key.encode_utf16());
        env.push(b'=' as u16);
        env.extend(wide(value));
    }
    env.push(0);
    let directory = wide(std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?);
    // SAFETY: 下列指针和数组覆盖整个 CreateProcessW 调用，属性列表在成功与失败时均清理。
    unsafe {
        for handle in handles {
            check(SetHandleInformation(
                handle,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            ))?;
        }
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 4, 0, &mut size);
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(list, 4, 0, &mut size))?;
        let mut pi = PROCESS_INFORMATION::default();
        let created = (|| {
            for (kind, value, len) in [
                (
                    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                    (&raw const capabilities).cast(),
                    size_of_val(&capabilities),
                ),
                (
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                    handles.as_ptr().cast(),
                    size_of_val(&handles),
                ),
                (
                    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
                    (&raw const child_policy).cast(),
                    size_of_val(&child_policy),
                ),
                (
                    PROC_THREAD_ATTRIBUTE_JOB_LIST,
                    jobs.as_ptr().cast(),
                    size_of_val(&jobs),
                ),
            ] {
                check(UpdateProcThreadAttribute(
                    list,
                    0,
                    kind as usize,
                    value,
                    len,
                    null_mut(),
                    null(),
                ))?;
            }
            let startup = STARTUPINFOEXW {
                StartupInfo: STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    dwFlags: STARTF_USESTDHANDLES,
                    hStdInput: handles[0],
                    hStdOutput: handles[1],
                    hStdError: handles[2],
                    ..Default::default()
                },
                lpAttributeList: list,
            };
            // 不创建控制台宿主。隐藏控制台仍会触发额外进程，与单进程 Job 冲突。
            check(CreateProcessW(
                path.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut pi,
            ))
        })();
        DeleteProcThreadAttributeList(list);
        created?;
        CloseHandle(pi.hThread);
        Ok((
            Process {
                handle: OwnedHandle::from_raw_handle(pi.hProcess),
                _job: owner,
            },
            write,
            read,
        ))
    }
}

/// 仅在已受 AppContainer 和 Job 约束时允许进入解析循环。
pub(crate) fn restrict() -> io::Result<()> {
    // SAFETY: 当前进程伪句柄不需关闭，令牌仅用于只读查询。
    unsafe {
        let process = GetCurrentProcess();
        let mut raw = null_mut();
        check(OpenProcessToken(process, TOKEN_QUERY, &mut raw))?;
        let token = OwnedHandle::from_raw_handle(raw);
        let mut isolated = 0u32;
        let mut used = 0;
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            (&raw mut isolated).cast(),
            size_of_val(&isolated) as u32,
            &mut used,
        ))?;
        // 任何声明的能力都违反零授权约定。长度不足也按失败处理。
        let mut caps = TOKEN_GROUPS::default();
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenCapabilities,
            (&raw mut caps).cast(),
            size_of_val(&caps) as u32,
            &mut used,
        ))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        check(QueryInformationJobObject(
            null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size_of_val(&limits) as u32,
            &mut used,
        ))?;
        let required = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        if isolated != 1
            || caps.GroupCount != 0
            || limits.BasicLimitInformation.LimitFlags & required != required
            || limits.BasicLimitInformation.ActiveProcessLimit != 1
            || limits.ProcessMemoryLimit > MAX_COMMIT
            || GetFileType(GetStdHandle(STD_INPUT_HANDLE)) != FILE_TYPE_PIPE
            || GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)) != FILE_TYPE_PIPE
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
}
