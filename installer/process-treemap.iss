; Builds the installer from target\release\process-treemap.exe and the notices that
; notices\generate.ps1 puts in dist:
;   iscc installer\process-treemap.iss

#define VersionFile FileOpen("..\VERSION")
#define AppVersion Trim(FileRead(VersionFile))
#expr FileClose(VersionFile)
#ifndef ExeDir
  #define ExeDir "..\target\release"
#endif

[Setup]
; Identifies the app to later versions and the uninstaller. Never change it.
AppId={{8C0B1A5E-6F0D-4B7C-9A43-2D7E51C8F3B6}
AppName=Process Treemap
AppVersion={#AppVersion}
AppVerName=Process Treemap {#AppVersion}
AppPublisher=Webprofusion
AppPublisherURL=https://github.com/webprofusion/process-treemap
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\Process Treemap
DisableProgramGroupPage=yes
; Installs for the current user, or for everyone if they choose to.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 version 1703, the first with icuuc.dll, which GPUI needs.
MinVersion=10.0.15063
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\process-treemap.exe
OutputDir=..\dist
OutputBaseFilename=process-treemap-{#AppVersion}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#ExeDir}\process-treemap.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\dist\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\RUST-NOTICES.html"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Version 0.1.0 was called Memory Treemap.
Type: files; Name: "{app}\mem-treemap.exe"
Type: files; Name: "{autoprograms}\Memory Treemap.lnk"
Type: files; Name: "{autodesktop}\Memory Treemap.lnk"

[Icons]
Name: "{autoprograms}\Process Treemap"; Filename: "{app}\process-treemap.exe"
Name: "{autodesktop}\Process Treemap"; Filename: "{app}\process-treemap.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\process-treemap.exe"; Description: "{cm:LaunchProgram,Process Treemap}"; Flags: nowait postinstall skipifsilent
