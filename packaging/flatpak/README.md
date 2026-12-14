# Skiff's Flatpak

Skiff ships as the Flatpak `io.github.Mars7x.Skiff`. Why it's built this
way, and every permission it takes, is in
[decision 0022](../../docs/decisions/0022-flatpak.md).

## Build and install locally

`scripts/install-flatpak.sh` does all of this: it fetches Skaera beside the
checkout if it isn't there, installs the builder, then builds and installs.
By hand, the build needs `org.flatpak.Builder` from Flathub, which brings
`flatpak-builder` and Flathub's linter:

```sh
flatpak install --user flathub org.flatpak.Builder
flatpak run org.flatpak.Builder --user --install --force-clean \
  --state-dir=target/flatpak-state --install-deps-from=flathub \
  target/flatpak-build packaging/flatpak/io.github.Mars7x.Skiff.yml
flatpak run io.github.Mars7x.Skiff
```

The local manifest takes the working trees of this repository and of
`../skaera` (Skaera, the shared UI toolkit, decision 0003), placed side by
side so `Cargo.toml`'s `skaera` path resolves.

## On GitHub

`.github/workflows/flatpak.yml` builds the Flatpak for x86_64 on every push
to `main` and keeps `skiff-x86_64.flatpak` as the run's artifact. Pushing a
tag such as `v0.1.0` publishes that bundle as the tag's release.

## When something changes

- **`Cargo.lock`:** bring `cargo-sources.json`, the offline list of every
  crate the build needs, in line with it. `scripts/sync-cargo-sources.py`
  does that with no network, writing what Flatpak's
  [flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo)
  writes, and says what it added and removed:
  ```sh
  python3 scripts/sync-cargo-sources.py
  ```
- **The Rust the SDK extension ships:** `rust-version` in `Cargo.toml` is the
  extension's version (1.98 on 2026-12-01). `scripts/check-flatpak-rust.sh`
  checks that the code still builds with it.
- **CEF:** the `cef` module's archive and checksum, and the `archive.json` it
  writes, must name the build the `cef` crate pins (`=158.0.0`, CEF 158.0.6),
  so the helper and the library it loads agree.
- **umu-launcher:** pinned in the `umu-launcher` module.
- **Vulkan-Tools:** its tag matches the runtime's Vulkan headers (1.4.357 in
  26.08).
