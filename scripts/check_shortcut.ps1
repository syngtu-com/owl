# 在 Windows 验收机上以临时快捷方式验证并发冷启动，只操作本次副本。@author Andersen
param(
    [Parameter(Mandatory=$true)][string]$Client,
    [Parameter(Mandatory=$true)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256
)
$ErrorActionPreference = 'Stop'
if (Get-Process Owl -ErrorAction SilentlyContinue) { throw 'Exit Owl before this isolated test.' }
$root = Join-Path ([IO.Path]::GetTempPath()) ("owl-shortcut-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root
# 与系统进程报告的完整路径一致，避免 TEMP 的短名触发冷启动误报。
$root = (Get-Item -LiteralPath $root -ErrorAction Stop).FullName
$exe = Join-Path $root 'Owl.exe'
Copy-Item -LiteralPath $Client -Destination $exe
if ((Get-FileHash -LiteralPath $exe).Hash -ne $Sha256) { throw 'Unexpected client hash' }
$link = Join-Path $root 'Owl.lnk'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath = $exe
$shortcut.WorkingDirectory = $root
$shortcut.Save()

# 不依赖 MainWindowHandle，它也可能返回单实例插件的隐藏窗口。退出只发给同 PID 托盘。
if (-not ('OwlShortcutProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class OwlShortcutProbe {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsHungAppWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    static IntPtr Owned(string cls, string title, uint pid) {
        var h = FindWindow(cls, title);
        uint actual;
        return h != IntPtr.Zero && GetWindowThreadProcessId(h, out actual) != 0 && actual == pid ? h : IntPtr.Zero;
    }
    public static bool Ready(uint pid) {
        var h = Owned("Tauri Window", "Owl", pid);
        return h != IntPtr.Zero && IsWindowVisible(h) && !IsHungAppWindow(h);
    }
    public static bool Quit(uint pid) {
        var h = Owned("Static", "Owl \u00b7 \u6258\u76d8", pid);
        return h != IntPtr.Zero && PostMessage(h, 16, IntPtr.Zero, IntPtr.Zero);
    }
}
'@
}

# 使用进程环境变量隔离数据，拒绝非发行版。失败保留现场，不强行终止进程。
$oldData = $env:OWL_DATA_DIR
$oldWeb = $env:WEBVIEW2_USER_DATA_FOLDER
try {
    $env:OWL_DATA_DIR = Join-Path $root 'Data'
    $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $root 'WebView'
    if ((& $exe --build-info | Out-String).Trim() -notmatch '^owl-build/official/[0-9.]+/end$') {
        throw 'Expected an official-mode build'
    }
    foreach ($round in 1..3) {
        1..4 | ForEach-Object { Start-Process -FilePath $link }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 250
            $apps = @(Get-Process Owl -ErrorAction SilentlyContinue)
            if ($timer.Elapsed.TotalSeconds -gt 25) { throw 'Cold start timed out' }
        } until ($apps.Count -eq 1 -and $apps[0].Path -eq $exe -and [OwlShortcutProbe]::Ready($apps[0].Id))
        $app = $apps[0]
        $null = $app.Handle
        Start-Process -FilePath $link
        Start-Sleep -Seconds 3
        $app.Refresh()
        if ($app.HasExited -or !$app.Responding -or @(Get-Process Owl).Count -ne 1 -or
            ![OwlShortcutProbe]::Ready($app.Id) -or !(Test-Path "$env:OWL_DATA_DIR\mail.sqlite")) {
            throw 'Duplicate or unresponsive client'
        }
        if (![OwlShortcutProbe]::Quit($app.Id) -or !$app.WaitForExit(15000) -or ($null -ne $app.ExitCode -and $app.ExitCode -ne 0)) {
            throw 'Graceful exit failed'
        }
        "PASS shortcut round $round"
    }
    # 成功后仅回收本次创建的临时副本，WebView2 尚未释放时保留现场。
    if ((Get-FileHash -LiteralPath $exe).Hash -eq $Sha256 -and
        !((Get-Item -LiteralPath $root).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Continue
    }
} finally {
    $env:OWL_DATA_DIR = $oldData
    $env:WEBVIEW2_USER_DATA_FOLDER = $oldWeb
}
