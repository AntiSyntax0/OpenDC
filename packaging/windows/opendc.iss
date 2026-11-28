; The Windows setup. It installs for one user, so that no administrator is
; needed and the game can update itself afterwards.
;
; ISCC /DSource=<the portable package's folder> /DBuild=<number>
;      /DVersion=<x.y.z> /DOutput=<folder> opendc.iss

[Setup]
AppId={{6B0E7C0A-3F6D-4E0B-9B7E-2C1D5A9F4E31}
AppName=OpenDC
AppVersion={#Version}.{#Build}
AppVerName=OpenDC
AppPublisher=OpenDC contributors
AppPublisherURL=https://github.com/AntiSyntax0/OpenDC
VersionInfoVersion={#Version}.{#Build}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\OpenDC
DisableProgramGroupPage=yes
DisableWelcomePage=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Output}
OutputBaseFilename=OpenDC-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
WizardImageFile=..\art\wizard.bmp,..\art\wizard@2x.bmp
WizardSmallImageFile=..\art\wizard-small.bmp,..\art\wizard-small@2x.bmp
SetupIconFile=..\art\opendc.ico
UninstallDisplayIcon={app}\opendc.exe
UninstallDisplayName=OpenDC
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; What an earlier version brought. Mods of the player's own stay.
Type: filesandordirs; Name: "{app}\mods\base"
Type: filesandordirs; Name: "{app}\mods\painted-walls"
Type: filesandordirs; Name: "{app}\mods\town-fair"
Type: filesandordirs; Name: "{app}\previous-version"; Check: KeptByUpdater
Type: filesandordirs; Name: "{app}\.opendc-update"; Check: StagedByUpdater

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{autoprograms}\OpenDC"; Filename: "{app}\opendc.exe"
Name: "{autodesktop}\OpenDC"; Filename: "{app}\opendc.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\opendc.exe"; Description: "{cm:LaunchProgram,OpenDC}"; Flags: nowait postinstall skipifsilent

[Code]
function KeptByUpdater: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\previous-version\previous.toml'));
end;

function StagedByUpdater: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\.opendc-update\.made-by-opendc'));
end;

// The game may have updated itself since it was installed, so what the updater
// made goes too. Saves, settings and other mods are left.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  App: String;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  App := ExpandConstant('{app}');
  if FileExists(App + '\previous-version\previous.toml') then
    DelTree(App + '\previous-version', True, True, True);
  if FileExists(App + '\.opendc-update\.made-by-opendc') then
    DelTree(App + '\.opendc-update', True, True, True);
  DelTree(App + '\mods\base', True, True, True);
  DelTree(App + '\mods\painted-walls', True, True, True);
  DelTree(App + '\mods\town-fair', True, True, True);
end;
