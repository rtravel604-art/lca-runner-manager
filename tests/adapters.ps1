# Isolated adapter fixtures. No API calls or service changes.
$ErrorActionPreference='Stop'
$source=Get-Content -Encoding UTF8 -Raw "$PSScriptRoot/../src/operations.ps1"
$env:MANAGER_ACTION='fixture'
$source=$source.Replace("default {throw 'Unsupported request'}","'fixture' {}")
. ([scriptblock]::Create($source))
function api($route,$method='GET'){
    if($script:offline){throw 'offline'}
    if($script:limited){throw 'rate limited'}
    if($route -eq 'repos/test/sample'){return [pscustomobject]@{full_name='test/sample';private=$script:privateRepo}}
    throw 'Unknown route'
}
function denied([scriptblock]$block){
    try{& $block | Out-Null}catch{return}
    throw "Unexpected success: $block"
}
$repo='test/sample'
$privateRepo=$false
denied {installRunner}
$privateRepo=$true
if(!(repository).private){throw 'Repository adapter failed'}
$offline=$true
denied {repository}
$offline=$false
$limited=$true
denied {repository}
$limited=$false
$repo='test/../unsafe'
denied {repository}
$env:MANAGER_SERVICE="actions.runner.test' OR 1=1"
denied {serviceInfo}
function Get-CimInstance { [pscustomobject]@{StartName='LocalSystem';PathName='C:\outside\RunnerService.exe'} }
$env:MANAGER_SERVICE='actions.runner.test'
denied {serviceInfo}
Write-Output 'Repository, public-registration refusal, rate limiting, outage, invalid service and image mismatch passed'
& "$PSScriptRoot/ci.ps1"
