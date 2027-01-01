# Read-only Actions projection. Never forward response bodies on failure.
function ciRead($route,[switch]$optional){
    # Windows PowerShell treats CLI hints on stderr as RemoteException under Stop.
    # Only the HTTP status and exit code determine success. Discard the hints.
    $oldPreference=$ErrorActionPreference
    try{
        $ErrorActionPreference="Continue"
        $raw=& $gh api --hostname github.com --include --method GET $route 2>$null
        $failed=$LASTEXITCODE
    }finally{$ErrorActionPreference=$oldPreference}
    $status=0
    foreach($line in $raw){
        if(!$line){break}
        if($line -match '^HTTP/\S+ (\d+)'){$status=[int]$Matches[1]}
        if($line -match '^x-ratelimit-remaining:\s*(\d+)'){$script:left=[int]$Matches[1]}
        if($line -match '^x-ratelimit-reset:\s*(\d+)'){$script:reset=[long]$Matches[1]}
        if($line -match '^retry-after:\s*(\d+)'){$script:retry=[int]$Matches[1]}
    }
    if($script:left -eq 0 -or $status -eq 429 -or $script:retry -gt 0){throw 'quota'}
    if($failed -or $status -ne 200){
        if($optional -and $status -in 403,404){return $null}
        throw 'connection'
    }
    $body=($raw -join [Environment]::NewLine) -split '\r?\n\r?\n',2
    if($body.Count -ne 2){throw 'missing'}
    return ($body[1] | ConvertFrom-Json)
}
function ciPages($path,$field){
    for($n=1;$n -le 5;$n++){
        $page=ciRead "$path&per_page=100&page=$n"
        if($null -eq $page.$field){throw 'missing'}
        $page.$field
        if($page.$field.Count -lt 100 -or $page.total_count -le 100*$n){return}
    }
    $script:partial=$true
}
function ciTime($stamp){
    if($stamp){return ([DateTimeOffset]$stamp).ToUnixTimeSeconds()}
}
function ciBoard {
    $script:left=$null
    $script:partial=$false
    $script:retry=0
    $script:reset=0
    try{
        if($repo -notmatch '^[a-zA-Z0-9_-]+/[a-zA-Z0-9_.-]+$' -or $repo.Contains('..')){throw 'invalid'}
        $limit=[int]$env:MANAGER_LIMIT
        if($limit -notin 5,10,25,50){throw 'invalid'}
        $base="repos/$repo/actions"
        $r=ciRead "repos/$repo"
        if($r.full_name -ne $repo){throw 'invalid'}
        $pool=ciRead "$base/runners?per_page=100" -optional
        $runners=$null
        if($pool -and $null -ne $pool.runners){
            if($pool.total_count -gt 100){$script:partial=$true}
            $runners=@($pool.runners|Select-Object name,status,busy,@{n='labels';e={@($_.labels|ForEach-Object {$_.name})}})
        }
        $local=$null
        if(Test-Path -LiteralPath "$root\.runner"){
            try{
                $cfg=Get-Content -Raw -LiteralPath "$root\.runner"|ConvertFrom-Json
                if($cfg.gitHubUrl.TrimEnd('/') -eq "https://github.com/$repo"){$local=$cfg.agentName}
            }catch{$local=$null}
        }
        $latest=ciRead "$base/runs?per_page=50"
        if($null -eq $latest.workflow_runs -or $null -eq $latest.total_count){throw "missing"}
        $complete=@($latest.workflow_runs | Where-Object status -eq completed)
        $items=@($latest.workflow_runs | Where-Object status -ne completed)
        if($latest.total_count -gt $latest.workflow_runs.Count){
            foreach($status in "in_progress","queued","waiting","pending","requested"){
                $items+=@(ciPages "$base/runs?status=$status" "workflow_runs")
            }
            $finished=ciRead "$base/runs?status=completed&per_page=$limit"
        }else{
            $finished=[pscustomobject]@{workflow_runs=@($complete|Select-Object -First $limit);total_count=$complete.Count}
        }
        if($null -eq $finished.workflow_runs){throw 'missing'}
        $pulls=@{}
        $known=([string]$env:MANAGER_CACHE).Split(',')
        $checkPrs=0
        $seen=@{}
        $items+=@($finished.workflow_runs)
        $rows=foreach($run in $items){
            $rid=[long]$run.id
            if($rid -lt 1){throw 'missing'}
            if($seen[$rid]){continue}
            $seen[$rid]=$true
            $key="$rid-$($run.run_attempt)-$($run.updated_at)"
            $cached=!$script:partial -and $run.status -eq 'completed' -and ([string]$env:MANAGER_CACHE).Split(',') -contains $key
            $pr=($run.pull_requests | Select-Object -First 1 -ExpandProperty number -ErrorAction SilentlyContinue)
            if(!$pr -and $run.event -like 'pull_request*' -and $run.head_sha -match '^[0-9a-f]{40}$'){
                $related=ciRead "repos/$repo/commits/$($run.head_sha)/pulls" -optional
                $match=@($related | Where-Object {$_.head.sha -eq $run.head_sha -and $_.head.ref -eq $run.head_branch})
                if($match.Count -eq 1){$pr=$match[0].number}
            }
            if($pr -and [long]$pr -gt 0 -and !$pulls[[long]$pr] -and $known -notcontains "pr-$pr"){
                $checkPrs++
                if($checkPrs -le 20){
                    $pull=ciRead "repos/$repo/pulls/$([long]$pr)" -optional
                    if($pull.number -eq $pr){
                        $body=([string]$pull.body).Trim()
                        $pulls[[long]$pr]=[pscustomobject]@{title=$pull.title;description=$body.Substring(0,[math]::Min(2500,$body.Length));long=($body.Length -gt 2500)}
                    }
                }else{$script:partial=$true}
            }
            $list=@()
            if(!$cached){
                $list=@(foreach($job in (ciPages "$base/runs/$rid/jobs?filter=latest" 'jobs')){
                    $exitCode=$null
                    if($run.status -eq "completed" -and $job.conclusion -eq "failure" -and $job.check_run_url -match "/check-runs/([0-9]+)$"){
                        $check=ciRead "repos/$repo/check-runs/$($Matches[1])" -optional
                        if($check.output.annotations_count -gt 0){
                            $notes=ciRead "repos/$repo/check-runs/$($check.id)/annotations?per_page=50" -optional
                            foreach($note in $notes){
                                if($note.annotation_level -eq "failure" -and $note.message -match "^Process completed with exit code (-?[0-9]{1,10})\.?$"){$exitCode=[long]$Matches[1];break}
                            }
                        }
                    }
                    [pscustomobject]@{exit=$exitCode;id=$job.id;name=$job.name;state=$job.status;result=$job.conclusion;runner=$job.runner_name;pool=$job.runner_group_name;labels=@($job.labels);created=ciTime $job.created_at;start=ciTime $job.started_at;end=ciTime $job.completed_at;reason=$job.waiting_reason;steps=@($job.steps|Select-Object name,status,conclusion,number)}
                })
            }
            [pscustomobject]@{id=$rid;key=$key;cached=$cached;name=$run.name;status=$run.status;conclusion=$run.conclusion;branch=$run.head_branch;sha=$run.head_sha;event=$run.event;pr=$pr;summary=$run.display_title;pull=$pulls[[long]$pr];start=ciTime $run.run_started_at;updated=ciTime $run.updated_at;jobs=$list}
        }
        [pscustomobject]@{private=$r.private;write=($r.permissions.push -eq $true);remaining=$script:left;reset=$script:reset;runners=$runners;local=$local;partial=$script:partial;total=$finished.total_count;runs=@($rows)}|ConvertTo-Json -Depth 10 -Compress
    }catch{
        [pscustomobject]@{error='unavailable';remaining=$script:left;retry=$script:retry;reset=$script:reset}|ConvertTo-Json -Compress
    }
}
