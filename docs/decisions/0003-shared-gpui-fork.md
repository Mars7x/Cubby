# 0003: Skaera, one UI toolkit shared with Aera

| Status | Accepted, amended 2026-12-06, 2026-12-07 and 2026-12-08 |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | If Skiff or Aera needs a platform other than Linux Wayland |

## Context

GPUI 0.2.2 on crates.io doesn't meet Skiff's needs as published:

- It isn't pure Rust: it uses FreeType and fontconfig through `font-kit`,
  `libxkbcommon` for the keyboard, and an HTTP client that brings in `ring`.
- On Wayland it lacks native popup menus (`xdg_popup`), file drag and drop,
  reliable clipboard transfers, client-side window moves and startup
  activation.

Aera already carries a patch (about 7,300 lines) that fixes all of this, plus a
backport of GPUI's AccessKit screen-reader support, against GPUI and two of its
dependencies (`blade-graphics`, `kbvm`). GPUI's README tells users to depend on
it from Zed's repository; there is no standalone release yet, and community
forks fill the gap.

## Decision

Move Aera's patched GPUI, `blade-graphics` and `kbvm` into one repository of
their own. Each change is its own commit on top of the pristine upstream
sources, so the fork reads as a list of features, not one diff. Aera and Skiff
both take it through `[patch.crates-io]`: for now as a path (`../gpui-fork`,
beside this repository), and as a pinned commit once the fork is hosted.

When Zed publishes GPUI in its own repository, the fork is rebased onto it, and
each commit that upstream now covers is dropped.

**Amended 2026-12-06: the fork is its own project.** It no longer follows
Zed's GPUI and nothing is offered upstream. It's trimmed to what Skiff and
Aera use:
- **Linux Wayland only.** The macOS, Windows and X11 platforms, screen
  capture and Metal are gone, with every condition for them; the headless
  client and the test platform stay.
- **Zed's helper crates** that GPUI pulled from crates.io (`collections`,
  `refineable`, `sum_tree`, `util` and the rest) are in the fork's own
  `crates/`, trimmed to what it uses.
- **Examples:** only the fork's own (backdrop blur, window shadow, the text
  field).
- Skiff and Aera take it as a plain path dependency, not through
  `[patch.crates-io]`.

**Amended 2026-12-07: the fork is Skaera.** The folder is `../skaera` and the
repository Mars7x/skaera. GPUI's crate is `skaera-core`, its macros
`skaera-macros`, and the shared widgets `skaera-widgets`; apps depend on one
crate, `skaera` (`skaera = { path = "../skaera/crates/skaera" }`), which
has the core at `skaera::...` and the widgets at `skaera::widgets::...`.
Its environment variables and clipboard metadata carry a `SKAERA_` or
`skaera:` prefix (`SKAERA_NO_A11Y`, `SKAERA_SHM_FRAMES`, and so on).
Since then, fewer and clearer crates: Zed's helpers (`collections`,
`refineable`, `sum_tree`, `util`) are modules of `skaera-core`, and
`derive_refineable` is in `skaera-macros`. Third-party code is in `vendor/`
(`blade-graphics`, without its GLES backend; `blade-util`; `blade-macros`;
`kbvm`), each with a `PATCHES.md` of our changes. The text field is
`skaera::widgets::TextInput`, and the examples are one package,
`skaera-examples`, in `examples/`.

**Amended 2026-12-08: the name is spelled Skaera.** It was first spelled
Skaero, a typo; the folder, crates, `SKAERA_` variables and `skaera:`
metadata above are the corrected names.

## Consequences

- One copy of the patches to maintain, review and rebase, instead of two that
  drift.
- Skiff uses Skaera's public API. Features only Skaera has are listed with
  their commits in [workarounds.md](../workarounds.md), so they're easy to
  find at the next rebase. Skiff's code marks a few of them; not all.
- Motion (2026-12-01) added to the fork only what Skiff can't do through
  its public API: an app-wide animations switch, public element opacity,
  inert drawing (`Window::with_inert`, for a dialog fading out) and image
  fade-in. Not added: a paint-offset style (Skiff's `motion::Layer` moves its
  child in prepaint) and a layer that fades as a whole (an offscreen target
  per layer in `platform/blade`, at odds with backdrop blur; per-primitive
  opacity shows overlaps through each other only for the moment a fade
  lasts).
- Notifications (2026-12-02) added `Window::activate_window_with_token`: a
  window already open comes forward with an activation token another
  program handed over (the notification portal's, when one is pressed),
  which Mutter honours where it refuses a window's own request. GPUI had used a
  handed-over token only at startup (`XDG_ACTIVATION_TOKEN`).
- Skaera loads images from files only, so Skiff's service caches
  artwork on disk ([engineering.md](../engineering.md#rules-at-the-boundaries)).

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Drawing on a timer while Mutter withholds frame callbacks | fork `08a6943` | Mutter sends frame callbacks to a window it shows |
| No grab for a popup opened by touch, as Mutter crashes granting one | fork `ee0c433` | Mutter grants it without crashing |
| A header's double click counted only after a click there that didn't move the window | `skaera/crates/skaera-widgets/src/window.rs` (`drag_area`) | Skaera doesn't count a click after a window move toward a double click |
| The window starts itself again, with the Vulkan drivers this computer's GPUs need and two memory arenas: setting them in-process would take `unsafe` | `skiff/src/main.rs` (`lighter`) | Skaera's renderer picks the GPU itself, and glibc's arenas can be limited without `unsafe` |

## Alternatives

- **Keep following Zed's GPUI**, rebasing onto each release: most of what
  comes is for Zed's editor and its other platforms, and every rebase has to
  carry the fork's Wayland work across code Skiff doesn't run.

- **Upstream GPUI from Zed's repository.** Loses the pure-Rust build and the
  native Wayland behaviour Aera's design depends on.
- **A second vendored copy inside Skiff.** The quickest start, but the two
  copies would diverge, and every fix would be made twice.
- **A community fork (GPUI-CE and others).** Useful to watch, but none carries
  these patches, and following one adds a second upstream.
