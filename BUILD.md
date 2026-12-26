# Building AE2 Horizon

This preview targets Nightly 2026-12-25 (Minecraft 26.4.1) and uses the Horizon SDK for `0342a42bd8279d6d5ba4b06ef6f3271b797f5667` and Rust `1.99.1` (`58cf8f9c35b355199727627d07ae34a4e2846d67`). The packaged `Cargo.toml` points to the SDK's local API path.

The SDK build is pinned under `[package.metadata.horizon]`. From a clean checkout run `cargo horizon-mod build --wasm` to fetch it and build the package. Run `cargo test --locked --lib` after the SDK is present.

The release archive includes the Rust source, lockfile, data, visual assets and attribution notices. See the [Horizon SDK documentation](https://playhorizon.dev/docs/make-a-mod) and [NOTICE](NOTICE).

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

The script checks the exact Wasm links before starting a disposable offscreen world. It encodes a pattern for oak planks, inserts three logs, configures the requested quantity, verifies eight planks and one remaining log, then reloads the world to check persistence. Use `-WithInstalled` to include Jade and JEI from their default catalog filenames. Add `-Lab` when the **same build** of AE2, ME Requester Lite and the [lab example](examples/ae2_lab) are present in the package folder. This also tests the card effect, monitor interaction and persistence of 25 cobblestone in an add-on cell.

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

The group packer in [0342a42](https://github.com/horizon-rust/horizon/blob/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/cargo-horizon-mod/src/wasm/group.rs#L828)
omits `uses.json`. For this local build we ran the Horizon source scanner separately
on each package. Use the SDK release's verified `surface.json`. Build
`scripts/scan-uses.rs.in` as a standalone Cargo binary with path dependencies
`horizon-mod-source` and `horizon-mod-surface` from the Horizon source tree.
The two crates export `mod_source` and `mod_surface`. The scanner accepts only
ordinary mods without game code. The SDK commit must match the project pin.

```powershell
$pin = "0342a42bd8279d6d5ba4b06ef6f3271b797f5667"
& $scanner $surface $project $table $pin
python scripts/package-uses.py $unsignedPackage $table $newPackage $project
cargo horizon-mod check $newPackage
```

Repeat for the Requester and run `scripts/check-addons.py` on the new pair. Keep the
originals separate. The packaging script verifies the sources, manifests and original
archive entries. Never apply it to signed downloads or copy a scan from another build.
