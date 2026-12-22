# 0023: Steam games beside a hidden Steam client

| Status | Accepted |
| --- | --- |
| Date | 2026-12-01 |
| Revisit | If umu-launcher lets a game reach a running Steam client, or Valve offers a supported way to use Steam's API without its client |

## Context

Skiff installs Steam games itself ([0021](0021-steam.md)) and started them
with no Steam running. Most Steam games need Steam:

- `SteamAPI_Init` and `SteamAPI_RestartAppIfNecessary`;
- the SteamStub DRM wrapper;
- achievements, Steam Cloud and online play.

Without Steam, they quit or lose those features. A Steamworks emulation
runtime was tried and removed: it was legally grey and large to maintain.

A game doesn't need Steam to have started it. It needs a Steam client that
is running, signed in to an account that owns the game, and reachable:
`~/.steam/steam.pid`, the `~/.steam/sdk64` link, and Steam's shared memory
in `/dev/shm`. Inside Skiff's Flatpak ([0022](0022-flatpak.md)), a Steam
client and the games run in one sandbox, so all of those are shared.

## Decision

**A Steam client runs hidden inside Skiff's Flatpak**, and the Steam games
Skiff installed run beside it.

- **Getting Steam:** the manifest builds Valve's launcher package
  (`steam_1.0.0.87.tar.gz`, as `com.valvesoftware.Steam` does on Flathub)
  into `/app/lib/steam`. On first start it downloads the Steam client into
  Skiff's folder (`$XDG_DATA_HOME/Steam`), and it keeps the client up to
  date itself.
