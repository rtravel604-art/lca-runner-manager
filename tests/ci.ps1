# Exercise the production projection offline, including gh response headers.
$ErrorActionPreference='Stop'
. "$PSScriptRoot/../src/ci.ps1"
$repo='example/dashboard'
$gh='fakeCli'
$root=Join-Path $env:TEMP ('absent-'+[guid]::NewGuid())
$env:MANAGER_LIMIT=5
$env:MANAGER_CACHE=''
$script:fetched=0
$script:scenario='normal'
function fakeCli {
    if(($args -join ' ') -notmatch '--method GET '){throw 'Only GET accepted'}
    $route=$args[-1]
    $global:LASTEXITCODE=0
    if($script:scenario -eq 'quota'){
        'HTTP/2.0 429 Too Many Requests'
        'Retry-After: 42'
        ''
        '{"message":"not for display"}'
        return
    }
    if($script:scenario -eq 'denied' -and $route -like '*/runners?*'){
        'HTTP/2.0 403 Forbidden'
        ''
        $global:LASTEXITCODE=1
        return
    }
    'HTTP/2.0 200 OK'
    'X-RateLimit-Remaining: 143'
    ''
    switch -Wildcard ($route){
        'repos/example/dashboard' {'{"full_name":"example/dashboard","permissions":{"push":false}}'}
        '*/runners?*' {'{"total_count":1,"runners":[{"name":"bench","status":"online","busy":false,"labels":[{"name":"Windows"}]}]}'}
        '*/runs?per_page=*' {'{"total_count":2,"workflow_runs":[{"id":17,"pull_requests":[{"number":24}],"status":"in_progress","name":"Compile"},{"id":19,"status":"completed","name":"Tests","conclusion":"failure","run_attempt":1}]}'}
        '*/pulls/24' {'{"number":24,"title":"Fixture","body":"Readable summary"}'}
        '*/runs/17/jobs?*' {'{"total_count":2,"jobs":[{"id":23,"name":"Compiler","status":"in_progress","runner_name":"bench","steps":[{"name":"Test","status":"in_progress"}]},{"id":24,"status":"queued","labels":["Windows"]}]}'}
        '*/runs/19/jobs?*' {
            $script:fetched++
            '{"total_count":1,"jobs":[{"id":26,"status":"completed","conclusion":"failure","check_run_url":"https://api.github.com/repos/example/dashboard/check-runs/12","steps":[{"name":"Test","status":"completed","conclusion":"failure"}]}]}'
        }
        '*/check-runs/12' {'{"id":12,"output":{"annotations_count":2}}'}
        '*/check-runs/12/annotations?*' {'[{"annotation_level":"failure","message":"not for display"},{"annotation_level":"failure","message":"Process completed with exit code 7."}]'}
        default {throw 'Unexpected GET'}
    }
}
$json=ciBoard
if($json.Contains('not for display')){throw 'Raw annotation exposed'}
$scan=$json|ConvertFrom-Json
if($scan.runs[0].pull.title -ne "Fixture" -or $scan.write -or $scan.remaining -ne 143 -or $scan.runs.Count -ne 2 -or $scan.runs[0].jobs.Count -ne 2 -or $scan.runs[1].jobs[0].exit -ne 7){throw 'Job mapping failed'}
$env:MANAGER_CACHE="$($scan.runs[1].key),pr-24"
$script:scenario='denied'
$next=ciBoard|ConvertFrom-Json
if($null -ne $next.runs[0].pull -or !$next.runs[1].cached -or $script:fetched -ne 1 -or $null -ne $next.runners){throw 'Scope or caching error'}
$script:scenario='quota'
$limited=ciBoard|ConvertFrom-Json
if($limited.retry -ne 42 -or !$limited.error){throw 'Missing rate limit'}
Write-Output 'CI adapter: multiple jobs, runner permission refusal, history reuse, read-only actions, exit-code projection and quota signals passed.'
