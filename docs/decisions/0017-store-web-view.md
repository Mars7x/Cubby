# 0017: The store as Epic's site, in Chromium (CEF)

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If GPUI gains a web view of its own, or a Rust engine (Servo) runs Epic's store and sign-in reliably |
| Amended | 2026-12-01: any service's shop, Steam's too ([0018](0018-game-services.md), [0021](0021-steam.md)); built into the Flatpak and sandboxed there through zypak ([0022](0022-flatpak.md)) |

## Context

The Store place should show Epic's own store site inside Skiff's window,
signed in, trimmed of Epic's own header and footer, with Skiff's bar above
it (options BB, BC). That needs a browser engine, and none is Rust that runs
Epic's site well, so it's an exception to [0001](0001-pure-rust.md).

The engine must draw into a window Skiff draws itself (GPUI over Wayland),
and a browser signed in to the user's Epic account must get security fixes
quickly. Candidates, checked on 2026-11-29:

- **WPE WebKit** is made for embedding and is light, but no distribution
  Skiff runs on packages it: Fedora 43 to rawhide don't, nor does Ubuntu
  24.04. Skiff would have to build it and ship every WebKit security fix
  itself.
- **WebKitGTK** is packaged everywhere and kept up to date by the system,
  but draws only into GTK windows: the store would be a separate window.
- **Servo** is Rust, but heavy sites such as Epic's store, and the checks
  on Epic's sign-in, often break in it.
- **Chromium Embedded Framework (CEF)** is what Epic's own launcher, Steam
  and GOG Galaxy embed, so Epic's site is built and tested for it. It can
  draw off screen into GPU buffers (DMA-BUF on Linux) for a host to show,
  and prebuilt releases follow Chrome's stable channel. Tauri's `cef`
  crate binds it (158.0.0, 27 November 2026, released most weeks).

## Decision

The store runs in CEF:

- **In a helper process of its own** (`skiff-web`), so Chromium's C++ stays
  out of the window's process and a crashed page doesn't take Skiff with
  it. It draws off screen; each frame reaches the window as a DMA-BUF over
  a Unix socket, and the window sends back input, sizes and navigation.
- **The window shows the frames straight from the GPU.** Chromium draws on
  the GPU (headless, with shared textures) and hands each frame over as a
  dma-buf; the helper sends its descriptor with the message (SCM_RIGHTS)
  and the window draws it with the GPUI fork's `Window::paint_dma_buf`
  ([0003](0003-shared-gpui-fork.md)), which imports each of Chromium's few
  buffers once and samples it: no copies. Like everything else drawn, a
  frame clips to its mask's rounded corners, so the window's corner stays
  round over the page. Pixels over the socket (each
  changed rectangle, in bands of at most 8 MB, patched into the window's
  copy and drawn as an image) remain the fallback (`SKIFF_WEB_SOFTWARE`):
  at a large window, the copies made scrolling lag.
  Chromium runs on X11 (`--ozone-platform=x11`): on Wayland it ignores the
  view's scale, and a page on a 2x screen came at 1x (2026-12-22).
- **At the display's refresh rate.** The window sends the refresh rate
  of the display it's on, as the compositor gives it through Skaera
  (`Window::refresh_rate`), whenever it changes (`FrameRate`); the helper
  sets Chromium's off-screen frame rate to it (30 to 240; 60 until told). The helper's loop sleeps until
  Chromium asks to be pumped (`on_schedule_message_pump_work`), a frame
  passes, or the window sends something, which it takes at once, instead
  of a fixed 8 ms tick. At 60 a 175 Hz display showed each of Chromium's
  frames about three times, and scrolling looked low; measured on a
  headless output, Chromium and the window now both draw a frame each
  refresh.
- **Built into the Flatpak** (`/app/cef`), at the release the `cef` crate
  pins. Skiff moves the pin with each Chrome security release. (It was
  downloaded on first use outside the Flatpak until Skiff became
  Flatpak-only.)
- **Closed when out of use.** Chromium holds about 600 MB with the store
  open, so its browser closes 10 seconds after the store is left. Coming
  back within that finds it as it was. Reopening is quick:
  - **Cold start:** Chromium starts in about 0.2 s. Its browser starts when
    the pointer comes over the store's place, so it's usually ready by the
    click.
  - **No sign-in detour:** once this browser has signed in as the account
    (noted in `signed-in-epic` beside its cookies), its cookies keep it
    signed in while its session lasts: 8 hours for Epic, whose exchange
    sign-in sets no "remember me", 12 for Steam (`sign_in_hours`). Within
    that it goes straight to the store, at the page it was on, without the
    exchange page's redirect. On the test screen
    the loaded store came in 0.83 s rather than 1.6 s.
