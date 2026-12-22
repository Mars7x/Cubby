# Engineering

How Skiff's code is split, what each part may depend on, and how it's
built and tested. Related pages:

- [design.md](design.md): the interface guidelines.
- [decisions/](decisions/README.md): the reasons behind the larger choices.
- [workarounds.md](workarounds.md): every workaround, and what would
  remove it.

In short: Skiff is three programs. A background service, `skiffd`, does
the work. The window, `skiff`, shows what the service reports. A helper,
`skiff-web`, draws the shops' websites. They're split into nine Rust
crates, and run only inside the Flatpak.

## Processes

Skiff runs as three programs:

| Program | Role |
| --- | --- |
| `skiffd` | The service. Owns the library, store accounts and tokens, the download queue, installs, artwork, and launching games (so playtime is counted even with the window closed). |
| `skiff` | The window. Shows what `skiffd` reports and sends it requests. Holds no state the service doesn't also have. |
| `skiff-web` | The store's helper: Chromium (CEF) drawing a shop's site off screen for the window ([0017](decisions/0017-store-web-view.md)). Started by the window while a shop is open. |

The window and the service talk over a Unix socket, using the messages in
`skiff-proto`. Both sides must speak the same protocol version
(`PROTOCOL_VERSION` in `crates/skiff-proto/src/lib.rs`, raised with every
change to the messages). The window starts the service if nothing answers
on the socket. Closing the window leaves the service running. The reasons
are in [decision 0004](decisions/0004-daemon-and-ipc.md).

Skiff ships as the Flatpak `io.github.Mars7x.Skiff`
([decision 0022](decisions/0022-flatpak.md)), and runs only there:

| | |
| --- | --- |
| Socket | `$XDG_RUNTIME_DIR/app/io.github.Mars7x.Skiff/skiffd.sock`, the one folder every instance of the app shares |
| Folders ([0024](decisions/0024-folders-and-installs.md)) | `~/.var/app/io.github.Mars7x.Skiff/`: `config/skiff/`, `data/skiff/` (games by default in `games/`), `.local/state/skiff/`, `cache/skiff/` |
| Starting the service | The window runs `skiffd` itself; its sandbox lives on after the window closes. The window asks the Background portal to let it (`skiff/src/background.rs`) |

The service exits after five minutes with nothing to do
(`Service::idle`): no window watching, no game playing or starting, nothing
being set up, no download waiting or running, and no installed game that
updates on its own (it watches for their updates). A window starts it again.
Desktop notifications say when an install or update ends, or fails
(`notify.rs`, through the Notification portal); the service sends them, as
it carries on with the window closed. Pressing one comes back to the
service (the portal sends a press to the program that sent the
notification): it tells the open window to show the game's page (or
Downloads, for a failure) and come forward with the desktop's activation
token, or starts a window on that page if none is open.

Restarting Skiff (`Request::Restart`, Compatibility's restart card): Flatpak
mounts an app's extensions (Gamescope, MangoHud) only when its sandbox
starts, and the service keeps its sandbox after the window closes, so a
newly installed one is seen only by a fresh Skiff. Once no game is running
or starting (after a game, once its saves are up), the service says
`Event::Restarting` and stops; the window waits for its socket to close,
starts Skiff again through the Flatpak portal's Spawn (latest version, a
sandbox of its own, which starts its own service), and closes
(`skiff/src/restart.rs`). If that fails, the window stays and reconnects.

## Building and running

Skiff runs only as its Flatpak. `scripts/install-flatpak.sh` builds and
installs it (cloning Skaera beside the checkout if `../skaera` is missing),
as [packaging/flatpak/README.md](../packaging/flatpak/README.md) describes;
then it's started with `flatpak run io.github.Mars7x.Skiff`.

