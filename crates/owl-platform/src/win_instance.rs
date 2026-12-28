//! Windows 旧版与新版共同使用的目录唤醒事件，不读取窗口、邮件或凭据。@author Andersen
use super::dialog_text;
use std::ptr::null;

/// 以产品与数据目录为边界，启动期间的重复打开也会保留一次唤醒。
pub struct Instance(std::os::windows::io::OwnedHandle);

impl Instance {
    /// 只有首个进程可以进入数据库初始化。事件不接收外部路径或命令。
    pub fn claim(identifier: &str, env: &str) -> std::io::Result<Option<Self>> {
        use std::{
            hash::{DefaultHasher, Hash, Hasher},
            os::windows::io::FromRawHandle,
        };
        use windows_sys::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::{CreateEventW, SetEvent},
        };
        let mut hash = DefaultHasher::new();
        if let Some(root) = std::env::var_os(env) {
            let dir = std::path::absolute(root)?;
            dir.to_string_lossy().to_lowercase().hash(&mut hash);
        }
        let name = dialog_text(&format!("Local\\{identifier}.show.{:016x}", hash.finish()));
        // SAFETY: 名称以零结束。新建和打开的句柄均只交给 OwnedHandle 关闭一次。
        unsafe {
            let raw = CreateEventW(null(), 0, 0, name.as_ptr());
            if raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let handle = std::os::windows::io::OwnedHandle::from_raw_handle(raw);
            if !exists {
                return Ok(Some(Self(handle)));
            }
            if SetEvent(raw) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(None)
        }
    }

    /// 等待线程不轮询，窗口创建前到达的请求也会在此消费。回调只可异步投递显示请求。
    pub fn listen(self, show: impl Fn() + Send + 'static) -> std::io::Result<Wake> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{INFINITE, WaitForSingleObject},
        };
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let event = self.0.try_clone()?;
        let worker = std::thread::Builder::new()
            .name("owl-activate".into())
            .spawn(move || {
                // SAFETY: 等待线程持有有效事件副本。回调只提交唤醒请求，不能等待 UI 线程。
                unsafe {
                    while WaitForSingleObject(event.as_raw_handle(), INFINITE) == WAIT_OBJECT_0 {
                        if flag.load(std::sync::atomic::Ordering::Acquire) {
                            break;
                        }
                        show();
                    }
                }
            })?;
        Ok(Wake {
            instance: self,
            stop,
            worker: Some(worker),
        })
    }
}

/// 保持单实例事件直至应用退出。
pub struct Wake {
    /// 主线程持有的事件。
    instance: Instance,
    /// 退出标志，防止将停止请求转发给已销毁的窗口。
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 窗口销毁时回收等待线程。
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Wake {
    /// 唤醒等待线程完成退出，释放系统句柄。
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        // SAFETY: 主线程仍持有相同事件的有效句柄。
        unsafe {
            windows_sys::Win32::System::Threading::SetEvent(self.instance.0.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// 单独使用本次测试的事件名，验证先于界面建立的唤醒和退出后的重新取得。
#[test]
fn startup_wake_is_retained_and_released() -> std::io::Result<()> {
    let id = format!("com.owl.desktop.test-{}", std::process::id());
    let claim = || Instance::claim(&id, "OWL_TEST_NO_DATA_OVERRIDE");
    let first = claim()?.expect("首次启动必须获得事件");
    assert!(claim()?.is_none());
    let (send, recv) = std::sync::mpsc::channel();
    let listener = first.listen(move || {
        let _ = send.send(());
    })?;
    recv.recv_timeout(std::time::Duration::from_secs(3))
        .expect("启动中唤醒丢失");
    assert!(claim()?.is_none());
    recv.recv_timeout(std::time::Duration::from_secs(3))
        .expect("重复唤醒丢失");
    drop(listener);
    assert!(claim()?.is_some());
    Ok(())
}
