# 0021: Steam, through Skiff's own client

| Status | Accepted (phases 1 to 5; the emulator mode was dropped) |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If Valve objects to third-party clients |
| Amended | 2026-12-01: every Steam game runs beside a hidden Steam client ([0023](0023-hidden-steam.md)); Skiff never installs through the user's own Steam client, and the store's `steam://install` links open Skiff's install dialog |

## Context

The research report (`reports/Reimplementing Steam in Skiff.md`, kept out
of the Flatpak build) found:

- **The network side can be reimplemented:** everything Steam does over
  its servers. That covers signing in, the library, downloads, cloud
  saves, friends and achievements. SteamKit2, node-steam-user and two
  Rust clients (SteamFlow, Aurelia) already do it.
- **The game side can't:** what a running game asks of the Steam client.
  That covers Steam's DRM wrapper, `SteamAPI_Init`, and live achievements.
  No open project has replaced the client there. Every launcher that adds
  Steam starts those games through the Steam client.

It proposed five phases:

1. **Sign-in and library.**
2. **Social and store:** friends, chat, the store, achievements.
3. **Content:** installing from Steam's content servers.
4. **Launch and saves:** starting games Skiff installed, and Steam Cloud.
5. **Extras:** Workshop downloads and group chat. Its emulator mode was
   never taken up ([0023](0023-hidden-steam.md)).

steam-vent, the Rust library of Steam's protocol, brings reqwest,
tokio-tungstenite, rust-protobuf and aws-lc-rs. None of those are in Skiff,
whose HTTPS is ureq and rustls with ring (decisions 0002, 0009).

## Decision

- **Skiff's own client (`skiff-steam`):**
  - **Transport:** a WebSocket to Steam's connection managers, through the
    tungstenite and rustls already in Skiff. TLS gives the encryption, so
    there's no handshake of Valve's own.
  - **Messages:** the few Skiff uses, written out by hand from Valve's
    published protobuf definitions (SteamTracking/Protobufs, public domain)
    with prost's derive. No protoc is needed at build time.
  - **Threads:** blocking, run on the daemon's threads, as Epic's chat is.
- **Signing in:** in the window, with a password or a QR code (option CL).
  - **Protocol:** Steam's `Authentication` service, with the SteamClient
    platform. The password goes encrypted with Steam's RSA key, and the
    window keeps it no longer than it takes to send.
  - **Steam Guard:** an emailed code, a code from the app, or approval in
    the app. Each step reaches the window as `Event::SignIn`.
  - **What's kept:** the refresh token and the machine's guard data go in
    the system keyring, like Epic's session.
- **Running beside the Steam client:** Skiff signs on with a random logon
  id of its own, so it doesn't replace the client's session. Its device
  calls itself "Skiff on HOST", running Linux.
- **The library:**
  - **Ownership and playtime:** `Player.GetOwnedGames`, including played
    free games and family-shared ones. It leaves out free games added to
    the account and never played, so the licenses Steam sends on signing
    on (`ClientLicenseList`) are read too: each package's apps, from its
    product info, the games among them added (`licensed_games`).
  - **Store details:** `StoreBrowse.GetItems`, for the kind of app,
    systems, description and the hashed picture names new apps have.
  - **When:** hourly, and when asked.
  - **Not games:** apps the store calls tools, videos or soundtracks are
    noted and left out.
- **Installed games:** read every 20 seconds from the Steam client's own
  files (`libraryfolders.vdf`, `appmanifest_*.acf`). The Flatpak is found
  first, then a system install. Inside Skiff's Flatpak, only once the user
  grants Steam's folder through the file chooser ([0022](0022-flatpak.md)).
- **Playing:**
  - **External installs:** an ordinary game installed by Steam is launched
    directly in place. Skiff reads Steam's selected compatibility tool,
    existing `compatdata/APPID` prefix, content launch record and the active
    account's saved `LaunchOptions`; it never substitutes its own Proton into
    that prefix. Like every Steam game, it runs beside Skiff's hidden Steam
    client ([0023](0023-hidden-steam.md)); none is handed to the user's own
    client.
  - **Install:** asks the Steam client to (`steam://install/APPID`).
    (Gone since 2026-12-01: Skiff installs every Steam game itself.)