- **Starting it** (`skiffd/src/services/steam/client.rs`): for the first
  such game, Skiff starts it with `-silent -nofriendsui -nochatui`, and
  waits until its connection log says it's signed in.
  - Steam allows one client per account: another Steam signing in (the
    Flathub app, say) ends the hidden client's session, and the games
    beside it lose Steam. Its log says "Session Replaced", and it doesn't
    sign in again by itself, so the next game started from Skiff starts it
    afresh, taking the session back (the other Steam is signed out).
  - Two Steam clients can't run side by side for one user anyway: games
    talk to their client over local ports, which every app shares, and
    reach the wrong one. So while another Steam is open (Remote Play's
    port, 27036, taken, and not by Skiff's client), Play says to close it.
    A Steam with Remote Play turned off isn't seen.
  - It shows itself only to be signed in to, once.
  - It has no tray icon: Skiff can't talk to the tray.
  - A minute after the last game exits (or fails to start) it quits, and
    when Skiff's daemon stops. Inside Skiff's sandbox only Skiff can start
    it, so it's always Skiff's to quit, whichever daemon started it.
- **Starting the game:**
  - Skiff starts it itself, with **the Proton build the user chose** (else
    GE-Proton, the default, decision 0025), inside the Steam Linux Runtime umu keeps, as
    Steam starts Proton: `_v2-entry-point --verb=waitforexitandrun --
    proton waitforexitandrun GAME`.
  - Steam's variables point Proton at the client
    (`STEAM_COMPAT_CLIENT_INSTALL_PATH`, `SteamAppId`/`SteamGameId`).
  - A native game gets the app ID.
  - Proton started this way keeps its Wine files in `pfx` below the
    prefix, where umu's keeps them at the prefix itself. So a new prefix
    is readied as umu does, with `pfx` linking back to the folder, before
    cloud saves come down into it: both are one, and a first start finds
    its saves (`runners.rs`, `ready_prefix_folder`).
  - Not through `umu-run`: a build umu starts runs `umu.exe` in place of
    Proton's `steam.exe`, which keeps the game away from Steam.
  - umu still fetches and updates the runtime and GE-Proton, and runs the
    games of the other stores.
- **Cloud saves, split with the client:** the client brings a game's
  cloud saves down only for games it starts itself, but runs Auto-Cloud
  and sends them up as any game beside it exits (its `cloud_log.txt`
  shows "Running AutoCloud on exit").
  - Before a start, Skiff brings the saves down: its save engine for the
    first save rule's folder, then the files of every other save rule into
    their folders, and those kept through Steam's API into the client's own
    `userdata/ACCOUNT/APPID/remote` (`steam/saves.rs`,
    `bring_down_other_saves`). Any that can't be had, the window asks
    whether to play anyway ([0012](0012-cloud-saves.md)).
  - The client is asked to bring those kept through its API down itself
    (`steam steam://nop +cloud_sync_down APPID`, `client.rs`, `sync_down`), so it has
    a record of them. With files Skiff put there and no record, it called
    a conflict as the game exited (Portal 2's `cfg/config.cfg`,
    2026-12-22) and sent nothing up. Skiff fetches only what it doesn't.
  - A game with saves in its own folder is linked from where the client
    looks for it, `steamapps/common/NAME` (`link_install`). Without that
    the client found no saves, and went to remove the cloud's as deleted.
  - Steam games have no cloud saves switch: the client sends their saves
    up whatever Skiff does, so Skiff always brings them down too.
  - A game doesn't start beside a client signed in to another account than
    Skiff's: its saves and achievements would go to that account.
  - Not placed: files under Steam's own documents root
    (`SteamCloudDocuments`), whose place under Proton Valve doesn't
    document, and macOS-only roots.
  - After it exits, Skiff sends nothing: it waits for the client's upload
    and notes the saves as in step (`saves.rs`, `sync_after_client`). Two
    uploads of one save would each see the other's change as a conflict.
    The client's cloud log says when its sync on exit is done, uploaded or
    with nothing new (`client.rs`, `exit_sync_finished`), usually within a
    second; Skiff waits up to a minute only if it never says.
  - Unless the client missed them: for a game with a Linux build it looks
    where that build keeps its saves, even while the Windows build is
    played (seen with Silksong, 2026-12-21: "Found 0 files", and nothing
    sent). When the client is done and the cloud still has only what was
    there before the start, Skiff sends the saves up itself. The cloud
    hasn't changed, so there's no conflict to make.
  - The client's own cloud setting stays on: the file that turns it off
    per game (`sharedconfig.vdf`) roams to the user's other computers.
  - A save changed both here and in the cloud since they last matched (a
    session played without the cloud save) is Steam's to settle: the
    client asks which to keep, in its own window.
- **Playtime and presence:** the client says the game is being played. So
  Skiff's own Steam session ([0021](0021-steam.md)) doesn't, which would
  make two players of one account.
- **Permission:** `--own-name=com.steampowered.*`, which Steam's runtime
  container uses to register its names. `com.valvesoftware.Steam` has the
  same.

**Anti-cheat:**

- VAC needs nothing more: the client is Steam's own.
- Proton games with Easy Anti-Cheat or BattlEye need Valve's runtimes for
  Proton (apps 1826330 and 1161040). The Steam client installs them only
  for games it starts itself.
- They're given whatever the anti-cheat list says of Linux: the list lags.
  Fortnite's Easy Anti-Cheat v2 let Linux in on 2026-12-02 (through a
  host service, `easyanticheat_eos`, on an abstract socket any Flatpak
  sharing the network reaches) while the list still said "Denied".
- Epic games, started without Steam's client, get them too, from Steam,
  when Skiff is signed in to it.
- So Skiff installs them, from Steam, into its own folder
  (`tools/steam/APPID`, `steam/anti_cheat_runtimes.rs`), the first time a
  game needs one. It asks for the app's free license first, as the client
  does, and checks for updates once a run.
- Proton is told where they are with `PROTON_EAC_RUNTIME` and
  `PROTON_BATTLEYE_RUNTIME`.
- The anti-cheat card says there's no ban risk. The "Play with Steam"
  choice, which handed a game to the user's own client, is gone: every
  Steam game already runs beside Steam.

**Signing in, kept in step (options SA, OA, CA):**

