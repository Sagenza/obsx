; Inno Setup 6 — per-user obsx installer, no administrator rights required.
; Build from the repository root:
;   ISCC.exe /DMyAppVersion=0.2.0 /DSourceDir=. installer/windows/obsx.iss

#define MyAppName "obsx"
#ifndef MyAppVersion
  #define MyAppVersion "0.2.0"
#endif
#ifndef SourceDir
  #define SourceDir "."
#endif

[Setup]
AppId={{4B5C9C52-24F3-4A3C-9559-0B5C00000001}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=Savely
AppPublisherURL=https://github.com/Sagenza/obsx
AppSupportURL=https://github.com/Sagenza/obsx/issues
AppUpdatesURL=https://github.com/Sagenza/obsx/releases/latest
DefaultDirName={localappdata}\Programs\obsx
DefaultGroupName=obsx
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#SourceDir}\dist
OutputBaseFilename=obsx-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes
UninstallDisplayIcon={app}\obsx.exe
LicenseFile={#SourceDir}\LICENSE

[Tasks]
Name: "envPath"; Description: "Add obsx to the current user's PATH"; GroupDescription: "Additional tasks:"; Flags: checkedonce

[Files]
Source: "{#SourceDir}\target\release\obsx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#SourceDir}\README.ru.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#SourceDir}\docs\AI_INSTALLATION.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: envPath; Check: NeedsAddPath(ExpandConstant('{app}')); Flags: preservestringtype

[Code]
function NormalizePath(const Value: string): string;
begin
  Result := Lowercase(Trim(Value));
  while (Length(Result) > 3) and
    ((Result[Length(Result)] = '\') or (Result[Length(Result)] = '/')) do
    Delete(Result, Length(Result), 1);
end;

function NeedsAddPath(const Directory: string): Boolean;
var
  PathValue: string;
  Entries: TStringList;
  I: Integer;
begin
  Result := True;
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', PathValue) then
    Exit;

  Entries := TStringList.Create;
  try
    Entries.Delimiter := ';';
    Entries.StrictDelimiter := True;
    Entries.DelimitedText := PathValue;
    for I := 0 to Entries.Count - 1 do
      if CompareText(NormalizePath(Entries[I]), NormalizePath(Directory)) = 0 then
      begin
        Result := False;
        Exit;
      end;
  finally
    Entries.Free;
  end;
end;

procedure RemoveFromPath(const Directory: string);
var
  PathValue, NewPath: string;
  Entries: TStringList;
  I: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', PathValue) then
    Exit;

  Entries := TStringList.Create;
  try
    Entries.Delimiter := ';';
    Entries.StrictDelimiter := True;
    Entries.DelimitedText := PathValue;
    NewPath := '';
    for I := 0 to Entries.Count - 1 do
      if (Trim(Entries[I]) <> '') and
        (CompareText(NormalizePath(Entries[I]), NormalizePath(Directory)) <> 0) then
      begin
        if NewPath <> '' then
          NewPath := NewPath + ';';
        NewPath := NewPath + Entries[I];
      end;

    if NewPath <> PathValue then
      RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', NewPath);
  finally
    Entries.Free;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
