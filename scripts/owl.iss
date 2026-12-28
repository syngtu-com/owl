; Owl 当前用户安装程序。只管理发行目录，不读取或删除邮件目录。
; @author Andersen
[Setup]
AppId=com.owl.desktop
AppName=Owl
AppVersion={#OwlVersion}
AppPublisher=Syngtu
AppPublisherURL=https://www.syngtu.com
DefaultDirName={localappdata}\Programs\Owl
DefaultGroupName=Owl
DisableProgramGroupPage=yes
DisableDirPage=yes
; 继承同一用户的既有安装目录。首次安装沿用默认路径，显式 /DIR 仍可选择验收目录。
UsePreviousAppDir=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\Owl.ico
UninstallDisplayIcon={app}\Owl.exe
OutputDir={#OutputFolder}
OutputBaseFilename=Owl-v{#OwlVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
CloseApplications=no
RestartApplications=no
SetupMutex=Local\OwlDesktopSetup
DisableWelcomePage=no
WizardStyle=modern

[Messages]
WelcomeLabel1=安装 Owl  /  Install Owl
WelcomeLabel2=安装前请保存工作、备份数据并退出所有 Owl 窗口，包括便携版和托盘中的 Owl。%n%nSave your work, back up your data and quit Owl before installing. Check the system tray and any portable copies.%n%n安装完成后从开始菜单打开 Owl。%nLaunch Owl from the Start menu after installation.
FinishedHeadingLabel=安装完成  /  Setup complete
FinishedLabel=Owl 已安装。今后请从开始菜单打开，避免同时运行旧版。%n%nOwl is installed. Use the Start menu to launch it. Do not run the old copy at the same time.
ButtonNext=下一步 / &Next
ButtonInstall=安装 / &Install
ButtonFinish=完成 / &Finish
ButtonCancel=取消 / Cancel

[Files]
Source: "{#Inventory}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Owl"; AppUserModelID: "com.owl.desktop"; Filename: "{app}\Owl.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\Owl.exe"; WorkingDir: "{app}"; Description: "打开 Owl / Open Owl"; Flags: nowait postinstall skipifsilent
Filename: "{app}\Owl.exe"; WorkingDir: "{app}"; Flags: nowait; Check: IsUpgrade

[Code]
// 交互安装使用向导末页，只有客户端主动发起的静默更新才自动重启。
function IsUpgrade: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:OWLUPDATE|0}') = '1');
end;

function OpenProcess(Access: LongWord; Inherit: Boolean; Pid: LongWord): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Timeout: LongWord): LongWord;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

// 按类名与完整标题匹配安装版、便携版及只剩托盘宿主的实例。
function MainWindow(ClassName, Caption: String): HWND;
  external 'FindWindowW@user32.dll stdcall';
function WindowProcess(Window: HWND; var Pid: LongWord): LongWord;
  external 'GetWindowThreadProcessId@user32.dll stdcall';

// 兼容旧版主窗口和新版独立托盘宿主。
function RunningOwl(): HWND;
begin
  Result := MainWindow('Zed::Window', 'Owl · 邮件');
  if Result = 0 then Result := MainWindow('Static', 'Owl · 托盘');
end;

// 只请求正常退出。静默安装不代替用户做决定，不向其他进程发送关闭消息。
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Previous: Integer;
  Pid: LongWord;
  Handle: THandle;
  Window: HWND;
  Retry: String;
begin
  Retry := '请先保存工作并退出 Owl（包括托盘和便携版），再重试。' + #13#10 +
    'Save your work and quit Owl, including tray and portable copies, then retry.';
  Result := Retry;
  Previous := StrToIntDef(ExpandConstant('{param:OWLPID|0}'), 0);
  if Previous > 0 then begin
    Handle := OpenProcess($00100000, False, Previous);
    if Handle <> 0 then begin
      try
        if WaitForSingleObject(Handle, 60000) <> 0 then Exit;
      finally
        CloseHandle(Handle);
      end;
    end;
  end;
  Window := RunningOwl();
  if Window <> 0 then begin
    if WizardSilent then Exit;
    if MsgBox('Owl 仍在运行。保存好工作后，是否请求 Owl 正常退出并继续安装？' + #13#10 +
      'Owl is running. After saving your work, allow Owl to close and continue setup?',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) <> IDYES then Exit;
    if WindowProcess(Window, Pid) = 0 then Exit;
    Handle := OpenProcess($00100000, False, Pid);
    if Handle = 0 then Exit;
    try
      if not PostMessage(Window, $0010, 0, 0) then Exit;
      if WaitForSingleObject(Handle, 15000) <> 0 then Exit;
    finally
      CloseHandle(Handle);
    end;
    if RunningOwl() <> 0 then Exit;
  end;
  // Tauri 进程在打开数据库之前即取得互斥体。启动期间及退出端点不可用时拒绝覆盖。
  if CheckForMutexes('com.owl.desktop-sim') then Exit;
  Result := '';
end;
