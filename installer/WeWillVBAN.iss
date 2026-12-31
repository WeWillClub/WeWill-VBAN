#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif

#ifndef DistDir
  #define DistDir "..\dist"
#endif

#define AppName "WeWill VBAN"
#define AppPublisher "WeWillClub"
#define AppURL "https://github.com/WeWillClub/WeWill-VBAN"
#define AppExeName "WeWillVBAN.exe"
#define PluginFolderName "com.wewill.vban.sdPlugin"

[Setup]
AppId={{8E5F8A3B-9C4D-4F21-B1A7-6D3E912C4A05}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} v{#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={localappdata}\Programs\WeWill\wewill-vban
AppendDefaultDirName=no
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
OutputDir={#DistDir}
OutputBaseFilename=WeWillVBAN-Setup-v{#AppVersion}
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start WeWill VBAN automatically with Windows (minimized to tray)"; GroupDescription: "Startup:"

[Files]
Source: "{#DistDir}\app\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#DistDir}\plugin\*"; DestDir: "{app}\plugin"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\WeWill\WeWill VBAN"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\WeWill VBAN"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\WeWillVBAN"; ValueType: string; ValueName: "InstallPath"; ValueData: "{app}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WeWillVBAN"; ValueData: """{app}\{#AppExeName}"" --tray"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
var
  AskPluginPage: TInputOptionWizardPage;
  DetectedPluginsPage: TInputOptionWizardPage;
  CustomPluginDirPage: TInputDirWizardPage;
  HasHotSpot: Boolean;
  HasElgato: Boolean;
  HotSpotDir: String;
  ElgatoDir: String;
  HotSpotIdx: Integer;
  ElgatoIdx: Integer;
  CustomOptIdx: Integer;
  PluginInstalledDuringSetup: Boolean;

function NormalizeAndEnforceWeWillDir(RawDir: String): String;
var
  D, LowD: String;
begin
  D := RemoveBackslashUnlessRoot(Trim(RawDir));
  LowD := LowerCase(D);

  if (Length(LowD) >= 19) and (Copy(LowD, Length(LowD) - 18, 19) = '\wewill\wewill-vban') then
    Result := D
  else if (Length(LowD) >= 7) and (Copy(LowD, Length(LowD) - 6, 7) = '\wewill') then
    Result := AddBackslash(D) + 'wewill-vban'
  else if (Length(LowD) >= 12) and (Copy(LowD, Length(LowD) - 11, 12) = '\wewill-vban') then
    Result := AddBackslash(RemoveBackslashUnlessRoot(ExtractFileDir(D))) + 'WeWill\wewill-vban'
  else
    Result := AddBackslash(D) + 'WeWill\wewill-vban';
end;

procedure CustomDirBrowseClick(Sender: TObject);
var
  SelectedDir: String;
begin
  SelectedDir := RemoveBackslashUnlessRoot(Trim(WizardForm.DirEdit.Text));
  if not DirExists(SelectedDir) then
    SelectedDir := RemoveBackslashUnlessRoot(ExtractFileDir(SelectedDir));
  if not DirExists(SelectedDir) then
    SelectedDir := ExpandConstant('{localappdata}\Programs');
  if BrowseForFolder('Select the folder where WeWill\wewill-vban should be installed:', SelectedDir, True) then
  begin
    WizardForm.DirEdit.Text := NormalizeAndEnforceWeWillDir(SelectedDir);
  end;
end;

procedure InitializeWizard;
var
  HotSpotBase, ElgatoBase: String;
begin
  PluginInstalledDuringSetup := False;
  HotSpotIdx := -1;
  ElgatoIdx := -1;
  CustomOptIdx := -1;
  WizardForm.DirBrowseButton.OnClick := @CustomDirBrowseClick;

  HotSpotBase := ExpandConstant('{userappdata}\HotSpot\StreamDock');
  HotSpotDir := HotSpotBase + '\plugins';
  HasHotSpot := DirExists(HotSpotBase) or DirExists(HotSpotDir);

  ElgatoBase := ExpandConstant('{userappdata}\Elgato\StreamDeck');
  ElgatoDir := ElgatoBase + '\Plugins';
  HasElgato := DirExists(ElgatoBase) or DirExists(ElgatoDir) or DirExists('C:\Program Files\Elgato\StreamDeck');

  AskPluginPage := CreateInputOptionPage(
    wpSelectDir,
    'Stream Deck / StreamDock Plugin',
    'Do you have Stream Deck or StreamDock on this PC?',
    'WeWill VBAN includes a companion plugin with live OBS-style volume meters, mute toggles, navigator knobs, and active window audio capture. You can also install it later from Settings.',
    True,
    False
  );
  AskPluginPage.Add('Yes — install the WeWill VBAN plugin for my Stream Deck / StreamDock');
  AskPluginPage.Add('No — skip plugin installation for now');
  if HasHotSpot or HasElgato then
    AskPluginPage.SelectedValueIndex := 0
  else
    AskPluginPage.SelectedValueIndex := 1;

  DetectedPluginsPage := CreateInputOptionPage(
    AskPluginPage.ID,
    'Choose Stream Deck Software',
    'Select where to install the WeWill VBAN plugin',
    'The following Stream Deck / StreamDock installations were detected on this PC:',
    False,
    False
  );

  if HasHotSpot then
  begin
    HotSpotIdx := DetectedPluginsPage.Add('HotSpot / Redragon StreamDock (' + HotSpotDir + ')');
    DetectedPluginsPage.Values[HotSpotIdx] := True;
  end;

  if HasElgato then
  begin
    ElgatoIdx := DetectedPluginsPage.Add('Elgato Stream Deck (' + ElgatoDir + ')');
    DetectedPluginsPage.Values[ElgatoIdx] := True;
  end;

  CustomOptIdx := DetectedPluginsPage.Add('Also install to another / custom plugins folder...');
  DetectedPluginsPage.Values[CustomOptIdx] := False;

  CustomPluginDirPage := CreateInputDirPage(
    DetectedPluginsPage.ID,
    'Stream Deck Plugins Folder',
    'Enter or browse to your Stream Deck / StreamDock plugins folder',
    'We could not locate a Stream Deck or StreamDock plugins folder automatically on this PC. Please select or enter the path to your software''s "plugins" folder below (leave blank to skip).',
    False,
    ''
  );
  CustomPluginDirPage.Add('Plugins folder path:');
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;

  if PageID = DetectedPluginsPage.ID then
  begin
    Result := (AskPluginPage.SelectedValueIndex <> 0) or (not HasHotSpot and not HasElgato);
  end
  else if PageID = CustomPluginDirPage.ID then
  begin
    if AskPluginPage.SelectedValueIndex <> 0 then
      Result := True
    else if (HasHotSpot or HasElgato) then
      Result := not ((CustomOptIdx >= 0) and DetectedPluginsPage.Values[CustomOptIdx])
    else
      Result := False; // Neither detected: show manual path page!
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  EnforcedDir, CustomPath: String;
begin
  Result := True;

  if CurPageID = wpSelectDir then
  begin
    EnforcedDir := NormalizeAndEnforceWeWillDir(WizardForm.DirEdit.Text);
    if CompareText(RemoveBackslashUnlessRoot(WizardForm.DirEdit.Text), EnforcedDir) <> 0 then
    begin
      WizardForm.DirEdit.Text := EnforcedDir;
    end;
  end
  else if CurPageID = CustomPluginDirPage.ID then
  begin
    CustomPath := Trim(CustomPluginDirPage.Values[0]);
    if (CustomPath <> '') and (not DirExists(CustomPath)) then
    begin
      if MsgBox('The folder "' + CustomPath + '" does not exist yet. Create it and install the plugin there?', mbConfirmation, MB_YESNO) <> IDYES then
        Result := False;
    end;
  end;
end;

procedure CopyPluginToFolder(BasePluginsDir: String; var SavedDirs: String);
var
  CleanDir, TargetDir, SrcDir, Params: String;
  ResultCode: Integer;
begin
  CleanDir := RemoveBackslashUnlessRoot(Trim(BasePluginsDir));
  if CleanDir = '' then Exit;

  if CompareText(ExtractFileName(CleanDir), '{#PluginFolderName}') = 0 then
    TargetDir := CleanDir
  else
    TargetDir := CleanDir + '\{#PluginFolderName}';

  SrcDir := ExpandConstant('{app}\plugin');
  if not DirExists(SrcDir) then Exit;

  Exec(ExpandConstant('{cmd}'), '/C taskkill /F /IM WeWillVbanPlugin.exe >nul 2>&1', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  ForceDirectories(TargetDir);

  Params := '/C xcopy "' + SrcDir + '\*" "' + TargetDir + '\" /E /I /Y /Q >nul';
  if Exec(ExpandConstant('{cmd}'), Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0) then
  begin
    PluginInstalledDuringSetup := True;
    if SavedDirs <> '' then SavedDirs := SavedDirs + ';';
    SavedDirs := SavedDirs + TargetDir;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  SavedDirs, CustomPath: String;
begin
  if CurStep = ssPostInstall then
  begin
    SavedDirs := '';
    if AskPluginPage.SelectedValueIndex = 0 then
    begin
      if (HotSpotIdx >= 0) and DetectedPluginsPage.Values[HotSpotIdx] then
        CopyPluginToFolder(HotSpotDir, SavedDirs);

      if (ElgatoIdx >= 0) and DetectedPluginsPage.Values[ElgatoIdx] then
        CopyPluginToFolder(ElgatoDir, SavedDirs);

      CustomPath := Trim(CustomPluginDirPage.Values[0]);
      if (CustomPath <> '') and ((not HasHotSpot and not HasElgato) or ((CustomOptIdx >= 0) and DetectedPluginsPage.Values[CustomOptIdx])) then
        CopyPluginToFolder(CustomPath, SavedDirs);
    end;

    if SavedDirs <> '' then
      RegWriteStringValue(HKEY_CURRENT_USER, 'Software\WeWillVBAN', 'InstalledPluginDirs', SavedDirs);
  end;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  S: String;
begin
  S := '';
  if MemoDirInfo <> '' then S := S + MemoDirInfo + NewLine + NewLine;
  if MemoTasksInfo <> '' then S := S + MemoTasksInfo + NewLine + NewLine;

  S := S + 'Stream Deck Plugin:' + NewLine;
  if AskPluginPage.SelectedValueIndex <> 0 then
    S := S + Space + 'Skip (can be installed later from Settings)' + NewLine
  else
  begin
    if (HotSpotIdx >= 0) and DetectedPluginsPage.Values[HotSpotIdx] then
      S := S + Space + 'HotSpot / Redragon StreamDock: ' + HotSpotDir + NewLine;
    if (ElgatoIdx >= 0) and DetectedPluginsPage.Values[ElgatoIdx] then
      S := S + Space + 'Elgato Stream Deck: ' + ElgatoDir + NewLine;
    if (Trim(CustomPluginDirPage.Values[0]) <> '') and
       ((not HasHotSpot and not HasElgato) or ((CustomOptIdx >= 0) and DetectedPluginsPage.Values[CustomOptIdx])) then
      S := S + Space + 'Custom folder: ' + Trim(CustomPluginDirPage.Values[0]) + NewLine;
  end;
  Result := S;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  SavedDirs, OneDir: String;
  P, ResultCode: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    if RegQueryStringValue(HKEY_CURRENT_USER, 'Software\WeWillVBAN', 'InstalledPluginDirs', SavedDirs) and (SavedDirs <> '') then
    begin
      if MsgBox('Do you also want to remove the installed WeWill VBAN Stream Deck / StreamDock plugin files?', mbConfirmation, MB_YESNO) = IDYES then
      begin
        Exec(ExpandConstant('{cmd}'), '/C taskkill /F /IM WeWillVbanPlugin.exe >nul 2>&1', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
        while SavedDirs <> '' do
        begin
          P := Pos(';', SavedDirs);
          if P > 0 then
          begin
            OneDir := Copy(SavedDirs, 1, P - 1);
            Delete(SavedDirs, 1, P);
          end
          else
          begin
            OneDir := SavedDirs;
            SavedDirs := '';
          end;
          OneDir := Trim(OneDir);
          if (OneDir <> '') and DirExists(OneDir) and (Pos('com.wewill.vban.sdplugin', LowerCase(OneDir)) > 0) then
            DelTree(OneDir, True, True, True);
        end;
      end;
    end;
  end;
end;
