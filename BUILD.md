# Building AE2 Horizon

This preview targets Nightly 2026-12-20 and uses the Horizon SDK for `c666da0ce8ba97d5542e9d321d40f9df10455e29` and Rust `1.99.1` (`58cf8f9c35b355199727627d07ae34a4e2846d67`). The packaged `Cargo.toml` points to the SDK's local API path.

The SDK build is pinned under `[package.metadata.horizon]`. From a clean checkout run `cargo horizon-mod build --wasm` to fetch it and build the package. Run `cargo test --locked --lib` after the SDK is present.

The release archive includes the Rust source, lockfile, data, visual assets and attribution notices. See the [Horizon SDK documentation](https://playhorizon.dev/docs/make-a-mod) and [NOTICE](NOTICE).
