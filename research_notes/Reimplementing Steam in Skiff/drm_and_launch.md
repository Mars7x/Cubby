# Running Steam games from a third-party launcher on Linux: DRM, run-time needs and the launch itself

Scope: what a Steam game needs at run time, the ways to provide it (official client, emulator, headless client), how to launch under Proton/umu outside Steam, anti-cheat, and the legal/ToS position. Researched 2026-11-29. Sources were fetched through a summarising fetcher. Quotes marked "quoted" are short excerpts the fetcher returned verbatim. Statements in **Inferences** that come from the researcher's background knowledge, not from a source fetched this session, are tagged **[background, unverified]**.

## 1. Steamworks API: what a game calls at start-up and what it needs

### Takeaway
Officially, a Steamworks game needs a **running, logged-in Steam client that owns the App ID**. `SteamAPI_Init` returns false without one, and `steam_api` reaches the client by finding the running process, loading its `steamclient` library and talking to it over an IPC pipe. How a game reacts when Init fails is up to the developer, so some games quit and others run with Steam features turned off.

### Cited Findings
- `SteamAPI_Init` "MUST be called and return successfully prior to accessing any of the Steamworks Interfaces". It returns false if the Steam client isn't running ("A running Steam client is required to provide implementations of the various Steamworks interfaces"), if the App ID can't be found, if the game runs as a different OS user or elevation level than Steam, if the account doesn't own the App ID, or if the App ID isn't fully configured. — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- "The Steamworks API will not initialize if it does not know the App ID of your game." — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- How steam_api finds the client (quoted): "it finds the actively running steam client process and loads steamclient.dll from that path". API calls are then marshalled to the Steam process over an IPC pipe (`HSteamPipe`). — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- `SteamAPI_RestartAppIfNecessary` "checks if your executable was launched through Steam and relaunches it through Steam if it wasn't". It is "optional but highly recommended" and should be the first Steamworks call. If it returns true, the game should quit. "This effectively runs steam://run/<AppID>". "if a steam_appid.txt file is present then this will return false regardless." Games wrapped with Steam DRM don't need it, because the wrapper does this check itself. — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- `steam_appid.txt` is a development aid: a file next to the executable holding only the App ID, which overrides the App ID Steam provides. "You should not ship this with your builds". It is read from the current working directory. — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- Section 2.A of the Steam Subscriber Agreement warns users that "you may be required to be running the Steam client and maintaining a connection to the Internet". — [Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/)
- Valve tells developers to rely on Steamworks features, such as multiplayer and achievements, that don't work on unauthorized copies, rather than on the DRM wrapper. — [Steam DRM docs](https://partner.steamgames.com/doc/features/drm)

### Inferences
- **[background, unverified]** How `steamclient` gets located. On Windows, `steam_api(64).dll` reads `HKCU\Software\Valve\Steam\ActiveProcess` (the `SteamClientDll`/`SteamClientDll64` and `pid` values). On Linux, `libsteam_api.so` loads `~/.steam/sdk64/steamclient.so` (or `sdk32`), which are symlinks Steam creates into its install. In both cases the loaded `steamclient` does the real work: it talks to the running `steam` process over shared memory and pipes. It is not a network client by itself.
- **[background, unverified]** Steam exports `SteamAppId` and `SteamGameId` (plus `SteamOverlayGameId` and others) to launched games. Steamworks reads `SteamAppId` as an App ID override, which is how a launcher can tell the API which app it is. umu sets both (section 5).
- The failure modes split three ways, because Init failing is handled by the game:
  1. Games that call `RestartAppIfNecessary`, or are SteamStub-wrapped, try to relaunch through Steam and exit.
  2. Games that treat a failed Init as fatal show an error and quit.
  3. Games that ignore the failure run with achievements, cloud and multiplayer turned off. These are what PCGamingWiki calls "can run without Steam" (section 2).

  The share of each could not be found.
- What any non-Steam provider has to replace is the `steamclient` side: the interfaces `steam_api` loads. That is the seam emulators use (section 3) and the seam Proton's lsteamclient bridges (section 5).

