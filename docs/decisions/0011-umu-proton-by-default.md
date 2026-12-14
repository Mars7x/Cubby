# 0011: UMU-Proton by default

| Status | Superseded by [0025](0025-wayland-and-app-grid.md): GE-Proton is the default, for its Wayland driver |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If umu stops providing UMU-Proton, or Skiff starts managing Proton builds itself |

## Context

A Windows game runs with a Proton build ([0005](0005-umu-launcher.md)). With
none chosen, Skiff first used the newest build it found on the system: on one test
machine, Proton-CachyOS, left in Steam's folder by another launcher.
What a game ran with then depended on what happened to be installed, and could
change under the player when another build appeared.

## Decision

With no build chosen for the game, nor as the default for new games, Skiff
leaves `PROTONPATH` unset and umu runs UMU-Proton: Valve's Proton with umu's
changes, the build umu and its fixes are tested against, which umu downloads
and keeps up to date itself. A build chosen by name is used; one that isn't
installed falls back to UMU-Proton, noted in the game's log. The first
download shows as its own step while the game gets ready.

## Consequences

- Every player gets the same tested default, and its updates, with nothing
  to install.
- The first start of a Windows game downloads UMU-Proton (several hundred
  megabytes) into Steam's `compatibilitytools.d`, where umu keeps it.
- Builds the player has installed (GE-Proton, Proton-CachyOS) stay available
  to choose by name, per game or for new games.

## Alternatives

- **The newest build found.** No download, but unpredictable, and the
  "newest" by name isn't the most tested.
- **GE-Proton by default.** Wide game coverage and codecs, but a community
  build with more changes than umu's own.
