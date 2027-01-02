#Requires -Version 7.0
param([string]$Package="$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
[string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9")
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-cable-"+[guid]::NewGuid().ToString('N')))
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


function Assert-Block($x,$z,$expected) {
    $chat = (Control command execute if block $x 140 $z $expected run say AE2-LINK-OK).chat -join ' '
    if ($chat -notmatch 'AE2-LINK-OK') { throw "Expected $expected at $x 140 $z. $chat" }
}

$launch=Start-World
try {
    Control tp 1.6 140 3.5 | Out-Null
    Control fill -5 139 -6 10 139 7 minecraft:smooth_stone | Out-Null
    Control fill -5 140 -6 10 145 7 minecraft:air | Out-Null
    Control setblock 0 140 0 ae2:creative_energy_cell | Out-Null
    Control setblock 2 140 0 'ae2:drive[facing=south]' | Out-Null
    Control key f1 tap | Out-Null
    $errorsFound = @()
    foreach ($type in 'glass','covered','smart','covered_dense','smart_dense') {
        Control setblock 1 140 0 "ae2:fluix_${type}_cable" | Out-Null
        Control look-at 1.7 140.5 0.5 | Out-Null
        Control wait 20 | Out-Null
        Control screenshot "$run/$type.png" | Out-Null
        try { Assert-Block 1 0 "ae2:fluix_${type}_cable[east=true,west=true]" }
        catch { $errorsFound += $_.Exception.Message }
    }
    Control setblock 1 140 0 ae2:fluix_glass_cable | Out-Null
    Control setblock 1 140 1 'ae2:terminal[facing=south]' | Out-Null
    Control tp 2.9 140 2.9 | Out-Null
    Control look-at 1.5 140.5 0.8 | Out-Null
    Control wait 30 | Out-Null
    Control screenshot "$run/terminal.png" | Out-Null
    Control tp 0.1 140 2.3 | Out-Null
    Control look-at 1.5 140.5 0.8 | Out-Null
    Control wait 10 | Out-Null
    Control screenshot "$run/side.png" | Out-Null
    foreach ($id in 'terminal','crafting_terminal','pattern_access_terminal','pattern_encoding_terminal') {
        Control setblock 1 140 1 "ae2:${id}[facing=south]" | Out-Null
        Control setblock 2 140 1 "ae2:${id}[facing=south]" | Out-Null
        Control setblock 1 140 -1 "ae2:${id}[facing=south]" | Out-Null
        Control wait 24 | Out-Null
        try {
            Assert-Block 1 1 "ae2:${id}[powered=true,with_channel=true]"
            Assert-Block 2 1 "ae2:${id}[powered=false,with_channel=false]"
            Assert-Block 1 -1 "ae2:${id}[powered=false,with_channel=false]"
            Assert-Block 1 0 'ae2:fluix_glass_cable[south=true,north=false]'
            Write-Host "PASS - $id only connected via rear cable"
        } catch { $errorsFound += $_.Exception.Message }
    }
    Control setblock 1 140 0 ae2:fluix_smart_dense_cable | Out-Null
    Control wait 24 | Out-Null
    try { Assert-Block 1 1 'ae2:pattern_encoding_terminal[powered=false,with_channel=false]' }
    catch { $errorsFound += $_.Exception.Message }
    Control setblock 1 140 1 air | Out-Null
    Control setblock 2 140 1 air | Out-Null
    Control setblock 1 140 -1 air | Out-Null
    Control setblock 1 140 0 ae2:fluix_glass_cable | Out-Null
    Control setblock 2 140 0 air | Out-Null
    Control wait 24 | Out-Null
    try { Assert-Block 1 0 'ae2:fluix_glass_cable[east=false,west=true]' }
    catch { $errorsFound += $_.Exception.Message }
    Control setblock 2 140 0 'ae2:drive[facing=south]' | Out-Null
    Control tp 1.5 140 2.5 | Out-Null
    Control give ae2:terminal 1 | Out-Null
    Control select 1 | Out-Null
    Control wait 10 | Out-Null
    Control interact 1 140 0 south | Out-Null
    Control select 9 | Out-Null
    Control tp 2.95 140 1.6 | Out-Null
    Control look-at 1.5 140.5 0.6 | Out-Null
    Control wait 30 | Out-Null
    Control screenshot "$run/mounted.png" | Out-Null
    Assert-Block 1 0 'ae2:mounted_fluix_glass_cable[powered=true,east=true,west=true]'
    Control setblock 4 140 0 ae2:cyan_covered_cable | Out-Null
    Control command setblock 4 140 0 air destroy | Out-Null
    Control wait 3 | Out-Null
    $drop = Control command execute positioned 4.5 140.5 0.5 if entity '@e[type=item,distance=..2,nbt={Item:{id:"ae2:cyan_covered_cable",count:1}}]' run say CABLE-DROP
    if (($drop.chat -join '') -notmatch 'CABLE-DROP') { throw "Missing covered cable drop" }
    if ($errorsFound.Count) { throw ($errorsFound -join [Environment]::NewLine) }
    Write-Host 'PASS - five cable types, removal, dense rejection and mounted terminal'
} finally { Stop-World $launch }
