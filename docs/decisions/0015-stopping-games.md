# 0015: Stopping a game

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If a game loses progress to being stopped this way, or umu gains a way to close a prefix's programs itself |

## Context

A game started through umu runs several layers deep: umu-run (Python),
the Steam Linux Runtime's container (pressure-vessel, under bwrap), Proton,
Wine's server and the game's own program. Skiff starts the whole chain in a
process group of its own, so closing the window doesn't take the game with
it. Some of Wine's processes can leave that group, but every one of them
carries the game's `WINEPREFIX` (Proton gives Wine `PREFIX/pfx`) in its
environment.

## Decision

`Stop` asks the game to close and ends it if it doesn't:

- **First, SIGTERM** to the game's process group and to every process whose
  `WINEPREFIX` lies in the game's Windows files.
- **After 10 seconds**, if the game hasn't exited or any of those processes
  remain, **SIGKILL** to the same set.

The window doesn't ask first (the player chose that): while a game runs, its
Play button is Stop. The game's exit is reported as any other, so its
playtime counts and its saves go up after it.

## Consequences

- One press stops a game that has hung, as well as one that's merely
  running; a game that saves on a close request gets the chance to.
- A game that ignores SIGTERM and holds unsaved progress loses it, as with
  any forced quit.
- Finding Wine's processes reads `/proc/*/environ`, which only the user's
  own processes allow; that's all a game's are.
- Every process of a launch also carries a `SKIFF_LAUNCH` mark, so those
  that leave the group, or start late in sessions of their own (umu's
  container), are found too. In the Flatpak that's how Stop finds them
  ([0022](0022-flatpak.md)).
- **Anti-cheat hides the game (2026-12-03).** Easy Anti-Cheat keeps others
  from reading its game's environment, so Fortnite's own process showed no
  mark and Stop missed it. Whatever a marked process started, or is in a
  session one leads, counts as the launch's too (`with_relatives`).
- **A game that hangs while closing is stopped by itself (2026-12-03).**
  Fortnite now and then shuts down but never lets go of its process, holding
  its memory while Skiff counts it as playing. Its windows can't be listed
  (Wine's Wayland driver), so its own log tells: an Unreal game that logged
  that it's exiting, then nothing for a minute, and uses next to no
  processor time, is stopped as Stop would. Its playtime ends when it began
  to close. Other engines' games still need Stop (`skiffd/src/closing.rs`,
  which says when this can go).
- `skiffd/src/runners.rs` (`stop`, `wine_processes`), `launch.rs` (the
  running game's process group, prefix and mark).

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| A game's processes found by their environment (the launch's mark, its prefix), as Flatpak's sub-sandboxes take them out of Skiff's process group | `skiffd/src/runners.rs` (`launch_processes`) | Flatpak's `SpawnSignal` reaches processes started in sub-sandboxes, or a launch gets its own cgroup |
| An Unreal game that hangs while closing is found by its log and ended | `skiffd/src/closing.rs` | Wine stops hanging at exit, or Wayland lets Skiff see a game's windows |
| Redistributable installers' exit codes read generously, three tries each | `skiffd/src/launch.rs` (`run_install_scripts`) | Never: installers report as they like |

## Alternatives

- **`wineserver -k`.** Ends every Wine process in a prefix, but it must be
  the Proton build's own wineserver, run inside the runtime container with
  the game's environment, and it doesn't stop umu or the container.
- **Closing the game's windows first.** Closer to what a player does, but
  Wayland gives no way to close another program's window.
- **Asking before stopping.** Drawn (option AI) and declined: a press of
  Stop means stop.
