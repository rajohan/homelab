; Built only from the exact, qualified Windows payload. No downloads or elevation.
#define Version "@VERSION@"
#define Engine "@ENGINE@"
#define Desktop "{app}\versions\" + Version + "\mira-computer-desktop.exe"
[Setup]
AppId={{52017324-6EBD-4BE6-A1EC-833EBDB364F7}
AppName=Homelab
AppVersion={#Version}
VersionInfoVersion=@NUMERIC_VERSION@
VersionInfoTextVersion={#Version}
VersionInfoProductTextVersion={#Version}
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
WizardStyle=modern dark hidebevels
WizardBackColor=#121213
WizardImageFile=@MARK@
WizardSmallImageFile=@MARK@
WizardImageBackColor=#121213
WizardSmallImageBackColor=#121213
SetupIconFile=@ICON@
UninstallDisplayIcon={#Desktop}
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

[Messages]
SetupWindowTitle=%1 Setup
WelcomeLabel1=Install [name]
WelcomeLabel2=This installs [name/ver] for your Windows account.%n%nOpen Homelab from the Start menu after installation. Pairing this computer is a separate step.
ClickNext=
WizardSelectTasks=Startup
SelectTasksDesc=Choose how Homelab starts when you sign in to Windows.
SelectTasksLabel2=You can change this later in Settings.
WizardReady=Ready to install
ReadyLabel1=If Homelab is running, exit it from the tray before updating.
FinishedHeadingLabel=Homelab is installed
FinishedLabel=Open Homelab from the Start menu.
ExitSetupMessage=Exit without finishing the installation?

[Tasks]
Name: "startup"; Description: "Start Homelab in the tray and connect when I sign in"; Flags: unchecked

[Files]
#include "@FILES@"

[Icons]
Name: "{app}\Homelab startup"; Filename: "{#Desktop}"; Parameters: "--startup"; WorkingDir: "{app}\versions\{#Version}"
Name: "{userprograms}\Homelab"; Filename: "{#Desktop}"; IconFilename: "{#Desktop}"; WorkingDir: "{app}\versions\{#Version}"
Name: "{userstartup}\Homelab"; Filename: "{#Desktop}"; Parameters: "--startup"; WorkingDir: "{app}\versions\{#Version}"; Tasks: startup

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
  ProgressId, LastProgress: Integer;
  ProgressWindow: HWND;

{ Use the native caption so Windows can apply the same black frame to
  Setup and Uninstall. Older systems keep their own caption colors. }
function DwmSetWindowAttribute(Window: HWND; Attribute: Cardinal;
  var Value: Cardinal; Size: Cardinal): Integer;
  external 'DwmSetWindowAttribute@dwmapi.dll stdcall delayload';

procedure StyleCaption(Window: HWND);
var Ink: Cardinal;
begin
  if HighContrastActive or not IsDarkInstallMode then Exit;
  try
    Ink := $00FAFAFA;
    if DwmSetWindowAttribute(Window, 36, Ink, SizeOf(Ink)) <> 0 then Exit;
    Ink := 0;
    DwmSetWindowAttribute(Window, 35, Ink, SizeOf(Ink));
    DwmSetWindowAttribute(Window, 34, Ink, SizeOf(Ink));
  except
    Log('Using system caption colors.');
  end;
end;

procedure InitializeWizard;
begin
  StyleCaption(WizardForm.Handle);
  if WizardSilent then begin
    ProgressId := StrToIntDef(ExpandConstant('{param:HOMELABPROGRESS|0}'), 0);
    if ProgressId > 0 then
      ProgressWindow := FindWindowByClassName('Homelab.Desktop.Main');
  end;
  LastProgress := -1;
end;

{ Only tell the running Windows app what Setup's own gauge shows. A missing
  or closed window must not prevent manual installs or repairs. }
procedure ReportProgress(Value: Integer);
begin
  if (ProgressWindow = 0) or (Value <= LastProgress) then Exit;
  LastProgress := Value;
  PostMessage(ProgressWindow, $8004, ProgressId, Value);
end;

procedure CurInstallProgressChanged(CurProgress, MaxProgress: Integer);
begin
  if (MaxProgress > 0) and (CurProgress >= 0) and (CurProgress <= MaxProgress) then
    ReportProgress((Int64(CurProgress) * 100) div MaxProgress);
end;

{ Share one logo column and one content column across all standard pages.
  Derive dimensions from the scaled notebook, never the previously resized image. }
procedure PlaceMark(Page: TNewNotebookPage; Image: TBitmapImage);
var Side: Integer;
begin
  Side := Page.Width div 5;
  Image.Parent := Page;
  Image.SetBounds(Page.Width div 20, (Page.Height - Side) div 2, Side, Side);
end;

procedure CenterIntro(Page: TNewNotebookPage; Image: TBitmapImage; Heading, Body: TNewStaticText;
  RestartChoice: Boolean);
var X, W, Y, Gap: Integer;
begin
  PlaceMark(Page, Image);
  X := Page.Width * 3 div 10;
  W := Page.Width - X - Page.Width div 20;
  Heading.Font.Size := 12;
  Heading.Caption := Trim(Heading.Caption);
  Heading.SetBounds(X, Heading.Top, W, 1);
  Body.SetBounds(X, Body.Top, W, 1);
  Body.Caption := Trim(Body.Caption);
  WizardForm.AdjustLabelHeight(Heading);
  WizardForm.AdjustLabelHeight(Body);
  Gap := ScaleY(12);
  Y := (Page.Height - Heading.Height - Gap - Body.Height) div 2;
  if RestartChoice then
    Y := Y - (Gap + WizardForm.YesRadio.Height + WizardForm.NoRadio.Height) div 2;
  if Y < 0 then Y := 0;
  Heading.Top := Y;
  Body.Top := Heading.Top + Heading.Height + Gap;
  if RestartChoice then with WizardForm do begin
    YesRadio.SetBounds(X, Body.Top + Body.Height + Gap, W, YesRadio.Height);
    NoRadio.SetBounds(X, YesRadio.Top + YesRadio.Height, W, NoRadio.Height);
  end;
end;

procedure CenterPage(Page: TNewNotebookPage; Image: TBitmapImage; Panel: TPanel;
  Heading, Description: TNewStaticText; Pages: TNewNotebook; ContentHeight: Integer);
var X, W, Gap, Y: Integer;
begin
  PlaceMark(Page, Image);
  X := Page.Width * 3 div 10;
  W := Page.Width - X - Page.Width div 20;
  Heading.Font.Size := 12;
  Heading.SetBounds(X, ScaleY(6), W, ScaleY(24));
  Description.SetBounds(X, ScaleY(36), W, ScaleY(32));
  Gap := Pages.Top - Panel.Top;
  Y := (Page.Height - Gap - ContentHeight) div 2;
  if ContentHeight = 0 then begin
    { Preparing initially shows only the heading and description. }
    WizardForm.AdjustLabelHeight(Description);
    Y := (Page.Height - Heading.Top - Description.Top - Description.Height) div 2;
  end;
  if (ContentHeight < 0) or (Y < 0) then Y := 0;
  Panel.Top := Y;
  Pages.SetBounds(X, Y + Gap, W, Page.Height - Y - Gap);
end;

procedure InitializeUninstallProgressForm;
begin
  StyleCaption(UninstallProgressForm.Handle);
  with UninstallProgressForm do
    CenterPage(InnerPage, WizardSmallBitmapImage, MainPanel, PageNameLabel,
      PageDescriptionLabel, InnerNotebook, ProgressBar.Top + ProgressBar.Height);
end;

procedure CurPageChanged(CurPageID: Integer);
var I, ContentHeight: Integer; Arg: String;
begin
  with WizardForm do begin
    ContentHeight := -1; { Keep the full page available to unmeasured lists. }
    case CurPageID of
      wpWelcome: CenterIntro(WelcomePage, WizardBitmapImage, WelcomeLabel1, WelcomeLabel2, False);
      wpSelectTasks: ContentHeight := TasksList.Top + ScaleY(24);
      wpReady: begin
        { Startup is the only choice. Show both outcomes without a scrolling memo. }
        ReadyMemo.Visible := False;
        if WizardIsTaskSelected('startup') then
          ReadyLabel.Caption := 'Start in the tray and connect at sign-in.'
        else
          ReadyLabel.Caption := 'Start manually from the Start menu.';
        ReadyLabel.Width := InnerPage.Width * 65 div 100;
        ReadyLabel.Height := 1;
        AdjustLabelHeight(ReadyLabel);
        ContentHeight := ReadyLabel.Top + ReadyLabel.Height;
      end;
      wpPreparing: if not PreparingMemo.Visible then begin
        ContentHeight := 0;
        if PreparingLabel.Visible then
          ContentHeight := PreparingLabel.Top + PreparingLabel.Height;
        if PreparingNoRadio.Visible then
          ContentHeight := PreparingNoRadio.Top + PreparingNoRadio.Height;
      end;
      wpInstalling: ContentHeight := ProgressGauge.Top + ProgressGauge.Height;
      wpFinished: CenterIntro(FinishedPage, WizardBitmapImage2, FinishedHeadingLabel,
        FinishedLabel, YesRadio.Visible);
    end;
    if (CurPageID <> wpWelcome) and (CurPageID <> wpFinished) then
      CenterPage(InnerPage, WizardSmallBitmapImage, MainPanel, PageNameLabel,
        PageDescriptionLabel, InnerNotebook, ContentHeight);
  end;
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

function ReleaseNumber(Value: String): Boolean;
var Index: Integer;
begin
  Result := False;
  if (Length(Value) = 0) or (Length(Value) > 4) then Exit;
  if (Length(Value) > 1) and (Value[1] = '0') then Exit;
  for Index := 1 to Length(Value) do
    if (Value[Index] < '0') or (Value[Index] > '9') then Exit;
  Result := True;
end;

{ Only recognized product directories may be retained or pruned. }
function ReleaseName(Name: String): Boolean;
var Index, Part: Integer; Suffix, Stage: String;
begin
  Result := False;
  if (Length(Name) < 5) or (Length(Name) > 32) then Exit;
  Index := Pos('-', Name);
  if Index > 0 then begin
    Suffix := Copy(Name, Index + 1, Length(Name));
    Name := Copy(Name, 1, Index - 1);
    Stage := '';
    while Length(Suffix) > 0 do begin
      if (Suffix[1] < 'a') or (Suffix[1] > 'z') then Break;
      Stage := Stage + Suffix[1];
      Delete(Suffix, 1, 1);
    end;
    if (Stage <> 'alpha') and (Stage <> 'beta') and (Stage <> 'preview') and (Stage <> 'rc') then Exit;
    if Suffix <> '' then begin
      if Suffix[1] = '.' then Delete(Suffix, 1, 1);
      if not ReleaseNumber(Suffix) then Exit;
    end;
  end;
  for Part := 1 to 2 do begin
    Index := Pos('.', Name);
    if Index = 0 then Exit;
    if not ReleaseNumber(Copy(Name, 1, Index - 1)) then Exit;
    Delete(Name, 1, Index);
  end;
  Result := ReleaseNumber(Name);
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
  ReportProgress(101);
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
