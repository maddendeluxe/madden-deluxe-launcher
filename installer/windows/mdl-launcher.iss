; =============================================================================
; Madden 09 Deluxe Launcher, Windows installer
;
; ONE JOB: put the launcher's files on the disk and make shortcuts.
;
; Everything a player has to decide happens in the launcher's own setup: the
; disc image, the BIOS, the controller, PenguinScreen2 and the texture pack.
; Nothing here runs a patcher, downloads game files or touches saves, because
; none of that can be undone if it goes wrong partway through a wizard.
;
; -----------------------------------------------------------------------------
; WHERE THINGS GO, AND WHY SAVES ARE SAFE
; -----------------------------------------------------------------------------
;
; The launcher keeps its data in {userappdata}\Madden Deluxe Launcher (plus
; " Beta" for the beta channel): mdl_core's PRODUCT plus the channel suffix.
; The program installs into the `app` subfolder INSIDE that data root, so a
; player has one folder. The uninstaller removes what it installed under
; `app` and nothing beside it, so it cannot reach memory cards, the game
; library or settings. InstallDirIsSafe below allows exactly that one
; subfolder under a data root and refuses every other folder inside one.
;
; UsePreviousAppDir is set to no: with it, an upgrade would put {app} wherever
; an earlier install recorded, even inside the data root itself.
; The launcher's own update therefore passes /DIR= the folder it runs from
; (launcher_update.rs, windows_installer_args), so a launcher installed in a
; folder the player chose is updated there.
;
; There is no [UninstallDelete] section. Inno removes what it installed and
; nothing else.
;
; -----------------------------------------------------------------------------
; BUILDING
; -----------------------------------------------------------------------------
;
;   ISCC.exe mdl-launcher.iss /DAppVersion=1.2.3 /DPayload="C:\path\to\payload"
;
; build.ps1 stages the payload and runs this. The payload folder is whatever
; should land in {app}.
; =============================================================================

#define AppPublisher   "Madden 09 Deluxe"
#define AppURL         "https://github.com/maddendeluxe/madden09deluxe"
#define LauncherExe    "mdl-launcher.exe"

; The channel. "stable" is what players get. "beta" installs SIDE BY SIDE
; with its own AppId, name and folder, and through the `channel` marker the
; build script lays in the payload, its own data root inside the launcher.
; Nothing a beta writes lands where the stable launcher reads, and
; uninstalling it removes only itself.
;
; The AppIds are the Madden launcher's own. They must never be another
; product's: Inno treats an install under the same AppId as an earlier
; version of this one.
#ifndef Channel
  #define Channel "stable"
#endif
#if Channel == "beta"
  #define AppId   "{{3E7B2C91-6D4A-4F58-9B0E-1A2C5D8F7E63}"
  #define AppName "Madden 09 Deluxe Beta"
  #define DataDir "Madden Deluxe Launcher Beta"
#elif Channel == "stable"
  #define AppId   "{{9A41D6E2-0C7B-4B3F-8E25-6F1D3A9C4B70}"
  #define AppName "Madden 09 Deluxe"
  #define DataDir "Madden Deluxe Launcher"
#else
  #error Channel must be "stable" or "beta"
#endif

#ifndef AppVersion
  #error Pass the launcher's version: /DAppVersion=1.2.3
#endif
#ifndef Payload
  #define Payload "..\..\target\installer-payload"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppUpdatesURL={#AppURL}

