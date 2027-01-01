[Setup]
AppName=LCA Runner Manager
AppVersion=0.2.0
DefaultDirName={localappdata}\Programs\LcaRunnerManager
DefaultGroupName=LCA Runner Manager
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=LcaRunnerManagerSetup
UninstallDisplayIcon={app}\lca-runner-manager.exe
[Tasks]
Name: desktop; Description: Create desktop shortcut; Flags: unchecked
Name: startup; Description: Start Manager at sign-in; Flags: unchecked
[Files]
Source: "..\target\x86_64-pc-windows-msvc\release\lca-runner-manager.exe"; DestDir: "{app}"
[Icons]
Name: "{group}\LCA Runner Manager"; Filename: "{app}\lca-runner-manager.exe"
Name: "{userdesktop}\LCA Runner Manager"; Filename: "{app}\lca-runner-manager.exe"; Tasks: desktop
Name: "{userstartup}\LCA Runner Manager"; Filename: "{app}\lca-runner-manager.exe"; Tasks: startup
[Code]
procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and (not UninstallSilent) then
    if MsgBox('Delete Manager storage settings and cleanup history?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DeleteFile(ExpandConstant('{localappdata}\LcaRunnerManager\storage.json'));
end;
