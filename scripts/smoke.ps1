#Requires -Version 7.0
# Launch a disposable local world without changing the player's mod list, options or saves.
param(
    [string] $Package = "$PSScriptRoot/../target/horizon-mod/ae2_horizon.hmod",
    [string] $Runtime = "$env:APPDATA/horizon-launcher/versions/nightly-2026-12-24-ee172b7",
    [string] $Minecraft = '26.4.1'
)
$ErrorActionPreference = 'Stop'
$client = (Resolve-Path -LiteralPath "$Runtime/horizon-client.exe").Path
$ctl = (Resolve-Path -LiteralPath "$Runtime/horizon-ctl.exe").Path
$resources = (Resolve-Path -LiteralPath "$Runtime/.local/horizon-client/$Minecraft").Path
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
        foreach ($x in 4,5) {
            $chest = if ($x -eq 4) { 'ae2:sky_stone_chest' } else { 'ae2:smooth_sky_stone_chest' }
            Invoke-HorizonControl setblock $x 140 0 "$chest[facing=south]" | Out-Null
            Invoke-HorizonControl command item replace block $x 140 0 container.35 with minecraft:apple 3 | Out-Null
            $data = (Invoke-HorizonControl command data get block $x 140 0 Items).chat -join ' '
            if ($data -notmatch 'minecraft:apple' -or $data -notmatch 'Slot: 35b') { throw "$chest slot 35 failed. $data" }
        }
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
    } finally {
        $process = Get-Process -Id $launch.launch.pid -ErrorAction SilentlyContinue
        Invoke-HorizonControl quit | Out-Null
        if ($process -and !$process.WaitForExit(20000)) { throw 'Game failed to shut down' }
    }
} finally {
    $env:HORIZON_HOME = $oldHome
    $env:HORIZON_NO_AUDIO = $oldAudio
}