### Gaps
- Could not fetch the `SteamAPI_InitEx` / `SteamAPI_InitFlat` docs (the newer init that returns an error string). They are worth checking for the exact error codes, such as "no steam client" versus "not owned".
- No primary source was found this session for the registry path or `~/.steam/sdk64` lookup, or for the exact list of environment variables Steam sets.

## 2. SteamStub (the Steam DRM wrapper): variants, ownership check, prevalence

### Takeaway
SteamStub is Valve's server-side executable wrapper. It checks ownership and makes sure Steam is running before the game starts. Valve itself calls it trivially removable and "not an anti-piracy solution". No documented way exists to satisfy it without the Steam client. Stripping it is technically easy (Steamless), but it means modifying the game and circumventing a technical protection measure, which the SSA and anti-circumvention law both forbid.

### Cited Findings
- The wrapper "verifies game ownership and ensures that Steamworks features work properly by launching Steam before launching the game". The wrap is applied on Valve's servers ("The wrap is performed server side") after the build tool posts the plaintext executable. — [Steam DRM docs](https://partner.steamgames.com/doc/features/drm)
- "The Steam DRM wrapper by itself is not an anti-piracy solution". It "protects against extremely casual piracy" and "is easily removed by a motivated attacker." — [Steam DRM docs](https://partner.steamgames.com/doc/features/drm)
- Valve's docs don't describe how the wrapper checks ownership. — [Steam DRM docs](https://partner.steamgames.com/doc/features/drm)
- Steamless supports these SteamStub variants (its own unofficial version numbers):
  - Variant 1: 32-bit only.
  - Variant 2: v2.0.0 and v2.0.1, 32-bit.
  - Variant 3: v3.0.0, v3.0.1, v3.1.0 and v3.1.2, 32-bit and 64-bit.

  It removes only the SteamStub layer. The `steam_api` integration stays and no emulator is included. — [Steamless repo](https://github.com/atom0s/Steamless)
- Steamless disclaimers (quoted): "not intended for malicious use or for the use of obtaining or playing games illegally"; "should only be used on games that you legally purchased and own"; "Do not distribute unpacked files." Licence CC BY-NC-ND 4.0. — [Steamless repo](https://github.com/atom0s/Steamless)
- The Goldberg emulator does not handle SteamStub. Games protected against a custom Steam API library "must be cracked first". — [Goldberg README](https://gitlab.com/Mr_Goldberg/goldberg_emulator/-/raw/master/README.md)
- SSA §2.G forbids users to "reverse engineer, derive source code from, modify, disassemble, decompile, create derivative works based on" the Content and Services. §4.B says users must not "tamper with the execution of Steam or Content and Services unless otherwise authorized by Valve". — [Steam Subscriber Agreement (updated 10 Sep 2026)](https://store.steampowered.com/subscriber_agreement/)
- PCGamingWiki keeps "The big list of DRM-free games on Steam", meaning games that run without the Steam client. A Steam community user says it is "not even remotely a complete listing". An older community list was compiled by hand, testing games with the Steam executable renamed. — [Steam discussion](https://steamcommunity.com/discussions/forum/0/7119694909425563229); [GOG forum thread](https://gog.com/forum/general/steam_games_you_can_play_without_the_steam_client)

### Inferences
- **[background, unverified]** SteamStub's ownership check goes through the running client. The stub's loader (`.bind` section) decrypts the original code. In v3 it checks for Steam, launching it via `steam://run` if needed, then asks the client to confirm the app is owned and licensed before handing over to the original entry point. The licence lives in the client. So without a real client, or something that answers those IPC calls the same way, the stub won't pass.
- Satisfying SteamStub without the official client therefore leaves two options:
  - (a) Strip it (Steamless). This modifies the user's copy, breaches SSA §2.G and §4.B, and likely counts as circumventing a technical protection measure under DMCA §1201 / EU InfoSoc Art. 6. Legitimate ownership is not a general defence under §1201, though interoperability and personal-use exceptions are narrow and vary by jurisdiction. That legal analysis is the researcher's, not a cited ruling.
  - (b) Answer the stub's IPC as the client would (client emulation). That breaches §2.G(ii) "emulate ... communication protocols".
- Neither option is advisable for a launcher that ships to users. Doing it automatically would make Skiff a circumvention tool.
- The legitimate route for SteamStub games is to launch through a real Steam client.

### Gaps
- **No reliable figures were found for how many games use SteamStub, Steamworks only, or no DRM.** PCGamingWiki pages returned 403, and no count of the DRM-free list could be retrieved. SteamDB tags files for SteamStub on some apps but that wasn't checked. This share is unknown.
- No court case specific to SteamStub or Steamless was found.

## 3. Client emulation: Goldberg, gbe_fork and headless clients backed by a real account

### Takeaway
Emulators (Goldberg, gbe_fork) replace `steam_api` or `steamclient` with an offline/LAN fake. They don't talk to Valve, so ownership, achievements and friends are all local. The newer idea is a **real-account headless client** that logs into the Steam CM network directly. It exists: **Aurelia**, a Rust project built on steam-vent and the successor to OpenSteamClient, is now Heroic 3.0's Steam backend. But it still falls back to the real Steam client (host or in-Wine) for games that need a Steamworks or DRM handshake. Real-account CM reimplementation is technically possible for login, library, downloads and tickets. It conflicts with SSA §2.G(ii).

### Cited Findings
- **Goldberg**: replaces `steam_api.dll` / `libsteam_api.so` so a game's Steam online features work over LAN, "without the Steam client", on Linux and Windows. It needs a `steam_appid.txt` beside the library. It has an experimental build with Windows-only extras (the steamclient loader). The author calls it "as illegal as Wine or any HLE console emulator" and says it doesn't break DRM. Licence LGPLv3+. Its README says nothing about real Steam auth or encrypted tickets. — [Goldberg README](https://gitlab.com/Mr_Goldberg/goldberg_emulator/-/raw/master/README.md)
- **gbe_fork (Detanup01)**: a fork of Goldberg, "incompatible with the original repo". It has folders for `steamclient`, `dll`, `steam_old_lib`, `networking_sockets_lib` and `overlay_experimental`, recommends the "ColdClientLoader setup" when the plain setup fails, and supports Linux (32- and 64-bit). — [gbe_fork repo](https://github.com/Detanup01/gbe_fork)
- **OpenSteamClient**: an open-source GUI frontend (Qt C++, being rewritten in C#/Avalonia), "not yet ready for general use". The Linux client "wraps Valve's proprietary Steam Client binaries like steamclient.so and steamservice.so", and Valve doesn't support third-party use of them. — [OpenSteamClient org](https://github.com/OpenSteamClient); [AUR opensteam-git](https://aur.archlinux.org/packages/opensteam-git)
- **Argon / argonx** are older projects that aimed to replace `steamclient.dll`. — [Argon](https://github.com/emily33901/Argon); [argonx](https://github.com/emily33901/argonx)
- **Aurelia** (Drackrath), GPL-3.0, Rust:
  - It is a command-line Steam client and library manager "without GUI, CEF, or WebView", for Linux and Windows. It describes itself as the successor to OpenSteamClient and an alternative to SteamCMD.
  - It talks to Steam's network protocols directly through **steam-vent**, with "no dependency on opaque 32-bit legacy Steam binaries".
  - Features: login (password, Steam Guard, mobile confirm, refresh-token sessions); owned-library listing and Family Sharing; a verified download pipeline with a daemon; Cloud sync; Workshop; DLC; depot and version pinning; friends and chat; and `--json` on every command "as a backend for other launchers".
  - It lists "app ownership tickets". `aurelia drm` "verifies DRM and ownership tickets headlessly, without a Steam client".
  - For titles needing a Steamworks or DRM handshake at launch, the routes are `play --steam`, which bridges to a host Steam client, or a self-contained in-Wine Steam runtime (`steam-runtime install`).
  - Its disclaimers say it is "independent, unofficial", that it "modifies Steam's files directly", that it carries no liability for banned or suspended accounts, and that third-party tools carry a risk of account action.

  — [Aurelia README v0.1.35](https://raw.githubusercontent.com/Drackrath/Aurelia/v0.1.35/README.md)
- SSA §2.G(ii): users may not "emulate or redirect the communication protocols used by Valve in any network feature" without Valve's prior written consent. §4.B: no "Cheats, mods, hacks, or any other unauthorized third-party software" to modify, interact with or control Steam processes, "unless otherwise authorized by Valve". §9.C: Valve "may restrict or cancel your Account ... at any time". — [Steam Subscriber Agreement (updated 10 Sep 2026)](https://store.steampowered.com/subscriber_agreement/)
- **Enforcement history.** In June 2024 the Steam client gained a warning titled "Software That Modifies Steam Behavior": "Steam detected %incompatname%, which is third party software ... known to crash Steam, violate the Steam Subscriber Agreement ...", and "Use of this software could result in VAC bans or account locks", plus "Please uninstall it in order to run Steam." The ArchiSteamFarm maintainer read it as aimed at tools that bypass ownership checks, i.e. cracks and unlockers. He said ASF, which logs in through the CM with the same JWT tokens as the client, is not affected. This is a secondhand reading of a SteamTracking commit. — [ASF discussion #3217](https://github.com/JustArchiNET/ArchiSteamFarm/discussions/3217)
- No dated Valve statement or list of banned third-party clients was found. Forum claims are anecdotal. — [Steam discussions search results](https://steamcommunity.com/discussions/forum/0/601899704908818235/)

### Inferences
- **Real tickets through the CM are technically feasible.** Aurelia claims ownership tickets work headlessly. **[background, unverified]** Libraries such as SteamKit2, node-steam-user and steam-vent implement `CMsgClientGetAppOwnershipTicket`, `CMsgClientRequestEncryptedAppTicket` and auth-session ticket generation. Bots like ASF and steam-user farms use them openly.
- The hard part is not the network. It is **delivering those tickets to the game**, which means implementing the whole `ISteamClient`/`ISteamUser`/`ISteamApps`/`ISteamUserStats`/... interface set over every SDK version. Proton's lsteamclient covers SDK 0.99u to 1.65, which shows how many versions are in the wild. On top of that, SteamStub's private IPC has to be answered.

  Aurelia's own fallback to a real Steam client for handshake titles suggests that, as of late 2026, nobody has a full open replacement that passes SteamStub and Steamworks for arbitrary games. Heroic's beta failing on Half-Life 2 points the same way (section 4).
- **Achievements and friends** can in principle be backed by real CM calls. Aurelia already does friends and chat. But a gbe_fork-style local `steam_api` that forwards stats to a real account would need a bridge that nobody was found to ship.
- **Legal and ToS position**, kept separate from feasibility:
  - Logging in with a real account through a CM reimplementation (as ASF, SteamCMD alternatives and Aurelia do) is tolerated in practice. No bans of ASF-style tools were found. But it is literally within §2.G(ii)'s ban on emulating protocols "without Valve's prior written consent".
  - Swapping a game's `steam_api` for an emulator modifies the Content (§2.G) and is the pattern Valve's 2024 warning targets when it is used to bypass ownership.
  - Account risk falls on the user, and Skiff can't remove it.
- Advisable for Skiff:
  - Use a CM client (steam-vent, Rust, the same stack as Aurelia) for **library, metadata, downloads and cloud**, which is lower risk and widely done.
  - Do **not** ship an emulator or DRM stripper.
  - For run time, rely on the real Steam client, or adopt or bundle Aurelia's approach, which already makes the same trade-off.

### Gaps
- Could not verify whether gbe_fork can forward to a real account. Its README fetch didn't say, and the researcher believes not.
- No primary Valve statement on third-party CM clients was found. Steam's "Restricted Account" help page was cited only by secondary guides.
- SmartSteamEmu and SteamTinkerLaunch weren't researched in detail. SteamTinkerLaunch is a wrapper run *by* Steam, not a client replacement **[background, unverified]**.
- steam-vent's specific coverage of ticket messages was not checked in its repo.

## 4. Running the real Steam client headlessly from Skiff

### Takeaway
The safe, ToS-clean way to support SteamStub and Steamworks games is to keep the official Steam client running (minimised or silent) and start games through it with `steam://rungameid/<id>` or `steam -applaunch <id>`. That is what Lutris, Playnite and Bottles do. Heroic's new 3.0 beta (24 Nov 2026) adds Steam through Aurelia but still requires the Steam client to be installed.

### Cited Findings
- `RestartAppIfNecessary` "effectively runs steam://run/<AppID>", which confirms the URL protocol is Valve's own launch path. — [Steamworks API Overview](https://partner.steamgames.com/doc/sdk/api)
- **Heroic 3.0.0-beta.1 (around 24–26 Nov 2026)** adds Steam and itch.io. "Heroic uses a helper called Aurelia to talk to Steam." "The Steam client has to be installed." Half-Life 2 "will not launch through the first 3.0 beta". Anti-cheat games are "unlikely to work". The stable release is still 2.22.4. — [GeekRadar](https://geekradar.co/article/heroic-3-beta-steam-itch-cloud-saves); [VideoCardz](https://videocardz.com/newz/heroic-games-launcher-3-0-beta-adds-steam-and-itch-io-support-introduces-redesigned-ui); [WindowsForum](https://windowsforum.com/news/heroic-games-launcher-3-0-beta-adds-steam-and-itch-io-with-compatibility-limits.454016/)
- Before 3.0, Heroic's only Steam feature was the reverse direction:
  - It could add Heroic games to Steam as shortcuts (experimental since 2.4.0).
  - v2.16 (Mar 2025) added shortcuts for games not yet installed.
  - v2.17 (May 2025) fixed Remote Play.
  - A March 2026 community script imported local Steam installs into Heroic as sideloaded entries that still launched through Steam.

  — [It's FOSS on 2.4.0](https://itsfoss.com/news/heroic-games-launcher-2-4-0-release/); [GamingOnLinux 2.16](https://gamingonlinux.com/2025/03/heroic-games-launcher-v2-16-released-with-improved-steam-deck-linux-game-compatibility); [GamingOnLinux 2.17](https://gamingonlinux.com/2025/05/heroic-launcher-for-epic-gog-amazon-games-on-linux-steamos-v2-17-released); [Heroic discussion #5400](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/discussions/5400)
- Aurelia's `play --steam` "bridges to a host Steam client", which is the same headless-client-plus-real-client hybrid. — [Aurelia README](https://raw.githubusercontent.com/Drackrath/Aurelia/v0.1.35/README.md)

### Inferences
- **[background, unverified]** Useful Steam client flags (Valve's developer wiki page returned 403, so these couldn't be confirmed):
  - `-silent`: start minimised to tray, with no main window.
  - `-applaunch <appid> [args]`: launch a game, passing arguments.
  - `steam://rungameid/<appid>` and `steam://run/<appid>//<args>/`: launch.
  - `steam://install/<appid>` and `steam://uninstall/<appid>`.
  - `-nofriendsui` and `-nochatui`: turn off the friends and chat UI. Partly obsolete since the 2023 client rewrite.
  - `-no-browser`: removed or broken in the modern CEF client. Treat it as unreliable.
  - `-shutdown`: tell the running client to quit.
  - `-gamepadui`: the Big Picture / Steam Deck UI. Its older form was `-tenfoot` / `-bigpicture`.
  - `-steamos3` with gamescope gives the Deck session.
- **[background, unverified]** Steam reaps processes it launched and adds the overlay and its runtime. Games started with `steam://` run as Steam's children, not Skiff's, so Skiff loses direct process control and play-time tracking. Lutris and Playnite track the game by polling for its process or watching `steamapps/appmanifest_*.acf` and the registry or `localconfig.vdf` (Steam's "Running" state).
- **[background, unverified]** Lutris has a "steam" runner that calls `steam -applaunch` / `steam://rungameid`, and Playnite's Steam library plugin uses `steam://rungameid`. Bottles can install Windows Steam inside a bottle. None of them reimplement the client.
- For Skiff the "Steam launch mode" is to:
  1. Detect a native or Flatpak Steam.
  2. Start it with `-silent` if it isn't running.
  3. Launch with `steam://rungameid/<id>`.
  4. Track the game by appid and process.

  This costs the user a background Steam process (memory) but covers all DRM, Steamworks and anti-cheat cases legitimately.

### Gaps
- Could not fetch Valve's command-line documentation (403), so the flag list above is unverified, especially which flags still work in the 2023+ client.
- Lutris, Bottles and Playnite source wasn't fetched this session.
- No Heroic primary release notes for 3.0 beta were read, only press coverage.

## 5. Launching Steam games under Proton/umu outside Steam

### Takeaway
umu-launcher already reproduces Steam's launch environment for Proton: `GAMEID=umu-<appid>` becomes `STEAM_COMPAT_APP_ID`, `SteamAppId` and `SteamGameId`, and it adds the Steam Linux Runtime (sniper) container. That is enough for DRM-free and Steamworks-optional games. For games that need Steamworks, Proton's `lsteamclient` only *bridges* Windows calls to the Linux `steamclient.so`, so a running Linux Steam client (or a replacement) is still needed.

### Cited Findings
- umu "is essentially a copy of the Steam Runtime Tools and Steam Linux Runtime that Valve uses for Proton". It downloads the runtime that Proton needs into `$HOME/.local/share/umu`. It needs "No Steam or Steam binaries". Sniper is used "for native Linux games, and for Proton 8.0+". — [umu-launcher README](https://github.com/Open-Wine-Components/umu-launcher)
- `GAMEID` picks a umu-database entry for protonfixes (default `umu-default`). `STORE` names the storefront (e.g. `egs`, `gog`; default "none"). Protonfixes "picks up the store type and umu ID and finds the appropriate fix script". `PROTONPATH` can be `GE-Proton` (auto-download); the default is UMU-Proton. — [umu-launcher README](https://github.com/Open-Wine-Components/umu-launcher); [umu(1) man page](https://raw.githubusercontent.com/Open-Wine-Components/umu-launcher/main/docs/umu.1.scd)
- Environment set in `umu_run.py`:
  - `UMU_ID = GAMEID`. If it matches `^umu-[\d\w]+$`, `STEAM_COMPAT_APP_ID` = the text after the first hyphen.
  - `SteamAppId = STEAM_COMPAT_APP_ID` and `SteamGameId = SteamAppId`.
  - `STEAM_COMPAT_DATA_PATH = <prefix>` and `STEAM_COMPAT_INSTALL_PATH = <exe parent>`.
  - `STEAM_COMPAT_TOOL_PATHS = <proton>:<runtime>`.
  - `STEAM_COMPAT_CLIENT_INSTALL_PATH = ""` (empty).

  The fetcher also reported a line setting `STEAM_COMPAT_APP_ID` to an MD5 of the prefix path in some branch. Its condition was not visible, so treat it as unconfirmed. — [umu_run.py](https://raw.githubusercontent.com/Open-Wine-Components/umu-launcher/main/umu/umu_run.py)
- Proton's `lsteamclient` (proton_10.0) holds per-interface C++ thunks (e.g. `ISteamApps` 001–005, `ISteamAppTicket` 001) and bundled headers for `steamworks_sdk_099u` through `steamworks_sdk_165`. — [Proton lsteamclient dir](https://github.com/ValveSoftware/Proton/tree/proton_10.0/lsteamclient)
- A WineHQ bug comment says that to run Steam-dependent games under plain Wine you need 32- and 64-bit builds of lsteamclient and steam_helper. — [WineHQ list](https://list.winehq.org/mailman3/hyperkitty/list/wine-bugs@winehq.org/message/YFO7YTHWWRFXWH6QRYQ6Z66PW3ZPWS7V)
- Proton's README mentions that the Steam client sets per-game options through `STEAM_COMPAT_CONFIG`. — [Proton README](https://raw.githubusercontent.com/ValveSoftware/Proton/proton_10.0/README.md)

### Inferences
- **[background, unverified]** How lsteamclient works: under Proton, the game's Windows `steam_api64.dll` loads Proton's Windows-side `steamclient64.dll`, which is lsteamclient, a Wine "unixlib". Proton writes the `ActiveProcess` registry keys so steam_api can find it. lsteamclient converts each call (structs, callbacks, paths) and forwards it to the **Linux `steamclient.so`** from `STEAM_COMPAT_CLIENT_INSTALL_PATH` / `~/.steam`. That in turn talks to the running Linux Steam client.
- **[background, unverified]** Proton's `steam.exe` stub (steam_helper) sets up the Windows-side Steam process, registry and environment.
- Consequences for running without Steam:
  - With umu and no Steam (`STEAM_COMPAT_CLIENT_INSTALL_PATH` empty), Steamworks Init fails. Steamworks-optional games run without Steam features. SteamStub and Init-required games fail.
  - With a **running Linux Steam client** plus umu and `SteamAppId` set, Windows Steamworks games launched by Skiff *may* reach the real client through lsteamclient, with real achievements and ownership. This needs `STEAM_COMPAT_CLIENT_INSTALL_PATH` pointed at the Steam install and Proton's steam.exe path. It is a plausible middle ground but **untested in this research**. The SSA doesn't obviously forbid it, since it uses Valve's own client and Proton unmodified.
  - A replacement `steamclient.so` speaking the client IPC (as Aurelia's in-Wine runtime or OpenSteamClient might) would slot in at the same point.
- **[background, unverified]** For native games, Steam runs them inside the Steam Linux Runtime: "scout" via LD_LIBRARY_PATH or "scout-on-soldier"; newer titles target "sniper". This happens through pressure-vessel, chosen per app by the compat tool mapping in appinfo. Skiff can run `SteamLinuxRuntime_sniper/run -- ./game` or use umu's bundled runtime.
- **[background, unverified]** Launch options come from appinfo (`appinfo.vdf`, or a PICS product-info request over the CM) under `config/launch/<n>`:
  - `executable`, `arguments` and `workingdir`.
  - `type`: default, option1, none and so on.
  - `config/oslist` (windows/linux/macos), `config/osarch` and `config/betakey`.

  A launcher filters by OS, architecture and the user's beta branch, then shows a chooser when more than one entry remains (which is what Steam does). steam-vent can fetch PICS appinfo.

### Gaps
- lsteamclient's own source comments (`steamclient_main.c`) weren't read this session, so the bridge description above is from background knowledge.
- Whether umu sets `STEAM_COMPAT_CLIENT_INSTALL_PATH` when Steam is present was not found. The code shows it initialised empty.
- How protonfixes keys Steam games (`umu-<appid>` with `STORE=steam`/`none`) wasn't confirmed in the umu-database.

## 6. Anti-cheat: EAC and BattlEye on Proton outside Steam

### Takeaway
Little was verified this session. Heroic's Steam beta explicitly expects anti-cheat Steam titles to fail, and anti-cheat is the area where launching outside the official client is least likely to work.

### Cited Findings
- In Heroic 3.0 beta, anti-cheat games are flagged as "unlikely to work through this integration". — [GeekRadar](https://geekradar.co/article/heroic-3-beta-steam-itch-cloud-saves)
- Heroic 2.4.0 had already added an "Anti-cheat Runtime" option for non-Steam stores. — [It's FOSS](https://itsfoss.com/news/heroic-games-launcher-2-4-0-release/)
- SSA §4.B forbids interfering with "software designed to prevent or report the use of Cheats". — [Steam Subscriber Agreement](https://store.steampowered.com/subscriber_agreement/)

### Inferences
- **[background, unverified]** Proton supports EAC and BattlEye via the Steam "Proton EasyAntiCheat Runtime" (appid 1826330) and "Proton BattlEye Runtime" (appid 1161040). Outside Steam they are pointed to with `PROTON_EAC_RUNTIME` and `PROTON_BATTLEYE_RUNTIME`, which umu and Heroic use for Epic and GOG games. The developer must have turned on Proton support. Many EAC games also need Steamworks auth tickets for their backend login, so they still need a real client. Running such games with an emulated or stripped Steam layer risks game bans as well as Steam account action.

### Gaps
- The Proton README returned nothing on the `PROTON_EAC_RUNTIME` / `PROTON_BATTLEYE_RUNTIME` variables, and umu_run.py didn't show them, so they are unverified here.
- No data was found on which Steam anti-cheat titles work under umu without Steam.
