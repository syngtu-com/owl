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

LanguageDetectionMethod=uilanguage
ShowLanguageDialog=auto

; 安装语言由安装程序选择，应用语言偏好仍由 Owl 独立管理。
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "compiler:Default.isl"

[LangOptions]
zh.LanguageName=简体中文
zh.LanguageID=$0804
zh.LanguageCodePage=936

[Messages]
en.WelcomeLabel1=Install Owl
en.WelcomeLabel2=Save your work, back up your data and quit Owl. Check the system tray and any portable copies.%n%nAfter installation, open Owl from the Start menu.
en.FinishedHeadingLabel=Setup complete
en.FinishedLabel=Owl is installed. Open it from the Start menu. Do not run the old copy at the same time.
zh.SelectLanguageTitle=选择安装语言
zh.SelectLanguageLabel=请选择安装向导使用的语言。
zh.SetupAppTitle=安装
zh.SetupWindowTitle=安装 %1
zh.WelcomeLabel1=安装 [name]
zh.WelcomeLabel2=安装前请保存工作、备份数据并退出所有 Owl 窗口，包括便携版和托盘中的 Owl。%n%n安装完成后从开始菜单打开 Owl。
zh.ClickNext=点击「下一步」继续，或点击「取消」退出安装。
zh.ButtonNext=下一步(&N)
zh.ButtonBack=上一步(&B)
zh.ButtonInstall=安装(&I)
zh.ButtonFinish=完成(&F)
zh.ButtonCancel=取消
zh.ButtonOK=确定
zh.ButtonYes=是(&Y)
zh.ButtonNo=否(&N)
zh.ConfirmTitle=确认
zh.ErrorTitle=出错了
zh.SetupAlreadyRunning=安装程序正在运行。
zh.ExitSetupTitle=退出安装
zh.ExitSetupMessage=安装尚未完成。现在退出将中止安装。要退出吗？
zh.WizardReady=准备安装
zh.ReadyLabel1=即将在这台电脑上安装 [name]。
zh.ReadyLabel2a=点击「安装」继续，或点击「上一步」查看设置。
zh.ReadyLabel2b=点击「安装」继续。
zh.ReadyMemoDir=安装位置
zh.ReadyMemoGroup=开始菜单文件夹
zh.WizardPreparing=正在准备安装
zh.PreparingDesc=正在检查能否安装 [name]。
zh.WizardInstalling=正在安装
zh.InstallingLabel=正在安装 [name]，请稍候。
zh.StatusCreateDirs=正在创建目录…
zh.StatusExtractFiles=正在解压文件…
zh.StatusCreateIcons=正在创建快捷方式…
zh.StatusCreateRegistryEntries=正在写入注册表…
zh.StatusSavingUninstall=正在保存卸载信息…
zh.StatusRunProgram=正在启动程序…
zh.StatusRollback=正在撤销本次安装…
zh.FinishedHeadingLabel=[name] 安装完成
zh.FinishedLabel=[name] 已安装。今后请从开始菜单打开，避免同时运行旧版。
zh.FinishedLabelNoIcons=[name] 已安装。请勿同时运行旧版。
zh.ClickFinish=点击「完成」退出安装向导。
zh.UninstallAppTitle=卸载
zh.UninstallAppFullTitle=卸载 %1
zh.ConfirmUninstall=要卸载 %1 吗？邮件和用户配置将保留。
zh.WizardUninstalling=正在卸载
zh.UninstallStatusLabel=正在卸载 %1，请稍候。
zh.StatusUninstalling=正在卸载 %1…
zh.UninstalledAll=已卸载 %1。
zh.UninstalledMost=已卸载 %1。部分文件未能移除。

