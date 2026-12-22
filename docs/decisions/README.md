# Decision records

One page per significant or non-obvious choice: what was decided, why, and what
it costs. Every exception to pure Rust and every use of something Skaera doesn't
provide has one, and code that depends on it links it in a comment.

A record is never rewritten to say something different. If a decision changes,
a new record replaces it, and the old one's status says "Replaced by NNNN". A
record kept up to date with smaller changes says so in an "Amended" row.

## Records

| Number | Decision | Status |
| --- | --- | --- |
| [0001](0001-pure-rust.md) | Pure Rust, with recorded exceptions | Accepted |
| [0002](0002-tls-rustls-ring.md) | TLS through rustls with ring | Accepted |
| [0003](0003-shared-gpui-fork.md) | Skaera, one UI toolkit shared with Aera | Accepted |
| [0004](0004-daemon-and-ipc.md) | A background service and a socket protocol | Accepted |
| [0005](0005-umu-launcher.md) | Run Proton through umu-launcher | Accepted |
| [0006](0006-epic-sign-in.md) | Sign in to Epic in the browser | Accepted |
| [0007](0007-accent-from-the-portal.md) | Read the accent colour from the portal | Accepted |
| [0008](0008-text-input.md) | A text field built on GPUI's input handling | Accepted |
| [0009](0009-http-client.md) | Blocking HTTPS through ureq | Accepted |
| [0010](0010-tokens-in-the-keyring.md) | Keep the Epic session in the system keyring | Accepted |
| [0011](0011-umu-proton-by-default.md) | UMU-Proton by default | Superseded by 0025 |
| [0012](0012-cloud-saves.md) | Cloud saves | Accepted |
| [0013](0013-add-ons.md) | Add-ons: optional parts and DLC | Accepted |
| [0014](0014-achievements.md) | Achievements | Accepted |
| [0015](0015-stopping-games.md) | Stopping a game | Accepted |
| [0016](0016-friends.md) | Friends from Epic's services | Accepted |
| [0017](0017-store-web-view.md) | The store as Epic's site, in Chromium (CEF) | Accepted |
| [0018](0018-game-services.md) | Game services behind one boundary | Accepted |
| [0019](0019-in-game-overlays.md) | In-game overlays: launch options first, notifications for toasts | Deferred |
| [0020](0020-save-locations-from-ludusavi.md) | Save locations from Ludusavi's list | Accepted |
| [0021](0021-steam.md) | Steam, through Skiff's own client | Accepted (phases 1 to 5); starting games amended by 0023 |
| [0022](0022-flatpak.md) | Ship as a sandboxed Flatpak, with as few permissions as possible | Accepted |
| [0023](0023-hidden-steam.md) | Steam games beside a hidden Steam client | Accepted |
| [0024](0024-folders-and-installs.md) | Standard folders, and installs that can't break a game | Accepted |
| [0025](0025-wayland-and-app-grid.md) | Games on Wayland, each with its own launcher | Accepted |
| [0026](0026-linux-games-on-arm.md) | x86 Linux games on ARM | Accepted |

## Template

Copy this into `NNNN-short-name.md`, with the next free number.

```markdown
# NNNN: The decision, as a short statement

| Status | Proposed, Accepted, Deferred, or Replaced by NNNN |
| --- | --- |
| Date | YYYY-MM-DD |
| Revisit | The event that should reopen this, if any |
| Amended | YYYY-MM-DD: what changed, if anything did |

## Context

What forced a choice. Facts, with sources where they came from outside.

## Decision

What Skiff does, in a few sentences.

## Consequences

What this costs and what it makes easier. Include the code it touches.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| What the code does that it shouldn't need to | The file, and the function | The condition that ends it |

## Alternatives

Each option not taken, and why not.
```
