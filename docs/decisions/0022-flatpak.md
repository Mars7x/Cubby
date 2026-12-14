# 0022: Ship as a sandboxed Flatpak, with as few permissions as possible

| Status | Accepted |
| --- | --- |
| Date | 2026-12-01 |
| Revisit | If Flathub's rust-stable extension, the portals, or pressure-vessel's Flatpak support change what's needed |

## Context

Skiff was written to run on the host. Today:

- the window starts the service through `systemctl --user`;
- it finds an old service through `/proc`;
- it downloads umu-run and Chromium and runs them;
- it reads other apps' folders (the Steam client's, Flatpak's);
- it reaches the host from a distrobox.

It should ship as a Flatpak before the hidden-Steam work starts
(that work is designed for the sandbox). The rule is as few permissions as
possible, without losing a feature.

Heroic, Bottles and Steam are all on Flathub and checked on 2026-12-01. They
set the precedent for a game launcher's sandbox:

- `devices=all`;
- `multiarch`, `per-app-dev-shm` and `devel`;
- `persistent=.`;
- `/run/udev:ro`;
- folder access limited to a games folder, `/run/media`, `/media` and
  `/mnt`.

None of them can drive another Flatpak.

## Decision

Skiff is the Flatpak `io.github.Mars7x.Skiff`, built from
`packaging/flatpak/` on the Freedesktop 26.08 runtime.

**One sandbox.**

- The window, the service, the store helper, umu, Proton and the games all
  run inside Skiff's sandbox.
- The window starts the service itself, and the sandbox it started in
  lives on for as long as the service runs, after the window closes. The
  window asks the Background portal to let Skiff run without a window
  (`skiff/src/background.rs`).
- **Only the Flatpak.** Skiff doesn't run outside it: the systemd unit, the
  downloads of umu-launcher and Chromium, and every other host-only path
  were removed on 2026-12-01.
- The socket moves to `$XDG_RUNTIME_DIR/app/io.github.Mars7x.Skiff/`, the one
  folder every instance of the app shares.

**Permissions, and why each one:**

