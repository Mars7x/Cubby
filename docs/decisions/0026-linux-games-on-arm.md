# 0026: x86 Linux games on ARM

**Status:** accepted (2026-12-22)

## Context

- Nearly every Linux game is made for x86. An ARM computer can't run one by
  itself.
- Valve's Steam client on ARM runs them with FEX, which it delivers as a
  Steam tool (app 3127680). On SteamOS it runs them in the Steam Linux
  Runtime, with an x86 Mesa that SteamOS brings
  (`/usr/share/guestos/fex-mesa`). Other systems have none.
- FEX comes with stand-ins for Vulkan, OpenGL, EGL, Wayland, DRM and ALSA
  that hand a game's calls to this computer's own libraries.

## Decision

- An x86 Linux game is started as `FEX GAME`, with nothing between.
  - Its x86 system is Steam Linux Runtime 4.0 (app 4183110). FEX's stand-ins
    need glibc 2.34; the older runtime (sniper) has 2.31.
  - All the stand-ins are on, so graphics run on the native driver and only
    the game's own code is translated.
- Skiff installs both from Steam into `tools/steam/`, the first time a game
  needs them (`steam/tools.rs`, `steam/x86_linux.rs`). They need a Steam
  account signed in, for Epic's and added games too.
- Steam delivers the runtime packed. Skiff lays it out as a system
  (`skiff_steam::runtime`), with hard links, so it takes no more room.
- What's translated is told from the program itself (its ELF header). A
  script runs as it is if the game has any ARM program, else translated: it
  then finds an x86 computer, and picks accordingly.
- A game's own ARM build is installed instead where Steam has one
  (`oscpu` `arm64` on its depots). On x86 those depots are left out; before,
  they came down too.

## Measured (Snapdragon X, Turnip 26.2.8)

- An x86 `bash` starts in 0.2 s, 64-bit and 32-bit programs run.
- Vulkan and OpenGL test programs draw on the Adreno's own driver.

## Not done

- 32-bit games that use Vulkan: FEX has no 32-bit stand-in for it. 32-bit
  OpenGL has one.
- A Windows game's ARM build isn't chosen; not tried.

## Turned down

- **The container Steam uses.** It wants an x86 Mesa, which would have to be
  brought along and kept up to date, and starts more programs under
  translation.
