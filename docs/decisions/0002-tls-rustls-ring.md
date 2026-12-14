# 0002: TLS through rustls with ring

| Status | Accepted |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | When a pure-Rust rustls crypto provider has a stable release and no open advisories |

## Context

Every connection to Epic is HTTPS, and the service holds the user's Epic
tokens. `rustls` is pure Rust, but it needs a cryptography provider. As of
November 2026:

- `aws-lc-rs`, rustls's recommended provider, wraps AWS-LC, which is C.
- `ring` is mostly Rust, but its core primitives are C and assembly.
- `rustls-rustcrypto`, the pure-Rust provider, has only alpha releases (latest
  0.0.2-alpha), is described as experimental, and builds on a version of its
  curve library with a published timing-leak advisory.

## Decision

Use `rustls` with `ring` as its provider. This is the only C that
`cargo build --workspace` compiles; the other exceptions are built apart
([engineering.md](../engineering.md#pure-rust)). The provider is chosen in one place in the service, so replacing it
is a one-line change.

## Consequences

- Building the service needs a C compiler (`cc`), which the system linker
  package already provides on Fedora, Debian and Arch.
- Only `skiffd` and the crates it uses for networking link `ring`. The window
  never does ([engineering.md](../engineering.md#rules-at-the-boundaries)).
- `ring` is small, widely audited and used by most of the Rust ecosystem's TLS.

## Alternatives

- **`rustls-rustcrypto`.** Pure, but alpha, and a timing leak in the code that
  protects account tokens isn't an acceptable trade.
- **`aws-lc-rs`.** Larger C codebase, and needs `cmake` for some targets.
- **The system's OpenSSL through `native-tls`.** C, linked at runtime, and
  behaves differently by distribution.