- **Status:** the Accounts page shows the client's account under Skiff's
  Steam account: ready (the same one), starting, waiting to be signed in,
  none yet, or another one. Skiff reads it from the client's connection log
  while it runs, and from its own `config/loginusers.vdf` otherwise (which
  the client writes only seconds after signing in).
- **One button:** "Sign in" or "Switch account" opens the client's window
  for the user. Skiff can't sign the client in itself, because the client
  keeps its own encrypted token.
- **Signing out of Steam in Skiff** signs out the client too: it quits and
  forgets its account. It's refused while a Steam game runs beside it.
  The sign-out asks first and names everything it signs out of. The store
  page forgets its Steam cookies too.

**Every Steam game, only beside this client:** games the user's own Steam
client installed (a folder chosen in Accounts) run beside it too. They keep
that client's prefix and Proton, and their files stay where they are. Skiff
never hands a game to the user's own Steam, and never installs through it.

## Consequences

- **Zero ban risk:** Valve's own client answers every Steamworks call, and
  nothing is circumvented.
- **A Steam client of Skiff's own:** about a gigabyte on disk. It runs only
  while a game does, using about a gigabyte of memory, mostly its web helper.
- **One sign-in to Steam itself**, besides Skiff's own sign-in to Steam.
  The Accounts page shows both, and says when they differ.
- **Starting takes longer:** the first game after Steam has quit waits
  about half a minute for Steam to start and sign in.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Proton started as Steam starts it, not through `umu-run` | `skiffd/src/launch.rs` (`beside_steam`), `skiff-runner/src/command.rs` | umu lets a game reach a running Steam client |
| Game fixes off for builds whose fixes crash on a plain app ID (those made before umu-protonfixes fixed it on 2026-11-20) | `skiff-runner/src/proton.rs` (`fixes_break_under_steam`) | No build in use has umu-protonfixes from before 2026-11-20 |
| umu asked daily to bring the Steam Linux Runtime and GE-Proton up to date, as Steam games start without umu | `skiffd/src/runners.rs` (`refresh_runners`) | umu lets a game reach a running Steam client |
| The player's chosen status sent again (at most every 10 s) when the account shows as another while the client runs: it signs in as Online, knowing nothing of Skiff's choice | `skiffd/src/services/steam/friends.rs` (`steam_keep_status`) | Skiff can start the client with the chosen status |
| `TZ` set from `/etc/timezone` for the client | `steam/client.rs` (`start`) | Flatpak stops needing `TZ` unset for Wine |
| The client is signed out by editing its files once it has quit: `local.vdf` removed, `config/loginusers.vdf` emptied, `AutoLoginUser` cleared in `~/.steam/registry.vdf` | `steam/client.rs` (`forget_hidden_steam_sign_in`) | Steam takes a command to sign out |
| The client's sign-in read from its registry, and from its connection log for a session replaced elsewhere and for reaching Steam | `steam/client.rs` (`active_user`, `latest_state`) | The client can be asked its state |
| Cloud saves a game keeps through Steam's API written into the client's folder, dated as the cloud's | `steam/saves.rs` (`bring_down_other_saves`) | The client downloads saves for games it didn't start |
| Another Steam told by its port, 27036, being taken | `steam/client.rs` (`another_steam`) | Skiff can see other Steam installs from its sandbox |
| Waiting for the client's upload: Steam Cloud's change number counted as settled when it stops moving, the cloud log when nothing was sent | `steam/client.rs` (`exit_sync_finished`) | The client says when its sync is done |
| Valve's anti-cheat runtimes installed for any game the list names, whatever its Linux status | `steam/anti_cheat_runtimes.rs` | The anti-cheat list keeps up with games |

## Alternatives

- **Steam starts the game** (`steam://rungameid`): Steam's "Starting game"
  box shows, its own Proton is used rather than the one chosen, and it
  needs Steam to manage the install.
- **The user's own Steam Flatpak:** another sandbox can't share its
  processes and shared memory with Skiff's.
- **Emulating Steamworks:** legally grey, a ban risk online, and large to
  keep up with Valve's SDK.
