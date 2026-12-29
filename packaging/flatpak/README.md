# Cubby's Flatpak

How to build Cubby's Flatpak, and what to update when something in it changes.
Why Cubby is a Flatpak is in
[decision 0022](../../docs/decisions.md#0022-flatpak), and each permission is
explained in [Engineering](../../docs/engineering.md#the-flatpak).

## Build and install

You need `flatpak` and `git`. From the top of the repository:

1. Install Flathub's builder:
   ```sh
   flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
   flatpak install --user flathub org.flatpak.Builder
   ```
2. Build, install and run:
   ```sh
   flatpak run org.flatpak.Builder --user --install --force-clean --disable-rofiles-fuse \
     --state-dir=target/flatpak-state --install-deps-from=flathub \
     target/flatpak-build packaging/flatpak/io.github.Mars7x.Cubby.yml
   flatpak run io.github.Mars7x.Cubby
   ```

`rofiles-fuse` is left out because its `fusermount` fails inside the builder on Ubuntu. It
only guards the builder's cache.

The build uses this folder as it is, uncommitted changes included, and Skaera at
the release `Cargo.toml` names.

## Files

| File | What it is |
| --- | --- |
| `io.github.Mars7x.Cubby.yml` | The manifest: runtime, permissions and everything built in |
| `cargo-sources.json` | Skaera and every Rust crate the build needs, so it can build offline |
| `umu-arm-runtime-updates.patch` | Makes umu-launcher keep its ARM runtime up to date, until umu does so itself |

## On GitHub

`.github/workflows/flatpak.yml` builds for x86_64 and ARM (aarch64) on each push
to `main` and each pull request. Pushing a tag such as `v2026.12.26` also publishes
both files as a release.

## What to update when

| When this changes | Do this |
| --- | --- |
| `Cargo.lock` | Run `flatpak-sources`, a tool of Skaera's: `cargo install --git https://github.com/Mars7x/Skaera flatpak-sources` |
| Skaera has a new release | Change its tag, twice, in `Cargo.toml`, run `cargo check`, then the line above |
| The SDK's Rust | Set `rust-version` in `Cargo.toml` and the version in [the command that checks it](../../docs/engineering.md#building-and-testing), then run that |
| The `cef` crate, or a Chrome security release | Update the archive, checksum and `archive.json` in the `cef` module, for both processors. They must match the build the crate names |
| umu-launcher | Update its release and checksum, and check that the patch still applies |
| The runtime version | Match `vulkan-tools` to the runtime's Vulkan headers, update the versions under `add-extensions`, and recheck the [workarounds](../../docs/engineering.md#the-stores-and-the-flatpak) marked "manifest" |