- **Installing, Skiff's own (phase 3):**
  - **What:** the product info (PICS) names the depots for the chosen
    system (the Linux build first when there is one), in English or no
    language, 64-bit over 32-bit, not DLC's or Steam's shared ones.
  - **Ownership:** a depot the account doesn't own has no key, so it's
    left out.
  - **Fetching:** each depot's manifest comes from Steam's content
    servers with a fresh request code, and its file names are decrypted
    with the depot key. Chunks are decrypted (AES-256), decompressed
    (Valve's Zstd or LZMA frames, or ZIP) and checked (length, Adler-32
    started at 0), then written and checked again (SHA-1) by Skiff's own
    engine, which also resumes, verifies and removes. A server that asks
    for a CDN token gets one.
  - **The record:** the depots' manifests, kept as the build's record
    (`manifests/steam/APPID.json`).
  - **Linux programs** are made runnable. Before a native start, Skiff also
    repairs missing executable bits on nested shebang scripts and dynamically
    linked ELF programs, without making shared libraries executable.
- **Starting what Skiff installed:** Skiff starts it, with the launch
  option's arguments.
  - Beside the Steam client Skiff runs hidden in its Flatpak
    ([0023](0023-hidden-steam.md)), with the Proton build the user chose.
  - **Playtime:** the hidden client tells Steam the game is being played,
    so friends see it and Steam counts the time.
  - **Shader pre-cache:** Skiff downloads Steam's portable Fossilize pipeline
    collection, replays it for the current Vulkan device and driver, and gives
    the game the same persistent driver-cache directory. The prepared-cache
    receipt is device-specific and recognizes both Mesa and NVIDIA cache
    layouts; a changed GPU or driver is replayed instead of assumed valid.
  - **Steam API and wrapped executables:** Skiff answers no Steamworks
    calls itself and changes no game file. A game that needs Steam's API or
    is wrapped in SteamStub needs the hidden client, so it gets those only
    in the Flatpak.
  - **Before a first start:** a Windows game's redistributables (Visual
    C++, DirectX, .NET) run in its prefix from Steam's install scripts:
    the shared ones first, then the game's own in its script's order, as
    Steam runs them. One is done once it works or says there's nothing to
    do (3010, 1641, 1638, 5100); a failure is tried again at the next
    start, three times at most. Stellar Blade's PlayStation runtime needs
    Visual C++, and run before it, it failed and the game couldn't start.
  - **Stopping native games:** Skiff follows the entire launch process group
    through the graceful-stop period. If a wrapper exits while its game keeps
    running, the remaining descendants are ended when that period expires.
  - **What the Steam client installed** keeps its files, prefix, saves and
    player launch template. For a compatible direct launch, Auto-Cloud uses
    the existing Proton prefix and Skiff's guarded backup/sync path;
    client-handoff titles remain exclusively client-synced. Proton-managed
    DLLs and registry remain untouched.
- **Friends (phase 2):** the session's friends list and each friend's
  name, avatar, status and game, kept as Steam sends them; the user's
  status set with `ClientChangeStatus` while the friends part is on.
  Requests by friend code, SteamID or profile link (Steam takes no account
  names). One status for every service in the account card (option CW).
- **Achievements (phase 2):** `Player.GetGameAchievements` for the list,
  names, icons and rarity; `ClientGetUserStats` for the unlocks, its
  schema (binary KeyValues) mapping each achievement to a stat's bit.
- **The store (phase 2):** shown in Skiff's browser, signed in with the
  account's session cookie (`steamLoginSecure`: the SteamID and a fresh
  access token), which the browser is given before the page opens
  (`ToWeb::SetCookies`). It lasts about a day, so the window asks for a
  fresh one after 12 hours. `steam://install` and `steam://run` links
  are Skiff's.
- **Cloud saves (phase 4):** a game's Auto-Cloud rules (`ufs`) name its
  save folder per system, a Linux root override moving it for a native
  build; its cloud files whose names start with that folder
  (`%WinAppDataLocalLow%Studio/Game/`) are its save. The save engine
  syncs them around a start as it does Epic's, backing up first; files go
  up in a batch (`BeginAppUploadBatch`) and are never deleted. Games that
  keep saves only through Steam's API (Remote Storage) get theirs in the
  hidden Steam client's own folder (`userdata/ACCOUNT/APPID/remote`), dated
  as the cloud's, where the client hands them to the game (decision 0023,
  `bring_down_other_saves`).
