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
$p=Start-Process $binary -PassThru
try{
    for($i=0;$i -lt 60;$i++){
        Start-Sleep -Milliseconds 300
        $p.Refresh()
        if($p.HasExited){throw "Unexpected app exit: $($p.ExitCode)"}
        if($p.MainWindowHandle -and (Test-Path "$settings/storage.json")){
            try{$data=Get-Content -Raw "$settings/storage.json" | ConvertFrom-Json}catch{continue}
            if($data.Count -eq 2 -and !$data[0].enabled){break}
        }
    }
    if($i -eq 60){throw "Startup/recovery failed"}
    $null=$p.CloseMainWindow()
    if(!$p.WaitForExit(15000)){throw "Shutdown timeout"}
}finally{
    if(!$p.HasExited){$p.Kill()}
}
runChecked "$target\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
if(Test-Path $binary){throw "Uninstall failed"}
if(!(Test-Path "$settings/storage.json")){throw "Settings unexpectedly removed"}
Write-Host 'Per-user installation, payload identity, corrupted settings recovery, launch, shutdown and uninstall passed'