| Permission | Why |
| --- | --- |
| `--share=network`, `--share=ipc` | Stores, downloads, online games; X11 shared memory |
| `--socket=wayland`, `--socket=pulseaudio` | The window, game audio |
| `--socket=x11` | Only for Valve's Steam client, run hidden (decision 0023), which has no Wayland support and won't start without X11; native Linux games that pick X11 themselves use it too. Windows games draw on Wayland alone (decision 0025). `fallback-x11` would hide it on Wayland. The linter warns (`finish-args-contains-both-x11-and-wayland`) |
| `--device=all` | Controllers (hidraw, uinput) and the GPU; `--device=input` lacks hidraw |
| `--allow=multiarch` | 32-bit Windows games through Proton |
| `--allow=per-app-dev-shm` | Wine and Steam's shared memory between the app's processes |
| `--allow=devel` | pressure-vessel and Wine need `ptrace` and personality calls |
| `--persist=.` | Games write to `~/.name` (`HOME` isn't redirected); kept in the app's folder |
| `--filesystem=/run/media`, `/media`, `/mnt` | Other drives for installs |
| `--filesystem=/run/udev:ro` | Controller hotplug and Wine's hidraw lookup |
| `--filesystem=xdg-config/MangoHud:ro` | The user's MangoHud settings |
| `--talk-name=org.freedesktop.ScreenSaver` | Games keep the screen awake |
| `--own-name=com.steampowered.*` | The hidden Steam client's runtime container registers its names ([0023](0023-hidden-steam.md)) |

**Not taken:**

- **home:** the games folder and drives cover installs; anything else goes
  through the FileChooser portal.
- **`org.freedesktop.Flatpak`:** a way out of the sandbox.
- **`org.freedesktop.secrets`:** the sign-ins use the Secret portal through
  oo7 ([0010](0010-tokens-in-the-keyring.md)).
- **UDisks2:** drives are read from `/proc/self/mountinfo`.
- **Other apps' folders.**
- **A shared `xdg-data/umu`:** a folder other apps can write, holding
  programs Skiff runs, would let them change what Skiff runs. Skiff keeps
  its own copy of Proton and the runtime.

**Nothing runnable is downloaded by Skiff.**

- umu-launcher, Fossilize, `vulkaninfo` and Chromium (CEF) are built into
  `/app` at pinned versions.
- umu still fetches Proton and the Steam Linux Runtime into Skiff's own
  data folder, as it does in Heroic and Bottles.
- Valve's launcher downloads and updates the Steam client itself
  ([0023](0023-hidden-steam.md)).
- What games need from Steam (redistributables, the anti-cheat runtimes)
  comes from Steam's content servers, as the games do.

**Chromium gets its sandbox back.**

- The store helper starts through zypak, which hands Chromium's renderers
  to Flatpak sub-sandboxes.

**Features kept, through portals or the user's own grant:**

- **Install folders anywhere:** a folder chosen through the FileChooser
  portal stays granted. A folder granted with `flatpak override
  --filesystem` is read from `/.flatpak-info`. Games run from a portal
  folder may load more slowly.
- **Other Proton builds:** the `com.valvesoftware.Steam.CompatibilityTool`
  extension point (Proton-GE and others from Flathub), and
  `compatibilitytools.d` in Skiff's data folder.
- **Games the Steam client installed:** listed once the user grants Skiff
  the Steam folder through the portal (Settings, Integrations: option FA).
  Skiff starts them in place, with that client's prefix and Proton,
  beside its own hidden Steam client ([0023](0023-hidden-steam.md)).
- **Flatpak apps as games:** they need the user to grant
  `org.freedesktop.Flatpak` themselves (Flatseal, or `flatpak override`).
  Skiff detects the grant, explains it where it's missing, and runs them
  through `flatpak-spawn --host`.

**Rust.**

- The Flatpak builds with the Freedesktop SDK's `rust-stable` extension,
  1.98.0 on 2026-12-01, so `rust-version` is 1.98.
- `rust-toolchain.toml` keeps everyday builds on a newer compiler.
- `scripts/check-flatpak-rust.sh` checks that nothing newer than 1.98 has
  crept in.

## Consequences

- **Data folder:** the sandboxed service keeps everything in
  `~/.var/app/io.github.Mars7x.Skiff/`, each kind of file in its standard
  folder there, games included by default ([0024](0024-folders-and-installs.md)).
  Sign-ins are the Flatpak's own: the host's keyring isn't reachable.
- **Stopping a game:** the game's processes are children of the Flatpak
  portal (pressure-vessel's sub-sandbox), not of the service. Stop finds
  them by the launch's `SKIFF_LAUNCH` mark.
- **Old services:** a window can't see another instance's processes, so an
  old service is asked to make way, not signalled. It does unless a game is
  running or starting.
- **Hidden Steam:** Skiff's own Steam client lives inside this sandbox
  ([0023](0023-hidden-steam.md)).

## Workarounds, and what would remove them

Each is commented where it lives.

| Workaround | Where | Remove when |
| --- | --- | --- |
| `rust-version` held at the SDK extension's Rust (1.98) | `Cargo.toml`, `scripts/check-flatpak-rust.sh` | The extension ships the toolchain `rust-toolchain.toml` pins |
| CEF's `chrome-sandbox` deleted from the app | the manifest's `cef` module | CEF stops shipping the setuid helper, or Flatpak can use it |
| `skiff-web` finds Chromium's library by an rpath (`/app/cef`) | the manifest's `skiff` module | zypak's sub-sandboxes carry `LD_LIBRARY_PATH` over to the processes they start |
| Other Flatpaks' desktop files read through `flatpak-spawn --host`, their icons from `/run/host` | `skiffd/src/flatpaks.rs` | A portal lists installed apps and launches them |
| The user's Flatpak installation taken to be at `~/.local/share/flatpak` | `skiffd/src/flatpaks.rs` (`installations`) | The host's `XDG_DATA_HOME` can be read from inside the sandbox |
| `--socket=x11` at all | the manifest | Valve's Steam client runs on Wayland (decision 0025) |

## Alternatives

- **Host packages (rpm, deb):** no sandbox, and one package per
  distribution.
- **Broad access (home, `org.freedesktop.Flatpak`):** simplest, keeps every
  feature without asking, but Flathub would likely refuse it, and it would
  make the sandbox decorative.
- **Sharing umu's folder with other apps:** saves a few gigabytes of Proton
  downloads, but lets other apps change the programs Skiff runs.

## Update, 2026-12-02

Skiff won't be published on Flathub. The Flatpak is built and installed from
this repository; the rules above (the sandbox, as few permissions as
possible) stay.
