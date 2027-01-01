; ClipFlow All-In-One Per-User Windows Desktop Installer (Inno Setup 6)
; Zero UAC elevation required; installs to %LOCALAPPDATA%\Programs\ClipFlow
; Bundles all 5 verified media engines offline + conditional WebView2 bootstrapper.
; Preserves full compatibility with ClipFlow's lightweight Ed25519 signed auto-updater.

#ifndef AppVersion
  #define AppVersion "3.5.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\backend\target\release\clipflow.exe"
#endif
#ifndef ToolsDir
  #define ToolsDir "..\staging\tools"
#endif
#ifndef OutputDir
  #define OutputDir "..\staging\installer-out"
#endif

[Setup]
AppId={{8F54C9B3-3E4D-4F18-9A4B-62E3D4B7C119}
AppName=ClipFlow
AppVersion={#AppVersion}
AppVerName=ClipFlow {#AppVersion}
AppPublisher=ClipFlow
AppPublisherURL=https://github.com/amrpyt/clipflow
AppSupportURL=https://github.com/amrpyt/clipflow/issues
DefaultDirName={localappdata}\Programs\ClipFlow
DefaultGroupName=ClipFlow
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=ClipFlow-Setup-v{#AppVersion}
SetupIconFile=..\backend\assets\clipflow.ico
UninstallDisplayIcon={app}\ClipFlow.exe
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
; Earlier versions bundled auto-editor; nothing uses it now.
Type: files; Name: "{app}\tools\auto-editor.exe"
; Libraries of an older yt-dlp must not mix with the new ones.
Type: filesandordirs; Name: "{app}\tools\_internal"
Type: files; Name: "{app}\ClipFlow.exe.old"
Type: files; Name: "{app}\ClipFlow.exe.*.new"
Type: files; Name: "{app}\ClipFlow.exe.*.failed"

[UninstallDelete]
Type: files; Name: "{app}\ClipFlow.exe.old"
Type: files; Name: "{app}\ClipFlow.exe.*.new"
Type: files; Name: "{app}\ClipFlow.exe.*.failed"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "ClipFlow.exe"; Flags: ignoreversion
; DLLs of the shared FFmpeg build (a static build has none).
Source: "{#ToolsDir}\*.dll"; DestDir: "{app}\tools"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#ToolsDir}\ffmpeg.exe"; DestDir: "{app}\tools"; Flags: ignoreversion
Source: "{#ToolsDir}\ffprobe.exe"; DestDir: "{app}\tools"; Flags: ignoreversion
Source: "{#ToolsDir}\yt-dlp.exe"; DestDir: "{app}\tools"; Flags: ignoreversion
Source: "{#ToolsDir}\_internal\*"; DestDir: "{app}\tools\_internal"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#ToolsDir}\deno.exe"; DestDir: "{app}\tools"; Flags: ignoreversion
Source: "{#ToolsDir}\MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Check: IsWebView2RuntimeNeeded

[Icons]
Name: "{group}\ClipFlow"; Filename: "{app}\ClipFlow.exe"
Name: "{autodesktop}\ClipFlow"; Filename: "{app}\ClipFlow.exe"; Tasks: desktopicon

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "Installing Microsoft Edge WebView2 Runtime..."; Check: IsWebView2RuntimeNeeded; Flags: waituntilterminated
Filename: "{app}\ClipFlow.exe"; Description: "{cm:LaunchProgram,ClipFlow}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WebView2Guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasValidWebView2Version(RootKey: Integer; SubKey: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, SubKey, 'pv', Version) and
            (Version <> '') and
            (Version <> '0.0.0.0');
end;

function IsWebView2RuntimeNeeded(): Boolean;
begin
  Result := not (
    HasValidWebView2Version(HKEY_LOCAL_MACHINE, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\' + WebView2Guid) or
    HasValidWebView2Version(HKEY_LOCAL_MACHINE, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\' + WebView2Guid) or
    HasValidWebView2Version(HKEY_CURRENT_USER, 'Software\Microsoft\EdgeUpdate\Clients\' + WebView2Guid)
  );
end;
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  { Gracefully stop any running headless ClipFlow instance on port 3845 before overwriting ClipFlow.exe }
  Exec(
    ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -WindowStyle Hidden -Command "' +
      'try { ' +
        '$h = Invoke-RestMethod -Uri ''http://127.0.0.1:3845/api/health'' -TimeoutSec 2 -ErrorAction Stop; ' +
        'if ($h.app -eq ''clipflow'') { ' +
          'Invoke-RestMethod -Method Post -Uri ''http://127.0.0.1:3845/api/app/shutdown'' -TimeoutSec 2 -ErrorAction SilentlyContinue | Out-Null; ' +
          'if ($h.pid) { ' +
            '$p = Get-Process -Id ([int]$h.pid) -ErrorAction SilentlyContinue; ' +
            'if ($p) { $p.WaitForExit(5000) | Out-Null } ' +
          '} ' +
        '} ' +
      '} catch {}"',
    '',
    SW_HIDE,
    ewWaitUntilTerminated,
    ResultCode
  );
  Result := '';
end;
