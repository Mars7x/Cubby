# 0019: In-game overlays: launch options first, notifications for toasts

| Status | Deferred (2026-11-29): no work until a compositor protocol or a clear need makes it worth it |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If GNOME gains a way to draw over fullscreen games, or a Skiff overlay of its own becomes worth building |
| Since | MangoHud ("Frame rate overlay", optionally starting hidden) and Gamescope are per-game switches under While playing; DXVK's HUD, the Epic overlay, vkBasalt and the "While you played" list aren't built |

## Context

"Overlay" covers three different things:

- **A store's own overlay**, drawn inside the game.
  - Epic's EOS overlay shows friends, invites, achievement toasts, and some
    sign-in and purchase prompts. It is Chromium, loaded by the EOS SDK.
  - Steam's overlay is a preloaded library (`gameoverlayrenderer.so`) plus a
    Vulkan layer.
- **A performance HUD.**
  - MangoHud: a Vulkan layer turned on by `MANGOHUD=1`; OpenGL games need
    its wrapper.
  - DXVK's HUD (`DXVK_HUD`), built into DXVK, with nothing injected.
  - gamescope's `--mangoapp`.
- **A launcher's own toasts:** achievements, friends online, invites.

Each has its own limits:

- **No window can float over a fullscreen game on GNOME.** Wayland doesn't
  let a client keep itself on top, and Mutter has no layer-shell. Only
  something inside the game (a Vulkan layer, or a preloaded library) or a
  nested compositor (gamescope) can draw there.
- **Notifications wait while a game is fullscreen.** GNOME shows only urgent
  ones then and holds the rest. This rule comes from older sources and needs
  checking on current GNOME.
- **EOS overlay.** Most games run without it, but joining friends and some
  prompts go through it.
  - Legendary and Heroic enable it per prefix: they write
    `HKCU\Software\Epic Games\EOS\OverlayPath` into the prefix's registry.
  - That has to be redone when the prefix or the Proton version changes.
  - It breaks across Proton releases now and then.
- **Steam's overlay.** It appears only in games the Steam client starts.
  Steamworks games need Steam running anyway.
- **Anti-cheat.** Injected layers and preloads are code inside the game. No
  vendor policy was found; Valve has banned for one injected library (AMD
  Anti-Lag+ in CS2).

Research was done on 2026-11-29. Not verified:

- the Vulkan layer paths inside umu's container;
- which EOS prompts need the overlay;
- gamescope's overlay protocol.

## Decision

Overlays are launch options, per game, off by default. They live in the
game's Compatibility settings beside Proton's, and each says what it
injects.

1. **Performance HUD:** off, MangoHud, or DXVK's HUD. MangoHud is offered
   only when it is installed. A game with anti-cheat says injected HUDs may
   be refused.
2. **Store overlay:** a capability of the game's service ([0018](0018-game-services.md)).
   - **Epic:** "Epic overlay". Skiff installs it once into its data folder
     and writes `OverlayPath` into the prefix at every launch, so a new
     prefix or Proton version doesn't lose it.
   - **Steam:** Skiff doesn't imitate Steam's overlay. The games Skiff
     installs run beside a hidden Steam client but aren't started by it
     ([0023](0023-hidden-steam.md)), so Steam's overlay doesn't show.
3. **Optional tools:** "Run in gamescope" (which takes over the HUD as
   `--mangoapp`) and vkBasalt, each when installed.
4. **Toasts are notifications** (the notification portal), not an overlay.
   - They come from the daemon: an achievement, a friend coming online, an
     invite.
   - What arrives during play is also listed when Skiff is next shown ("While
     you played"), since GNOME may have held it.
5. **No Skiff overlay inside games for now.** A Vulkan layer of Skiff's own
   could draw toasts and friends in the game. It would need input capture,
   per-API hooks and HDR handling, and it raises anti-cheat risk. That is a
   decision of its own, if ever.

## Consequences

- **Cost:** most of this is environment variables and arguments at launch
  (`skiff-runner`) plus a settings section. The EOS overlay adds a download
  and a registry write.
- **Fullscreen:** toasts may not show over a fullscreen game on GNOME; the
  "While you played" list covers that.
- **Steam:** the overlay depends on the Steam client starting the game.
