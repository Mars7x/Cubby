# Skiff's Flatpak

Skiff ships only as the Flatpak `io.github.Mars7x.Skiff`, on the
freedesktop runtime 26.08. Why it's built this way, and every permission
it takes, is in [decision 0022](../../docs/decisions/0022-flatpak.md).
Skiff isn't published on Flathub; it's built from this repository.

## Build and install it

`scripts/install-flatpak.sh` does everything below. To do it by hand:

1. Put Skaera, the UI toolkit, beside this checkout, so `../skaera`
   exists ([decision 0003](../../docs/decisions/0003-shared-gpui-fork.md)):
   ```sh
   git clone https://github.com/Mars7x/skaera ../skaera
   ```
2. Install Flathub's builder, which brings `flatpak-builder`:
   ```sh
   flatpak install --user flathub org.flatpak.Builder
   ```
3. Build, install and run:
   ```sh
   flatpak run org.flatpak.Builder --user --install --force-clean \
     --state-dir=target/flatpak-state --install-deps-from=flathub \
     target/flatpak-build packaging/flatpak/io.github.Mars7x.Skiff.yml
   flatpak run io.github.Mars7x.Skiff
   ```

The manifest builds from the working trees of this repository and of
`../skaera`, so uncommitted changes are included.

## What's in this folder

| File | What it is |
| --- | --- |
| `io.github.Mars7x.Skiff.yml` | The manifest: the runtime, permissions, and every module built into the Flatpak |
| `cargo-sources.json` | Every crate the build needs, so it can build offline |
| `umu-arm-runtime-updates.patch` | Has umu-launcher keep its ARM runtime up to date. Goes once umu releases its own fix |

Built into the Flatpak besides Skiff: umu-launcher, Chromium (CEF) for the
shops, zypak (so Chromium can sandbox itself inside Flatpak), Fossilize
(shader caches), `vulkaninfo`, and Valve's Steam launcher, which downloads
the Steam client Skiff runs hidden (on ARM, Skiff fetches that client itself).

## On GitHub

`.github/workflows/flatpak.yml` builds the Flatpak for x86_64 and for
aarch64 (ARM) on every push to `main` and on pull requests, and keeps
`skiff-x86_64.flatpak` and `skiff-aarch64.flatpak` as the run's artifacts.
Pushing a tag such as `v0.1.0` also publishes both as the tag's release,
once both have built.

## When something changes

- **`Cargo.lock`:** bring `cargo-sources.json` in line with it. This runs
  with no network, writes what Flatpak's
  [flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo)
  would, and says what it added and removed:
  ```sh
  python3 scripts/sync-cargo-sources.py
  ```
- **The SDK's Rust:** `rust-version` in `Cargo.toml` is the Rust that the
  SDK's extension ships (1.98 for 26.08). `scripts/check-flatpak-rust.sh`
  checks that the code still builds with it. Day-to-day development uses
  the newer Rust pinned in `rust-toolchain.toml`.
- **CEF:** the `cef` module's archive and checksum, and the `archive.json`
  it writes, must name the build the `cef` crate pins (`=158.0.0`, CEF
  158.0.6), so the helper and the library it loads agree.
- **umu-launcher:** pinned to a release in the `umu-launcher` module.
- **Vulkan-Tools:** its tag matches the runtime's Vulkan headers (1.4.357
  in 26.08).
- **The runtime:** when it moves on from 26.08, recheck the build tricks
  listed in [workarounds.md](../../docs/workarounds.md#keep).
