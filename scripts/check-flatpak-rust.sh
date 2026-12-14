#!/bin/sh
# Checks that Skiff still builds with the Rust of Flathub's rust-stable SDK
# extension (decision 0022), which lags the toolchain rust-toolchain.toml
# pins for everyday builds. Keep RUST in step with `rust-version` in
# Cargo.toml and with the extension's version:
#   flatpak remote-info flathub org.freedesktop.Sdk.Extension.rust-stable//26.08
set -eu
RUST=1.98.0
cd "$(dirname "$0")/.."
rustup toolchain install "$RUST" --profile minimal >/dev/null
CARGO_TARGET_DIR=target/flatpak-rust exec cargo "+$RUST" check --workspace --all-targets --locked
