"""在临时 Windows 运行器验证安装器的旧窗口保护和重试，不运行客户端。

@author Andersen
"""
import ctypes
from ctypes import wintypes as win
import os
from pathlib import Path
import subprocess
import tempfile

from installers import check_windows_install, windows_setup
from release import project_version


class WindowClass(ctypes.Structure):
    """模拟旧版 GPUI 窗口类，仅保留系统默认处理程序。"""
    _fields_ = [('style', win.UINT), ('proc', ctypes.c_void_p),
                ('class_extra', ctypes.c_int), ('window_extra', ctypes.c_int),
                ('instance', win.HINSTANCE), ('icon', win.HICON), ('cursor', win.HANDLE),
                ('brush', win.HBRUSH), ('menu', win.LPCWSTR), ('name', win.LPCWSTR)]


def check():
    """静默安装遇到隐藏的便携窗口须中止，正常退出后允许安装及覆盖。"""
    if os.name != 'nt' or os.getenv('OWL_INSTALLER_RUNNER') != 'github-hosted':
        raise ValueError('仅在 GitHub 临时 Windows 运行器执行安装器验收')
    version = project_version()
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        payload = root / 'payload'
        payload.mkdir()
        for name in ('Owl.exe', 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'):
            (payload / name).write_bytes(b'installer-only-test')
        setup = root / f'Owl-v{version}-windows-x64-setup.exe'
        manifest = windows_setup(payload, setup, version, False)
        dest = root / 'install'
        args = [setup, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS', f'/DIR={dest}']
        user = ctypes.WinDLL('user32', use_last_error=True)
        kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        kernel.GetModuleHandleW.restype = win.HMODULE
        cls = WindowClass(name='Zed::Window', proc=ctypes.cast(user.DefWindowProcW, ctypes.c_void_p),
                          instance=kernel.GetModuleHandleW(None))
        if not user.RegisterClassW(ctypes.byref(cls)):
            raise ctypes.WinError(ctypes.get_last_error())
        user.CreateWindowExW.restype = win.HWND
        for name, caption in [(cls.name, 'Owl · 邮件'), ('Static', 'Owl · 托盘')]:
            window = user.CreateWindowExW(0, name, caption, 0, 0, 0, 100, 100,
                                          None, None, win.HINSTANCE(cls.instance), None)
            if not window:
                raise ctypes.WinError(ctypes.get_last_error())
            try:
                result = subprocess.run(args, timeout=45)
                if result.returncode != 7 or dest.exists() or not user.IsWindow(win.HWND(window)):
                    raise ValueError(f'未保护 {caption} 或已覆盖文件，安装器退出码 {result.returncode}')
            finally:
                user.DestroyWindow(win.HWND(window))
        # 模拟 Tauri 已取得互斥体、托盘退出端点尚未注册的启动窗口。
        kernel.CreateMutexW.argtypes = [win.LPVOID, win.BOOL, win.LPCWSTR]
        kernel.CreateMutexW.restype = win.HANDLE
        mutex = kernel.CreateMutexW(None, False, 'com.owl.desktop-sim')
        if not mutex:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            result = subprocess.run(args, timeout=45)
            if result.returncode != 7 or dest.exists():
                raise ValueError('启动中的客户端未受保护')
        finally:
            kernel.CloseHandle(win.HANDLE(mutex))
        check_windows_install(payload, setup, manifest, version, real_binary=False)


if __name__ == '__main__':
    check()
