# 0005: Run Proton through umu-launcher

| Status | Accepted |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | If umu-launcher stops being maintained, or if reimplementing it in Rust becomes worthwhile |
| Amended | 2026-11-29: setting up ahead of the first start, from Compatibility. 2026-12-01: umu-launcher built into the Flatpak, and no longer downloaded ([0022](0022-flatpak.md)); Steam games Skiff installed start beside Steam, not through `umu-run` ([0023](0023-hidden-steam.md)) |

## Context

Windows games run on Linux through Proton. Running Proton outside Steam well
means running it inside the Steam Linux Runtime container, applying per-game
fixes, and managing Wine prefixes. umu-launcher (`umu-run`) does exactly this,
and Heroic, Lutris, Faugus and others share it, so its per-game fixes
(umu-protonfixes) cover many titles. It is written in Python.

## Decision

Skiff runs Windows games with `umu-run` and a Proton build. The Flatpak
builds a pinned umu-launcher in, so nothing needs installing from the
distribution. umu fetches and updates the default Proton
(GE-Proton, decision 0025) and the Steam Linux Runtime. The
`Runner::Proton` setting chooses the build per game, with a default for all.

## Consequences

- Python runs at play time. Skiff doesn't build or link it, so the build stays
  pure ([0001](0001-pure-rust.md)), but this is recorded as an exception to "the
  code Skiff ships is Rust".
- Skiff gets the shared fix database and runtime container for free.
- Skiff must cope with umu's command-line and environment interface changing
  between releases; the runner crate pins and tests the versions it supports.
- umu fetches the Steam Linux Runtime (into `$XDG_DATA_HOME/umu`) and
  GE-Proton (into `$XDG_DATA_HOME/Steam/compatibilitytools.d`) when a game
  starts. Compatibility's Set up now (`SetUpRunners`) does it ahead: it
  runs `umu-run createprefix` on a throwaway prefix under `setup-prefix`, removed after, with the
  output in `logs/setup.log`. `Runners` reports what's installed, by whom,
  and whether a game could start without downloading
  (`skiffd/src/runners.rs`).
- A game's page asks umu's database whether it has fixes for the game
  (`GameProton`), as the launch does. (Since removed: a game's Proton
  settings show only its version, and the fixes are applied as it starts.)

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| umu's progress read from the words it prints | `skiffd/src/launch.rs` (`step_in`, `handing_over`) | umu reports progress a program can read |
| Proton set up by making a prefix with umu and throwing it away | `skiffd/src/runners.rs` (`run_setup`) | umu has a command that only fetches |
| A start waits for umu's update by checking twice a second | `skiffd/src/launch.rs` (`beside_steam`) | umu has a lock to wait on |
| `pfx` in a prefix links back to the prefix, so umu's layout and Proton's are one folder | `skiffd/src/runners.rs` (`ready_prefix_folder`) | umu and Proton agree on where `drive_c` goes |
| Wine's WoW64 for 32-bit games through umu, not beside Steam's client | `skiff-runner/src/command.rs` | WoW64 is Proton's default |

## Alternatives

- **Run Proton directly.** No container, no fixes; many games work, but the
  ones that don't would need Skiff's own fix database.
- **Reimplement umu in Rust.** Possible later. Its core (setting up the runtime
  and its environment) is small, but the fix database is Python too and would
  need to be reimplemented or run separately.
