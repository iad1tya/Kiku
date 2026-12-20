#ifndef AppVersion
  #define AppVersion "1.0.6"
#endif
#ifndef AppSource
  #define AppSource "..\..\target\dist"
#endif

[Setup]
AppId={{59DC98EE-A136-40C9-A7BD-EB0CC50E37C2}
AppName=Kiku
AppVersion={#AppVersion}
AppPublisher=iad1tya
AppPublisherURL=https://github.com/iad1tya/Kiku
; quiet.md before 0.2.1 (the app was Quiet.md): an earlier install keeps its folder (UsePreviousAppDir).
DefaultDirName={localappdata}\Programs\Kiku
DisableDirPage=no
DisableProgramGroupPage=yes
DisableWelcomePage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\..\dist\windows
OutputBaseFilename=kiku-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\branding\app-icon.ico
UninstallDisplayIcon={app}\kiku.exe
WizardStyle=modern light
WizardSmallImageFile=wizard-logo.bmp
WizardSmallImageBackColor=$FFFFFF
WizardImageStretch=no
WizardSizePercent=105,105
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
; The quiet command on the user's PATH (task addtopath): running programs hear of it.
ChangesEnvironment=yes
SetupLogging=yes
#ifdef Signed
SignTool=quietmd
SignedUninstaller=yes
SignedUninstallerDir={#AppSource}
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
SelectDirLabel3=Choose an install folder. Your notes are stored separately.
SelectTasksLabel2=Make Kiku easier to reach.
FinishedLabel=Kiku is ready. A calm place for your notes.

[Tasks]
Name: "startmenu"; Description: "Create a Start Menu shortcut"
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "contextmenu"; Description: "Add ""Open with Kiku"" to the folder context menu"
Name: "addtopath"; Description: "Add the kiku-cli command to PATH (for the terminal and AI agents)"

[Files]
Source: "{#AppSource}\kiku.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\kiku-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"
Source: "..\..\THIRD_PARTY.md"; DestDir: "{app}"

; The shortcuts were named Kiku.md before.
[InstallDelete]
Type: files; Name: "{userprograms}\Kiku.md.lnk"; Check: not IsStage
Type: files; Name: "{userdesktop}\Kiku.md.lnk"; Check: not IsStage
Type: files; Name: "{userprograms}\Kiku.lnk"; Tasks: not startmenu; Check: not IsStage

[UninstallDelete]
Type: files; Name: "{app}\registration"
Type: filesandordirs; Name: "{app}\.update-old-*"

[Icons]
Name: "{userprograms}\Kiku"; Filename: "{app}\kiku.exe"; WorkingDir: "{app}"; Tasks: startmenu; Check: not IsStage
Name: "{userdesktop}\Kiku"; Filename: "{app}\kiku.exe"; WorkingDir: "{app}"; Tasks: desktopicon; Check: not IsStage

; "Open with" for Markdown files and folders (not the default app): they are edited in place.
[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Kiku"; Flags: uninsdeletevalue dontcreatekey; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\QuietMd.Markdown"; ValueType: string; ValueName: ""; ValueData: "Markdown"; Flags: uninsdeletekey; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\QuietMd.Markdown\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\kiku.exe,0"; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\QuietMd.Markdown\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\kiku.exe"" ""%1"""; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "QuietMd.Markdown"; ValueData: ""; Flags: uninsdeletevalue; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "QuietMd.Markdown"; ValueData: ""; Flags: uninsdeletevalue; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\Applications\kiku.exe\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""; Flags: uninsdeletekey; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\Applications\kiku.exe\SupportedTypes"; ValueType: string; ValueName: ".markdown"; ValueData: ""; Check: not IsStage
; Folders: "Open with Kiku" in the Explorer's context menu.
Root: HKA; Subkey: "Software\Classes\Directory\shell\QuietMd"; ValueType: string; ValueName: ""; ValueData: "Open with Kiku"; Flags: uninsdeletekey; Tasks: contextmenu; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\Directory\shell\QuietMd"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\kiku.exe,0"; Tasks: contextmenu; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\Directory\shell\QuietMd\command"; ValueType: string; ValueName: ""; ValueData: """{app}\kiku.exe"" ""%1"""; Tasks: contextmenu; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\Directory\shell\QuietMd"; ValueType: none; Flags: deletekey dontcreatekey; Tasks: not contextmenu; Check: not IsStage
; quietmd:// links (`kiku-cli open`): they only navigate, see crates/core/src/app_url.rs.
Root: HKA; Subkey: "Software\Classes\quietmd"; ValueType: string; ValueName: ""; ValueData: "URL:Kiku link"; Flags: uninsdeletekey; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\quietmd"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\quietmd\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\kiku.exe,0"; Check: not IsStage
Root: HKA; Subkey: "Software\Classes\quietmd\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\kiku.exe"" ""%1"""; Check: not IsStage

[Run]
Filename: "{app}\kiku.exe"; Description: "Launch Kiku"; Flags: nowait postinstall skipifsilent; Check: not IsStage
; The in-app updater installs silently with /UPDATE=1 and expects the app back afterwards.
Filename: "{app}\kiku.exe"; Flags: nowait; Check: IsUpdate

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

function IsStage: Boolean;
begin
  Result := ExpandConstant('{param:STAGE|0}') = '1';
end;

// The install folder on the current user's PATH (HKCU\Environment), once however
// often it is installed; taken off again on uninstall, or when the task is unticked.
const EnvKey = 'Environment';

function PathPos(Paths, Dir: String): Integer;
begin
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';');
end;

procedure AddToPath(Dir: String);
var Paths: String;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then Paths := '';
  if PathPos(Paths, Dir) > 0 then exit;
  if (Paths <> '') and (Paths[Length(Paths)] <> ';') then Paths := Paths + ';';
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths + Dir);
end;

procedure RemoveFromPath(Dir: String);
var Paths: String; At: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then exit;
  At := PathPos(Paths, Dir);
  if At = 0 then exit;
  Paths := ';' + Paths + ';';
  Delete(Paths, At, Length(Dir) + 1);
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Copy(Paths, 2, Length(Paths) - 2));
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    if WizardIsTaskSelected('addtopath') then AddToPath(ExpandConstant('{app}')) else RemoveFromPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then RemoveFromPath(ExpandConstant('{app}'));
end;

procedure InitializeWizard;
begin
  WizardForm.Caption := 'Quiet';
end;
