# 0004: A background service and a socket protocol

| Status | Accepted |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | If Skiff ever targets a system without Unix sockets |
| Amended | 2026-12-01: in the Flatpak the window starts the service and the socket moves ([0022](0022-flatpak.md)); an older service makes way when asked; no command-line client yet. 2026-12-02: the service exits after five minutes with nothing to do (`Service::idle`; [engineering.md](../engineering.md#processes)) |

## Context

Downloads must keep going after the window closes. Playtime should be counted
for games started from the window even if the window is then closed. The
interface should be separate from everything else, so that a second frontend
(a command line, later perhaps a controller-first view) needs no changes
elsewhere.

## Decision

The library, downloads, installs, accounts and game processes live in a
service, `skiffd`. The window starts it, and talks to it over a Unix socket
at `$XDG_RUNTIME_DIR/app/io.github.Mars7x.Skiff/skiffd.sock` ([0022](0022-flatpak.md):
Skiff runs only as its Flatpak; the systemd user unit it first ran as is
gone). Any other client, such as a command line, would use the same socket
and protocol.

The protocol (`skiff-proto`) is a sequence of frames, each a four-byte
little-endian length followed by a `postcard`-encoded message. A client sends
`Hello` with its protocol version first; requests carry an identifier the reply
echoes; after `Subscribe`, the service pushes events. The crate is sans-I/O: it
encodes and decodes bytes, and each side drives its own socket.

## Consequences

- Closing the window stops nothing. The service keeps running until it is
  stopped; it doesn't yet exit when idle (since 2026-12-02 it does, after
  five minutes with nothing to do). The window starts it when needed.
- The window holds a copy of state, kept current by events. Events carry whole
  values (a whole `Game`), so the copy is replaced, never patched.
- `postcard` isn't self-describing: any change to a message or to the
  `skiff-core` types inside one bumps `PROTOCOL_VERSION`. The window and service
  are installed together, so a mismatch only means an old service is still
  running; the window replaces it. A service refuses a `Hello` of another
  version and makes way for the window's own, unless a game is running or
  starting. A service newer than the window is left alone,
  and the window says so. A game still running keeps running
  (its playtime and saves from that session aren't recorded); a download
  resumes in the new service.
- The socket lives in the user's runtime folder, which only they can open.
  Skiff never falls back to `/tmp`.
- Frames over 16 MiB are refused before they're buffered.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| The window and the service agree on versions by words, the one message every version must read alike; made and read in one place | `skiff-proto/src/lib.rs` (`version_refusal`, `read_version_refusal`) | Never: frames carry no field names, so this message can't gain fields older Skiffs read |
| Waiting for the service to start or stop by trying its socket every 50 ms | `skiff/src/client.rs` | The service can be waited on (socket activation) |

## Alternatives

- **One process.** Simplest, but downloads would stop with the window, or the
  window would have to hide instead of closing.
- **D-Bus through `zbus`.** Pure Rust, and Aera already uses it, but it ties the
  core protocol to Linux desktops, adds a message bus between two programs that
  only talk to each other, and its type system fits Rust enums less well.
- **JSON instead of postcard.** Readable with `socat`, but several times larger
  and slower for frequent progress events.
