; Builds the installer from target\release\mem-treemap.exe:
;   iscc installer\mem-treemap.iss

#define VersionFile FileOpen("..\VERSION")
#define AppVersion Trim(FileRead(VersionFile))
#expr FileClose(VersionFile)
#ifndef ExeDir
  #define ExeDir "..\target\release"
#endif

[Setup]
; Identifies the app to later versions and the uninstaller. Never change it.
AppId={{8C0B1A5E-6F0D-4B7C-9A43-2D7E51C8F3B6}
AppName=Memory Treemap
AppVersion={#AppVersion}
AppVerName=Memory Treemap {#AppVersion}
AppPublisher=Webprofusion
AppPublisherURL=https://github.com/webprofusion/process-treemap
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\Memory Treemap
DisableProgramGroupPage=yes
; Installs for the current user, or for everyone if they choose to.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 version 1703, the first with icuuc.dll, which GPUI needs.
MinVersion=10.0.15063
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\mem-treemap.exe
OutputDir=..\dist
OutputBaseFilename=mem-treemap-{#AppVersion}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#ExeDir}\mem-treemap.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Memory Treemap"; Filename: "{app}\mem-treemap.exe"
Name: "{autodesktop}\Memory Treemap"; Filename: "{app}\mem-treemap.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\mem-treemap.exe"; Description: "{cm:LaunchProgram,Memory Treemap}"; Flags: nowait postinstall skipifsilent
