; Builds folder-color_setup.exe. Run build.ps1 instead of compiling this directly.
#ifndef Version
  #error Pass /DVersion=x.y.z
#endif

[Setup]
AppId={{8B1C8A52-3C0E-4E0B-9E57-5B0E7A3C6F41}
AppName=Folder Color
AppVersion={#Version}
AppPublisher=themorajr
AppPublisherURL=https://github.com/themorajr/colorust
VersionInfoVersion={#Version}
; Per user: no administrator rights.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\folder-color
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
LicenseFile=notice.txt
SetupIconFile=folder-color.ico
UninstallDisplayIcon={app}\folder-color.ico
UninstallDisplayName=Folder Color
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=folder-color_setup

[Messages]
WizardLicense=Before you install
LicenseLabel=This is what Folder Color changes on your computer.
LicenseLabel3=Please read the following. Setup continues only if you accept it.
LicenseAccepted=I &accept
LicenseNotAccepted=I &do not accept
FinishedLabelNoIcons=To color a folder, right-click it and choose Folder Color.%n%nOn Windows 11, choose Show more options first, or press Shift+F10.
ClickFinish=

[Files]
Source: "..\target\release\folder-color.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\folder-color-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "folder-color.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Run]
Filename: "{app}\folder-color-gui.exe"; Parameters: "install-menu --include-background --yes"; StatusMsg: "Creating the color icons..."

[UninstallRun]
Filename: "{app}\folder-color-gui.exe"; Parameters: "uninstall-menu"; RunOnceId: "RemoveMenu"
