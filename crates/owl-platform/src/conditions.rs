//! 仅查询本机电源和网络状态，不发送探测包、不读取网络名称或地址。@author Andersen

/// 网络只作重连提示，系统判定离线时仍允许内网和代理连接。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Conditions {
    /// 本机是否具有可用的网络路由，查询失败时未知。
    pub online: Option<bool>,
    /// 正在使用电池或系统已开启低功耗模式。
    pub conserve: bool,
}

#[cfg(target_os = "macos")]
/// 通过系统框架读取电源来源、低功耗模式和缺省路由，不持有原生对象。
pub fn conditions() -> Conditions {
    use objc2::{
        class, msg_send,
        rc::autoreleasepool,
        runtime::{AnyObject, Bool},
    };
    use std::ffi::c_void;
    type Ref = *const c_void;
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> Ref;
        fn IOPSGetProvidingPowerSourceType(info: Ref) -> Ref;
    }
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(allocator: Ref, address: *const u8) -> Ref;
        fn SCNetworkReachabilityGetFlags(target: Ref, flags: *mut u32) -> u8;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(value: Ref, buf: *mut u8, len: isize, encoding: u32) -> u8;
        fn CFRelease(value: Ref);
    }
    // SAFETY: 使用部署目标提供的 NSProcessInfo，只在自动释放池内借用；Copy/Create 非空时各释放一次。
    unsafe {
        let low = autoreleasepool(|_| {
            let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            let enabled: Bool = msg_send![info, isLowPowerModeEnabled];
            enabled.as_bool()
        });
        let info = IOPSCopyPowerSourcesInfo();
        let mut battery = false;
        if !info.is_null() {
            let source = IOPSGetProvidingPowerSourceType(info);
            let mut buf = [0u8; 48];
            if !source.is_null()
                && CFStringGetCString(source, buf.as_mut_ptr(), 48, 0x08000100) != 0
            {
                battery = buf.starts_with(b"Battery Power");
            }
            CFRelease(info);
        }
        // Darwin sockaddr_in 的长度和 AF_INET，地址为 0.0.0.0。
        let address = [u32::from_ne_bytes([16, 2, 0, 0]), 0, 0, 0];
        let reach =
            SCNetworkReachabilityCreateWithAddress(std::ptr::null(), address.as_ptr().cast());
        let mut flags = 0;
        let mut online = None;
        if !reach.is_null() {
            if SCNetworkReachabilityGetFlags(reach, &mut flags) != 0 {
                online = Some(flags & 2 != 0);
            }
            CFRelease(reach);
        }
        Conditions {
            online,
            conserve: low || battery,
        }
    }
}

#[cfg(windows)]
/// Win32 本机供电及联网提示。未知状态不会当成低电量或强制断网。
pub fn conditions() -> Conditions {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut u32) -> i32;
    }
    #[link(name = "wininet")]
    unsafe extern "system" {
        fn InternetGetConnectedState(flags: *mut u32, reserved: u32) -> i32;
    }
    let mut data = [0u32; 3];
    let mut flags = 0;
    // SAFETY: SYSTEM_POWER_STATUS 为四个字节及两个 DWORD，缓冲区大小和对齐均匹配。
    unsafe {
        let valid = GetSystemPowerStatus(data.as_mut_ptr()) != 0;
        let [ac, _, _, saving] = data[0].to_ne_bytes();
        Conditions {
            conserve: valid && (ac == 0 || saving == 1),
            online: Some(InternetGetConnectedState(&mut flags, 0) != 0),
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
/// 其他平台仍可依赖连接结果和应用唤醒进行补偿。
pub fn conditions() -> Conditions {
    Conditions::default()
}
