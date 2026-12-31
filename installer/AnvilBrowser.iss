; AnvilBrowser Windows Kurulum Betiği (Inno Setup 6)
; Varsayılan kurulum yeri: C:\Program Files\AnvilBrowser (kullanıcı değiştirebilir veya kullanıcı bazlı kurabilir)

#ifndef MyAppVersion
  #define MyAppVersion "0.10.1"
#endif

#define MyAppName "AnvilBrowser"
#define MyAppPublisher "Anvil Forge (mertdmrc8)"
#define MyAppURL "https://github.com/mertdmrc8/AnvilBrowser"
#define MyAppExeName "AnvilBrowser.exe"
#define MyAppIconFile "anvilbrowser-v" + MyAppVersion + ".ico"

[Setup]
AppId={{BC62C329-58B9-4CF7-8D80-063DE8A24C3E}
AppMutex=Local\AnvilBrowser_Running_v1
ChangesAssociations=yes
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
VersionInfoVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
; Varsayılan olarak 64-bit Program Files altında kurar, kullanıcı kurulum yolunu seçebilir veya kullanıcı bazlı kurabilir
DefaultDirName={autopf}\{#MyAppName}
DisableDirPage=no
UsePreviousAppDir=yes
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=AnvilBrowser-Setup-v{#MyAppVersion}
SetupIconFile=anvilbrowser.ico
UninstallDisplayIcon={app}\{#MyAppIconFile}
UninstallDisplayName={#MyAppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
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

[InstallDelete]
Type: files; Name: "{app}\anvilbrowser-v*.ico"
Type: files; Name: "{app}\AnvilBrowser.old.exe"
Type: files; Name: "{app}\AnvilBrowser.new.*.exe"

[Files]
Source: "..\target\release\anvil-browser.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "..\target\release\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "anvilbrowser.ico"; DestDir: "{app}"; DestName: "{#MyAppIconFile}"; Flags: ignoreversion
Source: "anvilbrowser.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIconFile}"; Tasks: startmenuicon
Name: "{autoprograms}\{#MyAppName}\{cm:UninstallName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\{#MyAppIconFile}"; Tasks: startmenuicon
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIconFile}"; Tasks: desktopicon

[Registry]
; Default Browser registration using HKA (HKLM for admin installs, HKCU for per-user installs)
Root: HKA; Subkey: "Software\Classes\AnvilBrowserURL"; ValueType: string; ValueName: ""; ValueData: "AnvilBrowser URL"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\AnvilBrowserURL"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\AnvilBrowserURL\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIconFile},0"
Root: HKA; Subkey: "Software\Classes\AnvilBrowserURL\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" -- ""%1"""

Root: HKA; Subkey: "Software\Classes\AnvilBrowserHTML"; ValueType: string; ValueName: ""; ValueData: "AnvilBrowser HTML Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\AnvilBrowserHTML\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIconFile},0"
Root: HKA; Subkey: "Software\Classes\AnvilBrowserHTML\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" -- ""%1"""

Root: HKA; Subkey: "Software\Classes\AnvilBrowserPDF"; ValueType: string; ValueName: ""; ValueData: "AnvilBrowser PDF Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\AnvilBrowserPDF\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIconFile},0"
Root: HKA; Subkey: "Software\Classes\AnvilBrowserPDF\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" -- ""%1"""

Root: HKA; Subkey: "Software\Classes\.html\OpenWithProgids"; ValueType: none; ValueName: "AnvilBrowserHTML"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.htm\OpenWithProgids"; ValueType: none; ValueName: "AnvilBrowserHTML"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: none; ValueName: "AnvilBrowserPDF"; Flags: uninsdeletevalue

Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#MyAppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppExeName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#MyAppExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser"; ValueType: string; ValueName: ""; ValueData: "{#MyAppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIconFile},0"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"""
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#MyAppName}"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "AnvilBrowser - Hızlı ve hafif Windows web tarayıcısı"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\{#MyAppIconFile},0"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "AnvilBrowserURL"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "AnvilBrowserURL"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "AnvilBrowserHTML"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "AnvilBrowserHTML"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "AnvilBrowserPDF"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "AnvilBrowser"; ValueData: "Software\Clients\StartMenuInternet\AnvilBrowser\Capabilities"; Flags: uninsdeletevalue

[Run]
; Orijinal kullanıcı (Medium IL) haklarıyla isteğe bağlı başlat — /VERYSILENT veya /NOAUTOSTART sırasında otomatik açılmaz
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchAppDesc}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\{#MyAppExeName}"; Flags: nowait skipifnotsilent runasoriginaluser; Check: ShouldAutoLaunchSilent

[Code]
procedure SHChangeNotify(wEventId: LongInt; uFlags: Cardinal; dwItem1, dwItem2: LongInt);
  external 'SHChangeNotify@shell32.dll stdcall';

function HasValidWebView2Version(const RootKey: Integer; const SubKey: String): Boolean;
var
  Ver: String;
begin
  Result := RegQueryStringValue(RootKey, SubKey, 'pv', Ver) and (Trim(Ver) <> '') and (Trim(Ver) <> '0.0.0.0');
end;

function IsWebView2Installed: Boolean;
begin
  Result :=
    HasValidWebView2Version(HKLM, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') or
    HasValidWebView2Version(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') or
    HasValidWebView2Version(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') or
    HasValidWebView2Version(HKCU, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') or
    HasValidWebView2Version(HKCU, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}');
end;

function InitializeSetup: Boolean;
var
  ErrorCode: Integer;
begin
  Result := True;
  if (not IsWebView2Installed) and (not WizardSilent) then
  begin
    if MsgBox(
      'Sisteminizde Microsoft Edge WebView2 Runtime bulunamadı.' + #13#10 +
      'AnvilBrowser''ın çalışması için Microsoft Edge WebView2 Runtime gereklidir.' + #13#10 + #13#10 +
      'Resmi indirme sayfasını şimdi açmak ister misiniz?',
      mbConfirmation,
      MB_YESNO
    ) = IDYES then
    begin
      ShellExec('open', 'https://go.microsoft.com/fwlink/p/?LinkId=2124703', '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
    end
    else
    begin
      if MsgBox(
        'Microsoft Edge WebView2 Runtime olmadan AnvilBrowser çalışmayacaktır.' + #13#10 +
        'Kurulumu iptal etmek ister misiniz?',
        mbConfirmation,
        MB_YESNO
      ) = IDYES then
      begin
        Result := False;
      end;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    { SHCNE_ASSOCCHANGED = $08000000, SHCNF_IDLIST = $0000 }
    SHChangeNotify($08000000, $0000, 0, 0);
  end;
end;

function HasCmdSwitch(const SwitchName: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    if UpperCase(ParamStr(I)) = UpperCase(SwitchName) then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { SHCNE_ASSOCCHANGED = $08000000, SHCNF_IDLIST = $0000 }
    SHChangeNotify($08000000, $0000, 0, 0);

    DataDir := ExpandConstant('{localappdata}\AnvilBrowser');
    if DirExists(DataDir) then
    begin
      if UninstallSilent then
      begin
        if HasCmdSwitch('/PURGEDATA') then
        begin
          DelTree(DataDir, True, True, True);
        end;
      end
      else
      begin
        if MsgBox(
          'Yer imleri, kayıtlı şifreler ve önbellek dahil tüm AnvilBrowser kullanıcı verilerini aşağıdaki klasörden silmek ister misiniz?' + #13#10 + #13#10 +
          DataDir,
          mbConfirmation,
          MB_YESNO or MB_DEFBUTTON2
        ) = IDYES then
        begin
          if not DelTree(DataDir, True, True, True) then
          begin
            MsgBox(
              'Bazı kullanıcı veri dosyaları kullanımda veya kilitli olduğu için tamamen silinemedi.' + #13#10 +
              'Kalan dosyaları aşağıdaki klasörden elle silebilirsiniz:' + #13#10 + #13#10 +
              DataDir,
              mbError,
              MB_OK
            );
          end;
        end;
      end;
    end;
  end;
end;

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
