#Requires -Version 7.0
param([string]$Package="$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
[string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9")
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-bench-"+[guid]::NewGuid().ToString('N')))
$game=Join-Path $run game
New-Item -ItemType Directory -Path "$game/horizon-mods" -Force|Out-Null
Copy-Item -LiteralPath $Package -Destination "$game/horizon-mods/ae2.hmod"
'mod.ae2_horizon:true'|Set-Content "$game/horizon-mods.txt" -Encoding ascii
$actual=$Runtime
$ctl="$actual/horizon-ctl.exe"
$client="$actual/horizon-client.exe"
Write-Host "Logs in $run"
$env:HORIZON_HOME = $game
$env:HORIZON_NO_AUDIO = '1'
$env:HORIZON_TICK_SCRIPT = Join-Path $run 'clicks.json'
$resources = Join-Path $actual '.local/horizon-client/26.4.1'
if ($env:AE2_TEST_RESOURCES) { $resources = (Resolve-Path -LiteralPath $env:AE2_TEST_RESOURCES).Path }
$socket = Join-Path $run 'horizon.json'
$log = Join-Path $run 'commands.log'
$world = 'AE2Auto-' + [guid]::NewGuid().ToString('N').Substring(0, 8)

function Control {
    $lines = & $ctl --socket $socket --timeout 300 @args
    $exit = $LASTEXITCODE
    Add-Content -LiteralPath $log -Value ("{0} => {1}" -f ($args -join ' '), ($lines -join ' '))
    if ($exit -ne 0) { throw "Horizon command failed ($exit): $($args -join ' ')" }
    ($lines -join "`n") | ConvertFrom-Json
}

function Start-World {
    Control launch --game $client --world $world --creative --seed 17 --wait --offscreen `
        --resources $resources --game-dir $game --home $game --render-distance 3 --width 1280 --height 720
}

function Stop-World($launch) {
    $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
    Control quit | Out-Null
    if ($process -and !$process.WaitForExit(20000)) { throw 'Horizon did not exit cleanly' }
}


# Populate the module and content caches, then reopen the same disposable world.
$prime=Start-World
try { Control wait 25 | Out-Null } finally { Stop-World $prime }
if (Select-String -Path "$run/horizon.log" -Pattern 'stopped its group|fatal error' -Quiet) { throw 'Module failed to load' }
Copy-Item "$run/horizon.log" "$run/prime.log"
$launch=Start-World
try {
    Control tp 0.5 141 9.5 | Out-Null
    Control command tp '@p' 0.5 141 9.5 180 0 |Out-Null
    Control command time set noon|Out-Null
    Control command weather clear |Out-Null
    Control fill -10 140 -4 10 140 10 minecraft:smooth_stone | Out-Null
    Control fill -8 141 0 7 144 0 'ae2:drive[facing=south]' | Out-Null
    Control fill -8 140 1 7 140 1 ae2:fluix_glass_cable | Out-Null
    Control command execute if block 0 141 0 ae2:drive run say AE2-OK | ForEach-Object {if(($_.chat -join '') -notmatch 'AE2-OK'){throw 'missing Drive'}}
    Control gpu-passes on |Out-Null
    Control wait 100 |Out-Null
    Control bench 3 | Out-Null
    for($k=1;$k -le 3;$k++){
        $proc=Get-Process -Id $launch.launch.pid
        $before=$proc.CPU; $watch=[Diagnostics.Stopwatch]::StartNew()
        $b=Control bench 6
        $proc.Refresh()
        $record=[ordered]@{sample=$k;rss=$proc.WorkingSet64;private=$proc.PrivateMemorySize64;cores=($proc.CPU-$before)/$watch.Elapsed.TotalSeconds;metrics=$b}
        $record | ConvertTo-Json -Depth 20 | Set-Content "$run/sample$k.json"
    }
} finally {Stop-World $launch}
# A subsequent launch can choose a new log name beside the first.
$logs = Get-ChildItem -LiteralPath $run -Filter 'horizon*.log'
if (Select-String -LiteralPath $logs.FullName -Pattern 'stopped its group|fault:|panicked|fatal error|Mod parts refused' -Quiet) { throw 'Invalid sample' }
Get-Content "$run/sample*.json" -Raw | ForEach-Object {
    $sample=$_ | ConvertFrom-Json
    [pscustomobject]@{Run=$sample.sample;MiB=[math]::Round($sample.rss/1MB,1);Cores=$sample.cores;
        FPS=$sample.metrics.avg_fps;Low1=$sample.metrics.low_1pct_fps;CPU=$sample.metrics.cpu.avg_ms;GPU=$sample.metrics.gpu.avg_ms}
}
