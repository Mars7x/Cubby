# Engineering

How to build and test Cubby, how its code is organised, and the workarounds in
it. The reasons behind the larger choices are in [Decisions](decisions.md).

- [Building and testing](#building-and-testing)
- [How the code is organised](#how-the-code-is-organised)
- [The service](#the-service)
- [Starting games](#starting-games)
- [The window](#the-window)
- [The store's helper](#the-stores-helper)
- [The Flatpak](#the-flatpak)
- [Dependencies](#dependencies)
- [Known limits and workarounds](#known-limits-and-workarounds)

## Building and testing

Cubby runs only as a Flatpak. Build and install it with:

```sh
flatpak run org.flatpak.Builder --user --install --force-clean --disable-rofiles-fuse \
  --state-dir=target/flatpak-state --install-deps-from=flathub \
  target/flatpak-build packaging/flatpak/io.github.Mars7x.Cubby.yml
flatpak run io.github.Mars7x.Cubby
```

[The packaging page](../packaging/flatpak/README.md) says how to get the builder, and
what to update when.

To run the tests outside the Flatpak you need:

- Rust, through [rustup](https://rustup.rs). `rust-toolchain.toml` pins the
  version.
- A C compiler and linker, called as `cc`: `gcc` on Fedora, `build-essential` on
  Debian, `base-devel` on Arch.

To try a change to Skaera here before it's released, add this to the end of
`Cargo.toml`, with Skaera checked out beside this repository. Don't commit it, or the
`Cargo.lock` it changes:

```toml
[patch."https://github.com/Mars7x/Skaera"]
skaera = { path = "../skaera/crates/skaera" }
skaera-decode = { path = "../skaera/crates/skaera-decode" }
```

### Checks

| Command | What it checks |
| --- | --- |
| `cargo fmt --check` | Formatting. Not `--all`, which formats Skaera too |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | Lints |
| `cargo test --locked --workspace` | Every crate, and that views draw no controls of their own |
| `cargo test --locked -p cubby --features ui-tests` | The real window, on Skaera's test platform |
| `cargo test -p cubbyd --no-default-features` | The service with no Epic or Steam |
| `cargo test -p cubby-epic -- --ignored` | Reaches Epic, which refuses a made-up code |
| `CARGO_TARGET_DIR=target/flatpak-rust cargo +1.98.0 check --workspace --all-targets --locked` | The code builds with the Flatpak SDK's Rust |

Signing in, installing and playing are checked by hand in the installed Flatpak.

To time the window in a library of 500 games:

```sh
cargo test --release -p cubby --features ui-tests -- --ignored --nocapture timings
```

The UI tests run with animations off, so each sees things where they end. Tests
of motion turn them on and move time with `motion::advance`.

### Lints

`unsafe` code is forbidden, except in the store's helper, which allows it where
it reads Chromium's pixels. Undocumented public items and `unwrap` outside tests
are warnings, which the checks treat as errors.

### Command line

After `flatpak run io.github.Mars7x.Cubby`:

| Argument | Opens |
| --- | --- |
| none | The library |
| `GAME-ID`, such as `epic:Fortnite` or `steam:620` | That game's page |
| `play GAME-ID` | The game, with only a small window while it gets ready |
| `downloads`, `friends`, `shop` | That place |
| `settings`, `compatibility` | Settings, at that page |

## How the code is organised

| Path | Contents |
| --- | --- |
| `crates/` | The code, one crate per part |
| `data/` | The desktop file, app store description and icon |
| `packaging/flatpak/` | The Flatpak manifest |

### Processes

| Program | What it does |
| --- | --- |
| `cubbyd` | The service. It owns the library, accounts, downloads, installs and running games |
| `cubby` | The window. It shows what the service reports and sends it requests |
| `cubby-web` | The store's helper. It draws a store's website with Chromium |

The window starts the service if nothing answers on its socket,
`$XDG_RUNTIME_DIR/app/io.github.Mars7x.Cubby/cubbyd.sock`. Closing the window
leaves the service running. It exits after five minutes with nothing to do: no
window, game, download, or installed game that updates by itself.

### Crates

| Crate | What it owns |
| --- | --- |
| `cubby-core` | The shared types: games, jobs, settings, preferences, save rules |
| `cubby-proto` | The messages between window and service, and their framing |
| `cubby-epic` | Epic's web services, manifests and chunks |
| `cubby-steam` | Cubby's own Steam client, and reading an installed Steam's files. Other apps can use it as a git dependency |
| `cubby-install` | The download engine, for any store: stage, check, resume, verify, remove |
| `cubby-runner` | The command that starts a game, and finding Proton builds |
| `cubbyd` | The service |
| `cubby-web` | The store's helper, and the window's side of talking to it |
| `cubby` | The window |

### Rules at the boundaries

- `cubby-core` and `cubby-proto` do no I/O. The one exception is
  `cubby_core::sandbox`, which reads what the Flatpak may reach.
- The window never connects to the internet. Only the service, the crates it uses
  and the store's helper do.
- The window depends on `cubby-core`, `cubby-proto` and `cubby-web`, never on the
  service's crates. If it needs something, that is a request in the protocol.
- A store crate turns its service into `cubby-core` types and install plans.
  Adding a store shouldn't change the window ([0018](decisions.md#0018-game-services)).
- The service uses tokio. The window uses Skaera's executor and doesn't link
  tokio.

### Folders

In `~/.var/app/io.github.Mars7x.Cubby/` (`cubbyd/src/paths.rs`):

| Folder | Holds |
| --- | --- |
| `config/cubby/` | Preferences |
| `data/cubby/` | The library and accounts, `saves/`, `save-backups/`, `manifests/` (install records), `prefixes/`, `workshop/`, `tools/steam/` and, by default, `games/` |
| `data/Steam/` | The hidden Steam client, and Proton builds in `compatibilitytools.d/` |
| `data/umu/` | umu's copy of the Steam Linux Runtime |
| `.local/state/cubby/` | Logs, the download queue, the window's sort and sidebar |
| `cache/cubby/` | Pictures, shader caches, looked-up lists, the store browser's profile |

## The service

Paths are in `crates/cubbyd/src/`.

| Part | Where |
| --- | --- |
| Requests and events | `service.rs`, `server.rs` |
| Library and preferences | `library.rs`, `preferences.rs` |
| Download queue and installs | `jobs.rs`, `installs.rs`, `drives.rs` |
| Starting and stopping games | `launch.rs`, `runners.rs`, `closing.rs`, `game_mode.rs` |
| Cloud saves and save folders | `saves.rs`, `save_finder.rs` |
| Anti-cheat | `anticheat.rs` |
| App grid launchers | `app_grid.rs`, `exe_icon.rs` |
| Sign-ins | `keyring.rs` |
| Flatpak games | `flatpaks.rs` |
| Epic and Steam | `services/epic/`, `services/steam/` |
| Notifications | `notify.rs` |

- State files are written whole through a temporary file and a rename, so a
  crash leaves the old file or the new one. A file from a newer Cubby is refused.
- Each connection says `Hello` with its protocol version first. A malformed frame
  closes it.
- A window more than 1,024 events behind is disconnected, and reloads.
- Epic and Steam are checked when the service starts, after signing in, and every
  hour. No lock is held while a request runs.
- A job that was running when the service stopped carries on. A paused one stays
  paused.
- Achievements, profiles and chats are answered at once with the last known, then
  asked again in the background (`kept.rs`). Messages are never written to disk.
- Icons and covers from games are untrusted. The service decodes those it uses
  in Skaera's sandboxed picture workers.

## Starting games

| Game | How it starts |
| --- | --- |
| Windows, from Epic or your own | `umu-run` with the chosen Proton |
| Any Steam game | Beside the hidden Steam client, without umu |
| Linux | Its own program, through FEX on ARM if it is made for x86 |
| Flatpak | `flatpak run` on the host, with the user's permission |

- Around a start, `launch.rs` brings cloud saves down, installs what the game
  needs, and reports each step. Play time counts from when the game's own program
  runs.
- A Windows Steam game's redistributables (Visual C++, DirectX) run before its
  first start, shared ones first, then its own in its script's order.
- Steam's shader cache is replayed with Fossilize for this GPU and driver.
- The hidden client is started for the first Steam game, and quits a minute after
  the last one exits.
- Linux games see the usual `~/.config` and `~/.local/share`, kept in Cubby's
  own folder, so their saves land where Steam Cloud and Ludusavi expect.
- GameMode is asked for the game's own process through its portal.
  `gamemoderun` can't work inside the Steam runtime.

## The window

Paths are in `crates/cubby/src/`.

| Part | Where |
| --- | --- |
| Connection to the service | `client.rs` |
| The window's copy of the library | `store.rs` |
| Places, tabs and history | `view/navigation.rs` |
| Library | `view/library.rs` |
| Game page, a file per tab | `view/game/` |
| Colours from art | `view/art_colours.rs`, `view/key_art.rs` |
| Downloads and install dialog | `view/downloads.rs`, `view/install.rs` |
| Friends | `view/friends.rs`, `view/chat.rs`, `view/profile.rs` |
| Stores | `view/shop_page.rs`, `web.rs` |
| Settings | `view/settings_page.rs`, `view/compat.rs`, `view/accounts.rs` |
| Motion | `view/motion.rs`, on Skaera's |
| Colours and sizes | `theme.rs`, on Skaera's |

- The window subscribes, then loads. Events that arrive while it loads are applied
  after, in order.
- Views compose Skaera's widgets (see [Design](design.md#built-from-widgets)).
- Long lists build only the rows near the screen.
- Pictures are shrunk in the background to the size they're drawn at. The GPU
  alone would leave jagged edges.
- The surface behind the sidebar and page paints no colour. Two layers at a
  rounded corner show as a light rim.
- Restarting Cubby, after installing Gamescope or MangoHud, goes through the
  Flatpak portal, since only a fresh sandbox sees them (`restart.rs`).

To see Cubby's own window frame in sway, which draws its own by default, add this
rule: `for_window [app_id="io.github.Mars7x.Cubby"] floating enable, border csd`.

## The store's helper

The window's side is plain Rust (`cubby-web/src/lib.rs`). The program that links
Chromium is built only with the `engine` feature, which the Flatpak uses. A plain
`cargo build` leaves it out.

- Its rules (hosts, hidden parts, launcher links, colours) come from the service's
  `Shop`, so the helper names no store.
- The first page is signed in from the service's session: a one-time code for
  Epic, a cookie for Steam. Within 8 hours for Epic and 12 for Steam, the saved
  cookies are used instead.
- Chromium draws at the display's refresh rate.

## The Flatpak

The permissions, and why each is there:

| Permission | Why |
| --- | --- |
| `--share=network`, `--share=ipc` | Stores, downloads and online games; shared memory for X11 |
| `--socket=wayland`, `--socket=pulseaudio` | The window, and sound |
| `--socket=x11` | Valve's Steam client needs it. The store's Chromium uses it too, and Linux games may |
| `--device=all` | The GPU and controllers. `--device=input` lacks what some controllers need |
| `--allow=multiarch` | 32-bit Windows games |
| `--allow=per-app-dev-shm` | Shared memory between Steam, Wine and games |
| `--allow=devel` | Wine and Steam's runtime use `ptrace` |
| `--persist=.` | Files games write in the home folder, kept in Cubby's own |
| `--filesystem=/run/media`, `/media`, `/mnt` | Games on other drives |
| `--filesystem=/run/udev:ro` | Noticing controllers |
| `--filesystem=xdg-config/MangoHud:ro` | Your MangoHud settings |
| `--talk-name=org.freedesktop.ScreenSaver` | Keeping the screen awake |
| `--own-name=com.steampowered.*` | Names Steam's runtime registers |

Adding one needs a strong reason ([0022](decisions.md#0022-flatpak)). Try a
portal first.

### Releasing

A pushed tag such as `v2026.12.27` builds both downloads on GitHub and publishes them.
Skaera's `tools/release-notes` writes the page, from the release's entry in
`CHANGELOG.md`: a first paragraph that sums it up, then `### Added`, `### Changed`,
`### Removed` and `### Fixed`, `### Moving to this release` and `### Known problems`.
Anything under another heading stays in the changelog. There's no release if the entry has
nothing new.

## Dependencies

The build compiles no C, with these exceptions:

| Exception | Where |
| --- | --- |
| `ring`, for TLS | The service and its networking crates ([0002](decisions.md#0002-tls)) |
| Chromium (CEF) | `cubby-web` with `engine` ([0017](decisions.md#0017-the-stores-web-view)) |
| umu-launcher, in Python | Run when a game starts ([0005](decisions.md#0005-umu-launcher)) |
| zypak, Fossilize, `vulkaninfo` | Built into the Flatpak |
| Valve's Steam client | Downloaded and run hidden ([0023](decisions.md#0023-hidden-steam-client)) |

Before adding a dependency, look at `cargo tree -e build` for a new `cc`, `cmake`
or `bindgen`. Skaera's tree already has a `cc` that compiles nothing.

Epic's and Steam's logos are their trademarks; see
`crates/cubby/assets/icons/LICENSE`.

## Known limits and workarounds

Limits:

- Cubby links Workshop items into the hidden client's
  `steamapps/workshop/content/APPID` when that path is free. A game that asks
  the client for installed items can still miss them. Cubby leaves Steam's
  subscription records alone.
- Steam's client handles API saves and roots Cubby can't place. If Steam can't
  confirm the sync, the player can retry or play without it. A save location
  exclusive to another operating system needs a mapping to be usable here.
- Steam's shared installers download as a game starts, not in the download queue.

The tables below list each workaround, why it's there and when it can go. When
you add one, mark it `Workaround:` in the code and add it here.

### Steam

Paths are in `crates/cubbyd/src/services/steam/` unless they start elsewhere.

| Workaround | Why | Goes when |
| --- | --- | --- |
| Signing the client out by editing its files (`client.rs`, `forget_hidden_steam_sign_in`) | It has no command for it | Valve adds one |
| The client's state read from its registry and logs (`client.rs`, `active_user`, `latest_state`) | It can't be asked | It can be |
| The end of its save upload read from its cloud log (`client.rs`, `exit_sync_finished`) | It doesn't say when it's done | It does |
| Another Steam found by port 27036 or a reported sign-in elsewhere (`client.rs`, `another_steam`, `replaced`) | The sandbox hides other apps | Cubby can see them |
| Asking Steam to sync its own saves (`saves.rs`, `bring_down_other_saves`) | It fetches saves only for games it starts | It fetches them for any game |
| Your status sent again after a game starts (`friends.rs`, `steam_keep_status`) | The client signs in as Online | It can start with a chosen status |
| `TZ` set for the client (`client.rs`) | The Flatpak unsets it for Wine | Wine no longer needs that |
| Linking downloads into the Workshop folder (`workshop.rs`, `link_workshop`) | Games look there for installed items | Steam finds Cubby's items itself |
| Palworld told Cubby's Workshop folder (`workshop.rs`, `OWN_WORKSHOP_SETTING`) | The client doesn't know Cubby's items | It does |
| Early installs' start programs repaired (`installs.rs`, `repair_steam_launches`) | Cubbys from before 2026-12 saved some wrongly | No such install is left |
| Anti-cheat read from the store page and Steam Deck report (`cubby-steam/src/library.rs`) | Steam's product info doesn't name it | It does |
| Steam's store cookie made from Cubby's token (`mod.rs`) | There's no web sign-in for other clients | Valve offers one |

### Proton and umu

Paths are in `crates/cubbyd/src/` unless they start elsewhere.

| Workaround | Why | Goes when |
| --- | --- | --- |
| Steam games start Proton without umu (`launch.rs`, `beside_steam`) | umu keeps a game away from Steam | umu can reach a running client |
| umu asked daily for updates (`runners.rs`, `refresh_runners`) | Steam games don't start through it | As above |
| Game fixes turned off for some builds (`cubby-runner/src/proton.rs`, `fixes_break_under_steam`) | Fixes made before 2026-11-20 crash beside Steam | No build in use has them |
| umu's progress read from its output (`launch.rs`, `step_in`) | It reports none a program can read | It does |
| Proton set up with a throwaway prefix (`runners.rs`, `run_setup`) | umu has no command that only downloads | It has one |
| `pfx` links back to its prefix (`runners.rs`, `ready_prefix_folder`) | umu and Proton lay a prefix out differently | They agree |
| `UMU_FOLDERS_PATH` set (`runners.rs`, `umu_folders_path`) | In a Flatpak, umu would keep a second copy elsewhere | umu uses the app's data folder |
| A plain-named link for folders with other letters, such as "™" (`launch.rs`, `plain_named`) | Wine often can't start a game there | Such a game starts reliably without it |
| `umu-arm-runtime-updates.patch` (`packaging/flatpak/`) | umu doesn't update its ARM runtime | umu releases a fix |

### Windows, processes and the desktop

Paths are in `crates/` or as given.

| Workaround | Why | Goes when |
| --- | --- | --- |
| Which program opens a game's window is guessed from processor time (`cubbyd/src/app_grid.rs`, `window_program`) | Wayland doesn't say who owns a window | It does |
| How Proton names windows is told from its driver's text (`cubby-runner/src/proton.rs`, `names_windows_by_steam_app`) | Proton doesn't say | It does |
| A game's processes found by their environment (`cubbyd/src/runners.rs`, `launch_processes`) | Steam's runtime takes them out of Cubby's process group | Flatpak can signal them, or a launch has its own cgroup |
| Hung Unreal games found by their log (`cubbyd/src/closing.rs`) | Wine sometimes hangs at exit | It stops, or Cubby can see a game's windows |
| Other Flatpaks listed through `flatpak-spawn --host` (`cubbyd/src/flatpaks.rs`) | The sandbox hides them | A portal lists and starts apps |
| The window restarts itself once to use less memory (`cubby/src/main.rs`, `lighter`) | Setting its environment while running needs `unsafe` | Skaera picks the GPU itself, and memory arenas can be limited safely |
| The service's start and stop found by trying its socket (`cubby/src/client.rs`) | Nothing can be waited on | The socket can start the service |

### The stores and the Flatpak

| Workaround | Why | Goes when |
| --- | --- | --- |
| Cubby signs in to Epic and its chat as Epic's launcher (`cubby-epic/src/auth.rs`, `services/epic/presence.rs`) | Epic accepts no other clients | It does |
| Epic's store told it lost focus after Install or Play (`services/epic/service.rs`, `HANDED_OFF`) | It would ask "Didn't work?" | It knows of other launchers |
| Chromium runs on X11 (`cubby/src/web.rs`) | On Wayland it draws at the wrong scale | It keeps to the scale there |
| Pasting into a store arrives as typing (`cubby-web`) | Chromium drawn off screen has no clipboard | It has one on Wayland |
| Cubby's scrollbar sends wheel movements (`cubby/src/web.rs`) | Setting the scroll waits on a busy page | It doesn't |
| Chromium's `chrome-sandbox` deleted (manifest) | It can't work in a Flatpak; zypak replaces it | CEF stops shipping it |
| Chromium's library found through a path in the program (manifest) | zypak's sandboxes drop `LD_LIBRARY_PATH` | They keep it |
| `archive.json` written by hand for CEF (manifest) | The `cef` crate checks its download by it | The crate doesn't need it |
| `steamdeps` replaced and `cmp` copied in (manifest) | Steam's launcher checks system packages, and needs `cmp`, which the runtime lacks | It needs neither |
| CI builds on the runner, not Flathub's container (`flatpak.yml`) | The container's SDK can't be updated on GitHub | It can |

### Here to stay

No better way is expected for these:

- The stores' headers and footers are hidden by selector (`TRIM` in
  `cubby-web.rs`, and each service's `Shop`). A site redesign can break this
  without an error, so look at both stores now and then.
- Epic's achievements and profiles come from its website's own service, which can
  change.
- Steam's client version, protocol version and user agent are constants in
  `cubby-steam`. Follow SteamKit when Valve changes them.
- Some games are matched by title: save locations, anti-cheat lists and covers for
  your own games.
- A Steam game's start program is guessed when Steam's product info names none
  (`installs.rs`, `windows_player`).
- Redistributable installers' exit codes are read generously, and a failed one is
  tried at three starts at most.
- The window and service compare versions in words (`version_refusal` in
  `cubby-proto`). Every version must be able to read that one message, so never
  change its form.
