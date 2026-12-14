# Workarounds

Every place Skiff works around something it can't fix where it should be
fixed, or guesses where it can't know. Each entry says why, how far a wrong
guess goes, what would really fix it, and what to do. Audited 2026-12-05
across the window, the store helper, the daemon, the runner, both stores,
the Flatpak manifest and Skaera.

**What to do**, in the last column:
- **Fix**: a real fix is in Skiff's hands today.
- **Check, then fix**: suspected from the code; confirm on a real build first.
- **Upstream**: waits on someone else; the column names who and what.
- **Keep**: no better way exists; the entry stays, marked in the code.

Paths are under `crates/` unless they say otherwise.

## Fix

Nothing left that Skiff can fix itself.

## Fixed on 2026-12-05

Each was replaced by the real fix, or, where one part can't be fixed yet,
narrowed to that part, which stays below with its reason.

- **Signing in to Epic** happens on Epic's page in the store's own
  Chromium, whose answer page the helper reads; no code is copied or read
  from the clipboard (decisions 0006, 0017).
- **A game's start** is spotted only among its own launch's processes, by
  its own program's name, so a launch template no longer hides it
  (`runners.rs`, `running_game_program`).
- **The store's dropdowns** are drawn, as a second layer over the page
  (`skiff-web`: `on_popup_show`, `on_popup_size`; `web.rs`).
- **Keys reach the store in full**, with input methods (`skiff-web/src/keys.rs`;
  `WebView` as an input handler, its composing sent as `ToWeb::Compose` and
  `ToWeb::Commit`).
- **Copy, cut and paste** in the store reach the desktop's clipboard,
  through the window.
- **The store's scroll position** comes by a CEF process message from a
  function the page can't replace, carrying a token the page doesn't know;
  the console channel and the unused `ScrollTo` are gone.
- **Chromium closes cleanly:** it waits for the browser to close and its
  cookies to be written, at most 2.5 seconds.
- **The store is backed by the open shop's own colour.**
- **Steam's client's sign-in** is read from its registry
  (`ActiveProcess/ActiveUser`), the log only where the registry can't say.
- **Blocking on Steam** goes over Skiff's own Steam connection
  (`ClientSetIgnoreFriend`), not Steam Community's web page.
- **The Proton Steam names for a game** comes from Steam's own list (app
  891390), names compared only if the list can't be had.
- **Waiting for Steam's client to upload saves** asks Steam Cloud whether
  the game's change number has moved, the log only for when there was
  nothing to send.
- **Fossilize** is only the one built into Skiff.
- **Linux games' programs** are made runnable when their files change, not
  at every start.
- **Epic games start in the desktop's language.**
- **Epic's chat** reads element text with an XML parser.
- **A launcher in the app grid** is looked up through the portal before it's
  removed, not told apart by an error's wording.
- **Steam's port** is named when another Steam is open.
- **The code for games handed to Steam's client to sync** is gone, as is
  handing them over (0023).

## Fixed on 2026-12-08

- **Skaera's background blur** comes from `wayland-protocols` 0.32's own
  bindings, not ones made from the protocol's XML.
