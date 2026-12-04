; KerygmaFlow Windows Installer (Inno Setup)
; Bundles KerygmaFlow.exe + RVR1960.kfb (31,103 verses) + ggml-base.bin (Whisper STT)
; Installs per-user under %LOCALAPPDATA%\KerygmaFlow (no Administrator prompt required).

[Setup]
AppId={{8E9B3C74-5F41-4A12-9B64-3A2C1D8E7F10}
AppName=KerygmaFlow
AppVersion=1.1.2
AppPublisher=KerygmaFlow
SetupIconFile=kerygmaflow.ico
DefaultDirName={localappdata}\KerygmaFlow
DefaultGroupName=KerygmaFlow
PrivilegesRequired=lowest
OutputDir=..\..\..\dist
OutputBaseFilename=KerygmaFlow-Setup
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\..\dist\KerygmaFlow-Windows\KerygmaFlow.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\..\dist\KerygmaFlow-Windows\bibles\*"; DestDir: "{app}\bibles"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\..\dist\KerygmaFlow-Windows\models\*"; DestDir: "{app}\models"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\..\dist\KerygmaFlow-Windows\LEEME.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "kerygmaflow.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\KerygmaFlow"; Filename: "{app}\KerygmaFlow.exe"; IconFilename: "{app}\kerygmaflow.ico"
Name: "{autodesktop}\KerygmaFlow"; Filename: "{app}\KerygmaFlow.exe"; IconFilename: "{app}\kerygmaflow.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\KerygmaFlow.exe"; Description: "{cm:LaunchProgram,KerygmaFlow}"; Flags: nowait postinstall skipifsilent