; 其余向导、系统错误和卸载提示与编译器消息标识逐项对应。
zh.InformationTitle=信息
zh.SetupLdrStartupMessage=即将安装 %1。是否继续？
zh.LdrCannotCreateTemp=无法创建临时文件。请检查临时目录的写入权限和可用空间。
zh.LdrCannotExecTemp=无法在临时目录中运行安装程序。请检查临时目录的权限。
zh.LastErrorMessage=%1。%n%n错误 %2，%3
zh.SetupFileMissing=找不到安装文件“%1”。请修复安装包或重新下载。
zh.SetupFileCorrupt=安装文件已损坏。请重新下载安装包。
zh.SetupFileCorruptOrWrongVer=安装文件损坏或版本不正确。请重新下载安装包。
zh.InvalidParameter=参数“%1”无效。
zh.WindowsVersionNotSupported=此程序不支持当前 Windows 版本。
zh.WindowsServicePackRequired=此程序需要 %1 Service Pack %2 或更高版本。
zh.NotOnThisPlatform=此程序无法在 %1 上运行。
zh.OnlyOnThisPlatform=请在 %1 上运行此程序。
zh.OnlyOnTheseArchitectures=此程序仅支持以下处理器架构%n%1
zh.WinVersionTooLowError=此程序需要 %1 %2 或更高版本。
zh.WinVersionTooHighError=无法在 %1 %2 或更高版本上安装此程序。
zh.AdminPrivilegesRequired=安装此程序需要管理员权限。
zh.PowerUserPrivilegesRequired=安装此程序需要管理员或高级用户权限。
zh.SetupAppRunningError=%1 仍在运行。%n%n请先保存工作并退出所有实例，再点击“确定”继续安装，或点击“取消”退出。
zh.UninstallAppRunningError=%1 仍在运行。%n%n请先保存工作并退出所有实例，再点击“确定”继续卸载，或点击“取消”退出。
zh.PrivilegesRequiredOverrideTitle=选择安装范围
zh.PrivilegesRequiredOverrideInstruction=要为哪些用户安装？
zh.PrivilegesRequiredOverrideText1=可为所有用户安装 %1（需要管理员权限），也可仅为当前用户安装。
zh.PrivilegesRequiredOverrideText2=可仅为当前用户安装 %1，也可为所有用户安装（需要管理员权限）。
zh.PrivilegesRequiredOverrideAllUsers=为所有用户安装(&A)
zh.PrivilegesRequiredOverrideAllUsersRecommended=为所有用户安装（推荐）(&A)
zh.PrivilegesRequiredOverrideCurrentUser=仅为当前用户安装(&M)
zh.PrivilegesRequiredOverrideCurrentUserRecommended=仅为当前用户安装（推荐）(&M)
zh.ErrorCreatingDir=无法创建目录“%1”
zh.ErrorTooManyFilesInDir=目录“%1”中的文件过多，无法创建文件
zh.AboutSetupMenuItem=关于安装程序(&A)…
zh.AboutSetupTitle=关于安装程序
zh.AboutSetupMessage=%1 版本 %2%n%3%n%n%1 主页%n%4
zh.ButtonYesToAll=全部选是(&A)
zh.ButtonNoToAll=全部选否(&O)
zh.ButtonBrowse=浏览(&B)…
zh.ButtonWizardBrowse=浏览(&R)…
zh.ButtonNewFolder=新建文件夹(&M)
zh.BrowseDialogTitle=浏览文件夹
zh.BrowseDialogLabel=请选择文件夹，然后点击“确定”。
zh.NewFolderName=新建文件夹
zh.WizardPassword=安装密码
zh.PasswordLabel1=此安装程序受密码保护。
zh.PasswordLabel3=请输入密码，然后点击“下一步”。密码区分大小写。
zh.PasswordEditLabel=密码(&P)
zh.IncorrectPassword=密码不正确，请重试。
zh.WizardLicense=许可协议
zh.LicenseLabel=安装前请阅读以下重要信息。
zh.LicenseLabel3=请仔细阅读许可协议。继续安装前需要接受协议条款。
zh.LicenseAccepted=我接受协议(&A)
zh.LicenseNotAccepted=我不接受协议(&D)
zh.WizardInfoBefore=安装前说明
zh.InfoBeforeLabel=继续前请阅读以下重要信息。
zh.InfoBeforeClickLabel=准备好后，点击“下一步”。
zh.WizardInfoAfter=安装后说明
zh.InfoAfterLabel=继续前请阅读以下重要信息。
zh.InfoAfterClickLabel=准备好后，点击“下一步”。
zh.WizardUserInfo=用户信息
zh.UserInfoDesc=请输入用户信息。
zh.UserInfoName=用户名(&U)
zh.UserInfoOrg=组织(&O)
zh.UserInfoSerial=序列号(&S)
zh.UserInfoNameRequired=请输入用户名。
zh.WizardSelectDir=选择安装位置
zh.SelectDirDesc=要将 [name] 安装到哪里？
zh.SelectDirLabel3=将把 [name] 安装到以下文件夹。
zh.SelectDirBrowseLabel=点击“下一步”继续。如需其他文件夹，请点击“浏览”。
zh.DiskSpaceGBLabel=至少需要 [gb] GB 可用磁盘空间。
zh.DiskSpaceMBLabel=至少需要 [mb] MB 可用磁盘空间。
zh.CannotInstallToNetworkDrive=无法安装到网络驱动器。
zh.CannotInstallToUNCPath=无法安装到 UNC 路径。
zh.InvalidPath=请输入带盘符的完整路径（如 C:\App）或 UNC 路径（如 \\server\share）。
zh.InvalidDrive=所选驱动器或网络位置不存在，或当前无法访问。请选择其他位置。
zh.DiskSpaceWarningTitle=磁盘空间不足
zh.DiskSpaceWarning=安装至少需要 %1 KB 可用空间，所选驱动器只有 %2 KB 可用。%n%n仍要继续安装吗？
zh.DirNameTooLong=目录名称过长。
zh.InvalidDirName=目录名称无效。
zh.BadDirName32=目录名不得包含以下字符%n%n%1
zh.DirExistsTitle=目录已存在
zh.DirExists=目录“%1”已存在。%n%n仍要安装到该目录吗？
zh.DirDoesntExistTitle=目录不存在
zh.DirDoesntExist=目录“%1”不存在。%n%n要创建该目录吗？
zh.WizardSelectComponents=选择组件
zh.SelectComponentsDesc=要安装哪些组件？
zh.SelectComponentsLabel2=勾选要安装的组件，取消勾选不需要的组件，然后点击“下一步”。
zh.FullInstallation=完整安装
zh.CompactInstallation=精简安装
zh.CustomInstallation=自定义安装
zh.NoUninstallWarningTitle=组件已存在
zh.NoUninstallWarning=以下组件已安装在这台电脑上%n%n%1%n%n取消勾选不会卸载这些组件。仍要继续吗？
zh.ComponentsDiskSpaceGBLabel=所选组件至少需要 [gb] GB 可用磁盘空间。
zh.ComponentsDiskSpaceMBLabel=所选组件至少需要 [mb] MB 可用磁盘空间。
zh.WizardSelectTasks=选择附加任务
zh.SelectTasksDesc=要执行哪些附加任务？
zh.SelectTasksLabel2=选择安装 [name] 时要执行的附加任务，然后点击“下一步”。
zh.WizardSelectProgramGroup=选择开始菜单文件夹
zh.SelectStartMenuFolderDesc=要在哪里创建程序快捷方式？
zh.SelectStartMenuFolderLabel3=将在以下开始菜单文件夹中创建程序快捷方式。
zh.SelectStartMenuFolderBrowseLabel=点击“下一步”继续。如需其他文件夹，请点击“浏览”。
zh.MustEnterGroupName=请输入文件夹名称。
zh.GroupNameTooLong=文件夹名称过长。
zh.InvalidGroupName=文件夹名称无效。
zh.BadGroupName=文件夹名称不得包含以下字符%n%n%1
zh.NoProgramGroupCheck2=不创建开始菜单文件夹(&D)
zh.ReadyMemoUserInfo=用户信息
zh.ReadyMemoType=安装类型
zh.ReadyMemoComponents=所选组件
zh.ReadyMemoTasks=附加任务
zh.DownloadingLabel=正在下载文件，请稍候。
zh.ButtonStopDownload=停止下载(&S)
zh.StopDownload=要停止下载吗？
zh.ErrorDownloadAborted=下载已中止。
zh.ErrorDownloadFailed=下载失败，%1 %2
zh.ErrorDownloadSizeFailed=无法获取文件大小，%1 %2
zh.ErrorFileHash1=无法计算文件摘要，%1
zh.ErrorFileHash2=文件摘要不匹配。预期为 %1，实际为 %2。
zh.ErrorProgress=进度无效，当前为 %1，总计为 %2。
zh.ErrorFileSize=文件大小不匹配。预期为 %1，实际为 %2。
zh.ExtractionLabel=正在解压文件，请稍候。
zh.ButtonStopExtraction=停止解压(&S)
zh.StopExtraction=要停止解压吗？
zh.ErrorExtractionAborted=解压已中止。
zh.ErrorExtractionFailed=解压失败，%1
zh.PreviousInstallNotCompleted=上一次安装或卸载尚未完成。请先重启电脑，再安装 [name]。
zh.CannotContinue=无法继续安装。请点击“取消”退出。
zh.ApplicationsFound=以下应用正在使用需要更新的文件。请先保存工作。建议允许安装程序自动关闭这些应用。
zh.ApplicationsFound2=以下应用正在使用需要更新的文件。请先保存工作。建议允许安装程序自动关闭这些应用。安装完成后，安装程序将尝试重新打开它们。
zh.CloseApplications=自动关闭应用(&A)
zh.DontCloseApplications=不关闭应用(&D)
zh.ErrorCloseApplications=无法自动关闭所有应用。请先保存工作，手动关闭相关应用后再重试。
zh.PrepareToInstallNeedsRestart=需要重启电脑。重启后，请再次运行安装程序以完成 [name] 的安装。%n%n要立即重启吗？
zh.FinishedRestartLabel=必须重启电脑才能完成 [name] 的安装。要立即重启吗？
zh.FinishedRestartMessage=必须重启电脑才能完成 [name] 的安装。%n%n要立即重启吗？
zh.ShowReadmeCheck=查看说明文件(&V)
zh.YesRadio=是，立即重启电脑(&Y)
zh.NoRadio=否，稍后手动重启电脑(&N)
zh.RunEntryExec=运行 %1
zh.RunEntryShellExec=打开 %1
zh.ChangeDiskTitle=更换磁盘
zh.SelectDiskLabel2=请插入第 %1 张磁盘，然后点击“确定”。
zh.PathLabel=路径(&P)
zh.FileNotInDir2=在“%2”中找不到文件“%1”。请插入正确的磁盘或选择其他文件夹。
zh.SelectDirectoryLabel=请指定下一张磁盘的位置。
zh.SetupAborted=安装已中止。
zh.AbortRetryIgnoreSelectAction=选择操作
zh.AbortRetryIgnoreRetry=重试(&T)
zh.AbortRetryIgnoreIgnore=忽略错误并继续(&I)
zh.AbortRetryIgnoreCancel=取消安装
zh.StatusClosingApplications=正在关闭应用…
zh.StatusCreateIniEntries=正在写入 INI 文件…
zh.StatusRegisterFiles=正在注册文件…
zh.StatusRestartingApplications=正在重新启动应用…
zh.ErrorInternal2=安装程序内部错误，%1
zh.ErrorFunctionFailedNoCode=%1 执行失败。
zh.ErrorFunctionFailed=%1 执行失败，错误代码为 %2。
zh.ErrorFunctionFailedWithMessage=%1 执行失败，错误代码为 %2。%n%3
zh.ErrorExecutingProgram=无法执行文件%n%1
zh.ErrorRegOpenKey=无法打开注册表项%n%1\%2
zh.ErrorRegCreateKey=无法创建注册表项%n%1\%2
zh.ErrorRegWriteKey=无法写入注册表项%n%1\%2
zh.ErrorIniEntry=无法写入 INI 文件“%1”
zh.FileAbortRetryIgnoreSkipNotRecommended=跳过此文件（不推荐）(&S)
zh.FileAbortRetryIgnoreIgnoreNotRecommended=忽略错误并继续（不推荐）(&I)
zh.SourceIsCorrupted=源文件已损坏。
zh.SourceDoesntExist=源文件“%1”不存在。
zh.ExistingFileReadOnly2=现有文件为只读文件。
zh.ExistingFileReadOnlyRetry=移除只读属性并重试(&R)
zh.ExistingFileReadOnlyKeepExisting=保留现有文件(&K)
zh.ErrorReadingExistingDest=读取现有文件时出错
zh.FileExistsSelectAction=选择操作
zh.FileExists2=文件已存在。
zh.FileExistsOverwriteExisting=覆盖现有文件(&O)
zh.FileExistsKeepExisting=保留现有文件(&K)
zh.FileExistsOverwriteOrKeepAll=对所有冲突应用此选择(&A)
zh.ExistingFileNewerSelectAction=选择操作
zh.ExistingFileNewer2=现有文件的版本比即将安装的版本更新。
zh.ExistingFileNewerOverwriteExisting=覆盖现有文件(&O)
zh.ExistingFileNewerKeepExisting=保留现有文件（推荐）(&K)
zh.ExistingFileNewerOverwriteOrKeepAll=对所有冲突应用此选择(&A)
zh.ErrorChangingAttr=更改现有文件属性时出错
zh.ErrorCreatingTemp=在目标目录中创建文件时出错
zh.ErrorReadingSource=读取源文件时出错
zh.ErrorCopying=复制文件时出错
zh.ErrorReplacingExistingFile=替换现有文件时出错
zh.ErrorRestartReplace=无法安排在重启时替换文件
zh.ErrorRenamingTemp=重命名目标目录中的文件时出错
zh.ErrorRegisterServer=无法注册 DLL 或 OCX，%1
zh.ErrorRegSvr32Failed=RegSvr32 执行失败，退出代码为 %1
zh.ErrorRegisterTypeLib=无法注册类型库，%1
zh.UninstallDisplayNameMark=%1（%2）
zh.UninstallDisplayNameMarks=%1（%2，%3）
zh.UninstallDisplayNameMark32Bit=32 位
zh.UninstallDisplayNameMark64Bit=64 位
zh.UninstallDisplayNameMarkAllUsers=所有用户
zh.UninstallDisplayNameMarkCurrentUser=当前用户
zh.ErrorOpeningReadme=无法打开说明文件。
zh.ErrorRestartingComputer=无法重新启动电脑，请手动重启。
zh.UninstallNotFound=文件“%1”不存在，无法卸载。
zh.UninstallOpenError=无法打开文件“%1”，无法卸载。
zh.UninstallUnsupportedVer=当前卸载程序不支持卸载日志“%1”的版本，无法卸载。
zh.UninstallUnknownEntry=在卸载日志中遇到未知记录（%1）
zh.UninstallOnlyOnWin64=只能在 64 位 Windows 上卸载此程序。
zh.OnlyAdminCanUninstall=只有管理员可以卸载此程序。
zh.UninstalledAndNeedsRestart=必须重启电脑才能完成 %1 的卸载。%n%n要立即重启吗？
zh.UninstallDataCorrupted=文件“%1”已损坏，无法卸载。
zh.ConfirmDeleteSharedFileTitle=删除共享文件？
zh.ConfirmDeleteSharedFile2=系统报告以下共享文件已无程序使用。要删除它吗？%n%n如果仍有程序需要该文件，删除后这些程序可能无法正常运行。不确定时请选择“否”。
zh.SharedFileNameLabel=文件名
zh.SharedFileLocationLabel=位置
zh.ShutdownBlockReasonInstallingApp=正在安装 %1。
zh.ShutdownBlockReasonUninstallingApp=正在卸载 %1。

[CustomMessages]
en.LaunchOwl=Open Owl
zh.LaunchOwl=打开 Owl
en.QuitFirst=Save your work and quit Owl, including tray and portable copies, then retry.
zh.QuitFirst=请先保存工作并退出 Owl（包括托盘和便携版），再重试。
en.RequestQuit=Owl is running. After saving your work, allow Owl to close and continue setup?
zh.RequestQuit=Owl 仍在运行。保存好工作后，是否请求 Owl 正常退出并继续安装？

[Files]
Source: "{#Inventory}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Owl"; AppUserModelID: "com.owl.desktop"; Filename: "{app}\Owl.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\Owl.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchOwl}"; Flags: nowait postinstall skipifsilent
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
  Retry := CustomMessage('QuitFirst');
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
    if MsgBox(CustomMessage('RequestQuit'),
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
