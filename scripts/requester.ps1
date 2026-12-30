#Requires -Version 7.0
param([Parameter(Mandatory)][string]$Packages,
[string]$Runtime="$env:APPDATA/horizon-launcher/versions/nightly-2026-12-29-fbf1ec3",
[switch]$WithInstalled, [switch]$Lab, [switch]$Chemicals)
$ErrorActionPreference='Stop'
$run=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("ae2-requester-"+[guid]::NewGuid().ToString('N')))
$mods=New-Item -ItemType Directory -Path "$run/game/horizon-mods" -Force
Write-Host "Logs in $run"
$ids=@('ae2_horizon','me_requester_lite')
if($Chemicals){
    $ids+='ae2_chemicals'
    Copy-Item -LiteralPath "$Packages/ae2_chemicals.hmod" -Destination $mods.FullName
}
if($Lab){
    $ids+='ae2_lab'
    Copy-Item -LiteralPath "$Packages/ae2_lab.hmod" -Destination $mods.FullName
}
if($WithInstalled){
    foreach($id in 'jei_horizon','jade_horizon'){
        Copy-Item -LiteralPath "$env:APPDATA/horizon/horizon-mods/$id.hmod" -Destination $mods.FullName
        $ids+=$id
    }
}
foreach($id in 'ae2_horizon','me_requester_lite'){
    Copy-Item -LiteralPath "$Packages/$id.hmod" -Destination $mods.FullName
}
$ids|ForEach-Object {"mod.$($_):true"}|Set-Content "$run/game/horizon-mods.txt" -Encoding ascii
$selected=$ids|Where-Object {$_ -in 'ae2_horizon','me_requester_lite','ae2_lab','ae2_chemicals'}|ForEach-Object {"$($mods.FullName)/$($_).hmod"}
python "$PSScriptRoot/check-addons.py" @selected
if($LASTEXITCODE){throw 'Add-ons must be compiled against the supplied AE2 build'}
$actual=$Runtime
$ReadyWorld=$null
$client=Join-Path $runtime 'horizon-client.exe'
$ctl=Join-Path $runtime 'horizon-ctl.exe'
$game=Join-Path $run game
$env:HORIZON_HOME = $game
$env:HORIZON_NO_AUDIO = '1'
$env:HORIZON_TICK_SCRIPT = Join-Path $run 'clicks.json'
$resources = Join-Path $actual '.local/horizon-client/26.4.1'
if ($env:AE2_TEST_RESOURCES) { $resources = (Resolve-Path -LiteralPath $env:AE2_TEST_RESOURCES).Path }
$socket = Join-Path $run 'horizon.json'
$log = Join-Path $run 'commands.log'
$world = if ($ReadyWorld) { $ReadyWorld } else { 'AE2Auto-' + [guid]::NewGuid().ToString('N').Substring(0, 8) }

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

function Open-Block([int]$x, [int]$z, [int]$blockY = 140) {
    $culture = [System.Globalization.CultureInfo]::InvariantCulture
    Control tp (($x + 0.5).ToString($culture)) 140 (($z + 2.5).ToString($culture)) | Out-Null
    Control select 9 | Out-Null
    Control wait 8 | Out-Null
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        if ((Control interact $x $blockY $z).screen -eq 'container') { return }
        Control wait 7 | Out-Null
    }
    throw "Unable to open block at $x $blockY $z"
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

function Test-Pattern($ingredient, [int[]]$slots, $result, $count) {
    Click-Slot 349
    $item = Find-Slot $ingredient 0 35
    Click-Slot $item
    foreach ($slot in $slots) { Click-Slot $slot }
    Click-Slot $item
    Assert-Items $result $count 345 345
    Click-Slot 347
    Assert-Items ae2:crafting_pattern 1 348 348
    Click-Slot 348 shift
}
function Assert-CellStock($item, [long]$expected) {
    $raw = (Control command data get block 1 140 0 Items).chat -join ' '
    $keys = [regex]::Match($raw,'\bk:\s*\[([^\]]*)\]')
    $counts = [regex]::Match($raw,'\ba:\s*\[L;([^\]]*)\]')
    $amount = 0L
    if($keys.Success -and $counts.Success) {
        $ids = [regex]::Matches($keys.Groups[1].Value,'"([^"]+)"')
        $values = [regex]::Matches($counts.Groups[1].Value,'\d+')
        for($index=0;$index -lt $ids.Count;$index++) {
            if($ids[$index].Groups[1].Value.StartsWith("$item|")) { $amount += [long]$values[$index].Value }
        }
    }
    if($amount -ne $expected){throw "Cell contained $amount of $item, expected $expected. $raw"}
}

