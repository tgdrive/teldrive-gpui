#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef StageDir
  #define StageDir "..\..\dist\stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "teldrive-gpui-windows-x86_64-setup"
#endif
#ifndef ArchAllowed
  #define ArchAllowed "x64compatible"
#endif
#ifndef ArchInstall64
  #define ArchInstall64 "x64compatible"
#endif

[Setup]
AppId={{8E74A6C1-4B5D-4F31-9C22-7A1E5B8F1024}
AppName=Teldrive
AppVersion={#AppVersion}
AppPublisher=Teldrive Contributors
AppPublisherURL=https://github.com/tgdrive/teldrive-gpui
AppSupportURL=https://github.com/tgdrive/teldrive-gpui/issues
DefaultDirName={autopf}\Teldrive
DefaultGroupName=Teldrive
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
SetupIconFile=..\icons\teldrive.ico
UninstallDisplayIcon={app}\teldrive-gpui.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchInstall64}
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\teldrive-gpui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\Teldrive"; Filename: "{app}\teldrive-gpui.exe"
Name: "{group}\{cm:UninstallProgram,Teldrive}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Teldrive"; Filename: "{app}\teldrive-gpui.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\teldrive-gpui.exe"; Description: "{cm:LaunchProgram,Teldrive}"; Flags: nowait postinstall skipifsilent
