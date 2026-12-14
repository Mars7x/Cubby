# 0007: Read the accent colour from the portal

| Status | Accepted |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | If GPUI starts reporting the desktop's accent colour, or whether it plays animations |
| Amended | 2026-12-01: the animations setting too |

## Context

Skiff's design keeps one accent colour, the desktop's, for Play, switches that
are on, and progress ([design.md](../design.md)). On Linux the desktop
publishes it through the XDG Settings portal, as
`org.freedesktop.appearance accent-color`.

GPUI already reads the same portal for the colour scheme and reports it as
`Window::appearance`, which Skiff follows. It doesn't read the accent.

## Decision

The window reads the accent itself in `crates/skiff/src/appearance.rs` (since gone; see below), through
`ashpd`, the portal crate GPUI already depends on (same version, same
features). At startup it waits at most half a second for the portal, so a slow
or missing one never delays the window. After that it follows changes and
repaints. Without a portal, or when the desktop has no accent, it uses GNOME's
blue. Aera does the same.

Since then this has moved into Skaera's widgets, shared with Aera
(`skaera::widgets::Desktop`, `skaera::widgets::desktop`); Skiff reads it
before its first frame and hands it to `skaera::widgets::init`.

It reads `org.gnome.desktop.interface enable-animations` the same way, in the
same half-second wait, and follows changes: with it off, the window's motion
happens at once (`App::set_animations_enabled`, the GPUI fork's switch, which
`view/motion.rs` and the fork's own scroll settle and shadow read). It's the
key GTK itself reads; no new Flatpak permission is needed. If Aera wants it
too, the read can move into the fork's portal code, beside the colour scheme.

## Consequences

- If GPUI starts reporting the accent, this module goes. The window uses
  `ashpd` for two other portals too: Background, in the Flatpak
  (`background.rs`), and Documents, for where a folder chosen in the file
  chooser lies on the host (`view/settings_page.rs`).
- No new crates in the build: `ashpd`, `zbus`, `futures-lite` and `async-io`
  were already there under GPUI.
- `Theme` keeps the accent as a value of its own, so a change of colour scheme
  keeps the accent, and a change of accent keeps the scheme.

## Alternatives

- **A fixed accent.** Simplest, but Skiff would clash with a desktop set to any
  colour but blue, and Aera, next to it, follows the desktop.
- **Calling `gsettings`.** GNOME-only, a process per read, and no change
  notifications.
