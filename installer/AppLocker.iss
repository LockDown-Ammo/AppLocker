; AppLocker installer (Inno Setup 6). Normally built by scripts\build.ps1 (after the Rust binaries and the GUI bundle exist).
; By hand:  iscc /DAppVersion=0.5.0 /DAppVersionNumeric=0.5.0.0 installer\AppLocker.iss

#define AppName "AppLocker"

; Version is injected by scripts\build.ps1 (/DAppVersion=... /DAppVersionNumeric=...).
; The defaults only apply when you compile this file by hand.
#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif
#ifndef AppVersionNumeric
  #define AppVersionNumeric "0.0.0.0"
#endif

[Setup]
AppId={{B5C1E0A4-7A55-4E31-9C0B-2E6D1A6F4A10}
AppName={#AppName}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersionNumeric}
AppPublisher=AppLocker
DefaultDirName={autopf}\AppLocker
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
OutputDir=..\dist
OutputBaseFilename=AppLockerSetup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
UninstallDisplayName={#AppName}

[Files]
Source: "..\target\release\AppLockerGate.exe";     DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\AppLockerBroker.exe";   DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\AppLockerElevator.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\gui\dist\AppLockerGUI\*";              DestDir: "{app}\gui"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\AppLocker"; Filename: "{app}\gui\AppLockerGUI.exe"

[Run]
; data folders + ACLs + on-demand broker service
Filename: "{app}\AppLockerElevator.exe"; Parameters: "init"; Flags: waituntilterminated; StatusMsg: "Registering the AppLocker service..."
; choose the master password (native AppLocker dialog)
Filename: "{app}\AppLockerElevator.exe"; Parameters: "set-password"; Flags: waituntilterminated; StatusMsg: "Choose your AppLocker password..."
; logon verifier: readds missing locks, never weakens anything
Filename: "{sys}\schtasks.exe"; Parameters: "/create /tn ""AppLocker Verify"" /sc onlogon /rl highest /f /tr ""\""{app}\AppLockerElevator.exe\"" verify --repair"""; Flags: runhidden waituntilterminated
Filename: "{app}\gui\AppLockerGUI.exe"; Description: "Open AppLocker"; Flags: nowait postinstall skipifsilent

; Uninstall requires the AppLocker password (when one is set)
; The elevator removes all locks and the service first
[Code]
function InitializeUninstall(): Boolean;
var
  rc: Integer;
begin
  Result := False;
  if Exec(ExpandConstant('{app}\AppLockerElevator.exe'), 'uninstall', '', SW_SHOWNORMAL, ewWaitUntilTerminated, rc) then
    Result := (rc = 0);
  if not Result then
    MsgBox('Uninstall cancelled: wrong password, or AppLocker could not be removed cleanly.', mbError, MB_OK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  rc: Integer;
begin
  if CurUninstallStep = usUninstall then
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/delete /tn "AppLocker Verify" /f', '', SW_HIDE, ewWaitUntilTerminated, rc);
end;
