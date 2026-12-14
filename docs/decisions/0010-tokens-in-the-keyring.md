# 0010: Keep the Epic session in the system keyring

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If Skiff runs somewhere without a Secret Service or secret portal |
| Amended | 2026-12-01: every service's sign-in is kept this way, Steam's too (`skiffd/src/keyring.rs`); in the Flatpak, through the Secret portal ([0022](0022-flatpak.md)). Since Skiff became Flatpak-only, sessions kept in `epic.json` by earlier Skiffs are no longer moved ([0024](0024-folders-and-installs.md)) |

## Context

A signed-in Epic session is a refresh token that lasts for hours and buys new
access tokens: whoever holds it can use the account as the Epic launcher can.
Skiff first kept it in `epic.json`, readable only by the user (`0600`), as
Heroic and legendary keep theirs. That stops other users, but not other
programs running as the same user, and leaves it unencrypted on disk.

## Decision

The service keeps the session in the system keyring through the Secret Service
API (GNOME Keyring, KWallet), or the secret portal in a sandbox, using `oo7`
(pure Rust, its own Rust cryptography). The item is labelled "Skiff: Epic
Games sign-in". `epic.json` keeps only what a sync remembers (which owned items
aren't games). A session an earlier Skiff kept in `epic.json` is moved to the
keyring when the service starts.

If the keyring can't be used, the service doesn't fall back to a file: signing
in fails and says why.

`oo7` runs on its async-io runtime, matching the portal crate the window
already uses, and is driven from the service's blocking threads.

## Consequences

- The session is encrypted at rest and unlocked with the user's login, and the
  keyring's own tools show and remove it.
- Skiff needs a Secret Service on the desktop, which GNOME and KDE provide;
  without one, no service can be signed in to.
- Sign-ins don't move between a host install and the Flatpak: each keeps
  its own. (Skiff now runs only as its Flatpak.)
- Each change to the session (sign-in, a refresh every few hours, sign-out) is
  a D-Bus call to the keyring.

## Alternatives

- **A `0600` file, as before.** Simple, but readable by any program running as
  the user.
- **Fall back to the file when there's no keyring.** Would quietly undo this
  decision on the systems where it matters least to notice.
- **`keyring-rs`.** Wraps `oo7`-like backends per platform; Skiff is Linux-only
  and `oo7` is what GNOME's own tools use.