- **Signed in from Skiff's session**: the first page is Epic's exchange
  address with a one-time code from the service (`WebSignIn`), as Epic's
  launcher signs in its store pages; Epic sets the site's cookies and lands
  on the store signed in. The helper keeps its cookies
  (`cache/skiff/web` in the app's folder, decision 0024), one profile at a
  time.
- **Kept to Epic's store**: a script run on each load hides Epic's own
  header (`egs-navigation`) and footer (`egs-footer`), and Chromium's
  scrollbar; it reports the page's scrolling to the helper, so Skiff draws
  its own scrollbar over the page and drags it. The report goes through a
  function the helper's renderer gives the main frame's page, read-only and
  taking a token only the helper's script has, as a CEF process message:
  neither the page's scripts nor its frames can move Skiff's scrollbar.
- **Popups, keys, the clipboard and input methods passed through**: a
  `<select>`'s list is drawn apart by Chromium off screen, and the window
  draws it over the page (moved inside the view where it would stick out);
  keys go with their Windows codes and the keycodes the compositor sent,
  as CEF's `cefclient` sends them; Chromium off screen has no clipboard of the
  desktop's, so copying sends the page's selection to the window, and
  pasting types the desktop's text in; an input method's composing goes to
  Chromium's (`ImeSetComposition`, `ImeCommitText`).
- **Closed with its cookies written**: on quitting, the helper waits for
  Chromium to say the browser closed, and for its cookie store to be
  written, before shutting it down (each wait capped, within the window's
  3 seconds).
  Links leaving Epic's sites open in the user's browser. Chromium off
  screen has no desktop theme for its selection colour, so the same style
  sheet gives selected text a teal of Skiff's where the page sets none.
- **Signing in to Epic happens here** ([0006](0006-epic-sign-in.md)):
  Sign in opens Epic's sign-in page in the store's place, in place of the
  store's first page. When the main frame loads the page the sign-in ends
  on (the shop's `sign_in_answer`), the helper reads its text through
  Chromium (`Frame::GetText`) and sends it to the window, which signs in
  with it; the store then goes on to its first page, signed in by the same
  sign-in.
- **Epic's launcher links** (`com.epicgames.launcher://apps/…?action=…`,
  what Get, Install and Play ask of Epic's launcher) come to the window,
  which opens the game's install dialog, or plays it; a game just claimed is
  fetched into the library first. The page is told it lost focus, as the
  launcher coming forward would, so it doesn't say "Didn't work?".
- **A game the user owns** gets the bar from option BC (Play, Open its
  page), matched by its store page address.

## Consequences

- Chromium is big: CEF 158's minimal Linux release is a 340 MB download and
  1.6 GB unpacked (`libcef.so` alone is 1.5 GB). Skiff owns the engine's
  updates: each Chrome security release needs a Skiff release moving the
  pin.
- The helper is built on its own (`cargo build -p skiff-web --features
  engine`, which downloads CEF and compiles its C++ wrapper with CMake); a
  plain `cargo build` builds Skiff without it. `SKIFF_CEF` points Skiff at
  another Chromium folder.
- The GPUI fork gains external textures, which Aera may use too.
- Done: `skiff-web` with CEF off screen; the frame and input channel
  (`skiff-web`'s library); the store place, with Back, Forward and Reload;
  sign-in; the download; the trimming and Skiff's scrollbar; the BC bar;
  GPU frames through the fork; launcher links.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| The stores trimmed by selector and script: headers, footers, scrollbars, looping videos | `skiff-web/src/bin/skiff-web.rs` (`TRIM`), each service's `Shop` | Never: the stores have no embedded mode |
| Epic's store kept from saying "Didn't work?" after a launcher link | `skiffd/src/services/epic/service.rs` (`HANDED_OFF`) | Epic's store learns of launchers other than its own |
| Skiff's scrollbar drags the page by wheel events | `skiff/src/web.rs` | Setting the page's scroll doesn't wait on its busy main thread |
| A dropdown that would stick out is moved inside the view | `skiff-web` (`Popup`) | Never: CEF's own sample does the same |
| Paste arrives as typing; the page's own clipboard writes don't reach the desktop | `skiff-web` (copy and paste) | Chromium drawn off screen has a clipboard on Wayland |

## Alternatives

- **WPE WebKit, built and shipped by Skiff.** Lighter, but every WebKit
  security fix would be Skiff's to build and ship, with no distribution
  doing it alongside.
- **WebKitGTK in a separate window.** Kept up to date by the system, but
  not inside Skiff, which is what was asked for.
- **A link to the site in the user's browser.** Drawn (option AX) and
  declined.
