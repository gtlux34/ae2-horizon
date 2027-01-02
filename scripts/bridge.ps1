#Requires -Version 7.0
param([string]$Package="$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
[string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9")
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-bridge-"+[guid]::NewGuid().ToString('N')))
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

function Click-Slot($slot, $mode = '') {
    $name = "click-$([guid]::NewGuid().ToString('N'))"
    @{name = $name; ticks = 8; steps = @{'0' = @("click-slot $slot $mode")}} |
        ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $env:HORIZON_TICK_SCRIPT -Encoding utf8NoBOM
    New-Item -ItemType File -Path ([IO.Path]::ChangeExtension($env:HORIZON_TICK_SCRIPT, 'go')) -Force | Out-Null
    $done = [IO.Path]::ChangeExtension($env:HORIZON_TICK_SCRIPT, 'done')
    $limit = (Get-Date).AddSeconds(20)
    while (!(Test-Path $done) -or (Get-Content $done -Raw) -ne $name) {
        if ((Get-Date) -gt $limit) { throw "Click $slot $mode did not execute" }
        Start-Sleep -Milliseconds 120
    }
}

function Find-Slot($item, $min, $max) {
    $match = (Control menu).slots | Where-Object { $_.slot -ge $min -and $_.slot -le $max -and $_.stack.item -eq $item } | Select-Object -First 1
    if (!$match) { throw "Missing $item between slots $min and $max" }
    $match.slot
}

function Assert-Items($item, $count, $min, $max) {
    $actual = ((Control menu).slots | Where-Object { $_.slot -ge $min -and $_.slot -le $max -and $_.stack.item -eq $item } |
        Measure-Object -Property {$_.stack.count} -Sum).Sum
    if ([int]$actual -ne $count) { throw "Expected $count of $item in slots $min to $max, saw $actual" }
}


function In-Dimension([string]$dim,[string[]]$words){
    (Control command execute in $dim run @words).chat -join ' '
}
function Assert-Bridge([bool]$connected) {
    Control wait 50|Out-Null
    Control tp 7.5 110 6.5|Out-Null
    Control select 9|Out-Null
    Control wait 10|Out-Null
    Control interact 7 110 4|Out-Null
    Control wait 12|Out-Null
    if ((Control screen).screen -ne 'container') { throw 'Terminal did not open' }
    Assert-Items minecraft:emerald 1 300 326
    Assert-Items minecraft:coal ([int]$connected) 300 326
}
$launch=Start-World
try {
    Control tp 7.5 110 6.5|Out-Null
    Control command execute in minecraft:the_nether run forceload add 4 4|Out-Null
    Control wait 80|Out-Null
    foreach($dim in 'minecraft:overworld','minecraft:the_nether'){
        In-Dimension $dim @('fill',1,106,1,10,115,8,'minecraft:air')|Out-Null
        In-Dimension $dim @('fill',3,109,4,5,111,4,'ae2:quantum_ring') | Out-Null
        In-Dimension $dim @('setblock',4,110,4,'ae2:quantum_link') |Out-Null
        In-Dimension $dim @('setblock',6,110,4,'ae2:creative_energy_cell') |Out-Null
        In-Dimension $dim @('data','merge','block',4,110,4,'{Items:[{Slot:0b,id:"ae2:quantum_entangled_singularity",count:1,components:{"minecraft:custom_data":{ae2_entangled_singularity_id:123456L}}}]}')|Out-Null
    }
    Control fill 1 109 5 10 109 8 minecraft:smooth_stone|Out-Null
    Control options-set guiScale 2|Out-Null
    Control fill 6 110 3 8 110 3 ae2:fluix_glass_cable|Out-Null
    Control setblock 7 110 4 'ae2:crafting_terminal[facing=south]'|Out-Null
    In-Dimension minecraft:the_nether @('setblock',7,110,4,'ae2:drive[facing=south]')|Out-Null
    In-Dimension minecraft:the_nether @('data','merge','block',7,110,4,'{Items:[{Slot:0b,id:"ae2:item_storage_cell_1k",count:1,components:{"minecraft:custom_data":{"ae2:cell":{k:["minecraft:emerald|0|0|","minecraft:coal|0|0|"],a:[L;7L,4L]}}}}]}')|Out-Null
    Control give minecraft:diamond 3 | Out-Null
    Assert-Bridge $true
    Write-Host 'PASS - remote stock'
    Click-Slot (Find-Slot minecraft:diamond 0 35) shift
    Control wait 12|Out-Null
    Assert-Items minecraft:diamond 3 0 35
    Click-Slot (Find-Slot minecraft:emerald 300 326) shift
    Control wait 10|Out-Null
    Assert-Items minecraft:emerald 0 0 35
    $cell=In-Dimension minecraft:the_nether @('data','get','block',7,110,4)
    if($cell -match 'minecraft:diamond' -or $cell -notmatch '7L' -or $cell -notmatch 'minecraft:emerald'){throw "Remote cell changed. $cell"}
    Control close|Out-Null
    Control setblock 8 110 4 'ae2:drive[facing=south]'|Out-Null
    Control command data merge block 8 110 4 '{Items:[{Slot:0b,id:"ae2:item_storage_cell_1k",count:1}]}' | Out-Null
    Assert-Bridge $true
    Click-Slot (Find-Slot minecraft:diamond 0 35) shift
    Control wait 10|Out-Null
    Assert-Items minecraft:diamond 0 0 35
    Assert-Items minecraft:diamond 1 300 326
    $local=In-Dimension minecraft:overworld @('data','get','block',8,110,4)
    if ($local -notmatch 'minecraft:diamond' -or $local -notmatch '3L'){throw "Local deposit failed. $local"}
    Write-Host 'PASS - no local cell refuses remote moves and the local drive accepts deposits'
    Click-Slot (Find-Slot minecraft:emerald 300 326) shift
    Control wait 20|Out-Null
    $local=In-Dimension minecraft:overworld @('data','get','block',8,110,4)
    $far=In-Dimension minecraft:the_nether @('data','get','block',7,110,4)
    if($local -notmatch 'minecraft:emerald' -or $local -notmatch '7L' -or $local -notmatch 'minecraft:diamond' -or $far -match 'minecraft:emerald' -or $far -notmatch 'minecraft:coal' -or $far -notmatch '4L'){throw "Bridge failed $local / $far"}
    Assert-Items minecraft:emerald 0 0 35
    Write-Host 'PASS - atomic quantum import, seven emeralds, unchanged player inventory'
    Click-Slot (Find-Slot minecraft:emerald 300 326) 'shift right'
    Control wait 16|Out-Null
    $local=In-Dimension minecraft:overworld @('data','get','block',8,110,4)
    $far=In-Dimension minecraft:the_nether @('data','get','block',7,110,4)
    if ($local -match 'minecraft:emerald' -or $local -notmatch 'minecraft:diamond' -or $far -notmatch 'minecraft:emerald' -or $far -notmatch '7L' -or $far -notmatch '4L') {throw "Reverse transfer failed $local / $far"}
    Click-Slot (Find-Slot minecraft:emerald 300 326) shift
    Control wait 16|Out-Null
    Assert-Items minecraft:emerald 0 0 35
    Write-Host 'PASS - reverse transfer and second import'
    Control close|Out-Null
    In-Dimension minecraft:the_nether @('setblock',3,110,4,'minecraft:air') | Out-Null
    Assert-Bridge $false
    Assert-Items minecraft:diamond 1 300 326
    Control close|Out-Null
    Write-Host 'PASS - disconnect preserves the local network'
    Control tp 4.5 110 6.5|Out-Null
    Control wait 10|Out-Null
    Control interact 4 110 4|Out-Null
    Control wait 8|Out-Null
    if ((Control screen).screen -ne 'container'){throw 'Quantum chamber did not open'}
    Control close|Out-Null
    Write-Host 'PASS - quantum chamber'
    Control setblock 9 110 4 ae2:spatial_anchor | Out-Null
    Control wait 48|Out-Null
    Control tp 9.5 110 6.5|Out-Null
    Control wait 8|Out-Null
    Control interact 9 110 4|Out-Null
    Control wait 24|Out-Null
    if ((Control screen).screen -ne 'container'){throw 'Anchor panel did not stay open'}
    Control close|Out-Null
    Write-Host 'PASS - anchor panel'
    Control give minecraft:stone 1 | Out-Null
    Control give ae2:item_storage_cell_1k 1 | Out-Null
    Control select 9 | Out-Null
    Control interact 8 110 4 | Out-Null
    Control wait 12 | Out-Null
    Click-Slot (Find-Slot ae2:item_storage_cell_1k 0 35) shift
    Control wait 8 | Out-Null
    Assert-Items ae2:item_storage_cell_1k 2 300 309
    Assert-Items ae2:item_storage_cell_1k 0 0 35
    Click-Slot (Find-Slot minecraft:stone 0 35) shift
    Control wait 8 | Out-Null
    Assert-Items minecraft:stone 0 300 309
    Assert-Items minecraft:stone 1 0 35
    Control close | Out-Null
    Write-Host 'PASS - Drive shift move, no duplicate and no invalid item'
} finally {Stop-World $launch}
