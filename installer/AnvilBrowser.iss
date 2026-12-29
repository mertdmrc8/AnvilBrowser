; AnvilBrowser Windows Kurulum Betiği (Inno Setup 6)
; Varsayılan kurulum yeri: C:\Program Files\AnvilBrowser (kullanıcı değiştirebilir)

#ifndef MyAppVersion
  #define MyAppVersion "0.2.1"
#endif

#define MyAppName "AnvilBrowser"
#define MyAppPublisher "mertdmrc8"
#define MyAppURL "https://github.com/mertdmrc8/AnvilBrowser"
#define MyAppExeName "AnvilBrowser.exe"

[Setup]
AppId={{BC62C329-58B9-4CF7-8D80-063DE8A24C3E}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
; Varsayılan olarak 64-bit Program Files altında kurar, kullanıcı kurulum yolunu seçebilir
DefaultDirName={autopf}\{#MyAppName}
DisableDirPage=no
UsePreviousAppDir=yes
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=AnvilBrowser-Setup-v{#MyAppVersion}
SetupIconFile=anvilbrowser.ico
UninstallDisplayIcon={app}\anvilbrowser.ico
UninstallDisplayName={#MyAppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ShortcutsGroup=Shortcuts:
turkish.ShortcutsGroup=Kısayollar:
DesktopIconDesc=Create a desktop shortcut
turkish.DesktopIconDesc=Masaüstünde kısayol oluştur
StartMenuIconDesc=Create a Start Menu shortcut
turkish.StartMenuIconDesc=Başlat Menüsünde kısayol oluştur
UninstallName=Uninstall {#MyAppName}
turkish.UninstallName={#MyAppName} Kaldır
LaunchAppDesc=Launch {#MyAppName} now
turkish.LaunchAppDesc={#MyAppName} uygulamasını şimdi başlat

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopIconDesc}"; GroupDescription: "{cm:ShortcutsGroup}"
Name: "startmenuicon"; Description: "{cm:StartMenuIconDesc}"; GroupDescription: "{cm:ShortcutsGroup}"

[Files]
Source: "..\target\release\anvil-browser.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "..\target\release\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "anvilbrowser.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\anvilbrowser.ico"; Tasks: startmenuicon
Name: "{autoprograms}\{#MyAppName}\{cm:UninstallName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\anvilbrowser.ico"; Tasks: startmenuicon
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\anvilbrowser.ico"; Tasks: desktopicon

[Run]
; Windows Masaüstü ve Görev Çubuğu simge önbelleğini yenile
Filename: "{sys}\ie4uinit.exe"; Parameters: "-ClearIconCache"; Flags: runhidden nowait
Filename: "{sys}\ie4uinit.exe"; Parameters: "-show"; Flags: runhidden nowait
; Explorer üzerinden normal (Medium IL) haklarla isteğe bağlı başlat — /VERYSILENT veya /NOAUTOSTART sırasında otomatik açılmaz
Filename: "{win}\explorer.exe"; Parameters: """{app}\{#MyAppExeName}"""; Description: "{cm:LaunchAppDesc}"; Flags: nowait postinstall skipifsilent
Filename: "{win}\explorer.exe"; Parameters: """{app}\{#MyAppExeName}"""; Flags: nowait skipifnotsilent; Check: ShouldAutoLaunchSilent

[Code]
function ShouldAutoLaunchSilent: Boolean;
var
  I: Integer;
  P: String;
begin
  Result := True;
  for I := 1 to ParamCount do
  begin
    P := UpperCase(ParamStr(I));
    if (P = '/VERYSILENT') or (P = '/NOAUTOSTART') then
    begin
      Result := False;
      Exit;
    end;
  end;
end;
