#ifndef AppVersion
  #define AppVersion "3.4.0"
#endif

[Setup]
AppId={{8D6B2A6B-45A7-4250-B1CF-95A7A210D7C1}
AppName=LofyDownloader
AppVersion={#AppVersion}
AppPublisher=lofyist0
AppPublisherURL=https://github.com/lofyist0/LofyDownload-Releases
AppSupportURL=https://github.com/lofyist0/LofyDownload-Releases/issues
DefaultDirName={localappdata}\Programs\LofyDownloader
DefaultGroupName=LofyDownloader
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\Desktop\Lofy.ico
UninstallDisplayIcon={app}\LofyDownloader.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
CloseApplicationsFilter=LofyDownloader.exe,Bridge.exe
OutputDir=..\dist-win
OutputBaseFilename=LofyDownload-Setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist-win\stage\LofyDownloader.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-win\stage\Bridge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-win\stage\Connect.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-win\stage\Setup-Tools.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-win\stage\LofyDownloader-Firefox.xpi"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-win\stage\Extension\*"; DestDir: "{app}\Extension"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\dist-win\stage\Extension-Firefox\*"; DestDir: "{app}\Extension-Firefox"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\LofyDownloader"; Filename: "{app}\LofyDownloader.exe"
Name: "{autodesktop}\LofyDownloader"; Filename: "{app}\LofyDownloader.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Bridge.exe"; Parameters: "install"; Flags: runhidden waituntilterminated
Filename: "{app}\LofyDownloader.exe"; Description: "{cm:LaunchProgram,LofyDownloader}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\LofyDownloader.exe"; Parameters: "--upgrade-done"; Flags: nowait runasoriginaluser; Check: WizardSilent

[UninstallRun]
Filename: "{app}\Bridge.exe"; Parameters: "remove"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveLofyBridge"
