# Run only on a disposable Windows test host.
$ErrorActionPreference = 'Stop'
$target=Join-Path $env:RUNNER_TEMP "manager-$([guid]::NewGuid())"
$setup=(Resolve-Path 'dist/*Setup.exe').Path
function runChecked($exe,$arguments){
    $proc=Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru
    if($proc.ExitCode){throw "Exit code $($proc.ExitCode)"}
}
runChecked $setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$target`""
$binary=Join-Path $target 'lca-runner-manager.exe'
if((Get-FileHash $binary).Hash -ne (Get-FileHash dist/lca-runner-manager.exe).Hash){throw "Installed bytes differ"}
$env:LOCALAPPDATA=Join-Path $env:RUNNER_TEMP "profile-$([guid]::NewGuid())"
$settings=Join-Path $env:LOCALAPPDATA 'LcaRunnerManager'
New-Item -ItemType Directory $settings | Out-Null
Set-Content "$settings/storage.json" '{"truncated":'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class AppWindow {
    [DllImport("user32.dll", SetLastError=true)] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
}
"@
function waitForDashboard($p){
    for($i=0;$i -lt 120;$i++){
        Start-Sleep -Milliseconds 400
        $p.Refresh()
        if($p.HasExited){throw "Unexpected app exit $($p.ExitCode)"}
        if($p.MainWindowHandle -and $p.MainWindowTitle -like '*Runner Manager*' -and (Test-Path "$settings/storage.json")){
            try{$data=Get-Content -Raw "$settings/storage.json" | ConvertFrom-Json}catch{continue}
            if($data.Count -eq 2 -and !$data[0].enabled){return}
        }
    }
    throw "No recovered dashboard"
}
foreach($test in 'interruption','close'){
    $p=Start-Process $binary -PassThru
    try{
        waitForDashboard $p
        Write-Host "Verified $test : $($p.MainWindowTitle), settings valid, schedule inactive"
        if($test -eq 'interruption'){
            $p.Kill()
        }else{
            Start-Sleep -Seconds 4
            $p.Refresh()
            if(!$p.Responding){throw "Dashboard unresponsive"}
            if(![AppWindow]::PostMessage($p.MainWindowHandle,0x10,[IntPtr]::Zero,[IntPtr]::Zero)){throw "Close message failed"}
        }
        if(!$p.WaitForExit(35000)){throw "Shutdown timed out: $test"}
        if($test -eq 'close' -and $p.ExitCode){throw "Normal shutdown failed: $($p.ExitCode)"}
    }finally{
        if(!$p.HasExited){$p.Kill()}
    }
}
runChecked "$target\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
if(Test-Path $binary){throw "Uninstall failed"}
if(!(Test-Path "$settings/storage.json")){throw "Settings unexpectedly removed"}
Write-Host 'Per-user installation, payload identity, corrupted settings recovery, launch, shutdown and uninstall passed'
