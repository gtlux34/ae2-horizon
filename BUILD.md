# Building AE2 Horizon

This preview targets Nightly 2026-12-24 (Minecraft 26.4.1) and uses the Horizon SDK for `ee172b7b26ebc080a62d0914363e5e3c4de68c84` and Rust `1.99.1` (`58cf8f9c35b355199727627d07ae34a4e2846d67`). The packaged `Cargo.toml` points to the SDK's local API path.

The SDK build is pinned under `[package.metadata.horizon]`. From a clean checkout run `cargo horizon-mod build --wasm` to fetch it and build the package. Run `cargo test --locked --lib` after the SDK is present.

The release archive includes the Rust source, lockfile, data, visual assets and attribution notices. See the [Horizon SDK documentation](https://playhorizon.dev/docs/make-a-mod) and [NOTICE](NOTICE).

## In-game check on Windows

After building the package, run `pwsh -File scripts/smoke.ps1` with the pinned Nightly installed.
Use `-Runtime` for another installation directory or `-Package` for a different build.
The test launches the client offscreen, loads the package alone, checks both sky stone
chests, the Tiny TNT fuse, rejection of a protected block and a spatial storage round trip, then quits. It leaves a temporary game directory with logs
at the path printed on startup. No existing worlds or launcher settings are used.
