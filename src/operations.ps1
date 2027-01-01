# Fixed operation table. Inputs arrive as data, never as script text.
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$root='C:\actions-runner'
$repo=$env:MANAGER_REPO
$action=$env:MANAGER_ACTION
$id=$env:MANAGER_ID
$gh="$env:ProgramFiles\GitHub CLI\gh.exe"
function api($route,$method='GET'){
    $raw=& $gh api --hostname github.com --method $method $route 2>$null
    if($LASTEXITCODE){throw 'GitHub request failed. Check gh authentication, rate limits and repository permissions.'}
    if($raw){return ($raw | ConvertFrom-Json)}
}
function repository {
    if($repo -notmatch '^[a-zA-Z0-9_-]+/[a-zA-Z0-9_.-]+$' -or $repo.Contains('..')){throw 'Enter owner/repository'}
    $r=api "repos/$repo"
    if($r.full_name -ne $repo){throw 'Repository mismatch'}
    return $r
}
function restrictedAccount {
    $sid="S-1-5-20"
    if(Get-LocalGroupMember -SID S-1-5-32-544 | Where-Object {$_.SID.Value -in @($sid,"S-1-1-0","S-1-5-11","S-1-5-6")}){throw "Unsafe administrators membership"}
}
function serviceInfo {
    $name=$env:MANAGER_SERVICE
    if($name -notmatch '^actions\.runner\.[a-zA-Z0-9_.-]+$'){throw 'Select official service'}
    $svc=Get-CimInstance Win32_Service -Filter "Name='$name'" -OperationTimeoutSec 8
    if(!$svc -or $svc.PathName.Trim('"') -ne "$root\bin\RunnerService.exe"){throw 'Service image mismatch'}
    foreach($p in $root,"$root\bin","$root\bin\RunnerService.exe"){
        if((Get-Item -LiteralPath $p -Force).Attributes -band 1024){throw 'Unsafe service link'}
    }
    $sid=([System.Security.Principal.NTAccount]$svc.StartName).Translate([System.Security.Principal.SecurityIdentifier]).Value
    if($sid -ne 'S-1-5-20'){throw 'Only NETWORK SERVICE is supported'}
    restrictedAccount
    return $svc
}
function installRunner {
    $r=repository
    if($r.private -isnot [bool] -or !$r.private -or $r.full_name -eq 'rtravel604-art/lca-runner-manager'){throw 'Private target required'}
    if(Test-Path -LiteralPath $root){throw 'Installation already exists'}
    $release=api 'repos/actions/runner/releases/latest'
    $version=$release.tag_name
    if($version -notmatch '^v\d+\.\d+\.\d+$'){throw 'Unexpected release'}
    $file="actions-runner-win-x64-$($version.Substring(1)).zip"
    $asset=$release.assets | Where-Object name -eq $file
    if($asset.digest -notmatch '^sha256:[a-fA-F0-9]{64}$'){throw 'No official digest'}
    $url="https://github.com/actions/runner/releases/download/$version/$file"
    if($url -cne $asset.browser_download_url){throw 'Unexpected release URL'}
    $zip=[IO.Path]::GetTempFileName()
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip -TimeoutSec 150
        if("sha256:$((Get-FileHash $zip).Hash)" -ne $asset.digest){throw 'Digest mismatch'}
        if(!(New-Item -Path $root -ItemType Directory -ErrorAction Stop)){throw "Cannot create root"}
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($zip,$root)
    } finally { Remove-Item -LiteralPath $zip -Force }
    "Verified $version extracted. In elevated Windows PowerShell, run C:\actions-runner\config.cmd and follow the interactive prompts."
}
switch($action){
    'inspect' {
        Get-CimInstance Win32_Service -Filter "Name LIKE 'actions.runner.%'" -OperationTimeoutSec 8 | ForEach-Object {"$($_.Name)  $($_.State)  $($_.StartName)"}
        foreach($tool in 'git','rustup','rustc','cargo','cargo-clippy','rustfmt','python','gh'){
            "$tool - $(if(Get-Command $tool -CommandType Application -ErrorAction SilentlyContinue){'found'}else{'missing'})"
        }
        "Manager elevated: $(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"
        "Runner config present: $(Test-Path "$root\.runner")"
        "Build tools: $(Test-Path "$env:ProgramFiles\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*")"
        "Windows SDK: $(Test-Path "${env:ProgramFiles(x86)}\Windows Kits\10\Include\*")"
        if(Test-Path "$root\.runner"){
            $registration=Get-Content -Raw -LiteralPath "$root\.runner" | ConvertFrom-Json
            "Local runner: $($registration.agentName) - ID $($registration.agentId)"
            if($repo){"Matching registration: $($registration.gitHubUrl.TrimEnd('/') -eq "https://github.com/$repo")"}
            if(Test-Path "$root\bin\Runner.Listener.exe"){ "Version: $((Get-Item "$root\bin\Runner.Listener.exe").VersionInfo.ProductVersion)" }
        }
        if($env:MANAGER_SERVICE){$s=serviceInfo; "Verified Network Service - $($s.State) - $($s.StartMode)"}
    }

    'configure' {
        if(!([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){throw "Administrator console required"}
        $r=repository
        if($r.private -isnot [bool] -or !$r.private -or (Test-Path $root)){throw "Fresh private registration required"}
        restrictedAccount
        installRunner
        if(!(Test-Path "$root\config.cmd")){throw "Download first"}
        # Pass the temporary secret only to the official listener. Never log child output.
        $token=(api "repos/$repo/actions/runners/registration-token" 'POST').token
        if(!$token){throw 'No registration token'}
        if((Test-Path "$root\.runner") -or !(repository).private){throw "Changed registration state"}
        $info=[Diagnostics.ProcessStartInfo]::new()
        $info.FileName="$root\bin\Runner.Listener.exe"
        $info.WorkingDirectory=$root
        $info.UseShellExecute=$false
        $info.CreateNoWindow=$true
        $info.RedirectStandardOutput=$true
        $info.RedirectStandardError=$true
        $info.Arguments="configure --unattended --url https://github.com/$repo --name $env:COMPUTERNAME --work _work --labels lca-ci --runasservice --windowslogonaccount `"NT AUTHORITY\NETWORK SERVICE`""
        foreach($key in @($info.EnvironmentVariables.Keys)){
            if($key -match '^(ACTIONS_RUNNER_|RUNNER_|GITHUB_|GH_|MANAGER_)'){ $info.EnvironmentVariables.Remove($key) }
        }
        $info.EnvironmentVariables['ACTIONS_RUNNER_INPUT_TOKEN']=$token
        try{
            $proc=[Diagnostics.Process]::Start($info)
            $stdout=$proc.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
            $stderr=$proc.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
            if(!$proc.WaitForExit(60000)){ $proc.Kill(); throw 'Configuration timeout. Inspect partial state.' }
            if($proc.ExitCode){throw 'Official registration failed'}
        }finally{
            $info.EnvironmentVariables.Remove('ACTIONS_RUNNER_INPUT_TOKEN')
            $token=$null
        }
        $env:MANAGER_SERVICE=(Get-Content -Raw -LiteralPath "$root\.service").Trim()
        $svc=serviceInfo
        $registration=Get-Content -Raw -LiteralPath "$root\.runner"|ConvertFrom-Json
        if($registration.gitHubUrl.TrimEnd('/') -ne "https://github.com/$repo"){throw 'Registration target mismatch'}
        $remote=api "repos/$repo/actions/runners/$([long]$registration.agentId)"
        "Registered $($remote.name) - $($remote.status) - $($svc.Name) - $($svc.State)"
    }
    {$_ -in 'start','stop','restart','disable','enable'} {
        $s=serviceInfo
        switch($action){
            'start' {Start-Service -Name $s.Name}
            'stop' {Stop-Service -Name $s.Name}
            'restart' {Restart-Service -Name $s.Name}
            'disable' {Set-Service -Name $s.Name -StartupType Disabled}
            'enable' {Set-Service -Name $s.Name -StartupType Automatic}
        }
        $after=serviceInfo
        "$($after.State) - $($after.StartMode)"
    }
    'jobs' {
        $r=repository
        $runs=api "repos/$repo/actions/runs?per_page=25"
        $runners=api "repos/$repo/actions/runners?per_page=100"
        $quota=api 'rate_limit'
        [PSCustomObject]@{private=$r.private;remaining=$quota.resources.core.remaining;runners=@($runners.runners|Select-Object name,status,busy);runs=@($runs.workflow_runs | Select-Object id,name,status,conclusion,head_branch,head_sha,event,created_at,updated_at)} | ConvertTo-Json -Depth 6 -Compress
    }
    {$_ -in 'details','cancel','rerun-failed-jobs'} {
        $null=repository
        if($id -notmatch '^[1-9][0-9]+$'){throw 'Invalid run'}
        $route="repos/$repo/actions/runs/$id"
        if($action -eq 'details'){
            $jobs=api "$route/jobs?per_page=100"
            foreach($j in $jobs.jobs){
                "$($j.id)  $($j.name)  $($j.runner_name)  $($j.status)  $($j.conclusion)  $($j.started_at) - $($j.completed_at)"
                foreach($step in $j.steps){"  $($step.name) - $($step.status) $($step.conclusion)"}
            }
        }else{
            $null=api "$route/$action" 'POST'
            "GitHub accepted $action for $id"
        }
    }
    default {throw 'Unsupported request'}
}
