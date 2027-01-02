#Requires -Version 7.0
param([Parameter(Mandatory)][string]$Packages,
    [string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9")
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-chem-"+[guid]::NewGuid().ToString('N')))
$game=Join-Path $run game
New-Item -ItemType Directory -Path "$game/horizon-mods" -Force|Out-Null
foreach ($name in 'ae2_horizon','ae2_chemicals','ae2_status_check') {
    Copy-Item -LiteralPath "$Packages/$name.hmod" -Destination "$game/horizon-mods/"
}
'mod.ae2_horizon:true','mod.ae2_chemicals:true','mod.ae2_status_check:true'|Set-Content "$game/horizon-mods.txt" -Encoding ascii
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
    $lines = & $ctl --socket $socket --timeout 210 @args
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


function Check-Cell {
    $data=(Control command data get block 1 140 0 Items).chat -join ' '
    Write-Host $data
    if ($data -notmatch 'custom\|appmek:chemical\|mekanism:oxygen\|' -or $data -notmatch '\[L;\s*750L\]') {
        throw 'Unexpected persisted oxygen amount'
    }
}
$launch=Start-World
try {
    Control tp 1.5 140 4.5|Out-Null
    Control wait 10|Out-Null
    Control fill -9 139 -9 9 139 9 minecraft:stone|Out-Null
    Control setblock 4 140 0 minecraft:chest|Out-Null
    Control command data merge block 4 140 0 '{Items:[{Slot:0b,id:"ae2:item_storage_cell_1k",count:1,components:{"minecraft:custom_data":{"ae2:cell":{k:["minecraft:stone|0|0|","minecraft:dirt|0|0|"],a:[L;41L,3L]}}}}]}'|Out-Null
    Control setblock 0 140 0 ae2:creative_energy_cell|Out-Null
    Control setblock 0 140 1 ae2:interface|Out-Null
    Control setblock 1 140 0 ae2:drive|Out-Null
    Control command data merge block 1 140 0 '{Items:[{Slot:0b,id:"ae2_chemicals:chemical_storage_cell_1k",count:1}]}'|Out-Null
    Control wait 100|Out-Null
    $report=Get-ChildItem "$game/saves" -Recurse -Filter chemical-test.txt | Get-Content
    Write-Host "Probe $report"
    $items=Get-ChildItem "$game/saves" -Recurse -Filter item-cell-test.txt | Get-Content
    if ($items -ne 'counts read only') {throw 'Independent ITEM_STORAGE probe failed'}
    Write-Host 'PASS - network service, cell pages, exact counts and refusal of external writes'
    Check-Cell
    if ($report -ne 'saved=750') {throw 'Independent probe failed'}
    Control setblock -2 140 0 ae2:sky_stone_chest|Out-Null
    Control command data merge block -2 140 0 '{test_oxygen:250}' | Out-Null
    Control setblock -1 140 0 'ae2:storage_bus[facing=west]' | Out-Null
    Control wait 65|Out-Null
    $report=Get-ChildItem "$game/saves" -Recurse -Filter chemical-test.txt | Get-Content
    Write-Host "Storage $report"
    Write-Host ((Control command data get block -2 140 0).chat -join ' ')
    if ($report -ne 'bus=1000') {throw 'Storage bus did not report external oxygen'}
    Control setblock -1 140 0 'ae2:import_bus[facing=west]' | Out-Null
    Control wait 60|Out-Null
    $tank=(Control command data get block -2 140 0).chat -join ' '
    $cell=(Control command data get block 1 140 0 Items).chat -join ' '
    Write-Host "Import $tank $cell"
    if ($tank -notmatch 'test_oxygen: 0' -or $cell -notmatch '1000L') {throw 'Import failed'}
    Control setblock -1 140 0 'ae2:export_bus[facing=west]' | Out-Null
    Control command data merge block -1 140 0 '{ae2_filter:{id:"minecraft:glass_bottle",count:1,components:{"minecraft:custom_data":{"ae2:resource_display":"custom|appmek:chemical|mekanism:oxygen|"}}}}'|Out-Null
    Control wait 60|Out-Null
    $tank=(Control command data get block -2 140 0).chat -join ' '
    Write-Host "Export $tank"
    if ($tank -notmatch 'test_oxygen: 1000') {throw 'Export failed'}
    Control setblock -1 140 0 air|Out-Null
    Control command data merge block -2 140 0 '{test_oxygen:750}'|Out-Null
    Control setblock -1 140 0 'ae2:import_bus[facing=west]'|Out-Null
    Control wait 50|Out-Null
    Check-Cell
} finally {Stop-World $launch}
# Disable the probe before the second launch so it cannot refill an empty cell.
'mod.ae2_horizon:true','mod.ae2_chemicals:true','mod.ae2_status_check:false' |
    Set-Content "$game/horizon-mods.txt" -Encoding ascii
$launch=Start-World
try {
    Control wait 40|Out-Null
    Check-Cell
    Write-Host 'PASS - simulation, capacity, admission, rollback, transfer and reopen'
} finally {Stop-World $launch}