- **DLC:** a game's DLC depots install with it where the account owns the
  DLC: Steam gives their keys (and request codes) only then.
- **Friends' games:** a friend's games with achievements (their owned
  games, as far as their profile shows them, most played first), each
  with their progress and the user's (`Player.GetAchievementsProgress`),
  and the two compared achievement by achievement.
- **Branches (option DH):** the product info lists a game's branches
  (`depots/branches`), each depot's manifest per branch, the public one's
  standing in where a branch has none. A branch behind a password shows
  once a code is given (`ClientCheckAppBetaPassword` gives the branch's
  key, kept in `steam.json`), and its depots come from
  `ClientPICSPrivateBetaRequest` with that key. The request code names the
  branch. Choosing one updates the game; only games Skiff installed have
  one to choose. The same product info marks a newer build on the
  branch as an update, with each library check.
- **Workshop (option EW):** the items the account subscribes to, downloaded
  and kept up to date by Skiff in Steam's layout; subscribing happens on the
  Workshop's own pages, in Skiff's store view.
- **Chat (option DJ):** the `FriendMessages` service: recent messages
  (`GetRecentMessages`), sending (`SendMessage`, echoed to the account's
  other sessions), arrivals (`FriendMessagesClient.IncomingMessage`, the
  session signed on in the new chat mode), and marking read
  (`AckMessage`). Plain text, without BBCode. Epic's chat (the XMPP
  connection presence uses) carries messages too, with no history.
- **Cloud saves and the Steam client:** Skiff starts every Steam game
  itself (decision 0023), so it syncs each around its start. A compatible
  external installation is synced the same way, resolving Windows
  Auto-Cloud roots inside `compatdata/APPID/pfx`.

## Consequences

- **Dependencies:** no new network stack. New are prost, rsa (encrypting
  only: its timing advisory concerns private-key use), aes and cbc for
  depot keys and chunks, ruzstd and lzma-rs for chunks, and qrcode in the
  window.
- **The terms of service:** Valve's Subscriber Agreement forbids
  "emulat[ing] or redirect[ing]" its protocols. Third-party clients of
  this kind have been tolerated for fifteen years. Skiff touches no game
  and replaces no part of the Steam client: games run beside it
  ([0023](0023-hidden-steam.md)).
- **Playtime:** Steam's own figure replaces Skiff's at each sync, since
  Steam counts the time a game it started runs.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Steam's web sign-in cookie made by Skiff from its own token | `skiffd/src/services/steam/mod.rs` | Valve offers a web sign-in for clients |
| Anti-cheat read from the store page and the Deck report | `skiff-steam/src/library.rs` | Steam's product info says which anti-cheat a game uses |
| What starts a game guessed when its product info doesn't say (Unity, Unreal) | `skiffd/src/services/steam/installs.rs` (`windows_player`) | Never: some games' info names no program |
| Launches an earlier Skiff got wrong repaired once | `skiffd/src/services/steam/installs.rs` (`repair_steam_launches`) | Every install has been started by a Skiff from after 2026-12 |
| A game's Proton matched by name when Steam's own list can't be had | `skiff-steam/src/local.rs` (`compatibility_tool`) | Never: the list is asked first |
| Steam's protocol constants: client version, protocol version, user agent | `skiff-steam` | Valve changes them; follow SteamKit |

## Alternatives

- **steam-vent as a dependency:** it brings a second HTTP client, async
  WebSocket and TLS stack (aws-lc-rs, which is C), and rust-protobuf with
  every message generated. Skiff needs about thirty messages.
- **Aurelia's code (GPL-3.0, which Skiff could take while it was GPL; since
  2026-12-14 it's MIT or Apache 2.0, and can't):** it changes from
  release to release and is built around its own CLI. It stays a
  reference, as SteamFlow and node-steam-user are.
- **SteamCMD for installs:** it needs its own sign-in and Steam Guard, and
  reports progress only as text. Phase 3 reimplements depots instead.
- **A replacement for the Steam client that games talk to (`steamclient`):**
  nobody has built one with a real online session, and it would answer
  Steam's DRM as if it were Steam. That is the line the research drew.
