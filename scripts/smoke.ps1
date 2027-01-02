#Requires -Version 7.0
# Launch a disposable local world without changing the player's mod list, options or saves.
param(
    [string] $Package = "$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
    [string] $Runtime = "$env:APPDATA/horizon-launcher/versions/nightly-2027-01-01-0632bb9",
    [string] $Minecraft = '26.4.1',
    [switch] $LoadOnly
)
$ErrorActionPreference = 'Stop'
$client = (Resolve-Path -LiteralPath "$Runtime/horizon-client.exe").Path
$ctl = (Resolve-Path -LiteralPath "$Runtime/horizon-ctl.exe").Path
$resources = Join-Path $Runtime ".local/horizon-client/$Minecraft"
if ($env:AE2_TEST_RESOURCES) { $resources = (Resolve-Path -LiteralPath $env:AE2_TEST_RESOURCES).Path }
$source = (Resolve-Path -LiteralPath $Package).Path
$run = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "ae2-$([guid]::NewGuid().ToString('N'))")
$game = Join-Path $run.FullName game
$socket = Join-Path $run.FullName horizon.json
New-Item -ItemType Directory -Path "$game/horizon-mods" | Out-Null
Copy-Item -LiteralPath $source -Destination "$game/horizon-mods/ae2.hmod"
Set-Content -LiteralPath "$game/horizon-mods.txt" -Value 'mod.ae2_horizon:true' -Encoding ascii
Write-Host "Test world and logs in $game"

function Invoke-HorizonControl {
    $json = & $ctl --socket $socket --timeout 300 @args
    if ($LASTEXITCODE) { throw "horizon-ctl failed ($LASTEXITCODE) $args $json" }
    ($json -join [Environment]::NewLine) | ConvertFrom-Json
}

