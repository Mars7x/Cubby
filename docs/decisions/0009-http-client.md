# 0009: Blocking HTTPS through ureq

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | When downloads need many connections at once (`skiff-install`), if threads stop being enough |

## Context

The service talks to Epic over HTTPS: signing in, refreshing tokens, the
library, the catalogue, and pictures. Rust's HTTP clients either bring their
own async stack (`reqwest` on `hyper`, which also defaults to the C-based
`aws-lc-rs` in recent versions) or are small and blocking (`ureq`). The service
already runs requests on tokio's blocking pool ([0004](0004-daemon-and-ipc.md)),
and a sync is a few hundred small requests.

## Decision

`skiff-epic` uses `ureq` 3, blocking, with rustls on ring
([0002](0002-tls-rustls-ring.md)) and Mozilla's root certificates
(`webpki-roots`), and gzip through `flate2` on `miniz_oxide` (Rust). Requests
run on the service's blocking threads; a sync spreads catalogue and picture
requests over eight threads.

## Consequences

- No second async stack in the service, and no C beyond ring.
- The other crates that reach the network (`skiff-steam`, `skiff-runner`,
  `skiffd`) use `ureq` the same way.
- Trust follows Mozilla's list as compiled in, not the system's store; a new
  Skiff release picks up changes to it.
- Each request holds a thread while it waits. Fine for a library sync; the
  download engine may want more connections than threads, which is the revisit
  condition.

## Alternatives

- **`reqwest`.** Async and widely used, but brings `hyper` and its stack, and
  needs care to stay off `aws-lc-rs`.
- **`hyper` directly.** More code for the same requests.
- **The system's trust store (`rustls-platform-verifier`).** Follows the
  system, but reads it through platform code that differs by distribution;
  Mozilla's list is what most of the system stores are built from anyway.
