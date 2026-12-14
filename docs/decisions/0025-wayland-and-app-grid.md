# 0025: Games on Wayland, each with its own launcher

| Status | Accepted |
| --- | --- |
| Date | 2026-12-05 |
| Revisit | When Valve's Steam client runs on Wayland, when GE-Proton stops shipping Wine's Wayland driver, or when GNOME lets an app add launchers without asking each time |

## Context

Running games showed oddly in GNOME's dock and window switcher. Steam
games sat behind Skiff's icon; Epic games showed as nameless apps of their
own.

- **No game ran on Wayland.** Skiff's default Proton, UMU-Proton 11.0-2e,
  has no Wine Wayland driver, so every Windows game drew through XWayland.
- **How GNOME picks a window's app** (`shell-window-tracker.c`,
  `get_app_for_window`):
  1. The window's class or Wayland app id, matched against a desktop
     file's `StartupWMClass`. This comes first and wins. For a window from
     a Flatpak, only desktop files whose id starts with the Flatpak's count
     (`check_app_id_prefix`).
  2. The Flatpak the window's process runs in. This put Steam games under
     Skiff.
  3. Otherwise, an app of the window's own. Fortnite landed here: its
     anti-cheat hides its process, so GNOME can't see its sandbox.
- **Wine names a Wayland window after its program**, the file name in
  lower case (`winewayland.drv`, `wayland_init_process_name`): Valve's
  Wine, upstream Wine and GE-Proton alike. The program that opens the
  window isn't always the one Skiff starts: Fortnite starts
  `FortniteBootstrapper.exe` for its anti-cheat, and its window is
  `fortniteclient-win64-shipping.exe`.
- **The Dynamic Launcher portal** is how a sandboxed app adds launchers,
  and it requires that same id prefix. GNOME confirms each one in a dialog
  (`xdg-desktop-portal-gnome`: only GNOME Software may skip it); removing
  one needs no confirming.
- **Valve's Steam client needs X11.** Started without a display, its
  launcher refuses ("must provide the DISPLAY environment variable"), and
  Flatpak can't give X11 to one process of an app alone.

## Decision

**Windows games draw on Wayland alone.**
- The default Proton is GE-Proton, through umu (`PROTONPATH=GE-Proton`
  fetches the newest and keeps it current), in place of UMU-Proton
  (`skiff-runner/src/proton.rs`, `DEFAULT`).
- Only builds with Wine's Wayland driver are offered or run
  (`launch.rs`, `proton_builds`). A chosen build without it, or one
  Steam's own settings name, gives way to GE-Proton, with a note in the
  game's log.
- Every Proton game gets `PROTON_ENABLE_WAYLAND=1` and no `DISPLAY`. Inside
  Gamescope it gets Gamescope's own Wayland (`--expose-wayland`).
- **The x11 permission stays for Valve's Steam client alone,** which Skiff
  runs hidden (decision 0023). Native Linux games choose for themselves.

**A game can have its own launcher in the app grid**, from More on its
page: Add to app grid, Remove from app grid.
- The window asks the portal, so GNOME's dialog belongs with it
  (`skiff/src/app_grid.rs`). The service makes what the launcher holds and
  removes launchers (`skiffd/src/app_grid.rs`).
- The launcher's id is `io.github.Mars7x.Skiff.game.<store>_<key>`; it
  runs `skiff play <game>`, which starts the game without opening the
  window; its `StartupWMClass` is the window's name.
- **The window's name:** GE-Proton from 11-13 names a window
  `steam_app_<id>` when Wine knows the game's Steam app id (a Steam game,
  or a numeric umu id), as Proton's X11 driver always has; Skiff tells such
  a build by the format string in its driver
  (`proton::names_windows_by_steam_app`) and notes the name at each start
  (`window_app_id`). Otherwise the window is named after its program:
- **The window's program is learned:** while a game plays, the Windows
  program among its processes that uses the most processor time is taken
  as the one that opens its window, leaving out Wine's own, Proton's
  `steam.exe` and anti-cheat and crash helpers. Until a game has been
  played, the program Skiff starts stands in; a launcher made before then
  shows Update app grid icon once the name is learned.
- **Its icon is the game's own**, the largest in its program
  (`skiffd/src/exe_icon.rs`), else the middle of its cover.
- Uninstalling a game, or its leaving the library, removes its launcher.
- **Started from its launcher**, a game gets a small window of Skiff's:
  its cover, the step it's on with how far, a bar, and Cancel; it closes
  once the game runs, or says why it couldn't, with Open Skiff
  (`view/launch_window.rs`, option A from mockups).

## Consequences

- A game with a launcher shows in the dock, the window switcher and the
  app grid with its own name and icon, and starts from there.
- A game without one shows under Skiff's icon.
- GNOME asks once for each game added, and again for each update.
- Games that can't run under Wine's Wayland driver can't be run, short of a
  Proton build of their own that has it.
- GE-Proton is about 500 MB, fetched on the first Windows game's start or
  from Compatibility. Old UMU-Proton builds stay on disk, unused.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| `--socket=x11` | the manifest | Valve's Steam client runs on Wayland |
| The window's program guessed from processor time | `skiffd/src/app_grid.rs`, `window_program` | Wayland or GNOME lets an app learn which program owns a window |
| A build's window naming told by a format string in its Wayland driver | `skiff-runner/src/proton.rs`, `names_windows_by_steam_app` | Proton says how it names windows |

## Alternatives

- **One launcher per game, added automatically after install or first
  play:** GNOME would ask at moments the user didn't choose. Adding one is
  the user's choice, from the game's menu.
- **Launchers written straight into `~/.local/share/applications`:** needs
  a permission for the host's folders, and bypasses the confirmation the
  portal gives the user.
- **A per-game Wayland switch, with X11 for games that need it:** decided
  against; Skiff is Wayland only.
- **Proton-CachyOS**, whose Wayland driver names windows
  `steam_app_<id>`: not what Valve's and upstream Wine do, and not fetched
  by umu.
