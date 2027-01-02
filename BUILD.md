# Building AE2 Horizon

This preview targets Nightly 2027-01-01 (Minecraft 26.4.1) and uses the Horizon SDK for `0632bb989214233e82dcd837950a521c15d97d02` and Rust `1.99.1` (`58cf8f9c35b355199727627d07ae34a4e2846d67`). The packaged `Cargo.toml` points to the SDK's local API path.

The SDK build is pinned under `[package.metadata.horizon]`. From a clean checkout run `cargo horizon-mod build --wasm` to fetch it and build the package. Run `cargo test --locked --lib` after the SDK is present.

The release archive includes the Rust source, lockfile, data, visual assets and attribution notices. See the [Horizon SDK documentation](https://playhorizon.dev/docs/make-a-mod) and [NOTICE](NOTICE).

## Storage performance check

Use the same toolchain, profile and machine for both runs. This command optimizes the AE2 crate and runs only the manual benchmark.

```powershell
cargo test --locked --lib --config profile.test.package.ae2-horizon-drive.opt-level=2 storage_hot_paths -- --ignored --nocapture
```

Each number is the median of seven runs after a warm-up. Mounting uses empty test cells across eight priorities. The two fresh display cases each mount 200 cells and produce an identical map of 2,000 variants. The other cases use an already indexed inventory with 2,000 variants across 200 cells. They exclude host calls, loading block entities and rendering. Use the regular tests for correctness. There are no timing thresholds for CI.

Replace `storage_hot_paths` with `cell_component_reads` to compare the previous component copy with a borrowed read of a 63-type cell. Both cases measure only access to the saved compound.

## In-game check on Windows

After building the package, run `pwsh -File scripts/smoke.ps1` with the pinned Nightly installed.
Use `-Runtime` for another installation directory or `-Package` for a different build.
The test launches the client offscreen, loads the package alone, checks both sky stone
chests, the Tiny TNT fuse, rejection of a protected block and a spatial storage round trip, then quits. It leaves a temporary game directory with logs
at the path printed on startup. No existing worlds or launcher settings are used.

## Add-on integration check

The requester fixture is [ME Requester Lite by Thomas Tse](https://github.com/thomasxd24/ae2-horizon-me-requester-lite/tree/6535c291eb9552d5c41d3c98ca24ec09f4455062). Use Python 3.11+ and PowerShell 7. The setup script prepares a separate project under `target`, reuses the SDK and lockfile, and updates the dependency constraint. It leaves the original checkout intact.

```powershell
git clone https://github.com/thomasxd24/ae2-horizon-me-requester-lite.git ../me-requester-lite
git -C ../me-requester-lite checkout --detach 6535c291eb9552d5c41d3c98ca24ec09f4455062
python scripts/prepare-requester.py ../me-requester-lite
Push-Location target/requester-lite
cargo horizon-mod build --wasm
Pop-Location
$packages = "target/requester-lite/target/horizon-mod"
pwsh -File scripts/requester.ps1 -Packages $packages
```

The script checks the exact Wasm links before starting a disposable offscreen world. It encodes a pattern for oak planks, inserts three logs, configures the requested quantity, verifies eight planks and one remaining log, then reloads the world to check persistence. Use `-WithInstalled` to include Jade and JEI from their default catalog filenames. Add `-Chemicals` with a compatible `ae2_chemicals.hmod` in the same folder to keep a chemical cell in slot 10 of the drive alongside the item cell, including across reload. Use `scripts/chemicals.ps1` for actual transfer checks. Add `-Lab` when the **same build** of AE2, ME Requester Lite and the [lab example](examples/ae2_lab) are present in the package folder. This also tests the card effect, monitor interaction and persistence of 25 cobblestone in an add-on cell.

When building a combined test group, generate the lab first. In the test copy of the requester add `ae2_lab = { package = "ae2-lab", path = "../ae2_lab" }` under Cargo dependencies and `ae2_lab = { version = ">=0.1.0", reason = "Multi-addon regression test" }` under the Horizon dependencies, then build the requester again. Distribute a clean pair build for users who do not install the lab. The checker rejects missing or mismatched dependencies.

## Preview 13 checks

The launcher can share prepared assets across installs. Tests read the selected runtime’s `.local/horizon-client/26.4.1` and keep writes in isolated test homes. If the client exits with code 78 because that directory is not registered, launch the pinned version with Play or set `AE2_TEST_RESOURCES` to the official output of `horizon-prepare` for the same version. The client checks registration separately from the asset checker. The asset checker defaults to the pinned Windows Nightly.

Run `pwsh -File scripts/preview13.ps1 -Package "$packages/ae2_horizon.hmod"` to exercise the new dispenser, the knife menu, scale changes and the provider screens. The CLI only types in vanilla screens, so the knife test covers blank-name refusal. The second probe below tests named plates without keyboard input.

To check the independent extension, build a separate Horizon SDK mod with the ID `ae2_status_check`, files `scripts/status-probe.rs.in` as `src/lib.rs` and `src/api/status.rs` as `src/status.rs`, without an AE2 library dependency. Add `-Probe path/to/ae2_status_check.hmod` to the command above. Use this fixture only in the test world. It reads the Interface at (0, 140, 1) and writes its result to its own world data directory.

For the positive knife test, replace the probe’s `src/lib.rs` with `scripts/plate-probe.rs.in`, rebuild the probe and pass both `-NamedPress` and `-Probe path/to/ae2_status_check.hmod`. This test fixture sends the name "Teste 13" once through the knife menu payload. The test checks the output name, remaining gold and knife wear. Never install either fixture in the player profile.

## Regression checks

Run the following with the same pair of packages you plan to install. Each client starts
in a new temporary folder. If your launcher has not registered its resources yet, use
`horizon-prepare --prepare` as described in the game's PLAY.txt with your own installed
copy. Point `AE2_TEST_RESOURCES` to its output directory for 26.4.1.

```powershell
python scripts/check-preview11.py
pwsh -File scripts/smoke.ps1 -Package "$pair/ae2_horizon.hmod"
pwsh -File scripts/bridge.ps1 -Package "$pair/ae2_horizon.hmod"
pwsh -File scripts/recovery.ps1 -Package "$pair/ae2_horizon.hmod"
pwsh -File scripts/requester.ps1 -Packages $pair -WithInstalled
```

The recovery fixture restores an actual transition record after a clean shutdown. It checks
a completed transaction followed by one restore. This simulates a leftover record. It
does not test a power loss or torn region files.

### Compatibility data for local group builds

The local group packer used here omits `uses.json`. For this build we ran the Horizon source scanner separately
on each package. Use the SDK release's verified `surface.json`. Build
`scripts/scan-uses.rs.in` as a standalone Cargo binary with path dependencies
`horizon-mod-package` (features `index`, `prebuilt`, `scan`) and `horizon-mod-surface` from the same Horizon source tree. The scanner accepts only
ordinary mods without game code. The SDK commit must match the project pin.

```powershell
$pin = "0632bb989214233e82dcd837950a521c15d97d02"
& $scanner $surface $project $table $pin
python scripts/package-uses.py $unsignedPackage $table $newPackage $project
cargo horizon-mod check $newPackage
```

Repeat for the Requester and run `scripts/check-addons.py` on the new pair. Keep the
originals separate. The packaging script verifies the sources, manifests and original
archive entries. Never apply it to signed downloads or copy a scan from another build.

## Resource API 0.5 regression checks

Use the [chemical cells example](docs/API_05.md). To build the separate test mod, follow the status fixture instructions above with `scripts/chemical-probe.rs.in` as `src/lib.rs` and `src/api/ports.rs` as `src/ports.rs`. Keep the ID `ae2_status_check`. Place the resulting test package next to the matching AE2 and chemical cells packages in a temporary directory. Run `pwsh -File scripts/chemicals.ps1 -Packages <directory>`. The separate Wasm group reads two pages of a standard item cell in a chest and checks that direct writes are refused. The fixture adds a test tank on the east side of a sky stone chest, exercises the three buses and the Interface, and checks the cell after restarting without the probe. It generates and consumes resources in a disposable test world.

The native tank test uses a separate source checkout at [v0.6.0](https://github.com/thomasxd24/horizon-mekanism/tree/v0.6.0), including the generated JSON files omitted by the launcher. Run the following from the AE2 project with the pinned SDK present.

```powershell
python scripts/prepare-mekanism.py ../horizon-mekanism target/mekanism-test --tank-test
cargo test --manifest-path target/mekanism-test/Cargo.toml --lib -- ae2_tank_round_trip
```

The test calls the native tank handler using the SDK fake host. It covers tank limits, chemical identity and transaction rollback. A live native client with the adapter still needs testing. Use a separate destination without `--tank-test` to stage the integration for a native build.

## Preview 15 verification

Run `pwsh -File scripts/smoke.ps1 -LoadOnly` for an initialization check. The script inspects the runtime log for disabled groups and verifies a Drive in the world. Checking package metadata alone can miss a fault during Load.

Use `pwsh -File scripts/benchmark.ps1 -Package <package> -Runtime <runtime>` with the same client for both versions. Use a rebuild of Preview 14 with the current SDK as the baseline. A disabled AE2 group invalidates the result. This scene has 64 empty Drives and 16 glass cables. The script warms up a temporary world and records three six-second samples. RSS and CPU usage belong to the whole game process. GPU timings describe the whole frame.

To exercise the independent Wasm service, copy `src/api/service.rs` to the chemical probe as `src/service.rs` alongside `src/ports.rs`. Keep this test package out of distributions.
