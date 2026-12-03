#define Root AddBackslash(SourcePath) + ".."
#define BuildVersion GetStringFileInfo(Root + "\target\release\rustyfin.exe", "ProductVersion")
#if BuildVersion == ""
  #error Build a numbered release of RustyFin before packaging it.
#endif

[Setup]
AppId={{2DC6D607-A7B7-49D8-9E2F-89FE33D6CD47}
AppName=RustyFin
AppVersion={#BuildVersion}
AppPublisher=RustyFin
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
#ifdef RetailInputs
Source: "installer\licenses\mpv\Copyright"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
Source: "installer\licenses\mpv\LICENSE.*"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
Source: "installer\licenses\windows-mpv-source.txt"; DestDir: "{app}\licenses\mpv"; DestName: "SOURCE.txt"; Flags: ignoreversion
Source: "installer\windows-x64-retail-inputs.json"; DestDir: "{app}\licenses"; DestName: "windows-native-provenance.json"; Flags: ignoreversion
#else
Source: "installer\licenses\mpv\*"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
#endif
Source: "vendor\gpui-windows\LICENSE"; DestDir: "{app}\licenses\gpui-windows"; Flags: ignoreversion
Source: "vendor\gpui-component\LICENSE-APACHE"; DestDir: "{app}\licenses\gpui-component"; Flags: ignoreversion
Source: "vendor\accesskit_windows\LICENSE*"; DestDir: "{app}\licenses\accesskit"; Flags: ignoreversion
; The EXE imports vcruntime. The native backend restricts dependency lookup to its DLL directory and System32.
#ifndef SystemCrtMinimum
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}"
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}\media"
Source: "{#CrtDir}\vcruntime140_1.dll"; DestDir: "{app}\media"
Source: "{#CrtDir}\msvcp140.dll"; DestDir: "{app}\media"
#endif

#ifdef SystemCrtMinimum
[InstallDelete]
; Remove runtime copies installed by earlier RustyFin packages on upgrade.
Type: files; Name: "{app}\vcruntime140.dll"
Type: files; Name: "{app}\media\vcruntime140.dll"
Type: files; Name: "{app}\media\vcruntime140_1.dll"
Type: files; Name: "{app}\media\msvcp140.dll"

[Code]
function HasRuntime(const Name: String; const Minimum: Int64): Boolean;
var
  Installed: Int64;
begin
  Result := False;
  if GetPackedVersion(ExpandConstant('{sys}\' + Name), Installed) then
    Result := ComparePackedVersion(Installed, Minimum) >= 0;
end;

function InitializeSetup(): Boolean;
var
  Minimum: Int64;
  RuntimeMessage: String;
begin
  Result := False;
  if StrToVersion('{#SystemCrtMinimum}', Minimum) then
    Result := HasRuntime('vcruntime140.dll', Minimum) and
              HasRuntime('vcruntime140_1.dll', Minimum) and
              HasRuntime('msvcp140.dll', Minimum);
  if not Result then begin
    RuntimeMessage := 'Install the Microsoft Visual C++ Redistributable for x64 (version {#SystemCrtMinimum} or newer), then run RustyFin Setup again.';
    Log(RuntimeMessage);
    SuppressibleMsgBox(RuntimeMessage, mbError, MB_OK, IDOK);
  end;
end;
#endif

[Icons]
Name: "{group}\RustyFin"; Filename: "{app}\rustyfin.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\RustyFin"; Filename: "{app}\rustyfin.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\rustyfin.exe"; Description: "{cm:LaunchProgram,RustyFin}"; Flags: nowait postinstall skipifsilent
