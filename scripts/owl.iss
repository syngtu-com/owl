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
UsePreviousAppDir=no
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
WizardStyle=modern

[Files]
Source: "{#Inventory}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Owl"; Filename: "{app}\Owl.exe"

[Run]
Filename: "{app}\Owl.exe"; Description: "Open Owl"; Flags: nowait postinstall skipifsilent
Filename: "{app}\Owl.exe"; Flags: nowait; Check: IsUpgrade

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

// 等待旧程序正常退出，超时保留现状，不强制结束进程。
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Pid: Integer;
  Handle: THandle;
begin
  Result := '';
  Pid := StrToIntDef(ExpandConstant('{param:OWLPID|0}'), 0);
  if Pid <= 0 then Exit;
  Handle := OpenProcess($00100000, False, Pid);
  if Handle = 0 then Exit;
  try
    if WaitForSingleObject(Handle, 60000) <> 0 then
      Result := 'Close Owl before installing the update.';
  finally
    CloseHandle(Handle);
  end;
end;
