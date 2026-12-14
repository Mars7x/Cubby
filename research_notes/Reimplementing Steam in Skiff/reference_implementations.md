# Reference implementations: open-source projects that reimplement or integrate Steam (survey for Skiff, as of 29 Nov 2026)

Activity data (stars, last push, licence) comes from the GitHub API (`gh api repos/...`) and the crates.io API, queried on 2026-11-29 unless stated otherwise. Items marked "(from prior knowledge, not re-verified)" were not confirmed by a source fetched during this research. Treat them as leads to check.

## What is "Steam Flow", and what does it do?

### Takeaway
"Steam Flow" is **weter11/SteamFlow**, an MIT-licensed Rust Steam client and launcher (egui GUI plus headless CLI) built on `steam-vent`. It has reached "functional alpha", with 442 commits, 21 stars and a last push on 2026-10-27. Its more active offshoot is **Drackrath/Aurelia**, a GPL-3.0-or-later headless Rust Steam client (152 stars, pushed 2026-11-29). Aurelia publishes GPL forks of steam-vent and steam-cdn on crates.io. Together they are the closest existing thing to what Skiff wants.

### Cited Findings
**SteamFlow (weter11)**
- It is "A custom, lightweight Steam launcher and client written in Rust". It uses `steam-vent` for networking and `egui` for the GUI, and also ships a headless CLI "for scripting, server use, and CI / dogfooding". — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- Licence: MIT. It vendors a modified `steam-cdn` under Apache-2.0, noted in `THIRD-PARTY-NOTICES.md`. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- Status: "in active development and has reached a functional alpha-level state". Activity: 442 commits, 21 stars, 0 forks, last push 2026-10-27. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow); GitHub API
- **Login:** password login, Steam Guard by email and device code, mobile-app confirmation, and session restore from refresh tokens kept in an encrypted `session.json`. The README does not mention QR login. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- **Downloads:** a "Manifest → Security → Chunks" pipeline with hash-checked resume, plus update, uninstall and verify. Multi-task downloads are only partly done. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- **Cloud:** sync and restore. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- **Launch:** three modes, `DirectWine`, `SteamAppLaunch` (`-applaunch`) and `SteamProtocol` (`steam://rungameid`).
  - Steam-API modes are `Auto`, `OfflineEmulated` (clientless, through "a local steam_api emulator") and `OnlineContainerized` (inside Valve's `steamrt4` through `pressure-vessel-wrap`).
  - It also has per-game runner overrides, its own `steamflow-proton-11.0-purepe` runner, DXVK/VKD3D/WineD3D/D7VK choices, and a Rhai-scripted game-fixup engine.
  - It can install, repair and back up the Windows Steam client inside Wine, but that part is only partly done. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- **DRM:** the README does not describe SteamStub handling. It says VAC-secured games "may never be supported". Friends/chat, Workshop and Collections are listed as roadmap items. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- The README names OpenSteamClient, open-steamworks and Aurelia as research references, and calls SteamFlow "the modern successor to the OpenSteamClient project". — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- **Name clash:** keekyslusus/SteamFlow is an unrelated Flow Launcher (Windows) plugin that controls an installed Steam client. — [keekyslusus/SteamFlow](https://github.com/keekyslusus/SteamFlow), [Flow Launcher plugin page](https://www.flowlauncher.com/plugins/steamflow-A7F3C4E16B8D4B5AB2D7139EEC8FA0B4/)

**Aurelia (Drackrath), the SteamFlow derivative**
- It is a "headless Steam launcher and library manager written in Rust", for Linux and Windows. Every command takes `--json`. Status: beta. The README says it "grew directly out of" SteamFlow. — [Drackrath/Aurelia](https://github.com/Drackrath/Aurelia)
- Licence: GPL-3.0-or-later. Some sub-crates keep MIT; the README states that `aurelia-steam-vent-crypto` and another crate stay MIT. Activity: 152 stars, 718 commits, last push 2026-11-29. — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md); GitHub API
- **Login and library:** password, Steam Guard, mobile confirmation, refresh-token restore, and `login --qr` with streamed JSON events. It handles Family Sharing. — [Drackrath/Aurelia](https://github.com/Drackrath/Aurelia)
- **Downloads:** parallel CDN chunk download with failover, done in a background daemon with a resumable backlog.
  - It can pin manifests and downgrade. Old manifest IDs have to come from SteamDB.
  - It switches DLC and beta branches and browses depots file by file. — [Drackrath/Aurelia](https://github.com/Drackrath/Aurelia)
- **Online features:** Cloud (list, download, upload, sync), Workshop (browse, subscribe, rate, comment), friends with presence and live chat, read-only inventory and market, achievements and their rarity, store, news and reviews. — [Drackrath/Aurelia](https://github.com/Drackrath/Aurelia)
- **Launch:** native, Proton or Wine, run inside Valve's pressure-vessel Steam Linux Runtime containers. Native games get the runtime Steam would pick; Proton gets the runtime its `toolmanifest.vdf` asks for. It has a Proton/GE/CachyOS download manager and optional umu-launcher and luxtorpeda plugins. — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md)
- **DRM and Steamworks:**
  - `aurelia drm <appid>` will "verify DRM/ownership tickets headlessly (no Steam client)".
  - Games that need Steamworks or a DRM handshake are handled by `play --steam`. It either bridges to a host Steam client, or uses a "Self-contained Windows Steam runtime": a master Wine prefix with real Windows Steam "to satisfy Steamworks and DRM handshakes without a host Steam client".
  - The README warns that titles started through Aurelia "bypass the normal Steam client and may not behave as expected". — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md)
- **Account risk:** the README disclaims "banned or suspended accounts" and says Aurelia "modifies Steam's files directly". — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md)
- **Published crates:**
  - `aurelia-steam-vent` 0.8.0, GPL-3.0-or-later, 2026-11-17, "fork of steam-vent with per-session logon IDs".
  - `aurelia-steam-cdn` 5.3.0, GPL-3.0-or-later, 2026-11-28.
  - `aurelia-steam` 0.4.0 (the CLI). — [crates.io API: aurelia-steam-vent](https://crates.io/crates/aurelia-steam-vent), [aurelia-steam-cdn](https://crates.io/crates/aurelia-steam-cdn), [aurelia-steam](https://crates.io/crates/aurelia-steam)
- Heroic can drive Aurelia, per the Aurelia README. — [Drackrath/Aurelia](https://github.com/Drackrath/Aurelia)

### Inferences
- SteamFlow is MIT, so Skiff can copy and port code from it freely, for example its launch-mode design and its Steam-API mode split.
- Aurelia and its crates are GPL-3.0-or-later. Linking them would make Skiff GPL. Unless Skiff is willing to be GPL, take Aurelia as a reference only: its feature list, CLI design and `--json` event model.
- The upstream MIT/Apache crates (`steam-vent`, `steam-cdn`) are the licence-safe base. Aurelia's very fast version churn (cdn 5.3.0) suggests it found real gaps in the upstream crates; their changelogs are worth reading.
- Neither project removes DRM. Both solve "games that need Steam" by running real Steam (host or Windows-in-Wine) or by emulating steam_api. A pure clean-room client that games can talk to does not exist in either.

### Gaps
- SteamFlow's exact last-commit message and which steam_api emulator it uses (most likely Goldberg/gbe) were not confirmed.
- The line-by-line split of which Aurelia crates are MIT and which are GPL was not fully read.

## Coverage, licence, maturity and Skiff use, project by project

### Takeaway
Only C# (SteamKit2) and JS (DoctorMcKay's stack) have mature, broad protocol clients. Python's ValvePython/steam is broad but older.

In Rust, `steam-vent` (MIT, now on Codeberg) is the realistic base for the CM connection and auth, and newer crates (`steamroom`, `steam-client-rs`, `vapour-protocol`) are young.

The launch-side projects (umu, SteamTinkerLaunch, gbe_fork, Lutris, Heroic) are mostly GPL or LGPL, so treat them as references or as external tools Skiff runs, not as linked crates.

### Cited Findings

The "Covers" column was filled from the cited README or from prior knowledge where marked.

| Project | Lang | Licence | Activity (last push) | Covers | Skiff use |
|---|---|---|---|---|---|
| [SteamRE/SteamKit](https://github.com/SteamRE/SteamKit) (SteamKit2) | C# | LGPL-2.1 | 3,245★, 2026-11-11 | CM (TCP/WebSocket), new auth (credentials plus QR, refresh/access tokens), PICS, CDN/depot, friends, unified messages, GC *(from prior knowledge, not re-verified)* | Reference and port. It is the canonical protocol implementation, and LGPL code can be ported as clean logic. |
| [SteamRE/DepotDownloader](https://github.com/SteamRE/DepotDownloader) | C# | GPL-2.0 | 3,567★, 2026-11-29 | Depot manifests and chunks, manifest pinning, branches, QR login *(prior knowledge)* | Reference only (GPL) |
| [node-steam-user](https://github.com/DoctorMcKay/node-steam-user) | JS | MIT | 1,127★, 2025-12-04 | CM, friends, PICS, licences, app tickets, CDN downloads *(prior knowledge)* | Port (MIT) |
| [node-steam-session](https://github.com/DoctorMcKay/node-steam-session) | TS | MIT | 199★, 2025-12-04 | "authenticating with the Steam auth server", refresh tokens and web cookies (QR plus credentials) | Port (MIT). It is the cleanest reference for the IAuthenticationService flow. |
| [node-steam-tradeoffer-manager](https://github.com/DoctorMcKay/node-steam-tradeoffer-manager) | JS | MIT | 607★, 2026-03-27 | Trade offers (web) | Not relevant |
| [ValvePython/steam](https://github.com/ValvePython/steam) | Python | MIT | 1,286★, 2026-06-23 | CM client, web auth, CDN client, Web API, Guard codes *(prior knowledge)* | Reference and port (MIT) |
| [icewind1991/steam-vent](https://github.com/icewind1991/steam-vent), now [codeberg steam-vent](https://codeberg.org/steam-vent/steam-vent) | Rust | MIT | GitHub archived (last push 2025-05-21). Codeberg last commit 2026-11-12. Crate 0.5.0 (2026-04-03), 14k downloads. | Anonymous, password and **QR login**, Steam Guard (device, email, device-notification, saved machine token), raw messages, service RPC, game coordinator, game protobufs for TF2/CS/Dota 2/Deadlock. No high-level APIs. | **Crate.** The best licence-compatible base for the CM connection and auth. |
| [steam-vent-proto](https://crates.io/crates/steam-vent-proto) | Rust | MIT | 0.5.2, 2025-10-19, 21k downloads | Generated protobuf structs for the client protocol | Crate |
| [steam-cdn](https://crates.io/crates/steam-cdn) | Rust | Apache-2.0 | 1.0.0, 2025-01-12, 1.8k downloads (16 recent) | Steam CDN and depot download, built on steam-vent | Crate or vendor; SteamFlow vendors a modified copy |
| [steamroom](https://github.com/landaire/steamroom) | Rust | MIT OR Apache-2.0 | 0.3.0, 2026-07-15, 3.5k downloads | "Steam client protocol library for depots, manifests, and CDN" | Crate candidate; check maturity |
| [steam-client-rs](https://github.com/lengoclongk59/steam-client-rs) and [steam-protos](https://github.com/lengoclongk59/steam-protos) | Rust | MIT | 0.2.0 (2026-05-17); protos 0.1.2 (2026-05-05) | WebSocket CM, individual and anonymous accounts, refresh-token login. Pre-generated protos with "no build script". | Watch; young |
| [vapour-protocol](https://github.com/LargeModGames/vapour-protocol) | Rust | MIT | 0.4.0, 2026-06-08, 59 downloads | WebSocket CM, auth, friends, chat, library | Watch; very young |
| [garhow/steam-rs](https://github.com/garhow/steam-rs) | Rust | MIT | 0.5.1 (2025-03-08), repo pushed 2026-04-24 | Steam **Web API** bindings only | Crate for Web API calls |
| [steamworks-rs](https://github.com/Noxime/steamworks-rs) | Rust | MIT / Apache-2.0 | 0.13.1 (2026-05-05), 498★, 459k downloads | Bindings to Valve's Steamworks SDK, for games and not clients | Not a client. It is a model for the API surface a game expects. |
| [keyvalues-parser](https://codeberg.org/CosmicHarper/vdf-rs) and keyvalues-serde | Rust | MIT OR Apache-2.0 | 0.2.4 (2026-05), 493k downloads | Text VDF parse and render, serde | **Crate (text VDF)** |
| [vdf-reader](https://codeberg.org/icewind/vdf-reader) | Rust | MIT | 0.3.4 (2026-07-11) | VDF parser by the steam-vent author | Crate alternative |
| [steam-vdf-parser](https://github.com/mexus/steam-vdf-parser) | Rust | MIT OR Apache-2.0 | 0.1.2 (2026-07-14), 8.4k downloads | "Zero-copy parser for Steam's VDF" | Check whether it does binary VDF |
| [new-vdf-parser](https://github.com/Tormak9970/Steam-Art-Manager) | Rust | **LGPL-2.1** | 1.0.0 (2026-11-21) | Text plus binary `appinfo.vdf` and `shortcuts.vdf` | Usable as a dynamically linked crate with LGPL obligations, or as a reference |
| [steam-vdf](https://github.com/rust-steam/vdf/) | Rust | MIT/Apache-2.0 | 0.0.0, 2017 | Abandoned | Do not use |
| [steam_shortcuts_util](https://github.com/PhilipK/steam_shortcuts_util) | Rust | MIT OR Apache-2.0 | 1.1.9 (2026-10-02) | `shortcuts.vdf` | Crate if Skiff writes Steam shortcuts |
| [steamlocate](https://github.com/WilliamVenner/steamlocate-rs) | Rust | MIT | 2.1.1 (2026-08-13), 275k downloads | Finds the local Steam install, libraries and app manifests | Crate, for the "Steam installed" path |
| [steamid-ng](https://github.com/Majora320/steamid-ng) | Rust | MIT | 3.0.0 (2025-10-22) | SteamID types | Crate |
| [steamguard-cli / steamguard](https://github.com/dyc3/steamguard-cli) | Rust | crate MIT OR Apache-2.0; CLI GPL-3.0 | 0.19.0 (2026-11-21) | TOTP 2FA codes and mobile confirmations | Crate (library part) if Skiff acts as an authenticator |
| "steamy" | — | — | — | No crate named `steamy` exists on crates.io (API returned not-found) | — |
| [OpenSteamClient](https://github.com/OpenSteamClient/OpenSteamClient) | C++ (C# rewrite branch) | MIT | 650★, last push 2025-05-01 | "Partially open-source alternative Steam Client for Linux". README says "Deprecated and unsupported", with a C# remake on a branch. | Reference only. It wraps Valve's closed steamclient *(prior knowledge)*. |
| [gbe_fork](https://github.com/Detanup01/gbe_fork) (Goldberg fork) | C++ | LGPL-3.0 | 2,911★, 2026-10-30 | Emulates `steam_api(64)` and steamclient for offline/LAN play: achievements, stats, overlay, DLC lists *(prior knowledge)* | External tool; ship as a separate binary. It is the de facto "offline Steam API". |
| [Steamless](https://github.com/atom0s/Steamless) | C# | Custom/unclear (GitHub reports NOASSERTION) | 5,227★, last push 2024-03-30 | "DRM remover of the SteamStub variants" | Avoid shipping. Legally risky DRM circumvention (see the Valve stance section). |
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | Python | GPL-3.0 | 3,872★, 2026-11-28 | Runs Proton outside Steam inside the Steam Linux Runtime, with protonfixes and umu-database | Run as an external process (GPL is fine at arm's length). Aurelia also uses it as a plugin. |
| [SteamTinkerLaunch](https://github.com/sonic2kk/steamtinkerlaunch) | Shell | GPL-3.0 | 2,868★, 2025-12-27 | Wrapper used as a compat tool inside real Steam | Reference for launch options and tools |
| [Heroic](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher) | TS/Electron | GPL-3.0 | 12,741★, 2026-11-29 | Epic, GOG, Amazon and Zoom. Its Steam support is adding non-Steam shortcuts to Steam, with no Steam store. | Reference |
| Valiant (a Heroic fork) | TS | — | Based on Heroic 2.22.4 | Claims to add Steam as a store | Not verified (see Gaps) |
| [Lutris](https://github.com/lutris/lutris) | Python | GPL-3.0 | 10,425★, 2026-11-29 | Steam service imports the library and launches through the installed Steam client *(prior knowledge)* | Reference |
| [Playnite](https://github.com/JosefNemec/Playnite) / [PlayniteExtensions](https://github.com/JosefNemec/PlayniteExtensions) | C# | MIT | 14,639★ / 262★ | Steam library plugin: owned games from Web API plus local manifests, launch through `steam://` *(prior knowledge)* | Port the metadata and import logic (MIT) |
| [Minigalaxy](https://github.com/sharkwouter/minigalaxy) | Python | GPL-3.0 | 1,332★, 2026-11-03 | GOG through public REST/OAuth and installers; no protocol emulation | Approach comparison |
| [legendary](https://github.com/legendary-gl/legendary) (and Rare as its GUI) | Python | GPL-3.0 | 5,371★, 2026-11-04 | Full Epic reimplementation: auth, manifests, CDN chunks, cloud saves, launch with ownership token | Already mirrored in Skiff's Rust Epic code |
| [steam-tui](https://github.com/dmadisetti/steam-tui/) | Rust | MIT | 0.3.0, 2024-05-24 | TUI that wraps **steamcmd** | Headless "steam-cli" pattern; wraps Valve's tool |
| [SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs) (redirected from SteamDatabase/Protobufs) | .proto | Unlicense | 598★, 2026-11-25 | Automatically tracked Steam, CS2, Dota and Deadlock protobufs | Source for codegen (prost or rust-protobuf) |

- Heroic's own Steam feature, which adds games to the Steam library, dates from 2.4.0. A 2025 request for launching Steam games from Heroic's UI was shown as still open. Releases in 2026 (2.19 in January with Zoom Platform, 2.20.1 in February, and an April console-like mode) add no Steam store. — [Heroic discussion #1330](https://www.github.com/Heroic-Games-Launcher/HeroicGamesLauncher/discussions/1330); [GamingOnLinux 2.19](https://www.gamingonlinux.com/2026/01/heroic-games-launcher-v2-19-released-adding-zoom-platform-appimage-updates-and-more/comment_id=288942); [GamingOnLinux 2.20.1](https://www.gamingonlinux.com/2026/02/heroic-games-launcher-v2-20-1-brings-more-essential-bug-fixes/comment_id=290712); [GamingOnLinux console mode](https://www.gamingonlinux.com/2026/04/heroic-games-launcher-gets-a-slick-full-screen-console-like-mode/comment_id=293287)
- Valiant is a fork based on Heroic 2.22.4 that says it adds Steam as a store. — [Valiant on gitea](https://gitea.com/slycat555/valiant-launcher), [releases](https://gitea.com/slycat555/valiant-launcher/releases)
- The steam-vent README encourages "high level apis in separate crates that wrap a `Connection`". It warns that the project is "still in early development and apis might see large changes". — [steam-vent docs](https://docs.rs/crate/steam-vent/0.5.0/source/README.md), [Codeberg steam-vent](https://codeberg.org/steam-vent/steam-vent)

### Inferences (Rust answer for Skiff)

| Area | Recommendation |
|---|---|
| CM connection and auth (access tokens, QR) | **`steam-vent`** (MIT). It supports QR and Guard. Because QR login only exists in the new `IAuthenticationService` flow, it almost certainly yields refresh/access tokens, as SteamFlow's refresh-token sessions confirm. "Production-quality" is a stretch: it is 0.x, by a single maintainer, and moved to Codeberg. Aurelia had to fork it (per-session logon IDs), which hints at multi-session limits. |
| Protobufs | `steam-vent-proto` (MIT, generated from SteamTracking/Protobufs). Alternatively, run Skiff's own prost codegen over SteamTracking/Protobufs (Unlicense), or use `steam-protos` (pre-generated, MIT, young). |
| Text VDF | **`keyvalues-parser` / `keyvalues-serde`**: mature and widely used. |
| Binary VDF (`appinfo.vdf`, `shortcuts.vdf`) | `new-vdf-parser` handles appinfo but is LGPL-2.1. `steam_shortcuts_util` (MIT/Apache) covers shortcuts. PICS appinfo comes over the wire as text KeyValues, so Skiff may not need the binary `appinfo.vdf` at all unless it reads a local Steam cache. |
| Depot downloads | `steam-cdn` (Apache-2.0; low adoption, SteamFlow had to modify it) or `steamroom` (MIT/Apache, 2026). Port DepotDownloader's logic for robustness, keeping in mind it is GPL. Neither Rust crate is battle-tested. |
| Cloud | No standalone Rust crate exists. SteamFlow (MIT) and Aurelia (GPL) both implement cloud over `steam-vent` service calls. Port from SteamFlow, or from SteamKit2 / node-steam-user. |
| Friends and chat | steam-vent-chat (an example crate), `vapour-protocol`, or Aurelia (GPL) as reference. |

### Gaps
- SteamKit2's exact feature list, including whether it implements Cloud, was taken from prior knowledge. The README was not re-fetched.
- Lutris's Steam service details and Playnite plugin internals were not re-verified.
- No crate called "steamy" was found. The brief may mean `steamroom`, `steam-client-rs` or `vapour-protocol`.
- The quality, tests and maintenance of `steamroom`, `steam-client-rs` and `vapour-protocol` were not audited.
- Steamless's actual licence text was not read; GitHub reports NOASSERTION.
- Valiant's actual Steam implementation was not inspected.

## What has Valve's stance been toward these projects?

### Takeaway
No evidence was found of Valve taking down or banning users of SteamKit2, DepotDownloader, node-steam-user, ValvePython/steam, steam-vent or the other protocol projects, many of which have existed for over a decade. The Steam Subscriber Agreement (SSA) does nominally forbid protocol emulation and "unauthorized third-party software", so the risk is contractual and per-account, not legal action against the code.

### Cited Findings
- SSA §2.G(ii): users may not "emulate or redirect the communication protocols used by Valve in any network feature" without written consent. §2.G also forbids reverse engineering, "subject to exceptions in the Agreement or applicable law". — [Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/)
- SSA §4.B forbids "Cheats, mods, hacks, or any other unauthorized third-party software" to interact with Steam. §4.C forbids "scripts, bots, macros, or other non-human-controlled systems". §4.D lets Valve restrict accounts for "Cheat or Automation". — [Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/)
- A search for takedowns or bans tied to SteamKit or DepotDownloader returned nothing. The Valve DMCA actions found were against fan games and mods (for example Portal 64), not client reimplementations. — [VideoGamer on Valve takedowns](https://www.videogamer.com/?p=448135), [Notebookcheck on Steam DMCA](https://www.notebookcheck.net/DMCA-abuse-on-Steam-is-out-of-control-and-Valve-isn-t-fixing-it.1084373.0.html)
- All the third-party clients carry account-risk disclaimers. Aurelia says the authors accept no liability for "banned or suspended accounts". SteamFlow says "Use at your own risk". — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md), [SteamFlow](https://github.com/weter11/SteamFlow)
- SteamKit2 (LGPL), DepotDownloader (GPL) and the DoctorMcKay modules are still actively developed and hosted on GitHub as of November 2026: SteamKit pushed 2026-11-11, DepotDownloader 2026-11-29. — GitHub API

### Inferences
- Valve in practice tolerates protocol clients: SteamKit is about 15 years old, and Valve's own SteamDB-adjacent ecosystem relies on these libraries.
- The real exposure is twofold. First, VAC or anti-cheat games behaving badly when started outside Steam. Second, DRM-circumvention tools (Steamless, Goldberg) on the legal side: DMCA §1201 anti-circumvention. Skiff should not bundle Steamless, and should keep any gbe_fork use opt-in and separate.
- Skiff's README should carry the same "unofficial / at your own risk" disclaimer.

### Gaps
- No official Valve statement endorsing or condemning third-party clients was found.
- No documented case of account bans for using SteamKit-based clients was found; anecdotal Reddit or Hacker News reports were not searched exhaustively.

## Which features has no open project done?

### Takeaway
No open project provides a clean-room **`steamclient.so` / steamclient64.dll replacement backed by a real online session**: one that games' `steam_api` talks to for real ownership tickets, achievements, cloud, overlay and multiplayer, without Valve's binaries. Projects either run real Steam (Aurelia's Windows-Steam-in-Wine and host bridge, SteamFlow's containerised mode), or emulate offline (gbe_fork).

### Cited Findings
- To "satisfy Steamworks and DRM handshakes", Aurelia installs real Windows Steam into a Wine prefix or bridges to host Steam, and does not implement the steamclient interface itself. — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/main/README.md)
- SteamFlow's clientless mode is "OfflineEmulated", through "a local steam_api emulator". Its online mode runs inside Valve's runtime containers. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- OpenSteamClient is "Partially open-source" and "Deprecated and unsupported". — [OpenSteamClient](https://github.com/OpenSteamClient/OpenSteamClient)
- SteamFlow lists VAC-secured games as possibly never supported. — [weter11/SteamFlow](https://github.com/weter11/SteamFlow)
- No crate on crates.io wraps Steam Cloud as a standalone library (based on the crate queries run for this research).

### Inferences
- **Gaps still open across the ecosystem:**
  - An online steamclient emulator, which would be gbe_fork's interfaces wired to a real CM session (steam-vent) so games get real tickets, stats and achievements.
  - A production-grade standalone Rust depot downloader.
  - A standalone Rust Steam Cloud crate.
  - Remote Play and the overlay.
  - Big Picture/Steam Input controller configs.
  - VAC/anti-cheat compatibility.
- The most practical path for Skiff:
  - Build on `steam-vent` (MIT) for the CM connection and auth (QR plus refresh tokens), `keyvalues-*` for VDF, and `steam-cdn` or `steamroom` (or a port of DepotDownloader logic) for content.
  - Port cloud and launch ideas from SteamFlow (MIT).
  - Launch through umu-launcher or pressure-vessel as Aurelia does.
  - For Steamworks-dependent games, offer the "real Steam in Wine/host bridge" fallback.
  - Treat an online steamclient replacement as a long-term research item that no one has shipped.

### Gaps
- Whether any private or unlisted project (for example on Codeberg or Gitea) implements an online steamclient replacement was not found by search.
