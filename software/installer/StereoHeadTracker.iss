; Inno Setup script for Stereo Head Tracker.
; Built by installer\build.ps1, which stages the files in dist\stage and passes AppVersion.
; Per-user install: no administrator rights, installs to %LOCALAPPDATA%\Programs.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef StageDir
  #define StageDir "..\dist\stage"
#endif

[Setup]
AppId={{6B0E3A57-2C1D-4C7B-9A8E-5D3F1B2E7C41}
AppName=Stereo Head Tracker
AppVersion={#AppVersion}
AppVerName=Stereo Head Tracker {#AppVersion}
AppPublisher=DIY Head Tracker
DefaultDirName={autopf}\Stereo Head Tracker
DefaultGroupName=Stereo Head Tracker
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=StereoHeadTracker-Setup-{#AppVersion}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\StereoHeadTracker.exe
UninstallDisplayName=Stereo Head Tracker
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#StageDir}\StereoHeadTracker.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\DirectML.dll"; DestDir: "{app}"; Flags: ignoreversion
; Game output: the TrackIR / freetrack DLLs games load, and the stand-in TrackIR.exe
Source: "{#StageDir}\NPClient64.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\freetrackclient64.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\TrackIR.exe"; DestDir: "{app}"; Flags: ignoreversion
; Visual C++ runtime, app-local (so no separate VC++ redistributable install is needed)
Source: "{#StageDir}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\msvcp140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\msvcp140_1.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\models\*"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "{#StageDir}\boards\*"; DestDir: "{app}\boards"; Flags: ignoreversion
Source: "{#StageDir}\usb-keys\*"; DestDir: "{app}\usb-keys"; Flags: ignoreversion
Source: "{#StageDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#StageDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{autoprograms}\Stereo Head Tracker\Stereo Head Tracker"; Filename: "{app}\StereoHeadTracker.exe"
Name: "{autoprograms}\Stereo Head Tracker\Calibration board (A4)"; Filename: "{app}\boards\Calibration board (A4).pdf"
Name: "{autoprograms}\Stereo Head Tracker\Calibration board (US Letter)"; Filename: "{app}\boards\Calibration board (US Letter).pdf"
Name: "{autoprograms}\Stereo Head Tracker\Read me"; Filename: "{app}\README.txt"
Name: "{autoprograms}\Stereo Head Tracker\Settings and log folder"; Filename: "{userappdata}\StereoHeadTracker"
Name: "{autoprograms}\Stereo Head Tracker\Uninstall Stereo Head Tracker"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Stereo Head Tracker"; Filename: "{app}\StereoHeadTracker.exe"; Tasks: desktopicon

[Dirs]
Name: "{userappdata}\StereoHeadTracker"; Flags: uninsneveruninstall

[Run]
Filename: "{app}\StereoHeadTracker.exe"; Description: "{cm:LaunchProgram,Stereo Head Tracker}"; Flags: nowait postinstall skipifsilent

[Code]
// The program points games at its DLLs through two HKCU "Path" values each time it starts
// (as opentrack does). On uninstall, clear them only if they still point here, so another
// tracker that has since taken over (opentrack, TrackIR) keeps working.
procedure ClearGamePath(Key: String);
var
  Value, Here: String;
begin
  Here := ExpandConstant('{app}');
  StringChangeEx(Here, '\', '/', True);
  if RegQueryStringValue(HKCU, Key, 'Path', Value) then
    if (CompareText(Value, Here + '/') = 0) or (CompareText(Value, Here) = 0) then
      RegDeleteValue(HKCU, Key, 'Path');
end;

// Settings and the camera calibration live in %APPDATA%\StereoHeadTracker. Keep them on
// uninstall unless the user asks, so a reinstall doesn't need recalibrating.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Dir: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    ClearGamePath('Software\Freetrack\FreetrackClient');
    ClearGamePath('Software\NaturalPoint\NATURALPOINT\NPClient Location');
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    Dir := ExpandConstant('{userappdata}\StereoHeadTracker');
    if DirExists(Dir) and not UninstallSilent then
      if MsgBox('Also delete your settings and camera calibration?' #13#10 + Dir,
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(Dir, True, True, True);
  end;
end;