$launch=Start-World
try {
    Control options-set guiScale 2|Out-Null
    Control command tp '@p' 2.5 140 3.5|Out-Null
    Control wait 12|Out-Null
    Control fill -5 139 -6 12 139 7 minecraft:smooth_stone | Out-Null
    Control setblock 0 140 0 ae2:creative_energy_cell | Out-Null
    Control setblock 1 140 0 'ae2:drive[facing=south]' | Out-Null
    Control setblock 2 140 0 ae2:fluix_glass_cable | Out-Null
    Control setblock 2 141 0 ae2:fluix_glass_cable | Out-Null
    Control setblock 2 141 1 'ae2:pattern_encoding_terminal[facing=south]' | Out-Null
    Control setblock 2 140 1 'ae2:crafting_terminal[facing=south]' | Out-Null
    Control setblock 3 140 0 ae2:pattern_provider | Out-Null
    Control setblock 4 140 0 ae2:molecular_assembler | Out-Null
    Control setblock 3 140 -1 ae2:4k_crafting_storage | Out-Null
    Control setblock 4 140 -1 ae2:crafting_accelerator | Out-Null
    Control command item replace block 1 140 0 container.0 with ae2:item_storage_cell_1k | Out-Null
    if($Chemicals){
        Control command item replace block 1 140 0 container.9 with ae2_chemicals:chemical_storage_cell_1k | Out-Null
    }
    # Keep the real modifier held as well as sending quick-move clicks.
    Control give minecraft:stone 17 | Out-Null
    Control give minecraft:dirt 9 | Out-Null
    Control give minecraft:apple 5 | Out-Null
    Open-Block 2 1
    Control key shift down | Out-Null
    try {
        Control wait 12 | Out-Null
        Click-Slot (Find-Slot minecraft:stone 0 35) shift
        $stone = Find-Slot minecraft:stone 300 326
        $dirt = Find-Slot minecraft:dirt 0 35
        $apple = Find-Slot minecraft:apple 0 35
        Control click-slot $dirt shift | Out-Null
        Control click-slot $apple shift | Out-Null
        Control wait 5 | Out-Null
        Assert-Items minecraft:stone 1 $stone $stone
        Assert-Items minecraft:dirt 1 300 326
        Assert-Items minecraft:apple 1 300 326
        Assert-CellStock minecraft:stone 17
        Assert-CellStock minecraft:dirt 9
        Assert-CellStock minecraft:apple 5
        Write-Host 'PASS - three quick deposits shown before Shift release, first slot stable'
    } finally { Control key shift up | Out-Null }
    Control wait 10 | Out-Null
    foreach ($item in 'minecraft:stone','minecraft:dirt','minecraft:apple') {
        Click-Slot (Find-Slot $item 300 326) shift
    }
    Control close | Out-Null
    Control wait 10 | Out-Null
    Control command clear '@p' | Out-Null
    Control give ae2:blank_pattern 1 | Out-Null
    Control give minecraft:oak_log 3 | Out-Null

    Open-Block 2 1 141
    Click-Slot (Find-Slot ae2:blank_pattern 0 35) shift
    Test-Pattern minecraft:oak_log @(336) minecraft:oak_planks 4
    Control close | Out-Null
    Open-Block 3 0
    Click-Slot (Find-Slot ae2:crafting_pattern 0 35)
    Click-Slot 300
    Control close | Out-Null
    Open-Block 2 1
    Click-Slot (Find-Slot minecraft:oak_log 0 35) shift
    Assert-Items minecraft:oak_log 1 300 326
    Assert-CellStock minecraft:oak_log 3
    Assert-Items minecraft:oak_planks 1 300 326

    Control close|Out-Null
    if($Lab){
        Control setblock 0 140 -1 ae2_lab:monitor|Out-Null
        Control setblock 1 140 -1 ae2:inscriber|Out-Null
        Control command data merge block 1 140 -1 '{Items:[{Slot:4b,id:"ae2_lab:probe_card",count:1}]}'|Out-Null
        Control wait 24|Out-Null
        $probe=(Control command data get block 1 140 -1).chat -join ' '
        if($probe -notmatch 'lab_online: 1b'){throw "Upgrade callback failed. $probe"}
        Control command item replace block 1 140 0 container.1 from block 1 140 0 container.0|Out-Null
        Control command item replace block 1 140 0 container.0 with ae2_lab:stone_cell|Out-Null
        Control give minecraft:cobblestone 25|Out-Null
        Open-Block 2 1
        Click-Slot (Find-Slot minecraft:cobblestone 0 35) shift
        Control close|Out-Null
        $cell=(Control command data get block 1 140 0 Items).chat -join ' '
        if($cell -notmatch 'ae2_lab:stones".*25L'){throw "Add-on cell failed. $cell"}
        Control tp 0.5 140 -3.5|Out-Null
        Control wait 10|Out-Null
        Control interact 0 140 -1|Out-Null
        Write-Host 'PASS - network monitor, diagnostic upgrade and add-on cell'
    }
    Control setblock 0 140 1 me_requester_lite:requester|Out-Null
    Control command item replace entity '@p' hotbar.8 with minecraft:oak_planks 8|Out-Null
    Control tp 0.5 140 3.5|Out-Null
    Control select 9|Out-Null
    Control wait 10|Out-Null
    Control interact 0 140 1|Out-Null
    Control wait 150|Out-Null
    $state=(Control command data get block 0 140 1).chat -join ' '
    Write-Host $state
    if($state -notmatch 'keep: 8' -or $state -notmatch 'status: 2'){throw 'Requester did not reach target'}
    Assert-CellStock minecraft:oak_planks 8
    Assert-CellStock minecraft:oak_log 1
    Write-Host 'PASS - two logs crafted into eight planks by the requester'
}finally{Stop-World $launch}
$launch=Start-World
try {
    Control wait 60|Out-Null
    Assert-CellStock minecraft:oak_planks 8
    Assert-CellStock minecraft:oak_log 1
    $state=(Control command data get block 0 140 1).chat -join ' '
    if($state -notmatch 'keep: 8' -or $state -notmatch 'status: 2'){throw "State after reload $state"}
    if($Lab){
        $cell=(Control command data get block 1 140 0 Items).chat -join ' '
        if($cell -notmatch 'ae2_lab:stones".*25L'){throw "Cell lost stock after reload. $cell"}
    }
    if($Chemicals){
        $cell=(Control command data get block 1 140 0 Items).chat -join ' '
        if($cell -notmatch 'ae2_chemicals:chemical_storage_cell_1k'){throw "Missing chemical cell after reload. $cell"}
        Write-Host 'PASS - chemical and item cells in the same drive after reload'
    }
    Write-Host 'PASS - requester restored its target without a duplicate job'
}finally{Stop-World $launch}
