# 0001: Pure Rust, with recorded exceptions

| Status | Accepted |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | Never as a goal; each exception has its own revisit condition |

## Context

Aera showed that a GPUI application can build with no C or C++ and link only
the system C library. That makes builds reproducible with only `rustup` and a
linker, keeps memory safety arguments in one language, and avoids system
development headers. A game launcher needs more than a file manager:
networking, TLS, compression, hashing, persistent storage and running Windows
games.

## Decision

Skiff's build compiles no C or C++, and the code Skiff ships is Rust, as far as
that can be done safely. Where it can't, the exception is the smallest one that
works, it is confined to the crate that needs it, and it gets a decision record.

Pure-Rust choices so far: `rustls` for TLS, `serde` and `postcard` for the
protocol, tokio for the service's async runtime, GPUI as patched in
[0003](0003-shared-gpui-fork.md) (since become Skaera).

## Consequences

- Each new dependency is checked for build scripts that compile C
  (`cc`, `cmake`, `bindgen`); [engineering.md](../engineering.md#pure-rust) has
  the check and the list of exceptions.
- Some features cost more: Epic's download protocol is written in Rust instead
  of wrapping legendary.
- Exceptions so far: [0002](0002-tls-rustls-ring.md) (ring),
  [0005](0005-umu-launcher.md) (umu-launcher, run but not built),
  [0017](0017-store-web-view.md) (Chromium, in a helper built on its own),
  [0022](0022-flatpak.md) (programs the Flatpak builds in) and
  [0023](0023-hidden-steam.md) (Valve's Steam client).
  [engineering.md](../engineering.md#pure-rust) keeps the list.

## Alternatives

- **Allow C freely.** Simpler in places, but loses what Aera gained, and C
  dependencies tend to multiply once one is in.
- **Forbid any exception.** Would mean an experimental cryptography provider
  holding Epic credentials; see [0002](0002-tls-rustls-ring.md).