; Program files, inside the data root. See the notes at the top.
DefaultDirName={userappdata}\{#DataDir}\app
DefaultGroupName={#AppName}

UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no

; No elevation. The launcher writes only under the player's own profile, and an
; installer that asks for administrator rights it does not need trains people to
; grant them.
PrivilegesRequired=lowest

; The folder page stays: someone with a small system drive needs to be able to
; put the program elsewhere.
DisableDirPage=no
DisableProgramGroupPage=yes
DisableReadyPage=no

OutputDir={#OutDir}
; No spaces: the file is attached to a GitHub release under this name, GitHub
; turns spaces into dots, and the launcher's self-update looks for
; Madden-09-Deluxe-Launcher-Setup-<version>.exe (launcher_update.rs).
OutputBaseFilename={#StringChange(AppName, " ", "-")}-Launcher-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

SetupIconFile=..\..\crates\mdl-ui\icons\icon.ico
DisableWelcomePage=no

; Never ask for a restart. Inno defaults RestartIfNeededByRun to yes, and the
; WebView2 bootstrapper can return 3010 (reboot required) when the runtime
; works the moment it is installed.
RestartIfNeededByRun=no
AlwaysRestart=no
ArchitecturesInstallIn64BitMode=x64
MinVersion=10.0.17763

UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#LauncherExe}

; The before page tells a player what they need before installing (their own
; Madden NFL 09 disc image and BIOS); the after page says what happens next.
InfoBeforeFile=text\README.txt
InfoAfterFile=text\READMEAFTER.txt

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
; The launcher on the desktop, ticked by default: it is the way in.
Name: "desktopicon"; Description: "Desktop shortcut to the launcher"; \
  GroupDescription: "{cm:AdditionalIcons}"

; Two extras, off unless asked for. Both run the LAUNCHER with a switch,
; never the emulator: a shortcut that went straight to PenguinScreen2 would
; skip the launcher's checks and settings.
Name: "gameicon"; Description: "Desktop shortcut that starts the game straight away"; \
  GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "foldericon"; Description: "Desktop shortcut to the folder the game is installed in"; \
  GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Everything staged in the payload folder, recursively: the launcher, mdlctl,
; SDL3, the WebView2 loader, xdelta3 and the licences (the launcher's own GPL
; licence included).
Source: "{#Payload}\*"; DestDir: "{app}"; \
  Flags: ignoreversion recursesubdirs createallsubdirs

#ifdef Redist
; The WebView2 runtime, which draws the launcher's window. Windows 11 and an
; updated Windows 10 already have it; a fresh image does not, and the failure
; without it is a window that opens blank. The bootstrapper is Microsoft's
; own, checked by its signature at build time. It is started at the START of
; installation and waited for at the end (see CurStepChanged), so the download
; runs alongside the copy. dontcopy: a machine that already has WebView2 never
; writes it to disk.
#ifndef WebView2File
  #define WebView2File "MicrosoftEdgeWebView2Setup.exe"
#endif
[Files]
Source: "{#Redist}\{#WebView2File}"; Flags: dontcopy
#endif

[Icons]
; The Start menu gets all of them; the desktop gets what was ticked.
Name: "{group}\{#AppName}"; Filename: "{app}\{#LauncherExe}"
Name: "{group}\Play {#AppName}"; Filename: "{app}\{#LauncherExe}"; \
  Parameters: "--play"; Comment: "Start the game without opening the launcher"
Name: "{group}\{#AppName} files"; Filename: "{app}\{#LauncherExe}"; \
  Parameters: "--folder"; Comment: "Open the folder the game is installed in"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
; And one in the install folder itself, so a player who goes looking for
; the program finds the way out beside it.
Name: "{app}\Uninstall {#AppName}"; Filename: "{uninstallexe}"

Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#LauncherExe}"; \
  Tasks: desktopicon
Name: "{userdesktop}\Play {#AppName}"; Filename: "{app}\{#LauncherExe}"; \
  Parameters: "--play"; Comment: "Start the game without opening the launcher"; \
  Tasks: gameicon
Name: "{userdesktop}\{#AppName} files"; Filename: "{app}\{#LauncherExe}"; \
  Parameters: "--folder"; Comment: "Open the folder the game is installed in"; \
  Tasks: foldericon

[Registry]
; The launcher's link scheme, maddendeluxe://. Opening a link starts this
; launcher, which opens its window. Per user (HKCU), so no elevation. One key
; for both channels: the last install wins it, and only the stable uninstall
; removes it, so removing a beta never breaks the stable launcher's links.
#if Channel == "stable"
Root: HKCU; Subkey: "Software\Classes\maddendeluxe"; ValueType: string; ValueName: ""; ValueData: "URL:Madden Deluxe link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\maddendeluxe"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\maddendeluxe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LauncherExe}"",0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\maddendeluxe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LauncherExe}"" ""%1"""; Flags: uninsdeletekey
#else
Root: HKCU; Subkey: "Software\Classes\maddendeluxe"; ValueType: string; ValueName: ""; ValueData: "URL:Madden Deluxe link"
Root: HKCU; Subkey: "Software\Classes\maddendeluxe"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\maddendeluxe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LauncherExe}"",0"
Root: HKCU; Subkey: "Software\Classes\maddendeluxe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LauncherExe}"" ""%1"""
#endif

[Run]
; Named in full on the Finish page: what opens is the launcher, not the game.
Filename: "{app}\{#LauncherExe}"; Description: "{cm:LaunchProgram,{#AppName} Launcher}"; \
  Flags: nowait postinstall skipifsilent

; The self-update relaunch (mdl-core launcher_update). The launcher downloads a
; checked installer, starts it with /SILENT /RELAUNCH=1 and exits so its files
; can be replaced. The entry above is skipped when silent, so without this one
; the launcher would not come back after updating. Gated on the parameter so a
; plain silent install does not start the launcher.
Filename: "{app}\{#LauncherExe}"; Flags: nowait; Check: RelaunchRequested

[Code]

// NOTE ON COMMENT STYLE: these are // line comments, not Pascal brace blocks.
// An Inno constant written inside a brace comment closes that comment at its
// own closing brace.

// The `app` subfolder of this channel's data root is the one safe install
// folder under a data root. The data root itself, and any other folder inside
// either channel's data root, is refused: the uninstaller could otherwise
// reach the player's saves.
function InstallDirIsSafe(Dir: String): Boolean;
var
  Normalized, Own: String;
  Roots: array[0..1] of String;
  I: Integer;
begin
  Normalized := Lowercase(RemoveBackslashUnlessRoot(ExpandFileName(Dir)));
  Own := Lowercase(ExpandConstant('{userappdata}\{#DataDir}\app'));
  if Normalized = Own then
  begin
    Result := True;
    exit;
  end;
  Roots[0] := Lowercase(ExpandConstant('{userappdata}\Madden Deluxe Launcher'));
  Roots[1] := Lowercase(ExpandConstant('{userappdata}\Madden Deluxe Launcher Beta'));
  Result := True;
  for I := 0 to 1 do
    if Pos(Roots[I] + '\', Normalized + '\') = 1 then
      Result := False;
end;

function UnsafeInstallDirMessage(): String;
begin
  Result := 'That folder holds Madden 09 Deluxe saves or settings.'
    + #13#10#13#10
    + 'Choose a separate folder for the program, such as the default `app` '
    + 'folder. Your existing files have not been changed.';
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = wpSelectDir then
  begin
    if not InstallDirIsSafe(WizardDirValue) then
    begin
      if not WizardSilent then
        MsgBox(UnsafeInstallDirMessage(), mbError, MB_OK);
      Result := False;
    end;
  end;
end;

// Checked again at the write boundary, whatever pages were shown.
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not InstallDirIsSafe(ExpandConstant('{app}')) then
    Result := UnsafeInstallDirMessage();
end;

// WebView2 draws the launcher's window. Checked so a missing runtime is named
// instead of leaving someone looking at an empty window.
function WebView2Present(): Boolean;
var
  Version: String;
begin
  Result :=
    RegQueryStringValue(HKLM,
      'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\'
      + '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)
    or RegQueryStringValue(HKCU,
      'SOFTWARE\Microsoft\EdgeUpdate\Clients\'
      + '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version);
end;

#ifdef Redist
// Started when installation begins, waited for when it ends. The wait polls
// the same registry check: what matters is whether the runtime is there.
var
  WebView2Started: Boolean;

procedure StartWebView2;
var
  Code: Integer;
begin
  WebView2Started := False;
  if WebView2Present() then
    Exit;
  ExtractTemporaryFile('{#WebView2File}');
  WebView2Started := Exec(
    ExpandConstant('{tmp}\{#WebView2File}'),
    '/silent /install', '', SW_HIDE, ewNoWait, Code);
end;

procedure WaitForWebView2;
var
  Waited: Integer;
begin
  if not WebView2Started then
    Exit;
  // Five minutes, then carry on: the launcher without WebView2 is fixable by
  // installing the runtime later.
  Waited := 0;
  while (Waited < 300000) and not WebView2Present() do
  begin
    WizardForm.StatusLabel.Caption := 'Installing Microsoft Edge WebView2';
    Sleep(500);
    Waited := Waited + 500;
    if Waited mod 2000 = 0 then
      WizardForm.Refresh();
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    StartWebView2;
  if CurStep = ssPostInstall then
    WaitForWebView2;
end;
#endif

// /RELAUNCH=1 on the command line: the launcher's self-update started this
// install and wants the new launcher started at the end. Defaults to 0, so a
// person double-clicking Setup answers no.
function RelaunchRequested(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
#ifndef Redist
  if not WebView2Present() then
  begin
    if MsgBox(
      'The Microsoft Edge WebView2 runtime was not found. The launcher uses it '
      + 'to draw its window, and without it the window opens blank.'
      + #13#10#13#10
      + 'Install anyway? WebView2 can be added afterwards and the launcher will '
      + 'then start normally.',
      mbConfirmation, MB_YESNO) = IDNO then
      Result := False;
  end;
#endif
end;