$oldHome = $env:HORIZON_HOME
$oldAudio = $env:HORIZON_NO_AUDIO
try {
    $env:HORIZON_HOME = $game
    $env:HORIZON_NO_AUDIO = '1'
    $launch = Invoke-HorizonControl launch --game $client --world AE2Smoke --creative --seed 17 --wait --offscreen `
        --resources $resources --game-dir $game --home $game --render-distance 3 --width 1280 --height 720
    try {
        Invoke-HorizonControl command tp '@p' 4.5 140 3.5 | Out-Null
        Invoke-HorizonControl wait 12 | Out-Null
        $log = Join-Path $run.FullName 'horizon.log'
        if (Select-String -Path $log -Pattern 'stopped its group|Mod parts refused|fatal error|panicked|Faulty loot table ae2:' -Quiet) {
            throw "AE2 failed to initialize. See $log"
        }
        if ($LoadOnly) {
            Invoke-HorizonControl setblock 0 140 0 ae2:drive | Out-Null
            Invoke-HorizonControl wait 20 | Out-Null
            $result = Invoke-HorizonControl command execute if block 0 140 0 ae2:drive run say AE2-LOADED
            if (($result.chat -join '') -notmatch 'AE2-LOADED' -or
                (Select-String -Path $log -Pattern 'stopped its group|fatal error|panicked' -Quiet)) {
                throw "Drive test failed. See $log"
            }
            Write-Host 'PASS - AE2 initialized and Drive placed'
            return
        }
        foreach ($x in 4,5) {
            $chest = if ($x -eq 4) { 'ae2:sky_stone_chest' } else { 'ae2:smooth_sky_stone_chest' }
            Invoke-HorizonControl setblock $x 140 0 "$chest[facing=south]" | Out-Null
            Invoke-HorizonControl command item replace block $x 140 0 container.35 with minecraft:apple 3 | Out-Null
            $data = (Invoke-HorizonControl command data get block $x 140 0 Items).chat -join ' '
            if ($data -notmatch 'minecraft:apple' -or $data -notmatch 'Slot: 35b') { throw "$chest slot 35 failed. $data" }
        }
        # Gravity test with a landing platform and a separate supported fuse.
        Invoke-HorizonControl setblock 11 139 0 minecraft:obsidian | Out-Null
        Invoke-HorizonControl setblock 15 139 0 minecraft:obsidian | Out-Null
        Invoke-HorizonControl setblock 15 143 0 ae2:tiny_tnt | Out-Null
        Invoke-HorizonControl setblock 14 143 0 minecraft:redstone_block | Out-Null
        Invoke-HorizonControl wait 24 | Out-Null
        $fall = (Invoke-HorizonControl command data get block 15 140 0).chat -join ' '
        if ($fall -notmatch 'ae2_fuse: [1-9]') { throw "Falling fuse failed. $fall" }
        Write-Host 'PASS - primed Tiny TNT fell three blocks with its fuse'
        Invoke-HorizonControl setblock 11 140 0 ae2:tiny_tnt | Out-Null
        Invoke-HorizonControl setblock 12 140 0 minecraft:glass | Out-Null
        Invoke-HorizonControl setblock 10 140 0 minecraft:redstone_block | Out-Null
        Invoke-HorizonControl wait 20 | Out-Null
        $data = (Invoke-HorizonControl command data get block 11 140 0).chat -join ' '
        if ($data -notmatch 'ae2_fuse: [1-9]') { throw "Fuse failed. $data" }
        Invoke-HorizonControl wait 75 | Out-Null
        $result = (Invoke-HorizonControl command execute if block 12 140 0 minecraft:air run say AE2-PASS).chat -join ' '
        if ($result -notmatch 'AE2-PASS') { throw 'Tiny TNT did not break adjacent glass' }
        Write-Host 'PASS — world startup, both chest inventories and Tiny TNT'

        # Three perpendicular pylon lines with a shared corner. All commands
        # target this script's disposable game directory.
        Invoke-HorizonControl fill 0 140 0 3 140 0 ae2:spatial_pylon | Out-Null
        Invoke-HorizonControl fill 0 141 0 0 143 0 ae2:spatial_pylon | Out-Null
        Invoke-HorizonControl fill 0 140 1 0 140 3 ae2:spatial_pylon | Out-Null
        Invoke-HorizonControl setblock -1 140 0 ae2:energy_cell | Out-Null
        Invoke-HorizonControl command data merge block -1 140 0 '{energy:190000000}' | Out-Null
        Invoke-HorizonControl setblock -2 140 0 ae2:spatial_io_port | Out-Null
        Invoke-HorizonControl setblock 1 141 1 minecraft:chest | Out-Null
        Invoke-HorizonControl setblock 2 141 2 minecraft:bedrock | Out-Null
        Invoke-HorizonControl command item replace block 1 141 1 container.6 with minecraft:emerald 17 | Out-Null
        Invoke-HorizonControl command item replace block -2 140 0 container.0 with ae2:spatial_storage_cell_2 | Out-Null

        function Invoke-SpatialPulse {
            Invoke-HorizonControl setblock -3 140 0 minecraft:air | Out-Null
            Invoke-HorizonControl wait 8 | Out-Null
            Invoke-HorizonControl setblock -3 140 0 minecraft:redstone_block | Out-Null
            Invoke-HorizonControl wait 65 | Out-Null
            (Invoke-HorizonControl command data get block -2 140 0).chat -join ' '
        }
        function Assert-SpatialChest {
            $chestData = (Invoke-HorizonControl command data get block 1 141 1 Items).chat -join ' '
            if ($chestData -notmatch 'minecraft:emerald' -or $chestData -notmatch 'Slot: 6b' -or $chestData -notmatch 'count: 17') {
                throw "Wrong chest contents $chestData"
            }
        }
        $refusal = Invoke-SpatialPulse
        if ($refusal -notmatch 'invalid_blocks' -or $refusal -notmatch 'Slot: 0b' -or $refusal -match 'ae2:spatial_plot') {
            throw "Unsafe capture of protected block $refusal"
        }
        Assert-SpatialChest
        $charge = (Invoke-HorizonControl command data get block -1 140 0).chat -join ' '
        if ($charge -notmatch 'energy: (\d+)' -or [long]$Matches[1] -lt 180000000) { throw "Charge after rejection $charge" }
        Invoke-HorizonControl setblock 2 141 2 minecraft:diamond_block | Out-Null
        Invoke-HorizonControl command summon minecraft:pig 2.5 142 2.5 '{NoAI:1b,NoGravity:1b,Tags:["ae2_traveller"]}' | Out-Null
        $capture = Invoke-SpatialPulse
        if ($capture -notmatch 'complete' -or $capture -notmatch 'Slot: 1b' -or $capture -notmatch 'ae2:spatial_plot') {
            throw "Spatial capture failed $capture"
        }
        $away = (Invoke-HorizonControl command execute in ae2_horizon:spatial_storage positioned 193.5 65 193.5 if entity '@e[tag=ae2_traveller,distance=..2]' run say AE2-AWAY).chat -join ' '
        if ($away -notmatch 'AE2-AWAY') { throw 'Spatial traveller missing from plot' }
        $empty = (Invoke-HorizonControl command execute if block 1 141 1 minecraft:air if block 2 141 2 minecraft:air run say AE2-EMPTY).chat -join ' '
        if ($empty -notmatch 'AE2-EMPTY') { throw 'Source was not cleared' }
        Invoke-HorizonControl command item replace block -2 140 0 container.0 from block -2 140 0 container.1 | Out-Null
        Invoke-HorizonControl command item replace block -2 140 0 container.1 with minecraft:air | Out-Null
        $restore = Invoke-SpatialPulse
        if ($restore -notmatch 'complete' -or $restore -notmatch 'Slot: 1b') { throw "Spatial restore failed $restore" }
        Assert-SpatialChest
        $back = (Invoke-HorizonControl command execute positioned 2.5 142 2.5 if entity '@e[tag=ae2_traveller,distance=..1]' run say AE2-BACK).chat -join ' '
        if ($back -notmatch 'AE2-BACK') { throw 'Spatial traveller did not return' }
        $returned = (Invoke-HorizonControl command execute if block 2 141 2 minecraft:diamond_block run say AE2-RETURNED).chat -join ' '
        if ($returned -notmatch 'AE2-RETURNED') { throw 'Diamond block did not return' }
        $charge = (Invoke-HorizonControl command data get block -1 140 0).chat -join ' '
        if ($charge -notmatch 'energy: (\d+)' -or [long]$Matches[1] -gt 122500000 -or [long]$Matches[1] -lt 110000000) {
            throw "Expected two payments of 33750 AE plus idle drain. $charge"
        }
        Write-Host 'PASS — protected block refused, spatial chest and diamond block round trip'

        function Assert-PreviewSlot([int]$Slot, [string]$Id) {
            # Result extraction and its remainders arrive from the server separately.
            foreach($attempt in 1..10){
                Invoke-HorizonControl wait 3 | Out-Null
                $items=(Invoke-HorizonControl menu).slots
                if ($items | Where-Object { $_.slot -eq $Slot -and $_.stack.item -eq $Id }) { return }
            }
            $actual=$items | ForEach-Object { "$($_.slot)=$($_.stack.item)" }
            throw "Expected $Id in slot $Slot. Menu $actual"
        }
        function Invoke-PreviewGrid([string]$Base, [string]$Part, [string]$Result) {
            # Allow the previous menu to return its remainder before clearing the player.
            Invoke-HorizonControl wait 12 | Out-Null
            Invoke-HorizonControl command clear '@p' | Out-Null
            Invoke-HorizonControl wait 5 | Out-Null
            Invoke-HorizonControl give $Base 1 | Out-Null
            Invoke-HorizonControl give $Part 1 | Out-Null
            Invoke-HorizonControl select 9 | Out-Null
            Invoke-HorizonControl wait 8 | Out-Null
            Invoke-HorizonControl interact 6 140 2 | Out-Null
            Invoke-HorizonControl wait 6 | Out-Null
            Assert-PreviewSlot 0 $Base
            Assert-PreviewSlot 1 $Part
            foreach($slot in 0,100,1,101){
                Invoke-HorizonControl click-slot $slot | Out-Null
                Invoke-HorizonControl wait 3 | Out-Null
            }
            Invoke-HorizonControl wait 5 | Out-Null
            Assert-PreviewSlot 200 $Result
            Invoke-HorizonControl click-slot 200 | Out-Null
        }
        Invoke-HorizonControl fill 4 139 0 12 139 6 minecraft:smooth_stone | Out-Null
        Invoke-HorizonControl tp 6.5 140 4.5 | Out-Null
        Invoke-HorizonControl command gamemode survival '@p' | Out-Null
        Invoke-HorizonControl command clear '@p' | Out-Null
        Invoke-HorizonControl give ae2:certus_quartz_crystal 1 | Out-Null
        Invoke-HorizonControl wait 10 | Out-Null
        $result=(Invoke-HorizonControl command execute if entity '@p[advancements={ae2:main/certus=true}]' run say CERTUS-PASS).chat -join ' '
        if($result -notmatch 'CERTUS-PASS'){throw "Certus advancement failed. $result"}
        Invoke-HorizonControl setblock 6 140 2 ae2:crafting_unit | Out-Null
        foreach($part in 'cell_component_4k','engineering_processor'){
            Invoke-HorizonControl command item replace entity '@p' weapon.mainhand with "ae2:$part" | Out-Null
            Invoke-HorizonControl wait 10 | Out-Null
            Invoke-HorizonControl interact 6 140 2 | Out-Null
            Invoke-HorizonControl wait 8 | Out-Null
            $cpu=(Invoke-HorizonControl command data get block 6 140 2).chat -join ' '
            $expected=if($part -eq 'cell_component_4k'){'ae2:4k_crafting_storage'}else{'ae2:crafting_accelerator'}
            if($cpu -notmatch $expected){throw "CPU swap failed. $cpu"}
        }
        $refund=(Invoke-HorizonControl command data get entity '@p' Inventory).chat -join ' '
        if($refund -notmatch 'ae2:cell_component_4k'){throw "CPU refund missing. $refund"}
        Write-Host 'PASS - survival advancement, CPU upgrade and refund'
        Invoke-HorizonControl command gamemode creative '@p' | Out-Null
        Invoke-HorizonControl setblock 6 140 2 minecraft:crafting_table | Out-Null
        Invoke-PreviewGrid ae2:wireless_terminal ae2:energy_card ae2:wireless_terminal
        Invoke-HorizonControl wait 6 | Out-Null
        Invoke-HorizonControl click-slot 100 | Out-Null
        Assert-PreviewSlot 200 ae2:energy_card
        Invoke-HorizonControl click-slot 200 | Out-Null
        Invoke-HorizonControl wait 6 | Out-Null
        Invoke-HorizonControl click-slot 1 | Out-Null
        Assert-PreviewSlot 100 ae2:wireless_terminal
        Invoke-HorizonControl close | Out-Null
        Invoke-PreviewGrid ae2:item_storage_cell_1k ae2:cell_component_4k ae2:item_storage_cell_4k
        Invoke-HorizonControl click-slot 0 | Out-Null
        Assert-PreviewSlot 100 ae2:cell_component_1k
        Invoke-HorizonControl close | Out-Null
        Write-Host 'PASS - crafting table energy card round trip and cell upgrade remainder'
        Invoke-PreviewGrid ae2:red_glass_cable minecraft:snowball ae2:fluix_glass_cable
        Invoke-HorizonControl close | Out-Null
        Invoke-PreviewGrid ae2:dark_monitor ae2:level_emitter ae2:storage_monitor
        Invoke-HorizonControl close | Out-Null
        Invoke-PreviewGrid ae2:monitor ae2:level_emitter ae2:storage_monitor
        Invoke-HorizonControl close | Out-Null
        Write-Host 'PASS - snowball cable cleaning and both additional monitor variants'
        Invoke-HorizonControl fill 7 140 0 11 140 4 minecraft:glass | Out-Null
        Invoke-HorizonControl setblock 9 140 2 minecraft:water | Out-Null
        Invoke-HorizonControl setblock 9 141 2 minecraft:water | Out-Null
        $reactions=@{
            certus_quartz_dust='certus_quartz_crystal'
            quartz_block='damaged_budding_quartz'
            damaged_budding_quartz='chipped_budding_quartz'
            chipped_budding_quartz='flawed_budding_quartz'
            fluix_dust='fluix_crystal'
        }
        foreach($inputId in $reactions.Keys){
            Invoke-HorizonControl command kill '@e[type=minecraft:item]' | Out-Null
            foreach($id in 'charged_certus_quartz_crystal',$inputId){
                $nbt='{Item:{id:"ae2:'+$id+'",count:1},PickupDelay:300s}'
                Invoke-HorizonControl command summon minecraft:item 9.5 140.1 2.5 $nbt | Out-Null
            }
            Invoke-HorizonControl wait 14 | Out-Null
            $item=(Invoke-HorizonControl command data get entity '@e[type=minecraft:item,sort=nearest,limit=1]' Item).chat -join ' '
            if($item -notmatch "ae2:$($reactions[$inputId])"){throw "Failed reaction with $inputId. $item"}
            if($inputId -eq 'certus_quartz_dust' -and $item -notmatch 'count: 2'){throw "Wrong dust yield. $item"}
        }
        if (Select-String -Path $log -Pattern 'stopped its group|fatal error|panicked' -Quiet) {
            throw "AE2 stopped during smoke test. See $log"
        }
        Write-Host 'PASS - four Certus transformations and Fluix dust'
    } finally {
        $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
        Invoke-HorizonControl quit | Out-Null
        if ($process -and !$process.WaitForExit(20000)) { throw 'Game failed to shut down' }
    }
} finally {
    $env:HORIZON_HOME = $oldHome
    $env:HORIZON_NO_AUDIO = $oldAudio
}
