#Requires -Version 7.0
# Launch a disposable local world without changing the player's mod list, options or saves.
param(
    [string] $Package = "$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
    [string] $Runtime = "$env:APPDATA/horizon-launcher/versions/nightly-2026-12-25-0342a42",
    [string] $Minecraft = '26.4.1'
)
$ErrorActionPreference = 'Stop'
$client = (Resolve-Path -LiteralPath "$Runtime/horizon-client.exe").Path
$ctl = (Resolve-Path -LiteralPath "$Runtime/horizon-ctl.exe").Path
$resources = (Resolve-Path -LiteralPath "$Runtime/.local/horizon-client/$Minecraft").Path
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
    $json = & $ctl --socket $socket --timeout 120 @args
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
        $probe=Start-ThreadJob -ArgumentList $game,$run.FullName -ScriptBlock {
            param($game,$dir)
            $until=(Get-Date).AddSeconds(15)
            do {
                $f="$game/saves/AE2Smoke/horizon-mod-data/ae2_horizon/spatial-transition.nbt"
                if ([IO.File]::Exists($f)){
                    try {
                        $bytes=[IO.File]::ReadAllBytes($f)
                        if ($bytes.Length -gt 256) {
                            [IO.File]::WriteAllBytes("$dir/record.nbt",$bytes)
                            return $f
                        }
                    } catch {}
                }
                [Threading.Thread]::Sleep(1)
            } while ((Get-Date) -lt $until)
        }
        Start-Sleep -Milliseconds 450
        $capture = Invoke-SpatialPulse
        if ($capture -notmatch 'complete' -or $capture -notmatch 'Slot: 1b' -or $capture -notmatch 'ae2:spatial_plot') {
            throw "Spatial capture failed $capture"
        }
        $empty = (Invoke-HorizonControl command execute if block 1 141 1 minecraft:air if block 2 141 2 minecraft:air run say AE2-EMPTY).chat -join ' '
        if ($empty -notmatch 'AE2-EMPTY') { throw 'Source was not cleared' }
        $path=Receive-Job $probe -Wait
        if (!$path -or (Test-Path $path)){ throw "Record not captured or not finalized. $path" }
        Write-Host "PASS - captured a complete journal from $path"
    } finally {
        $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
        Invoke-HorizonControl quit | Out-Null
        if ($process -and !$process.WaitForExit(20000)) { throw 'Game failed to shut down' }
    }
    Copy-Item -LiteralPath "$run/record.nbt" -Destination $path
    $launch = Invoke-HorizonControl launch --game $client --world AE2Smoke --creative --seed 17 --wait --offscreen `
        --resources $resources --game-dir $game --home $game --render-distance 3 --width 1280 --height 720
    try {
        Invoke-HorizonControl wait 125 |Out-Null
        $d=(Invoke-HorizonControl command data get block -2 140 0).chat -join ' '
        Write-Host $d
        if ((Test-Path $path) -or $d -notmatch 'Slot: 1b' -or $d -notmatch 'ae2:spatial_plot'){throw 'Pending commit was not recognized'}
        Write-Host "PASS - recovery recognized committed output"
        Invoke-HorizonControl command item replace block -2 140 0 container.0 from block -2 140 0 container.1 | Out-Null
        Invoke-HorizonControl command item replace block -2 140 0 container.1 with minecraft:air | Out-Null
        $restore = Invoke-SpatialPulse
        if ($restore -notmatch 'complete' -or $restore -notmatch 'Slot: 1b') { throw "Spatial restore failed $restore" }
        Assert-SpatialChest
        $returned = (Invoke-HorizonControl command execute if block 2 141 2 minecraft:diamond_block run say AE2-RETURNED).chat -join ' '
        if ($returned -notmatch 'AE2-RETURNED') { throw 'Diamond block did not return' }
        $charge = (Invoke-HorizonControl command data get block -1 140 0).chat -join ' '
        if ($charge -notmatch 'energy: (\d+)' -or [long]$Matches[1] -gt 122500000 -or [long]$Matches[1] -lt 110000000) {
            throw "Expected two payments of 33750 AE plus idle drain. $charge"
        }
        Write-Host "PASS - chest and diamond restored once after recovery"
    } finally {
        $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
        Invoke-HorizonControl quit | Out-Null
        if ($process -and !$process.WaitForExit(20000)) { throw 'Game failed to shut down' }
    }
    # This record predates the restore. Its cell still matches, its two regions do not.
    Copy-Item -LiteralPath "$run/record.nbt" -Destination $path
    $launch = Invoke-HorizonControl launch --game $client --world AE2Smoke --creative --seed 17 --wait --offscreen `
        --resources $resources --game-dir $game --home $game --render-distance 3 --width 1280 --height 720
    try {
        Invoke-HorizonControl wait 125 | Out-Null
        $port = (Invoke-HorizonControl command data get block -2 140 0).chat -join ' '
        if ($port -notmatch 'recovery_conflict' -or $port -notmatch 'Slot: 1b' -or !(Test-Path -LiteralPath $path)) {
            throw "A stale record must be retained for investigation. $port"
        }
        Assert-SpatialChest
        $block = (Invoke-HorizonControl command execute if block 2 141 2 minecraft:diamond_block run say AE2-INTACT).chat -join ' '
        if ($block -notmatch 'AE2-INTACT') { throw 'Stale recovery changed the restored region' }
        Write-Host 'PASS - stale record blocked without overwriting the restored region'
    } finally {
        $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
        Invoke-HorizonControl quit | Out-Null
        if ($process -and !$process.WaitForExit(20000)) { throw 'Game failed to shut down' }
    }
} finally {
    $env:HORIZON_HOME = $oldHome
    $env:HORIZON_NO_AUDIO = $oldAudio
}
