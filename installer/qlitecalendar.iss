#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#ifndef ExePath
  #define ExePath "..\target\release\qingdian.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{9F6C1B5D-2E8A-4D7E-A9C1-5F2B8E3D4C10}
AppName=QLiteCalendar
AppVersion={#MyAppVersion}
AppVerName=QLiteCalendar {#MyAppVersion}
AppPublisher=yongnetwork
AppPublisherURL=https://github.com/yongnetwork/qlitecalendar
AppSupportURL=https://github.com/yongnetwork/qlitecalendar/issues
AppUpdatesURL=https://github.com/yongnetwork/qlitecalendar/releases
DefaultDirName={autopf}\QLiteCalendar
DefaultGroupName=QLiteCalendar
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\icons\app.ico
UninstallDisplayIcon={app}\qingdian.exe
OutputDir={#OutputDir}
OutputBaseFilename=qlitecalendar-v{#MyAppVersion}-win-x64-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
AppMutex=Local\QingDian.Calendar

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Launch automatically at Windows startup"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; DestName: "qingdian.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\QLiteCalendar"; Filename: "{app}\qingdian.exe"
Name: "{group}\{cm:UninstallProgram,QLiteCalendar}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\QLiteCalendar"; Filename: "{app}\qingdian.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "QingDianCalendar"; ValueData: """{app}\qingdian.exe"" --autostart"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\qingdian.exe"; Description: "{cm:LaunchProgram,QLiteCalendar}"; Flags: nowait postinstall skipifsilent