- **The store's refresh rate** is the display's, as the compositor gives
  it (Skaera's `Window::refresh_rate`), not measured by timing 40 frames.
- **Wrapping rows** (a game page's column; then also the library's filter
  pills on a phone, since removed) are bounded by their parent's width in Skaera's layout, with no
  width of their own.
- **Hover is cleared when the pointer leaves the window** by Skaera itself,
  and the store's page hears the pointer leave its view (`MouseKind::Leave`),
  so a link under it unlights.
- **Keys reach the store from where they are on the keyboard**: the
  compositor's keycode, through Skaera's key events, not a US keyboard's.

## Check, then fix

| Workaround | Where | Suspected | Fix if so |
| --- | --- | --- | --- |
| Workshop items for other games run beside Steam's client | `skiffd/src/services/steam/workshop.rs` | Confirmed with Palworld: the client, asked by the game, knows nothing of Skiff's items. Palworld is told Skiff's folder in its own settings; games without such a setting still see none | Make the hidden client know the items: its `steamapps/workshop` with `appworkshop_APPID.acf`, and the game's install known to it |
| Cloud saves written into the hidden client's folder, dated as the cloud's | `skiffd/src/services/steam/saves.rs`: `bring_down_other_saves` | The client's own record of what it synced (`remotecache.vdf`) is left as it was; it may disagree and raise a conflict or upload an old copy | Update that record too, or show the conflict the client finds |

## Upstream

| Workaround | Where | Waits on |
| --- | --- | --- |
| The x11 permission, kept for Steam's client alone | the manifest | Valve: Steam's client on Wayland |
| The program that opens a game's window guessed from processor time | `skiffd/src/app_grid.rs`: `window_program` | Wine: a way to set a window's app id (it uses the program's name), or GNOME saying which program owns a window |
| Games' processes found by their environment, to stop them | `skiffd/src/runners.rs`: `launch_processes`, `marked` | Flatpak: `SpawnSignal` for processes started in sub-sandboxes, or a cgroup per launch. Meanwhile: don't match by prefix when the launch's mark is found |
| A game that hangs while closing is found by its Unreal log | `skiffd/src/closing.rs` | Wine: hanging at exit; or Wayland letting Skiff see a game's windows |
| Proton started as Steam starts it, without umu, beside the hidden client | `skiffd/src/launch.rs`: `beside_steam` | umu: letting a game reach a running Steam client |
| A plain-named link for install folders with other letters in their names | `skiffd/src/launch.rs`: `plain_named` | Proton: paths beyond ASCII |
| UMU-Proton 11.0-2e's game fixes turned off beside Steam | `skiff-runner/src/proton.rs`: `fixes_break_under_steam` | Nothing now: GE-Proton is the default; remove once no game is set to that build |
| umu's progress read from its output | `skiffd/src/launch.rs`: `step_in`, `handing_over` | umu: progress a program can read |
| Setting up Proton by making a prefix and throwing it away | `skiffd/src/runners.rs`: `run_setup` | umu: a command that only fetches |
| Signing Steam's client out by editing its files | `skiffd/src/services/steam/client.rs`: `forget_hidden_steam_sign_in` | Valve: a sign-out command |
| Sending your chosen Steam status again while the client shows another | `skiffd/src/services/steam/friends.rs`: `steam_keep_status` | Try `steam://friends/status/…` to the client first; if it works with its friends window off, this goes |
| A build's window naming told by a format string in its Wayland driver | `skiff-runner/src/proton.rs`: `names_windows_by_steam_app` | Proton saying how it names windows |
| Palworld told Skiff's Workshop folder in its own mod settings (`WorkshopRootDir`), as it asks the hidden Steam client, which knows none of Skiff's items | `skiffd/src/services/steam/workshop.rs`: `OWN_WORKSHOP_SETTING` | The hidden client knowing Skiff's Workshop items |
| Skaera: drawing on a timer while Mutter withholds frame callbacks (`08a6943`) | `../skaera` | Mutter |
| Skaera: no grab for a popup opened by touch, as Mutter crashes (`ee0c433`) | `../skaera` | Mutter: a bug to file |
| A header's double click counted only after a click there that didn't move the window | `skaera/crates/skaera-widgets/src/window.rs`: `drag_area` | Skaera: not counting a click after a window move toward a double click |

## Keep

These have no better way today. Each is marked in the code; the decisions
named hold the detail.

- **The stores trimmed to fit the window** (`skiff-web.rs`, `TRIM`; selectors in each service's `Shop`): headers and footers hidden by selector, looping videos paused, re-applied as pages settle. A site redesign breaks it quietly. Worth a check that each selector still finds something. (0017)
- **Epic's store kept from saying "Didn't work?"** after an Install or Play link (`HANDED_OFF`). (0017)
- **Skiff signs in to Epic as Epic's launcher**, with its public client id and its user agent, as every third-party client does. (0006)
- **Epic's achievements and profiles from its website's GraphQL**: no other source exists. (0014, 0016)
- **Steam's web sign-in cookie made by Skiff** from its own token. (0021)
- **Is another Steam open?** Skiff tries Steam's port 27036. The error should name the port. (0023)
- **Steam's anti-cheat runtimes installed whatever the anti-cheat list says**, as the list lags behind games: costs only a download.
- **Anti-cheat on Steam games read from the store page and the Deck report**: Steam's APIs don't say. Worth a test that fails when the page changes.
- **What starts a Steam game guessed** when its product info doesn't say (Unity, Unreal), and a one-time repair of launches an earlier Skiff got wrong (`repair_steam_launches`): date the repair.
- **Redistributable installers' exit codes read generously**, three tries each (`run_install_scripts`).
- **`pfx` linked back to the prefix**, so umu's layout and Proton's are one folder.
- **Linux games given the usual `~/.config` and the rest**, not the sandbox's, so saves land where Steam Cloud and Ludusavi look. (0024)
- **Polling with short sleeps** where nothing can be waited on: the service starting and stopping, the helper's socket.
- **Matching by title** for anti-cheat lists, save locations and pictures of imported games.
- **The window starts itself again to use less memory** (`skiff/src/main.rs`, `lighter`): setting the environment in the running process would take `unsafe`, which Skiff's window crate forbids; the restart sets it safely. Until Skaera's renderer picks the GPU itself and glibc's arenas can be limited safely.
- **The window and the service agree on versions by words** (`skiff_proto::version_refusal`): the one message every version must read alike, and frames carry no field names, so new fields couldn't be read by an older Skiff. Made and read in one place, so it can't drift.
- **Waiting for umu to finish updating**, checked twice a second: it ends as soon as umu does.
- **WoW64 through umu only**: beside Steam's client a game runs as Steam would start it.
- **A store dropdown that would stick out is moved inside the view**, as CEF's own sample does.
- **Paste in the store arrives as typing**: the page sees no `paste` event, and its own clipboard writes don't reach the desktop. Until Chromium drawn off screen has a clipboard on Wayland.
- **Steam's connection log, read where nothing else says**: a session replaced elsewhere, and the client reaching Steam.
- **Steam Cloud's change number counted as settled** when it stops moving for one ask, as the client sends a batch one file at a time.
- **Steam's protocol constants** (client version, protocol version, user agent).
- **The manifest's build tricks**: CEF's download record written by hand (update it with the CEF pin), `steamdeps` stubbed, `cmp` copied in, `chrome-sandbox` removed, the rpath to CEF, and the environment the runtime's extensions need (`PATH`, `LD_LIBRARY_PATH`, `TZ` unset). Recheck these when the runtime moves on from 26.08.

## In the decisions

Each decision that carries a workaround lists it in its own table, with
what would remove it: 0003, 0004, 0005, 0006, 0014, 0015, 0016, 0017, 0020,
0021, 0022, 0023, 0024 and 0025. This page gathers them all; keep both in
step.
