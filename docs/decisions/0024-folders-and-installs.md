# 0024: Standard folders, and installs that can't break a game

| Status | Accepted |
| --- | --- |
| Date | 2026-12-01 |
| Revisit | If Flatpak gives apps a standard games folder, or umu stops taking `UMU_FOLDERS_PATH` |

## Context

Skiff kept everything in one folder, `$XDG_DATA_HOME/skiff`:
- preferences beside the library;
- logs beside saves;
- 8 GB of shader caches and every re-downloadable picture beside what
  can't be had again.

In the Flatpak it got worse:
- **Two copies of umu's runtime.** umu inside a Flatpak ignores the app's
  data folder and uses the sandbox's hidden `~/.local/share`. Skiff then
  ran games from an older copy of its own that umu never updated.
- **Two "Steam" folders.** UMU-Proton went to `~/.local/share/Steam` beside
  the hidden Steam client's own.
- **Games outside the app's folder.** They installed to `~/Games/Skiff`,
  which took a permission of its own.

The install engine wrote over a game's files in place, so a stopped or
failed update left a mix of two builds. A cancel deleted files by name in a
folder nothing checked. A cross-drive move removed the original before the
library knew of the copy.

## Decision

**Each kind of file in its XDG base directory.** In the Flatpak these are
the app's own, under `~/.var/app/io.github.Mars7x.Skiff/`
(`skiffd/src/paths.rs`, `Folders`):

| Folder | Holds |
| --- | --- |
| `config/skiff/` | Preferences |
| `data/skiff/` | The library and accounts (`library.json`, `epic.json`, `steam.json`), cloud-save records and backups (`saves/`, `save-backups/`), install records (`manifests/`), Wine prefixes (`prefixes/`), Workshop items (`workshop/`), Steam's anti-cheat runtimes (`tools/steam/`), and games, by default (`games/<Store>/<Title>`) |
| `data/Steam/` | The hidden Steam client ([0023](0023-hidden-steam.md)); GE-Proton and the user's own Proton builds in its `compatibilitytools.d` |
| `data/umu/` | umu's runtime, one copy, which umu keeps up to date |
| `.local/state/skiff/` | Logs, the download queue, Epic's own status, launch tokens |
| `cache/skiff/` | Pictures, shader caches (`shaders/`), Steam's shared installers (`steam-shared/`), lists looked up (anti-cheat, ProtonDB, Ludusavi, install sizes, save statuses), the store browser's profile (`web/`) |

- **Native games see a desktop's usual folders:** in the Flatpak they're
  started with `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and
  `XDG_STATE_HOME` under the home (`~/.config`…, the app's own persisted
  home), not the app's `config`, `data` and `cache`. Steam Cloud's and the
  save list's paths assume those, so a game finds the save brought down for
  it on its first start (`util.rs`, `game_folder`).
- **umu:** Skiff sets `UMU_FOLDERS_PATH` to the shared data folder each time
  umu runs, so its runtime and GE-Proton land beside Steam's folder there,
  as on any desktop.
- **Games:** they install into the app's own folder by default, so
  `--filesystem=~/Games/Skiff:create` is gone. Another drive gets
  `<drive>/Skiff/<Store>/<Title>`.
- **No moving in:** `skiffd export-to-flatpak`, which copied a host library
  into the Flatpak, is gone, as is the code reading files older Skiffs
  wrote.

**Installs that can't break a game** (`skiff-install/src/run.rs`):
- **Staged:** every file is written into the game's `.skiff/staging` and
  checked against its hash. Once all are, they're moved into place
  together.
  - A stopped or failed update leaves the build that was there whole.
  - A cancelled one drops what it staged (`discard`).
  - A run stopped while moving files into place finishes that first
    (`.skiff/committing`).
- **Tied to a build:** the progress record starts with the plan's
  fingerprint (its files' paths and hashes). A resumed run of another build
  drops the stale staged files rather than trusting files of the right size.
- **Room:** an update needs room for each changed file whole, beside the one
  it replaces.
- **A free folder:** an install is refused into a folder with files in it, or
  one holding (or inside) another game's install (`installs.rs`,
  `check_install_folder`).
- **Moves:** a cross-drive move points the library at the whole copy before
  removing the original, so a failure removing it can't lose the game.
- **A running game:** update, verify, add-ons, move and uninstall wait for
  it to be quit.
- **Steam's whole build:** symbolic links and empty folders are made, and
  paths differing only in case are two files, as Steam installs them on
  Linux.
- **Updates download only what changed:** a chunk an updated file shares
  with the build there is read from that build (`Plan::reuse`), checked by
  its hash, rather than downloaded.
- **Room while downloading:** the drive's free space is looked at before
  each file, keeping 256 MB free. Steam's shared installers, anti-cheat
  runtimes and Workshop items get the same check and keep to the speed limit.
- **Folders from the file chooser:** installs go to the folder's host path
  where the Flatpak reaches it (a drive it may use), not through the slower
  document portal.
- **Names on any drive:** a game's folder name drops what exFAT and NTFS
  refuse, and is kept to 120 bytes. A drive that keeps no permissions isn't a
  failure, and nothing is written through a link inside the game's folder.
- **Verify** checks DLC too, and checks repaired files again.
- **Uninstall asks first** (option UA), and can remove the game's data too:
  its Windows prefix, if Skiff's own, and its shader cache. With no record
  of its files it removes nothing by guesswork and says where they are.
- **Epic** asks a slow chunk again from its next CDN.

## Consequences

- **Fewer permissions:** one fewer: the Flatpak reaches no folder of the
  home but its own.
- **Uninstalling the Flatpak with its data removes the games installed by
  default.** Games on other drives stay.
- **Cache can be cleared:** everything in `cache/skiff/` is downloaded or
  made again when needed. The store sign-in comes back on its own.
- **Updates take more room:** each changed file is held twice until the
  update finishes.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| `UMU_FOLDERS_PATH` set for umu, which in a Flatpak would use the sandbox's own `~/.local/share` | `skiffd/src/runners.rs` (`umu_folders_path`), `skiff-runner/src/command.rs` | umu uses `$XDG_DATA_HOME` inside a Flatpak |
| A Windows game in a folder named with more than ASCII (`Stellar Blade™`) starts through a plain-named link to it in its prefix (`skiff-folders/`): Wine created its process, which then often couldn't find its own program (c0000135) | `skiffd/src/launch.rs` (`plain_named`) | Proton starts such a game reliably: Stellar Blade launched without the link, several times, soon after Skiff starts |
| Linux games started with `~/.config` and the rest, not the sandbox's, so saves land where Steam Cloud and Ludusavi look | `skiffd/src/util.rs` (`game_folder`) | Never while games run inside Skiff's sandbox |

## Not done yet

- Steam's shared installers aren't jobs of the queue: they download as a
  game starts, without a place in the Downloads list.
- A move between drives that stops starts over next time.