| | |
| --- | --- |
| To run | A Wayland session and a Vulkan driver; a Secret Service (GNOME Keyring, KWallet) or the Secret portal, for sign-ins. umu-launcher, Fossilize, Chromium and Valve's Steam launcher are built into the Flatpak, and umu downloads Proton and the Steam Linux Runtime on first use |
| To build the Flatpak | `flatpak` and `git`: the SDK brings Rust; Skaera beside this repository at `../skaera` ([0003](decisions/0003-shared-gpui-fork.md)) |
| To build and test outside it (development only; Skiff itself runs only in the Flatpak) | Rust through [rustup](https://rustup.rs) (`rust-toolchain.toml` pins the version); a system linker, which Rust calls as `cc` (Fedora's `gcc`, Debian's `build-essential`, Arch's `base-devel`), with no development headers; Skaera at `../skaera` |

What the command line takes (`crates/skiff/src/main.rs`), after
`flatpak run io.github.Mars7x.Skiff`:

| Argument | Opens |
| --- | --- |
| none | The library |
| `GAME-ID` (`epic:Fortnite`, `steam:620`) | That game's page, for desktop shortcuts to a game |
| `play GAME-ID` | Starts the game with no main window, as a game's launcher in the app grid does ([0025](decisions/0025-wayland-and-app-grid.md)); if it can't, the window opens on the game's page |
| `downloads`, `friends`, `shop` (or `store`) | That place |
| `settings`, `compatibility` | Settings, at General or Compatibility |

Anything else on the command line is refused.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/` | The crates, below |
| `data/` | The desktop file, AppStream metadata and icon |
| `packaging/flatpak/` | The Flatpak manifest, its offline crate list, and how to build it |
| `scripts/` | Building and installing the Flatpak, keeping its crate list in step with `Cargo.lock`, the check against the Flatpak SDK's Rust, and the check that views draw no controls of their own |
| `docs/` | Design, engineering, workarounds and decision records; [README.md](README.md) is the index |

## Crates

| Crate | Owns | May depend on |
| --- | --- | --- |
| `skiff-core` | The domain model: `Game`, `GameId`, `InstallState`, `Job`, `GameSettings`, preferences, save rules. Plain data and the rules about it; `sandbox.rs` says what Skiff's Flatpak sandbox reaches | `serde` only |
| `skiff-proto` | Requests, replies and events; framing; the socket's path | `skiff-core`, `serde`, `postcard` |
| `skiff-epic` | Epic's web API: sign-in, tokens, the library, the catalogue, pictures, builds, cloud saves, achievements, friends; its binary manifests and chunk files, read and (for saves) written. Parsing apart from requests, tested on Epic's replies as text | `skiff-core`, `serde`, `serde_json`, `ureq` ([0009](decisions/0009-http-client.md)), `flate2` (on `miniz_oxide`), `sha1` |
| `skiff-steam` | Skiff's own client of Steam's servers ([0021](decisions/0021-steam.md)): the session with Steam's connection managers over a WebSocket, sign-in (password or QR code), the library and store details, PICS (Steam's product info), depots and their chunks, cloud saves, achievements, friends, chat, Workshop search and downloads, and shader caches; and the user's own Steam client's installed games (`local.rs`). Other apps can use it too, as a git dependency | `serde`, `serde_json`, `tungstenite`, `rustls`, `webpki-roots`, `ureq`, `prost`, `flate2`, `rsa`, `rand_core`, `base64`, `indexmap`, `sha1`, `aes`, `cbc`, `ruzstd`, `lzma-rs` |
| `skiff-install` | The download engine, for any store: installs a plan (files cut from chunks) from a source of verified chunks, fetching ahead on parallel threads within a memory budget (`run.rs`), checking every file's SHA-1, recording finished files so a stopped install resumes; verifies and removes installs | `sha1`, `rustix` |
| `skiff-runner` | Starting games: the command for a game (umu-run with `WINEPREFIX`, `GAMEID`, `STORE`, `PROTONPATH`; Proton beside Steam's client; or the program itself), wrapped in MangoHud and Gamescope when asked and installed; finding Proton builds; finding the umu-launcher built into the Flatpak; umu's fix database | `skiff-core`, `serde`, `serde_json`, `ureq` |
| `skiffd` | The service: the library on disk, the socket server, answering requests, each game service's account and sync, the download queue, starting and stopping games, cloud saves, achievements, and setting up what runs Windows games | Everything except the window |
| `skiff-web` | The store's web view: the window's side (`lib.rs`, plain Rust) and the helper program that runs CEF (`src/bin/skiff-web.rs`, built with the `engine` feature) | `skiff-proto`, `serde`, `rustix`, `cef` (helper only) |
| `skiff` | The window: the library, game pages, friends, shops, sidebar and window frame, as a client of the service | `skiff-core`, `skiff-proto`, `skiff-web` (without `engine`), Skaera, `async-channel`, `ashpd`, `jiff`, `image`, `qrcode` |

### Rules at the boundaries

- **`skiff-core` and `skiff-proto` do no I/O.** No files, sockets, threads,
  clocks beyond `UnixTime::now`, or async runtimes. They are tested with plain
  values and byte buffers. One exception: `skiff_core::sandbox` reads
  `/.flatpak-info` once, so every crate asks one place whether it runs in the
  Flatpak.
- **Only `skiffd`, the crates it uses, and the store's Chromium helper touch
  the network.** The window never opens a connection to the internet, so TLS
  stays out of it. It
  reads artwork from files the service has downloaded (`Artwork` holds paths,
  not URLs).
- **The window depends on `skiff-core` and `skiff-proto`, never on the service's
  crates.** If the window needs something, it is a request in the protocol.
- **Stores are plugged in, not special-cased.** A store crate turns its API into
  `skiff-core` values and manifests for `skiff-install`. Adding a store adds a
  `Source` variant and a crate; nothing in the window changes beyond labels.

## The service

| Part | Where | What it does |
| --- | --- | --- |
| Paths | `crates/skiffd/src/paths.rs` | The socket (`skiff_proto::socket_path_in`) and the service's four folders (`Folders`: config, data, state, cache), each `skiff` in its XDG base directory |
| Library | `crates/skiffd/src/library.rs` | Every game, the program to run for local ones, and per-game settings, in `library.json` |
| Preferences | `crates/skiffd/src/preferences.rs` | The user's preferences in `preferences.json` (install folder, updates, speed limit, defaults for new games), and finding Gamescope and MangoHud on `PATH` (Flatpak extensions of the runtime) and whether GameMode's portal answers |
| GameMode | `crates/skiffd/src/game_mode.rs` | "Full speed while playing": once a game's own program runs, the service registers that process through the GameMode portal, by pidfd, and GameMode unregisters it when it exits. Not `gamemoderun`: it preloads GameMode's library into every process, which inside the Steam runtime's container can't load the rest of GameMode, so no game ever reached it. Not the portal's calls by process number either: they fail where the portal can't read the sandbox's process namespace ("PIDFD_GET_PID_NAMESPACE ioctl failed", seen on Fedora 45). Each start notes in the game's log whether GameMode took it. |
| Jobs | `crates/skiffd/src/jobs.rs` | The download queue in `jobs.json`: add, pause, resume, cancel, reorder. A job that was running when the service stopped comes back paused |
| Launching | `crates/skiffd/src/launch.rs` | Starts a game (Proton: the build the game or the default for new games names, else GE-Proton, which umu fetches ([0025](decisions/0025-wayland-and-app-grid.md)), always on Wayland; Epic's one-time sign-in code, an ownership token for games whose DRM checks one (`-epicovt`, a file readable by the user alone in `tokens/`, removed when the game exits), and umu's fixes for Epic games), in a process group of its own; marks every process of the launch (`SKIFF_LAUNCH`) so Stop finds them all; reads its output into `logs/`, reporting the steps it shows (`GameStarting`); counts it started once Wine runs its program among the launch's own processes (seen in `/proc`), and from then adds the session to its playtime; `GameStarted` and `GameExited`. A Steam game Skiff installed starts beside the hidden Steam client (`beside_steam`, [0023](decisions/0023-hidden-steam.md)) |
| Installs | `crates/skiffd/src/installs.rs` | Runs the queue one job at a time on its own thread: install, update (only changed files, removing ones the new build dropped), check and repair, uninstall; keeps each installed game's build record in `manifests/SERVICE/`, and an unfinished install's beside it (`.pending`), so cancelling it in any state removes what it wrote; the last two build manifests read are kept in memory, so an install right after the install dialog read its sizes doesn't download the manifest again; reports progress three times a second without saving it |
| Service | `crates/skiffd/src/service.rs` | Answers requests and publishes an event for every change; makes way for a newer window's service when no game is running (`step_aside`) |
| Runners | `crates/skiffd/src/runners.rs` | What runs Windows games: what's installed, setting it up ahead (`SetUpRunners`), and stopping a game ([0015](decisions/0015-stopping-games.md)) |
| Anti-cheat | `crates/skiffd/src/anticheat.rs` | A game's anti-cheat and how it stands on Linux, from AreWeAntiCheatYet's list, Steam's own word and the game's files, kept on disk |
| Add-ons | `crates/skiffd/src/installs.rs`, `drives.rs` | A game's add-ons ([0013](decisions/0013-add-ons.md)): its build's optional parts (Epic's selective download file), installed as chosen and kept for updates and repairs, and its DLC (Epic's and Steam's, noted by the sync), installed into its folder from their own manifests; `ChangeAddOns` adds or removes them after |
| Achievements | `crates/skiffd/src/services/*/achievements.rs` | A game's achievements and the account's unlocks from its service: Epic's store-site GraphQL ([0014](decisions/0014-achievements.md)) or Steam's servers ([0021](decisions/0021-steam.md)); the list kept a while, pictures fetched once. Answered at once with the last known (`kept.rs`, kept in `cache/skiff/achievements-known.json` and `achievements-compared.json` between runs; friends' profiles the same way in `profiles.json`, and conversations and their messages only in memory, so no one's messages reach the disk), asked afresh in the background with pictures, and told as `AchievementsChanged` or `ComparedChanged` if it differs; the first ask fetches no pictures, so the list comes without waiting on them |
| Drives | `crates/skiffd/src/drives.rs` | Where a game could install (`InstallOptions`, answered at once from this computer: the sizes if known, what's downloading now) and what it takes (`InstallSizes`: read from the build's manifest once, and kept with the game's catalogue record until Epic publishes a new build). The drives: the home folder's, then writable drives mounted under `/run/media`, `/media`, `/mnt` or `/var/mnt` (from `/proc/self/mountinfo`, each source once, not a container's `/run/host`), with their room (statvfs) |
| Cloud saves | `crates/skiffd/src/saves.rs` | Around a launch, for Epic and Steam alike ([0012](decisions/0012-cloud-saves.md)): the save folder in the prefix or install folder, the last sync in `saves/`, the cloud save brought down before the start when newer (local files backed up to `save-backups/` first), the local saves sent up after the exit when changed |
| Services | `crates/skiffd/src/services/mod.rs` | The game services ([0018](decisions/0018-game-services.md)): the `GameService` trait (account, sign-in, launch arguments, achievements) with `Installs` (builds as plans, chunk sources and kept records; sizes), `CloudSaves` (save rules, list, download, upload), `Social` (friends, profiles, status) and `ShopSite` (signed-in shop address, launcher links) beside it, and the list of services this build has (`all`, one Cargo feature each, `epic` and `steam` by default; `cargo test -p skiffd --no-default-features` checks the daemon with none). Each service's running state is a field of `States`, and its part of a library entry a field of `Records`. Requests that name a source go to its service; `Services` tells the window what each has |
| Epic | `crates/skiffd/src/services/epic/` (`mod.rs` the session and sync, `service.rs` its traits, `installs.rs`, `saves.rs`, `achievements.rs`, `friends.rs`, `presence.rs`, `record.rs` what the library keeps) | Signing in and out, and the sync: the account's games added with their pictures (in `art/epic/`), Windows builds noted, games no longer owned removed unless installed |
| Steam | `crates/skiffd/src/services/steam/` (`mod.rs` the session, sync and the Steam client's installs, `service.rs` its traits, `sign_in.rs`, `installs.rs`, `branches.rs`, `saves.rs`, `achievements.rs`, `friends.rs`, `redist.rs`, `shaders.rs`, `news.rs`, `workshop.rs`, `anti_cheat_runtimes.rs`) | Steam through `skiff-steam` ([0021](decisions/0021-steam.md)): the account's games, installs from Steam's content servers, the games the user's own Steam client installed (started in place), every Steam game beside the hidden client ([0023](decisions/0023-hidden-steam.md)), redistributables and shader caches before a first start |
| Hidden Steam client | `crates/skiffd/src/services/steam/client.rs` | In the Flatpak, the Steam client Skiff runs hidden, which every Steam game runs beside ([0023](decisions/0023-hidden-steam.md)): started for the first such game, waited on until signed in, quit a minute after the last one exits and when the service stops |
| Keyring | `crates/skiffd/src/keyring.rs` | Each service's sign-in in the system keyring, or the Secret portal in the Flatpak ([0010](decisions/0010-tokens-in-the-keyring.md)) |
| Flatpak games | `crates/skiffd/src/flatpaks.rs` | Installed Flatpak apps filed under Game, from their desktop files, started with `flatpak run`. In Skiff's Flatpak, only with the user's `org.freedesktop.Flatpak` grant, through `flatpak-spawn --host` |
| Server | `crates/skiffd/src/server.rs` | Binds the socket, runs one task per connection, enforces the handshake |
| Save finder | `crates/skiffd/src/save_finder.rs` | Where games keep their saves when no service says ([0020](decisions/0020-save-locations-from-ludusavi.md)): Ludusavi's list fetched weekly (ETag), only the library's games' entries parsed into a small index, and their paths placed as each game runs (its Proton prefix or the home folder) |
| App grid | `crates/skiffd/src/app_grid.rs`, `exe_icon.rs`; the window's `crates/skiff/src/app_grid.rs` | A game's own launcher in the desktop's app grid ([0025](decisions/0025-wayland-and-app-grid.md)): what it holds (`AppGridLauncher`: its id, `skiff play`, the window's name, the game program's own icon), which program opens the game's window (learned while it plays), and removing it when the game goes. The program's icon and the cover it falls back to are decoded in Skaera's sandboxed picture workers (`skiffd` calls `skaera_decode::sandbox::dispatch` first in `main`), since both are untrusted files. The window adds it through the Dynamic Launcher portal, where GNOME confirms |
| Stopping and hangs | `crates/skiffd/src/runners.rs` (`stop`), `closing.rs` | Stop, and ending an Unreal game that hangs while closing ([0015](decisions/0015-stopping-games.md)) |
| Helpers | `crates/skiffd/src/util.rs`, `disk.rs` | What every part uses whatever the service: work in parallel, file-safe names, picture types and pictures fetched once, the time; state files written safely |

- **`library.json` is rewritten whole on each change**, through a temporary
  file, `fsync` and a rename, so a crash leaves the old file or the new one. If
  saving fails, the change is undone in memory too. The file carries a format
  number; a file from a newer Skiff is refused rather than misread.
- **The socket's folder is made private (`0700`)** before binding. A socket
  file nobody answers on is replaced; one that answers means another service
  is running, and the new one exits.
- **A connection that skips `Hello`, or sends another protocol version, gets
  an error reply and is closed.** One that sends a malformed frame is closed.
- **Requests run on tokio's blocking pool**, since they may write the library.
  The connection tasks only move bytes.
- **Epic is synced on its own thread**: when the service starts, after
  signing in, on `Refresh`, and hourly. Its requests run with no lock held;
  the results go into the library in one save. The catalogue is asked only
  about items not yet in the library (and games still without box or key
  art), and items found not to be games are remembered, so a sync of a known library
  is two requests. A game's catalogue details (its art, short description
  from its namespace's store offers, and cloud save folder) are kept with
  the build they were asked for at, and asked for again when Epic
  publishes a new build of it; one the store doesn't describe keeps an
  empty description. Cloud saves read the kept save folder, so only which
  side is newer is asked live. Pictures are fetched after the games are
  added, so the games show at once.
- **What counts as a game:** a catalogue item filed under games, with no
  main game of its own (DLC) and not an add-on. Apps such as Spotify are
  filed as software and stay out. When this rule changes (`GAME_RULE`), the
  next sync asks about everything once more and drops what no longer fits,
  unless it's installed. Epic's picture links can hold spaces; they're
  encoded before they're fetched, and pictures are named by their bytes.
- **Steam is synced on its own thread** too: when the service starts, after
  signing in, on `Refresh`, and hourly. The Steam client's own installs are
  read from its files every 20 seconds (`LOCAL_EVERY`).
- **Installs** follow the service's manifests: Epic's binary manifests (as
  legendary documents them; old JSON manifests are refused), or Steam's depot
  manifests. Every file of the build goes into the service's folder inside
  the install folder chosen in Settings (by default Skiff's data folder's
  `games/Epic Games/TITLE`). Files are staged and moved into place together
  once all are written ([0024](decisions/0024-folders-and-installs.md)).
  Pausing stops between pieces; resuming carries on from the last finished
  file of the same build; cancelling an install removes what it wrote, and
  cancelling an update leaves the build that was there. Removing a game deletes only
  the build's files and the folders they leave empty. Whether an update
  downloads by itself is the game's choice on its Settings tab, else its
  store's switch in Settings, else the old single switch
  (`Preferences::updates_game`). One check for every store
  (`Service::queue_updates`) queues those that should: after any store's
  refresh finds updates, and whenever settings or preferences change.
- **The session refreshes itself** ten minutes before its access token runs
  out. If Epic no longer takes it, the account is signed out (the games
  stay, for signing in again); signing out on purpose removes the Epic games
  that aren't installed.
- **A subscriber more than 1,024 events behind is disconnected.** Its copy of
  the library is wrong by then; reconnecting reloads it.

## The window

| Part | Where | What it does |
| --- | --- | --- |
| Client | `crates/skiff/src/client.rs` | Connects, starting the service if needed; a reader thread routes replies to their requests and events to a channel |
| Store | `crates/skiff/src/store.rs` | A Skaera entity holding the window's copy of the library, replaced as events arrive |
| Settings | `crates/skiff/src/view/settings_page.rs`, `compat.rs` | The Preferences dialog and its two pages. General: the accounts (Integrations), where games go, the speed limit, each store's automatic updates, what new games start with, and Blur. Compatibility: Proton's default and the extras while playing |
| Main menu | `crates/skiff/src/view/sidebar.rs`, `shortcuts.rs`, `about.rs` | The sidebar header's menu: Settings (also Ctrl+,), Keyboard Shortcuts (also Ctrl+?) and About Skiff |
| Downloads | `crates/skiff/src/view/downloads.rs` | The running job as a banner, updates waiting to be asked for (Update, Update all), Up next and Finished |
| Game colours | `crates/skiff/src/view/art_colours.rs` | A game's page, accent and library card colours, worked out from its art and held to their contrast ([design.md](design.md#the-game-page)) |
| Remembered | `crates/skiff/src/view/remembered.rs` | What the window keeps between launches in `$XDG_STATE_HOME/skiff/window`: the library's sort and the sidebar's rows as last shown |
| Launch window | `crates/skiff/src/view/launch_window.rs` | The small window `skiff play` shows while a game gets ready ([0025](decisions/0025-wayland-and-app-grid.md)) |
| Accounts | `crates/skiff/src/view/accounts.rs`, `password_sign_in.rs` | A row per service under Integrations in Settings, and who is signed in. Epic: opens its sign-in page in the store's place, whose last page the store's browser reads and hands to the service, which exchanges it for the tokens ([0006](decisions/0006-epic-sign-in.md), [0017](decisions/0017-store-web-view.md)). Steam: name and password, or a QR code for the Steam app, then Steam Guard ([0021](decisions/0021-steam.md)). The user's own Steam client's folder, for the games it installed, is chosen here through the file chooser |
| Navigation | `crates/skiff/src/view/navigation.rs` | The places (a service's games and shop are `Place::Games(source)` and `Place::Shop(source)`, from the daemon's list of services), a game's tabs, the library's sort, and the back and forward history within a place |
| Game page | `crates/skiff/src/view/game/` | The page (`mod.rs`) and a file per tab: `overview.rs`, `saves.rs`, `add_ons.rs`, `achievements.rs`, `news.rs`, `workshop.rs`, `settings.rs`. Which tabs, menu items and badge a game has come from its service's features |
| Shop | `crates/skiff/src/view/shop_page.rs`, `web.rs`, `skiff-web` | A service's shop site in Chromium off screen ([0017](decisions/0017-store-web-view.md)): its address, hosts, hidden parts, launcher scheme and colour come from the daemon (`skiff_proto::Shop`) and go to the helper as a `Site` |
| Friends | `crates/skiff/src/view/friends.rs`, `chat.rs`, `profile.rs`, `status.rs`, `account.rs` | The Friends place, every service's friends together ([0016](decisions/0016-friends.md)), conversations, profiles, and the account card at the header's end with the user's status |
| Wishlist | `crates/skiff/src/view/wishlist.rs` | A service's wishlist under Shop, what's on sale first |
| Background | `crates/skiff/src/background.rs` | In the Flatpak, asks the Background portal to let the service run with no window |
| Menus | `crates/skiff/src/view/menu.rs` | What menus hold and what their rows do; Skaera's `PopoverMenu` and `MenuButton` draw them, in the window: solid, and frosted only over a game page's blurred art |
| Controls | Skaera's widgets (`skaera::widgets`) | Every button, row, switch, menu, dialog and scrollbar is a Skaera widget; views draw no controls of their own, and place no shadows: every page, pane and dialog casts its header and footer shadows from `ToolbarView` (`scripts/check-nothing-custom.sh`, run by the tests) |
| Motion | `crates/skiff/src/view/motion.rs`, over `skaera::widgets::motion` | Everything that moves: Skaera's `appear` (a page or tab coming in rising, again when its key changes) and `arrive` (content after loading, fading in once), shared with Skaera's other apps; `Presence` (a dialog, menu or notice drawn from its last state while it fades out after closing, inert as it goes); `Joins` with `gap` (rows opening their place then fading in, and the reverse); `picture` (an image fading in once loaded); `ThemeFade` (the window's palette blending into the next, with the art's backdrop in `root.rs`). `Layer` fades, moves (in paint only) or makes inert without a layout node, so the layout kept between frames holds while things move. Each asks for frames (`next_frame`) only while it moves; time comes from `now`, which never steps more than 34 ms between readings, so a slow frame holds motion back rather than skipping it, and which tests move on. The durations, eases, fades, springs, `Presence`, `Layer` and the clock are the shared `skaera::widgets::motion`; the rest is Skiff's. With the desktop's animations off (read through the portal, `skaera::widgets::desktop`) all of it is at once |
| Long lists | Skaera's `LazyRows`, `GridView` | Lists in a scrolling page or pane (the library's covers, a game's achievements, those compared on a profile, the wishlist, the friends and chats lists, a conversation) build only the rows near the screen, in a page that scrolls as a whole, so they can sit under a game's art and tabs. Skaera keeps layout nodes from one frame to the next where they're built the same, so a frame that changes no layout (scrolling, hovering) computes almost none. Release builds are optimised as one program (`[profile.release]`, about 5% more) |
| Scrollbars | Skaera's `ScrollBar` | Aera's overlay scrollbar over every scroll area, kept per area in `root.rs` |
| Key art | `crates/skiff/src/view/key_art.rs` | Reads key art once in the background (the `image` crate, already built for Skaera): the picture, ready for Skaera, its shape, and a blurred copy (sampled at 48 pixels, smoothed to 1,280, about as wide as the page draws it, and dithered by half a level), washed in OKLab for the palette in use (a change of palette reads it again), that the game page stretches behind itself, with Blur on, as one opaque layer for its colour (a separate wash layer showed a light ring at the window's rounded corner); the last 12 used are kept |
| Add a game | `crates/skiff/src/view/add_game.rs` | Skaera's `prompt_for_paths` (the XDG portal's file chooser), then a dialog |
| Text input | Skaera's `skaera::widgets::TextInput`; colours in `theme.rs` | A one-line text field on Skaera's `EntityInputHandler` ([0008](decisions/0008-text-input.md)) |
| Theme | `crates/skiff/src/theme.rs` | Colours and sizes, as a Skaera global, dark or light with the desktop |
| Appearance | `skaera::widgets::desktop` (Skaera's `skaera-widgets` crate) | The desktop's accent colour and animations setting, from the portal ([0007](decisions/0007-accent-from-the-portal.md)) |
| Views | `crates/skiff/src/view/` | The frame, sidebar and library; `view/mod.rs` maps them |
| Assets | `crates/skiff/assets/` | Epic's and Steam's logos, alone and on a shopping bag (their trademarks theirs; `assets/icons/LICENSE`), compiled in; every other icon and Inter (OFL) come from Skaera's widgets (`skaera::widgets`) |

- **Memory.** The window restarts itself once at start (`main.rs`, `lighter`) with two settings, each only if the user hasn't set it:
  - **`VK_LOADER_DRIVERS_SELECT`:** only this computer's GPU drivers and lavapipe as a fallback, instead of every installed Vulkan driver.
  - **`MALLOC_ARENA_MAX=2`:** fewer glibc arenas for Skaera's threads.

  Together they took the window from 123 MB to 100 MB (proportional set size, measured). The store's helper inherits both. The daemon, and so games, are started without them (`client.rs`).

  Key art is read no wider than the game page draws it (the content column's 920 points, in the display's pixels; `key_art.rs`): about 6 MB less for each of the 12 games' art kept. With the store open, Chromium is about 600 MB. Running its GPU work in the browser process saved 13 MB, and dropping its spare renderer saved nothing, so neither is worth its trade-off; closing it when it's out of sight would make reopening slow.

- **The socket is blocking I/O on a thread of its own.** The window links no
  async runtime; replies come back through `async-channel`, which Skaera's
  executor awaits like any future.
- **Starting the service:** if nothing answers on the socket, the window runs
  the `skiffd` beside its own executable, in a process group of its own. It
  waits up to two seconds for the socket.
- **An older service makes way.** One that speaks an older protocol steps
  aside for the window's own when no game is running or starting.
- **Subscribe, then load.** Events that arrive while the library loads are
  applied after it, in order; each carries a whole value, so the result is the
  latest state.
- **Refusals show as notices.** A request the service refuses becomes a
  `StoreEvent::Refused`; the window shows why at its foot for six seconds,
  with a button to dismiss it.
- **The command line** is in [Building and running](#building-and-running).
- **Changes wait for the service.** Marking a favourite or flipping a switch
  on a game page sends a request; the change shows when the service's event
  arrives (`GameChanged`, `SettingsChanged`).
- **A game page loads its settings when it opens**, and again after a
  reconnect; the store asks once per game and keeps them current from events.
- **Colour scheme and accent:** Skaera reports the desktop's scheme and Skiff
  follows it; the accent and the animations setting are read from the
  portal by Skaera's widgets (`skaera::widgets::Desktop`, read before the
  first frame; [0007](decisions/0007-accent-from-the-portal.md)).
- **Losing the service clears the library** and shows "Try again", rather than
  showing counts nothing can vouch for.
- **The grid** has 24 points between cards both ways (`size::GRID_GAP`; 12
  on a phone) at every width. The covers share the rest of the row, as many
  across as brings them closest to 200 points (`size::COVER`), two at least
  (`library::cover_size`). They're read at widths 16 points apart, one
  already read standing in while the window is resized. Each cover sits on a card of its game's colour
  (`art_colours.rs`). It's Skaera's `GridView` over the page's `LazyRows`:
  only the rows near the screen are built and laid out, so a frame costs
  about the same for 50 games or 5,000, in a page that scrolls as a whole.
  Each tile keeps room for its line of status, used or not, so rows line
  up. Under the pointer, or with the keyboard's focus, a card lifts in
  paint only (Skaera's `collections::lift`).
- **Pictures** from files (covers, avatars, icons, thumbnails) are drawn
  through `motion::picture(id, path, points)`: a Skaera custom image source
  (`key_art::sharp`) that serves a copy shrunk in the background to the
  pixels it fills at the window's scale (Lanczos), kept app-wide. Skaera
  samples an image on the GPU without mipmaps, so a 1200 by 1600 cover
  drawn at 200 points came out jagged. Drawing every cover, a 500-game
  library took 28 ms a frame.
- **Timings:** `cargo test --release -p skiff --features ui-tests --
  --ignored --nocapture timings` times opening a game, changing tabs, going
  back, choosing a place and scrolling, in a 500-game library on Skaera's test
  platform (layout and paint, without the GPU). Each takes a few
  milliseconds.
- **The window frame is Aera's.** When floating, the surface (the element
  holding the sidebar and the page) is rounded at 12 points, with a light
  shadow (18% black, 8-point blur; 12% in the light palette) in an 18-point
  margin, and a one-pixel outline drawn over everything inside. The margin is
  reported to the compositor with Skaera's `set_client_inset`, so it snaps and
  tiles the window by its visible edge. The surface clips its contents to
  its rounded corners (Skaera's rounded content masks), so nothing
  inside rounds itself to match.
- **One opaque layer at the corners.** Skaera clips each layer by itself, so
  at a rounded corner each one partly covers the same edge pixels, and what
  lies beneath shows through between them. So the surface paints no colour:
  the sidebar and the page paint their own, and a game page with art paints
  only its wash, not the page colour too (that showed as a light rim at the
  right-hand corners over a darker wash). The outline is drawn by the frame,
  outside the surface's clip (`skaera::widgets::window::frame`): inside, its own rounded edge
  and the clip both thinned it at the corners.
- **Page columns have a definite width** (Skaera's `PreferencesPage`,
  `preferences::column_width`), worked out from the window, so a row's
  value cut short with an ellipsis is cut to the room the row has. A UI
  test holds the Compatibility page's controls inside their sections.
- **Dragging the window:** every header is a `skaera::widgets::HeaderBar` (the
  launch window's row a `skaera::widgets::window::drag_area`), which moves the
  window once a press travels 4 points, so buttons inside still get clicks;
  a press on a button can move it but never counts toward a double click,
  which does what GNOME is set to. The press is kept in Skaera's element
  state under the header's id, not in the frame's listeners, which Skaera
  rebuilds each frame: a redraw between press and drag used to forget it.
  A UI test holds it to that.
- **The keyboard:** Tab and Shift+Tab move between sections (the sidebar,
  the header bar, the page, a bar at the foot), not through every control.
  The arrows move the focus to the nearest control that way on screen, so
  they reach everything (Skaera's `Window::focus_toward`). A cover's card is
  what takes the focus and opens; it lifts, and the accent ring follows the
  card's own corners (Skaera's `focus::Ring`, followed by the window in
  `root.rs`). Escape and Backspace leave a game's page or a profile. UI
  tests hold each of these.
- **The pointer:** only Skaera's links show the hand. A test
  (`view/mod.rs`, `nothing_turns_the_pointer_into_a_hand`) keeps Skiff's
  views from setting it; only a shop's page shows the cursor its site asks
  for (`shop_page.rs`).
- **Motion support in Skaera:** an app-wide switch for animations
  (`App::animations_enabled`, which Skaera's own scroll settle and scroll
  shadow follow), `Window::with_element_opacity` made public (each primitive
  faded on its own: there's no layer composited as a whole, which the
  renderer would need offscreen targets for, so overlapping parts show
  through each other for the few frames a fade is under way),
  `Window::with_inert` (hitboxes not hit-tested and no tab stops, for what's
  drawn while it leaves), and `StyledImage::fade_in`. There's no paint-offset
  style: Skiff's `Layer` moves its child in prepaint itself.
- **Smooth scrolling** comes from Skaera: mouse-wheel notches glide in
  every scroll container (`crates/skaera-core/src/element/wheel_motion.rs` there, ported from
  Aera), and touchpads pass through unchanged. Skiff has no scrolling code of
  its own. Skaera draws scrolled content on whole device pixels while
  keeping the exact offset: a glide passes through fractions of a pixel,
  where text (drawn on whole pixels) and the boxes and pictures around it
  moved by different amounts from frame to frame, and edges and art went
  soft and sharp again.
- **Checking the frame headless:** sway gives windows server-side decorations
  unless told otherwise, and then Skiff draws no frame at all. A sway rule
  `for_window [app_id="skiff"] floating enable, border csd` makes it behave as
  on GNOME.
- **Features only Skaera has** (decision 0003) are marked where they're
  used: screen-reader roles and labels on icon-only buttons and switches, and
  the window frame's moves and resizes.

### Async

The service runs on tokio: the HTTP stack and parallel chunk downloads want it.
The window runs on Skaera's own executor and does not link tokio. `skiff-proto` is
sans-I/O so both sides can use it: each side reads bytes from its socket in its
own way and hands them to `FrameDecoder`.

## Pure Rust

`cargo build --workspace` compiles no C or C++ and links only the system C
library. The exceptions are listed here; each has a decision record.

| Exception | Where | Record |
| --- | --- | --- |
| `ring` (C and assembly), for TLS | `skiffd` and the crates it uses for networking, through `rustls` | [0002](decisions/0002-tls-rustls-ring.md) |
| umu-launcher (Python) | Run at play time, not built or linked | [0005](decisions/0005-umu-launcher.md) |
| Chromium (CEF, C++) | The store's helper, `skiff-web` with its `engine` feature, built on its own; never linked into the window | [0017](decisions/0017-store-web-view.md) |
| zypak, Fossilize and `vulkaninfo` (C++) | Built into the Flatpak by its manifest, not by Cargo | [0022](decisions/0022-flatpak.md) |
| Valve's Steam client | Downloaded by Valve's launcher in the Flatpak, and run hidden beside Steam games | [0023](decisions/0023-hidden-steam.md) |

A new dependency is checked before it is added: `cargo tree -e build` must show
no new `cc`, `cmake` or `bindgen` that actually compiles something, and the
dependency's own dependencies get the same check. One `cc` is already in the
tree: `wayland-backend` (under Skaera) uses it only for its `log` feature, which
isn't enabled. The final check is that a fresh build of the programs leaves no
C objects:

```sh
cargo build --locked --workspace --target-dir target/purity
find target/purity/debug/build \( -name '*.o' -o -name '*.a' \) | wc -l   # 0
```

The same holds for the UI tests (`--features ui-tests`): Skaera's
`test-support` leaves out the test helpers of Zed's `gpui_util`, which brought in
libgit2.

## Lints

`unsafe_code` is forbidden in every crate. Missing documentation on public
items, `unwrap` outside tests, `dbg!` and `todo!` are warnings, and the checks
below treat warnings as errors. The settings are in the root `Cargo.toml`.

## Verified

```sh
cargo fmt --check   # not --all: that also formats path dependencies, Skaera included
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked -p skiff --features ui-tests   # the real window on Skaera's test platform
cargo test -p skiffd --no-default-features         # the service with no game service
cargo test -p skiff-epic -- --ignored              # reaches Epic: a made-up code comes back refused
scripts/check-flatpak-rust.sh                      # still builds with the Flatpak SDK's Rust
scripts/check-nothing-custom.sh                    # views draw no controls of their own (cargo test runs it too)
```

The Flatpak is built and checked as `packaging/flatpak/README.md` says.

`skiff-epic`'s parsing is tested on Epic's replies as text; the one live
test checks the HTTPS path and Epic's refusal without an account. Signing in
for real is checked by hand.

`crates/skiff/src/ui_tests.rs` clicks through the real views (places, the
keyboard, opening a game and going back, a refused Play, phone widths in
`ui_tests/phone.rs`) with a store filled directly
and no service behind it. A test also checks that every icon file is served,
since a missing one draws as nothing. The tests run with animations off, so
each sees things where they end; tests of motion turn them on and move time
on (`motion::advance`), checking that what comes rises into place, that a
closing dialog takes no clicks, that a joining bar opens its place smoothly,
and that every motion settles and stops asking for frames.

The window is also checked by hand in the installed Flatpak, against a real
service.

## Roadmap

- **Not yet:** a link to the source code in About Skiff. The repository
  is public now.
- **Not planned:** publishing on Flathub. The Flatpak is built and
  installed from this repository ([packaging/flatpak](../packaging/flatpak/README.md)).
