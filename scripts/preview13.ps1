#Requires -Version 7.0
param([switch]$NamedPress,[string]$Probe="",[string]$Package="$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
[string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9")
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-p13-"+[guid]::NewGuid().ToString('N')))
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
    $lines = & $ctl --socket $socket --timeout 120 @args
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



if ($Probe) {
 Copy-Item -LiteralPath $Probe -Destination "$game/horizon-mods/status.hmod"
 'mod.ae2_status_check:true' | Add-Content "$game/horizon-mods.txt" -Encoding ascii
}
$launch=Start-World
try {
    Control tp 1.5 140 4.5|Out-Null
    Control wait 10|Out-Null
    Control fill -9 139 -9 9 139 9 minecraft:stone|Out-Null
    Control setblock 0 140 0 ae2:creative_energy_cell|Out-Null
    Control setblock 0 140 1 ae2:interface|Out-Null
    Control setblock 1 140 0 ae2:drive|Out-Null
    Control command data merge block 1 140 0 '{Items:[{Slot:0b,id:"ae2:item_storage_cell_1k",count:1,components:{"minecraft:custom_data":{"ae2:cell":{k:["minecraft:diamond|0|0|"],a:[L;7L]}}}}]}'|Out-Null
    Control wait 60|Out-Null
    if ($Probe) {
       $reading=Get-ChildItem "$game/saves" -Recurse -Filter grid.txt|Get-Content
       Write-Host "Grid API $reading"
    }
    Control setblock 4 140 0 'minecraft:dispenser[facing=south]'|Out-Null
    Control command data merge block 4 140 0 '{Items:[{Slot:0b,id:"ae2:matter_cannon",count:1,components:{"minecraft:custom_data":{ae2_battery:10000,"ae2:cell":{k:["ae2:red_paint_ball|0|0|"],a:[L;4L]}}}}]}'|Out-Null
    Control command summon minecraft:sheep 4.5 140 3.5 '{NoAI:1b,Color:0b}'|Out-Null
    Control wait 12|Out-Null
    Control setblock 5 140 0 minecraft:redstone_block|Out-Null
    Control wait 18|Out-Null
    $sheep=(Control command data get entity '@e[type=minecraft:sheep,limit=1,sort=nearest]').chat -join ' '
    $dispenser=(Control command data get block 4 140 0 Items).chat -join ' '
    Write-Host ([regex]::Matches($sheep,'[Cc]olor: [^,}]+|Health: [^,}]+').Value -join ' ')
    Write-Host "Dispenser $dispenser"
    Control setblock 1 140 1 ae2:pattern_provider|Out-Null
    Control tp 1.5 140 4.5|Out-Null
    Control wait 10|Out-Null
    Control look-at 1.5 140.5 1.5 | Out-Null
    Control wait 8|Out-Null
    Control interact 1 140 1 south|Out-Null
    Control wait 10 | Out-Null
    Control screenshot "$run/provider.png"|Out-Null
    Control close|Out-Null
    Control wait 5|Out-Null
    Control setblock 1 140 1 ae2:fluix_glass_cable|Out-Null
    Control setblock 1 140 2 'ae2:pattern_access_terminal[facing=south]'|Out-Null
    Control wait 14|Out-Null
    Control interact 1 140 2 south|Out-Null
    Control wait 10|Out-Null
    Control screenshot "$run/access.png"|Out-Null
    Control close|Out-Null
    Control wait 5|Out-Null
    Control setblock 1 140 2 minecraft:air|Out-Null
    Control setblock 1 140 1 ae2:cell_workbench|Out-Null
    Control options-set guiScale 1|Out-Null
    Control wait 8|Out-Null
    Control interact 1 140 1 south|Out-Null
    Control wait 8|Out-Null
    Control options-set guiScale 3|Out-Null
    Control wait 12|Out-Null
    Control screenshot "$run/resize.png"|Out-Null
    Control close|Out-Null
    Control wait 5|Out-Null
    Control setblock 1 140 1 air|Out-Null
    Control look-at 1.5 147 1.5|Out-Null
    Control wait 10|Out-Null
    Control select 1|Out-Null
    Control command item replace entity '@s' weapon.mainhand with ae2:certus_quartz_cutting_knife|Out-Null
    Control give minecraft:gold_ingot 3|Out-Null
    Control wait 8|Out-Null
    for($attempt=0;$attempt -lt 3;$attempt++){
        Control use-item|Out-Null
        Control wait 6|Out-Null
        if((Control state).screen -eq 'container'){break}
    }
    Control wait 8|Out-Null
    # The optional plate probe supplies the name through the menu payload.
    Control wait 6|Out-Null
    if ((Control state).screen -ne 'container') { throw 'Knife screen did not open' }
    # horizon-ctl uses hotbar 0..8 and maps container slots to 300+.
    Click-Slot (Find-Slot minecraft:gold_ingot 0 35)
    Control wait 7|Out-Null
    Control screenshot "$run/knife.png"|Out-Null
    Control menu|ConvertTo-Json -Depth 8|Set-Content "$run/menu13.json"
    Click-Slot 301 shift
    Control wait 10|Out-Null
    Control close|Out-Null
    Control wait 6|Out-Null
    if ($NamedPress) {
        Assert-Items ae2:name_press 1 0 35
        Assert-Items minecraft:gold_ingot 2 0 35
        $stacks=(Control menu).slots.stack
        if (!($stacks | Where-Object { $_.item -eq 'ae2:name_press' -and $_.custom_name -eq 'Teste 13' })) {throw 'Wrong press name'}
        if (!($stacks | Where-Object { $_.item -eq 'ae2:certus_quartz_cutting_knife' -and $_.damage -eq 1 })) {throw 'Wrong knife wear'}
        Write-Host 'PASS - named press cost one ingot and one durability'
    } else {
        Assert-Items ae2:name_press 0 0 35
        Assert-Items minecraft:gold_ingot 3 0 35
        Write-Host 'PASS - blank name keeps the ingot and produces no press'
    }
    if ($Probe -and $reading -notmatch 'diamonds=7'){throw 'Missing diamond count from independent consumer'}
    if ($dispenser -notmatch '8400' -or $dispenser -notmatch '3L'){throw 'Wrong dispenser budget'}
    if ($sheep -notmatch 'Color: 14b|color: "red"' -or $sheep -notmatch 'Health: 8'){throw 'Unexpected color or health'}
    Write-Host 'PASS - dispenser painted sheep without damage'
} finally { Stop-World $launch }
