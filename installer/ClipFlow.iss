; ClipFlow Lightweight Per-User Windows Installer (Inno Setup 6)
; Zero UAC elevation required; installs to %LOCALAPPDATA%\Programs\ClipFlow
; Preserves full compatibility with ClipFlow's Ed25519 signed auto-updater.

#ifndef AppVersion
  #define AppVersion "2.5.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\backend\target\release\clipflow.exe"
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
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=ClipFlow-Setup-v{#AppVersion}
SetupIconFile=..\backend\assets\clipflow.ico
UninstallDisplayIcon={app}\ClipFlow.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "ClipFlow.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\ClipFlow"; Filename: "{app}\ClipFlow.exe"
Name: "{autodesktop}\ClipFlow"; Filename: "{app}\ClipFlow.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ClipFlow.exe"; Description: "{cm:LaunchProgram,ClipFlow}"; Flags: nowait postinstall skipifsilent
