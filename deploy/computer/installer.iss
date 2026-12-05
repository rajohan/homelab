; Built only from the exact, qualified Windows payload. No downloads or elevation.
#define Version "@VERSION@"
#define Engine "@ENGINE@"
[Setup]
AppId={{52017324-6EBD-4BE6-A1EC-833EBDB364F7}
AppName=Homelab
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=Homelab
AppPublisherURL=https://github.com/rajohan/homelab
DefaultDirName={localappdata}\Programs\Homelab\MiraComputer
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
WizardStyle=modern dark polar
SetupIconFile=@ICON@
UninstallDisplayIcon={app}\versions\{#Version}\mira-computer-desktop.exe
UninstallDisplayName=Homelab
OutputDir=@OUTPUT@
OutputBaseFilename=mira-computer-{#Version}-windows-x64-setup
Compression=lzma2/fast
LZMANumBlockThreads=4
LZMABlockSize=16384
SolidCompression=yes
CloseApplications=no
RestartApplications=no
UninstallLogging=yes
DisableWelcomePage=no
UsePreviousAppDir=no
UsePreviousTasks=no

[Tasks]
Name: "startup"; Description: "Start Homelab in the tray and connect when I sign in"; Flags: unchecked

[Files]
#include "@FILES@"

[Icons]
Name: "{app}\Homelab startup"; Filename: "{app}\versions\{#Version}\mira-computer-desktop.exe"; Parameters: "--startup"; WorkingDir: "{app}\versions\{#Version}"
Name: "{userprograms}\Homelab"; Filename: "{app}\versions\{#Version}\mira-computer-desktop.exe"; WorkingDir: "{app}\versions\{#Version}"
Name: "{userstartup}\Homelab"; Filename: "{app}\versions\{#Version}\mira-computer-desktop.exe"; Parameters: "--startup"; WorkingDir: "{app}\versions\{#Version}"; Tasks: startup

[InstallDelete]
; Remove only the previous installer's named shortcuts when upgrading an existing PC.
Type: files; Name: "{userprograms}\Homelab\Mira.lnk"
Type: dirifempty; Name: "{userprograms}\Homelab"
Type: files; Name: "{userstartup}\Homelab Mira.lnk"
Type: files; Name: "{userstartup}\Homelab.lnk"; Tasks: not startup

[UninstallDelete]
Type: files; Name: "{userstartup}\Homelab.lnk"

[Code]
var
  StartupShown: Boolean;
  Maintenance: THandle;
  RollbackVersion: String;
  ExpectedPaths, ExpectedHashes: TArrayOfString;

procedure CurPageChanged(CurPageID: Integer);
var I: Integer; Arg: String;
begin
  if (CurPageID <> wpSelectTasks) or StartupShown then Exit;
  StartupShown := True;
  { Use the current user's actual shortcut, including changes made in Settings. }
  for I := 1 to ParamCount do begin
    Arg := Uppercase(ParamStr(I));
    if (Pos('/TASKS=', Arg) = 1) or (Pos('/MERGETASKS=', Arg) = 1) or (Pos('/LOADINF=', Arg) = 1) then Exit;
  end;
  if FileExists(ExpandConstant('{userstartup}\Homelab.lnk')) or
     FileExists(ExpandConstant('{userstartup}\Homelab Mira.lnk')) then WizardSelectTasks('startup');
end;

function NativeCreateFile(Name: String; Access, Share: Cardinal; Security: NativeInt;
  Creation, Flags: Cardinal; Template: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';
function NativeCloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function Attributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function DriveType(Root: String): Cardinal;
  external 'GetDriveTypeW@kernel32.dll stdcall';

procedure CheckLocalPath(Name: String);
var Parent: String; Attr: Cardinal;
begin
  Name := RemoveBackslashUnlessRoot(ExpandFileName(Name));
  if (Length(Name) < 3) or (Name[2] <> ':') or (DriveType(Copy(Name, 1, 3)) <> 3) then
    RaiseException('Homelab requires an ordinary local drive.');
  repeat
    Attr := Attributes(Name);
    if (Attr <> $FFFFFFFF) and ((Attr and FILE_ATTRIBUTE_REPARSE_POINT) <> 0) then
      RaiseException('Homelab cannot use linked installation paths.');
    Parent := RemoveBackslashUnlessRoot(ExtractFileDir(Name));
    if CompareText(Parent, Name) = 0 then Break;
    Name := Parent;
  until Length(Name) < 3;
end;

procedure AcquireMaintenance;
var Directory, LockFile: String;
begin
  if Maintenance <> 0 then Exit;
  Directory := ExpandConstant('{localappdata}\Homelab\MiraComputer');
  CheckLocalPath(Directory);
  if not ForceDirectories(Directory) then RaiseException('Could not open Homelab installation state.');
  LockFile := Directory + '\installation.lock';
  CheckLocalPath(LockFile);
  { Exclusive, non-inheritable, OPEN_ALWAYS; runtime readers hold the same file. }
  Maintenance := NativeCreateFile(LockFile, $C0000000, 0, 0, 4, $00200000, 0);
  if Maintenance = THandle(-1) then begin
    Maintenance := 0;
    RaiseException('Exit Homelab from the system tray and stop any Mira command-line clients, then try again.');
  end;
end;

procedure ReleaseMaintenance;
begin
  if Maintenance <> 0 then begin NativeCloseHandle(Maintenance); Maintenance := 0; end;
end;

function IsPackageFile(Name: String; var InventoryIndex: Integer): Boolean;
var Index: Integer; Cache: String;
begin
  Result := True;
  for Index := 0 to GetArrayLength(ExpectedPaths) - 1 do
    if CompareText(Name, ExpectedPaths[Index]) = 0 then begin
      InventoryIndex := Index;
      Exit;
    end;
  InventoryIndex := -1;
  { Windows wrote these caches under the working directory of older helpers. }
  Result := False;
  if CompareText(ExtractFileDir(Name), '%SystemDrive%\ProgramData\Microsoft\Windows\Caches') <> 0 then Exit;
  Cache := ExtractFileName(Name);
  Result := (CompareText(Cache, 'cversions.2.db') = 0)
    or (CompareText(Cache, '{6AF0698E-D558-4F6E-9B3C-3716689AF493}.2.ver0x0000000000000001.db') = 0)
    or (CompareText(Cache, '{DDF571F2-BE98-426D-8288-1A9A39C3FDA2}.2.ver0x0000000000000001.db') = 0);
end;

procedure CheckTree(Directory: String; Relative: String; KnownOnly: Boolean);
var Item: TFindRec; Name: String; Index: Integer;
begin
  CheckLocalPath(Directory);
  if not DirExists(Directory) then Exit;
  if FindFirst(Directory + '\*', Item) then begin
    try
      repeat
        if (Item.Name <> '.') and (Item.Name <> '..') then begin
          Name := Relative + Item.Name;
          if (Item.Attributes and FILE_ATTRIBUTE_REPARSE_POINT) <> 0 then
            RaiseException('Homelab cannot modify linked package files.');
          if (Item.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
            CheckTree(Directory + '\' + Item.Name, Name + '\', KnownOnly)
          else if KnownOnly then begin
            if not IsPackageFile(Name, Index) then
              RaiseException('This version contains unexpected files. Uninstall it before reinstalling.');
            if Index >= 0 then
              if CompareText(GetSHA256OfFile(Directory + '\' + Item.Name), ExpectedHashes[Index]) <> 0 then
                RaiseException('This version has modified files. Uninstall it before reinstalling.');
          end;
        end;
      until not FindNext(Item);
    finally FindClose(Item); end;
  end;
end;

procedure LoadInventory;
begin
#include "@INVENTORY@"
end;

function ReleaseName(Name: String): Boolean;
var Index, Parts, Digits: Integer;
begin
  Result := False; Parts := 1; Digits := 0;
  if (Length(Name) < 5) or (Length(Name) > 32) then Exit;
  for Index := 1 to Length(Name) do
    if (Name[Index] >= '0') and (Name[Index] <= '9') then Inc(Digits)
    else if (Name[Index] = '.') and (Digits > 0) then begin Inc(Parts); Digits := 0; end
    else Exit;
  Result := (Parts = 3) and (Digits > 0);
end;

procedure ReadRollbackVersion;
var Previous: String;
begin
  if RegQueryStringValue(HKCU,
     'Software\Microsoft\Windows\CurrentVersion\Uninstall\{52017324-6EBD-4BE6-A1EC-833EBDB364F7}_is1',
     'DisplayVersion', Previous) and (Previous <> '{#Version}') and ReleaseName(Previous)
  then RollbackVersion := Previous
  else RollbackVersion := GetPreviousData('RollbackVersion', '');
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'RollbackVersion', RollbackVersion);
end;

procedure PrunePackage(Directory, Relative: String);
var Item: TFindRec; Child: String; Index: Integer;
begin
  CheckLocalPath(Directory);
  if FindFirst(Directory + '\*', Item) then begin
    try
      repeat
        if (Item.Name <> '.') and (Item.Name <> '..') and
           ((Item.Attributes and FILE_ATTRIBUTE_REPARSE_POINT) = 0) then begin
          Child := Directory + '\' + Item.Name;
          if (Item.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
            PrunePackage(Child, Relative + Item.Name + '\')
          else if IsPackageFile(Relative + Item.Name, Index) then begin
            CheckLocalPath(Child);
            if not DeleteFile(Child) then Log('A file in an obsolete Homelab release is still in use.');
          end;
        end;
      until not FindNext(Item);
    finally FindClose(Item); end;
  end;
  RemoveDir(Directory); { Preserves directories with unrecognized or in-use files. }
end;

procedure PruneVersions;
var Root, Candidate: String; Item: TFindRec;
begin
  { An unidentified previous install might still be the user's rollback. }
  if not ReleaseName(RollbackVersion) then Exit;
  Root := ExpandConstant('{app}\versions');
  CheckLocalPath(Root);
  if FindFirst(Root + '\*', Item) then begin
    try
      repeat
        if ReleaseName(Item.Name) and (Item.Name <> '{#Version}') and (Item.Name <> RollbackVersion)
          and ((Item.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0)
          and ((Item.Attributes and FILE_ATTRIBUTE_REPARSE_POINT) = 0) then begin
          Candidate := Root + '\' + Item.Name;
          if FileExists(Candidate + '\mira-computer-desktop.exe') and FileExists(Candidate + '\mira-computer.exe')
          then PrunePackage(Candidate, '');
        end;
      until not FindNext(Item);
    finally FindClose(Item); end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  try
    if CompareText(RemoveBackslashUnlessRoot(ExpandFileName(ExpandConstant('{app}'))),
      ExpandConstant('{localappdata}\Programs\Homelab\MiraComputer')) <> 0 then
      RaiseException('Homelab installs only in the current user''s Programs folder.');
    AcquireMaintenance;
    ReadRollbackVersion;
    LoadInventory;
    CheckTree(ExpandConstant('{app}'), '', False);
    CheckTree(ExpandConstant('{app}\versions\{#Version}'), '', True);
    CheckTree(ExpandConstant('{app}\browser-engines\{#Engine}'), 'browser-runtime\', True);
  except
    Result := GetExceptionMessage;
    ReleaseMaintenance;
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := False;
  try
    AcquireMaintenance;
    CheckTree(ExpandConstant('{app}'), '', False);
    Result := True;
  except
    Log(GetExceptionMessage);
    if not UninstallSilent then MsgBox(GetExceptionMessage, mbError, MB_OK);
    ReleaseMaintenance;
  end;
end;

{ The Fixed Version renderer needs both AppContainer identities on Windows 10 and 11.
  Setup also runs for app updates and same-version repairs, including reused engines. }
procedure CurStepChanged(CurStep: TSetupStep);
var EngineDir: String; Code: Integer;
begin
  if CurStep <> ssPostInstall then Exit;
  EngineDir := ExpandConstant('{app}\browser-engines\{#Engine}');
  CheckLocalPath(EngineDir);
  if not Exec(ExpandConstant('{sys}\icacls.exe'),
    '"' + EngineDir + '" /grant *S-1-15-2-1:(OI)(CI)(RX) *S-1-15-2-2:(OI)(CI)(RX)',
    '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    RaiseException('Could not grant the browser renderer access to its installed engine. Run Homelab setup again to repair it.');
  PruneVersions;
end;

procedure DeinitializeSetup;
begin ReleaseMaintenance; end;

procedure DeinitializeUninstall;
begin ReleaseMaintenance; end;
