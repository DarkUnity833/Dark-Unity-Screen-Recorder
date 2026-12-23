[Setup]
AppName=Dark Unity Screen Recorder
AppVersion=0.1.0
AppPublisher=Dark Unity
DefaultDirName={autopf}\DarkUnityRecorder
DefaultGroupName=Dark Unity Screen Recorder
OutputDir=dist
OutputBaseFilename=DarkUnityRecorder-Setup-x64
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\dark-unity-screen-recorder.exe
ChangesEnvironment=yes
PrivilegesRequired=lowest

[Files]
Source: "target\release\dark-unity-screen-recorder.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Dark Unity Screen Recorder"; Filename: "{app}\dark-unity-screen-recorder.exe"
Name: "{group}\Удалить Dark Unity Screen Recorder"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Dark Unity Screen Recorder"; Filename: "{app}\dark-unity-screen-recorder.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительно:"
Name: "addtopath"; Description: "Добавить папку приложения в PATH (чтобы ffmpeg находился везде)"; GroupDescription: "Дополнительно:"
Name: "startup"; Description: "Запускать вместе с Windows"; GroupDescription: "Дополнительно:"; Flags: unchecked

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "DarkUnityScreenRecorder"; ValueData: """{app}\dark-unity-screen-recorder.exe"""; Tasks: startup; Flags: uninsdeletevalue

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
var
  PathVal, AppDir: string;
begin
  if (CurStep = ssPostInstall) and IsTaskSelected('addtopath') then
  begin
    AppDir := ExpandConstant('{app}');
    if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', PathVal) then
      PathVal := '';
    if Pos(Lowercase(AppDir), Lowercase(PathVal)) = 0 then
    begin
      if PathVal <> '' then
        PathVal := PathVal + ';' + AppDir
      else
        PathVal := AppDir;
      RegWriteStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', PathVal);
    end;
  end;
end;