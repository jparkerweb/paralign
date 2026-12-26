; The Windows installer. Build it with scripts/windows-installer.sh.
; It installs for the current user only, so Windows asks for no administrator password.

#ifndef Version
  #error Pass the version, as in /DVersion=1.2.3
#endif

[Setup]
; Never change AppId: it's how Windows knows a new version replaces the old one, and it must match APP_ID in
; src/update.rs, which finds the installed copy by it.
AppId={{9CD2217F-1E50-49AC-8EDD-257BBA00C24C}
AppName=Paralign
AppVersion={#Version}
AppVerName=Paralign {#Version}
AppPublisher=Justin Parker
AppPublisherURL=https://paralign.equilllabs.com
AppSupportURL=https://github.com/jparkerweb/paralign/issues
AppUpdatesURL=https://github.com/jparkerweb/paralign/releases/latest
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultDirName={autopf}\Paralign
DisableProgramGroupPage=yes
DisableDirPage=auto
SourceDir=..
OutputDir={#OutDir}
OutputBaseFilename=paralign-v{#Version}-windows-x64-setup
SetupIconFile=assets\icon.ico
WizardSmallImageFile=assets\icon.png
WizardStyle=modern dynamic
UninstallDisplayIcon={app}\paralign.exe
UninstallDisplayName=Paralign
Compression=lzma2/max
SolidCompression=yes
ChangesEnvironment=yes
; Running windows may hold unsaved work, so they are never closed. A running paralign.exe is moved aside instead,
; and the windows using it keep going.
CloseApplications=no

[Tasks]
Name: path; Description: "Let me use the paralign command in any terminal"
Name: desktop; Description: "Add a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#BinDir}\paralign.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[UninstallDelete]
Type: files; Name: "{app}\*.old"

[Icons]
Name: "{autoprograms}\Paralign"; Filename: "{app}\paralign.exe"
Name: "{autodesktop}\Paralign"; Filename: "{app}\paralign.exe"; Tasks: desktop

[Run]
Filename: "{app}\paralign.exe"; Description: "Open Paralign"; Flags: nowait postinstall skipifsilent
; An update started from inside Paralign shows no last page to tick, so it asks with /REOPEN=1.
Filename: "{app}\paralign.exe"; Flags: nowait skipifnotsilent; Check: Reopening; BeforeInstall: PutBackBeforeOpening

[Code]
const
  EnvKey = 'Environment';

var
  { Where each program moved aside was, and where it is now, in the same order. }
  MovedFrom, MovedTo: TArrayOfString;
  Finished: Boolean;

{ True when Paralign started this setup and expects to be opened again. }
function Reopening: Boolean;
begin
  Result := ExpandConstant('{param:REOPEN|0}') = '1';
end;

{ The user's PATH without our folder. Everything else keeps its order and spelling. }
function PathWithout(Path, Dir: String): String;
var
  Part: String;
  At: Integer;
begin
  Result := '';
  while Path <> '' do
  begin
    At := Pos(';', Path);
    if At = 0 then At := Length(Path) + 1;
    Part := Copy(Path, 1, At - 1);
    Delete(Path, 1, At);
    if (Part <> '') and (CompareText(RemoveBackslashUnlessRoot(Part), Dir) <> 0) then
    begin
      if Result <> '' then Result := Result + ';';
      Result := Result + Part;
    end;
  end;
end;

procedure SetOnPath(Wanted: Boolean);
var
  Old, New, Dir: String;
begin
  Dir := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Old) then
  begin
    { A PATH that's there but can't be read must not be replaced. }
    if RegValueExists(HKCU, EnvKey, 'Path') then Exit;
    Old := '';
  end;
  if Wanted = (Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Old) + ';') > 0) then Exit;
  New := PathWithout(Old, Dir);
  if Wanted then
  begin
    if New <> '' then New := New + ';';
    New := New + Dir;
  end;
  if New <> Old then RegWriteExpandStringValue(HKCU, EnvKey, 'Path', New);
end;

{ A program that's still running can't be replaced, but it can be renamed. The new one goes in
  its place, and the old file is deleted once setup is done, or by the next update if it's still
  running then. Until setup is done it's the way back, so nothing may delete it earlier. }
function MoveAside(Name: String): String;
var
  Path, Old: String;
  I, Count: Integer;
begin
  Result := '';
  Path := ExpandConstant('{app}\') + Name;
  if not FileExists(Path) then Exit;
  Old := Path + '.old';
  I := 1;
  while FileExists(Old) and not DeleteFile(Old) do
  begin
    Old := Path + '.' + IntToStr(I) + '.old';
    I := I + 1;
  end;
  if RenameFile(Path, Old) then
  begin
    Count := GetArrayLength(MovedFrom);
    SetArrayLength(MovedFrom, Count + 1);
    SetArrayLength(MovedTo, Count + 1);
    MovedFrom[Count] := Path;
    MovedTo[Count] := Old;
  end
  else
    Result := Name + ' is in use and can''t be replaced. Close it, then try again.';
end;

{ Undoes MoveAside, for a setup that didn't finish. }
procedure PutBack;
var
  I: Integer;
begin
  for I := 0 to GetArrayLength(MovedFrom) - 1 do
    if FileExists(MovedTo[I]) then
    begin
      { A new program that was only partly copied, or never used. }
      DeleteFile(MovedFrom[I]);
      if RenameFile(MovedTo[I], MovedFrom[I]) then
        Log('Put back ' + MovedFrom[I])
      else
        Log('Could not put back ' + MovedFrom[I] + ' from ' + MovedTo[I]);
    end;
end;

{ When a program can't be copied, setup offers to skip it and still finishes. That program has no
  new file, so the old one goes back. False if one couldn't. }
function PutBackSkipped: Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 0 to GetArrayLength(MovedFrom) - 1 do
    if FileExists(MovedTo[I]) and not FileExists(MovedFrom[I]) then
    begin
      if RenameFile(MovedTo[I], MovedFrom[I]) then
        Log('Put back ' + MovedFrom[I])
      else
      begin
        Log('Could not put back ' + MovedFrom[I] + ' from ' + MovedTo[I]);
        Result := False;
      end;
    end;
end;

{ [Run] comes before ssPostInstall, so a program that was skipped has to be back by now. }
procedure PutBackBeforeOpening;
begin
  PutBackSkipped;
end;

{ Other Paralign windows may still be open with unsaved work, so nothing asks them to quit.
  The exe they run from is moved aside and they keep going. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := MoveAside('paralign.exe');
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
  begin
    Finished := True;
    { Programs moved aside, now or by an earlier update. One that's still running stays. }
    if PutBackSkipped then DelTree(ExpandConstant('{app}\*.old'), False, True, False);
    SetOnPath(WizardIsTaskSelected('path'));
  end;
end;

{ Runs however setup ends. }
procedure DeinitializeSetup;
var
  App: String;
  Code: Integer;
begin
  if Finished then Exit;
  PutBack;
  { Paralign closed its window to update, so a failed update opens the old copy again. }
  if not Reopening then Exit;
  App := ExpandConstant('{app}\paralign.exe');
  if not FileExists(App) then Exit;
  Log('Opening the old ' + App);
  Exec(App, '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

{ The right-click entries Paralign adds when the person switches them on (src/explorer.rs).
  This script only ever removes them. }
procedure DropKey(Key: String);
begin
  if RegKeyExists(HKCU, Key) then RegDeleteKeyIncludingSubkeys(HKCU, Key);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  if Step = usUninstall then
  begin
    DropKey('Software\Classes\*\shell\Paralign.1.Pick');
    DropKey('Software\Classes\*\shell\Paralign.2.Compare');
    DropKey('Software\Classes\Directory\shell\Paralign.1.Pick');
    DropKey('Software\Classes\Directory\shell\Paralign.2.Compare');
    DropKey('Software\Paralign');
    SetOnPath(False);
  end;
  if (Step = usPostUninstall) and not UninstallSilent then
  begin
    Data := ExpandConstant('{userappdata}\Paralign');
    if DirExists(Data) and
       (MsgBox('Also delete your kept sessions and settings in %APPDATA%\Paralign?' + #13#10#13#10 +
               'Choose No to keep them for next time.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(Data, True, True, True);
  end;
end;
