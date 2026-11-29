#define Root AddBackslash(SourcePath) + ".."
#define BuildVersion GetStringFileInfo(Root + "\target\release\rustyfin.exe", "ProductVersion")
#if BuildVersion == ""
  #error Build a numbered release of RustyFin before packaging it.
#endif

[Setup]
AppId={{2DC6D607-A7B7-49D8-9E2F-89FE33D6CD47}
AppName=RustyFin
AppVersion={#BuildVersion}
AppPublisher=Duplex4773
AppPublisherURL=https://github.com/Duplex4773/RustyFin
AppSupportURL=https://github.com/Duplex4773/RustyFin/issues
DefaultDirName={userpf}\RustyFin
DefaultGroupName=RustyFin
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
WizardStyle=modern
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\rustyfin.exe
SetupIconFile={#Root}\assets\brand\waterline.ico
SourceDir={#Root}
OutputDir=target\installer
OutputBaseFilename=RustyFin-{#BuildVersion}-windows-x64-setup
VersionInfoVersion={#BuildVersion}.0
VersionInfoTextVersion={#BuildVersion}
VersionInfoProductName=RustyFin
VersionInfoProductVersion={#BuildVersion}.0
VersionInfoProductTextVersion={#BuildVersion}
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "target\release\rustyfin.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\media\rustyfin-media.dll"; DestDir: "{app}\media"; Flags: ignoreversion
Source: "target\release\media\avcodec-62.dll"; DestDir: "{app}\media"; Flags: ignoreversion
Source: "target\release\media\avformat-62.dll"; DestDir: "{app}\media"; Flags: ignoreversion
Source: "target\release\media\avutil-60.dll"; DestDir: "{app}\media"; Flags: ignoreversion
Source: "target\release\media\swresample-6.dll"; DestDir: "{app}\media"; Flags: ignoreversion
Source: "target\release\media\licenses\*.txt"; DestDir: "{app}\media\licenses"; Flags: ignoreversion
Source: "assets\shaders\*"; DestDir: "{app}\shaders"; Flags: ignoreversion
Source: "crates\desktop-ui\assets\fonts\*-LICENSE.txt"; DestDir: "{app}\licenses\fonts"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}\licenses"; DestName: "RustyFin.txt"; Flags: ignoreversion
Source: "installer\licenses\mpv\*"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
Source: "vendor\gpui-windows\LICENSE"; DestDir: "{app}\licenses\gpui-windows"; Flags: ignoreversion
Source: "vendor\gpui-component\LICENSE-APACHE"; DestDir: "{app}\licenses\gpui-component"; Flags: ignoreversion
Source: "vendor\accesskit_windows\LICENSE*"; DestDir: "{app}\licenses\accesskit"; Flags: ignoreversion
; The EXE imports vcruntime. The native backend restricts dependency lookup to its DLL directory and System32.
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}"
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}\media"
Source: "{#CrtDir}\vcruntime140_1.dll"; DestDir: "{app}\media"
Source: "{#CrtDir}\msvcp140.dll"; DestDir: "{app}\media"

[Icons]
Name: "{group}\RustyFin"; Filename: "{app}\rustyfin.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\RustyFin"; Filename: "{app}\rustyfin.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\rustyfin.exe"; Description: "{cm:LaunchProgram,RustyFin}"; Flags: nowait postinstall skipifsilent
