# Building the 0.8.0 source

The release uses the Horizon SDK for `7ec3f5b46c2cd06bff377e8080bffef3e7edff19` and Rust `1.99.1` (`58cf8f9c35b355199727627d07ae34a4e2846d67`). The packaged `Cargo.toml` points to the SDK's local API path.

For the standard Horizon CLI to fetch this SDK in a clean checkout, add the following to your local `Cargo.toml`, then run `cargo horizon-mod build --wasm` from the repository root.

```toml
[package.metadata.horizon]
sdk = "7ec3f5b46c2cd06bff377e8080bffef3e7edff19"
```

The release archive includes the Rust source, lockfile, data, visual assets and attribution notices. See the [Horizon SDK documentation](https://playhorizon.dev/docs/make-a-mod) and [NOTICE](NOTICE).
