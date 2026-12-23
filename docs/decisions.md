# Decisions

The larger choices behind Skiff, why each was made, and the limits to respect
when changing the code. Comments in the code cite them by number ("decision
0022").

Numbers are never reused. Three are gone because another replaced them: 0007
and 0008 are covered by [0003](#0003-skaera), and 0011 by
[0025](#0025-wayland-and-the-app-grid). Give a new decision the next free
number. Workarounds that come with a decision are listed in
[Engineering](engineering.md#known-limits-and-workarounds).

- [0001: Pure Rust](#0001-pure-rust)
- [0002: TLS](#0002-tls)
- [0003: Skaera](#0003-skaera)
- [0004: A background service](#0004-a-background-service)
- [0005: umu-launcher](#0005-umu-launcher)
- [0006: Signing in to Epic](#0006-signing-in-to-epic)
- [0009: HTTP client](#0009-http-client)
- [0010: Sign-ins in the keyring](#0010-sign-ins-in-the-keyring)
- [0012: Cloud saves](#0012-cloud-saves)
- [0013: Add-ons](#0013-add-ons)
- [0014: Achievements](#0014-achievements)
- [0015: Stopping games](#0015-stopping-games)
- [0016: Epic friends](#0016-epic-friends)
- [0017: The store's web view](#0017-the-stores-web-view)
- [0018: Game services](#0018-game-services)
- [0019: In-game overlays](#0019-in-game-overlays)
- [0020: Save locations](#0020-save-locations)
- [0021: Steam](#0021-steam)
- [0022: Flatpak](#0022-flatpak)
- [0023: Hidden Steam client](#0023-hidden-steam-client)
- [0024: Folders and installs](#0024-folders-and-installs)
- [0025: Wayland and the app grid](#0025-wayland-and-the-app-grid)
- [0026: x86 Linux games on ARM](#0026-x86-linux-games-on-arm)

## 0001: Pure Rust

Skiff's build compiles no C or C++, as far as that can be done safely. This
keeps builds reproducible with only Rust and a linker, and memory safety in one
language.

Where it can't be done, the exception is the smallest that works, is kept to
the crate that needs it, and is listed in
[Engineering](engineering.md#dependencies). Check each new dependency for build
scripts that compile C.

## 0002: TLS

HTTPS goes through `rustls` with `ring`, whose core is C and assembly. It is the
only C that `cargo build --workspace` compiles. The pure-Rust provider,
`rustls-rustcrypto`, is still experimental, and TLS protects account sign-ins.

Only `skiffd` and the crates it uses for networking may link `ring`, never the
window. Revisit when a pure-Rust provider has a stable release with no open
advisories.

## 0003: Skaera

Skiff's interface is built on Skaera, the toolkit it shares with Jellyfiche, taken as
a path dependency from `../skaera`. It began as a fork of Zed's GPUI and no
longer follows it. It runs on Linux with Wayland only.

- Something several apps need goes into Skaera, not into Skiff. The text field,
  and reading the desktop's accent colour and animations setting through the
  portal, live there.
- Skaera loads pictures from files only. So the service downloads artwork and
  the window gets paths, not web addresses.

## 0004: A background service

The library, downloads, accounts and running games live in a service, `skiffd`,
so they carry on when the window closes. The window talks to it over a Unix
socket. Each frame is a four-byte length and a `postcard` message.

- Any change to a message, or to a `skiff-core` type inside one, raises
  `PROTOCOL_VERSION`.
- Events carry whole values, so the window replaces its copy and never patches
  it.
- An older service makes way for a newer window, unless a game is running or
  starting. A newer service is left alone.
- The socket is only ever in the user's runtime folder, never `/tmp`.
- Frames over 16 MiB are refused before they're read into memory.

## 0005: umu-launcher

Windows games run in Proton through umu-launcher. It sets up Valve's Steam Linux
Runtime and applies fixes for many games, and other launchers share it. It is
written in Python and runs when a game starts, so it isn't part of Skiff's
build.

The Flatpak builds in a pinned version. umu downloads Proton and the runtime
itself. Its command line and environment can change between releases, so check
`skiff-runner` when moving the pin. Steam games start without it
([0023](#0023-hidden-steam-client)).

## 0006: Signing in to Epic

You sign in on Epic's own page, in the store's Chromium
([0017](#0017-the-stores-web-view)). The page ends on an answer holding a code.
The store's browser reads it, and the service exchanges it for tokens. One
sign-in covers both Skiff and the store.

- Skiff never asks for an Epic password.
- The page's text is read only from the answer's address, in the main frame.
- Tokens never pass through the window.
- Epic offers no client id to others, so Skiff uses its launcher's public one.

## 0009: HTTP client

Requests use `ureq`, a small blocking client, with `rustls`
([0002](#0002-tls)) and Mozilla's root certificates. They run on the service's
own threads, so no second async stack is needed.

The certificates are compiled in, not read from the system. A change to
Mozilla's list needs a new Skiff build. Revisit if downloads ever need more
connections than threads can give.

## 0010: Sign-ins in the keyring

Every service's sign-in is kept in the system keyring through `oo7`, using the
Secret portal in the Flatpak. A sign-in token lets its holder use the account,
and a plain file could be read by any program running as you.

If the keyring can't be used, signing in fails and says why. Never fall back to
a file: that would quietly undo the protection.

## 0012: Cloud saves

Skiff syncs saves around each launch with one engine for every service. Before
the start it compares the cloud, the local files and its record of the last
sync, and brings the cloud save down if it's newer. After the game exits it
sends up what changed.

- Local files are backed up before anything replaces them. The newest ten
  backups are kept.
- Skiff never deletes anything in the cloud, and a download leaves other local
  files alone.
- If the cloud save can't be brought down, Skiff asks before playing, and sends
  nothing up after a session played without it.
- A save folder must resolve inside the game's prefix or install folder, or it
  isn't synced.

Epic's format isn't documented; legendary, an open Epic client, is the
reference.

## 0013: Add-ons

Optional parts of a game and DLC you own are both add-ons, chosen when
installing and changed later. For Epic, Skiff reads the build's own list of
optional parts (the `.sdmeta` file) rather than a hand-made table, so any game
works without Skiff knowing it.

The chosen parts are kept with the install. Tags change between builds, so an
update looks the same parts up in the new build's list. DLC has its own manifest
and is removed with it.

## 0014: Achievements

Epic has no documented achievements service for launchers, so Skiff uses the one
behind its website (GraphQL). Epic can change it without notice. If that
happens, the tab says it couldn't load and nothing else is affected.

Epic's list is kept for a day; progress is asked for afresh. If progress can't be
read, nothing shows as unlocked. Steam's achievements fill the same tab
([0021](#0021-steam)).

## 0015: Stopping games

Stop asks a game to close (SIGTERM) and ends whatever remains after 10 seconds
(SIGKILL). It doesn't ask first: the owner chose that.

A game runs under several layers, and some leave its process group. So every
process of a launch carries a `SKIFF_LAUNCH` mark in its environment, and Stop
finds them by it. Anti-cheat can hide a game's environment, so whatever a marked
process started counts too. An Unreal game that hangs while closing is found by
its own log and ended (`closing.rs`).

## 0016: Epic friends

Friends, profiles and status come from the services Epic's own launcher and
website use. None is documented.

- Live status and messages need Epic's chat, a WebSocket connection. Epic accepts
  only clients it knows there, so Skiff connects as its launcher.
- A friend is shown as online only when the service says so.
- Epic keeps no message history, so messages live only while Skiff runs.
- With friends turned off for a service, Skiff leaves its chat, and friends see
  you as offline.

## 0017: The store's web view

A store's site is drawn by Chromium (CEF), which Epic's launcher and Steam embed
too, so the sites work in it. It runs in a helper of its own, `skiff-web`, so its
C++ stays out of the window and a crash doesn't close Skiff.

- The site is kept to its own hosts. Other links open in the browser.
- Each Chrome security release needs the CEF pin moved, and a Skiff build.
- Frames reach the window as GPU buffers without copies. `SKIFF_WEB_SOFTWARE`
  switches to pixels over the socket.
- Chromium uses about 600 MB, so it closes 10 seconds after you leave the store.
  Its cookies are written first.
- The page can't move Skiff's scrollbar: scroll reports need a token only the
  helper's script has.

## 0018: Game services

Epic and Steam are services behind one boundary. Each is a crate, a module in
`skiffd/src/services/` and a Cargo feature. The window knows a service only by
what the daemon says it can do.

- Keep what is specific to a service in its crate and module. Elsewhere, check
  for a feature it has, not for Epic or Steam.
- Optional abilities are traits: installs, cloud saves, friends, shop.
- A service counts only while signed in. Signed out, only its installed games
  show.
- A game owned on two services is two games.
- `cargo test -p skiffd --no-default-features` keeps this honest by building
  with no service.

## 0019: In-game overlays

Skiff draws nothing inside games. Wayland and GNOME give no way to draw over a
fullscreen game, and code injected into one risks trouble with anti-cheat.
MangoHud and Gamescope are switches on each game instead, and news about
downloads comes as notifications.

Steam's own overlay doesn't show, since the Steam client doesn't start the games
([0023](#0023-hidden-steam-client)). Revisit if desktops gain a supported way to
draw over games.

## 0020: Save locations

Where no service syncs a game's saves, Skiff finds them with the list from
Ludusavi, a backup tool. It is MIT licensed, compiled from PCGamingWiki, and
covers over 20,000 games.

- The list is downloaded weekly if it changed, and nothing about you is sent.
- Only entries for games in the library are parsed. Reading the whole list takes
  seconds and over 100 MB.
- Games are matched by title, as the list has no Epic ids. You can choose the
  folder yourself.
- The window credits the list where it's used.

## 0021: Steam

`skiff-steam` is Skiff's own client for Steam's servers: sign-in, library,
downloads, cloud saves, friends, chat and Workshop. The existing Rust library
would have brought a second network stack and C code.

- Messages are written by hand from Valve's published definitions
  (SteamTracking/Protobufs, public domain).
- SteamKit2, DepotDownloader and node-steam-user are the references when Steam
  changes. The first two, and Aurelia, are under LGPL or GPL licences: read them,
  but don't copy their code.
- Skiff signs on with an id of its own, so it doesn't end the Steam client's
  session.
- Steam's terms forbid other clients of its network. Valve has long tolerated
  them, but the risk is the user's.
- Skiff changes no game's programs and answers no Steamworks calls. Never add
  an emulator or strip a game's DRM.

## 0022: Flatpak

Skiff ships only as the Flatpak `io.github.Mars7x.Skiff`, with as few permissions
as it can take. The window, service, store helper and games share one sandbox.
Every permission and its reason is listed in
[Engineering](engineering.md#the-flatpak).

Not taken, on purpose:

- The home folder. Other folders come through the file chooser.
- `org.freedesktop.Flatpak`, which leads out of the sandbox. Only the user can
  grant it, for Flatpak games.
- Other apps' folders, or a Proton shared with them. They could change what Skiff
  runs.

Skiff's own programs are built in at pinned versions, never downloaded. umu
fetches Proton, and Valve's launcher fetches the Steam client. The code must
build with the Flatpak SDK's Rust. Skiff isn't published on Flathub.

## 0023: Hidden Steam client

Most Steam games need a running Steam client that owns them. Skiff runs Valve's
real one, hidden in its own sandbox, and starts every Steam game beside it. No
part of Steam is imitated, so DRM, achievements and online play work and there
is no added ban risk.

- Skiff starts the game, not Steam, with the Proton build you chose and not
  through umu, whose stand-in for `steam.exe` hides Steam from the game.
- The client sends saves up as a game exits, but doesn't bring them down for
  games it didn't start. So Skiff brings them down, then waits for the client's
  upload. Two uploads would look like a conflict. Skiff sends them itself only if
  the client missed them.
- Skiff doesn't report the game as played; the client does.
- A game won't start if the client is signed in to another account.
- Two clients can't run at once, as games reach them over shared local ports.
- Valve's Easy Anti-Cheat and BattlEye runtimes come from Steam, for any game
  that needs them.
- Signing out of Steam in Skiff signs out the client too.

## 0024: Folders and installs

Each kind of file goes in its standard XDG folder
([list](engineering.md#folders)). Everything in the cache folder must be possible
to download or make again.

An install must never break a game:

- Files are staged in the game's `.skiff/staging`, checked, then moved into place
  together. A stopped update leaves the old build whole.
- Staged files are tied to one build, and dropped if the build changes.
- An install is refused into a folder with files in it, or inside another game's.
- Updates, repairs, moves and uninstalls wait for the game to be quit.
- A move points the library at the finished copy before deleting the original.
- Removing a game deletes only the files its record lists.

## 0025: Wayland and the app grid

Windows games draw on Wayland only. The default Proton is GE-Proton, because it
has Wine's Wayland driver and umu keeps it up to date. A build without that
driver isn't offered or used. (This replaced decision 0011, UMU-Proton by
default.)

A game can have its own launcher in the app grid, so the desktop shows it by its
own name and icon. It is added through the Dynamic Launcher portal, and GNOME
asks the user to confirm each one. For that reason Skiff adds one only when
asked.

- A launcher's id must start with Skiff's app id, or GNOME ignores it.
- It must name the game's window, which is learned while the game plays.

## 0026: x86 Linux games on ARM

On ARM computers, Linux games made for x86 run through FEX, the translator
Valve's Steam client uses. Skiff installs it and Steam Linux Runtime 4.0 from
Steam when a game first needs them, so a Steam sign-in is needed for any store's
games.

- FEX passes graphics calls to this computer's own drivers, so only the game's
  code is translated. The older runtime's C library is too old for this.
- Valve's container isn't used. It needs an x86 copy of Mesa to be kept up to
  date.
- A game's own ARM build is used where Steam has one.
- 32-bit games that use Vulkan don't work, as FEX can't pass those calls on.
