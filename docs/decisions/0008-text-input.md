# 0008: A text field built on GPUI's input handling

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29, moved into the GPUI fork 2026-12-06 |
| Amended | Since 2026-12-07 the field is Skaera's `skaera::widgets::TextInput` (`../skaera/crates/skaera-widgets/src/text_input.rs`), styled through `skaera::widgets::TextInputStyle`; the `gpui::` names below are its earlier ones |
| Revisit | If GPUI ships a text field of its own |

## Context

Skiff needs one-line text fields: the library's search, a game's launch
options, and soon the Add a game dialog and Epic sign-in. GPUI has no text
field. It provides the parts one is made from: an entity that implements
`EntityInputHandler` receives typing, input-method composition and clipboard
requests through the platform, and a custom `Element` draws the text, caret and
selection. GPUI's own `examples/input.rs` shows the pattern, and Aera's
`editor.rs` grew it into a complete field.

## Decision

The field lives in the GPUI fork, as `gpui::TextInput`
(`gpui/src/text_input.rs`), started from GPUI's example (Apache-2.0) by way
of Aera's `editor.rs` and Skiff's first copy, and made complete enough to use
as it is, as GTK's entries behave:

- Moving by character, by word (Ctrl+Left, Ctrl+Right) and to either end
  (Home, End, Ctrl+Home, Ctrl+End), Shift with any of them selecting.
- Deleting by character or word (Ctrl+Backspace, Ctrl+Delete).
- Ctrl+C, X, V, with Ctrl+Insert, Shift+Delete and Shift+Insert; the
  selection offered as the primary selection, and a middle click pasting it.
- Undo and redo (Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y), typing grouped by word.
- A click places the caret, Shift+click extends, a double click selects a
  word and a drag after it goes by words, a triple click selects everything,
  a drag past either edge scrolls.
- The caret blinks as GNOME says (`cursor-blink`, `cursor-blink-time`,
  `cursor-blink-timeout`), solid while typing, hidden while the window is in
  the background.
- Input methods compose in place, underlined; a password field shows dots,
  can't be copied, keeps no history and moves by word as by the whole.

Its keys bind themselves the first time a field is made. It draws only its
line; callers frame it. Skiff gives it its colours through
`gpui::TextInputStyle` (`theme::colour_text_fields`), and gets `Changed`,
`Submitted` (Enter) and `Cancelled` (Escape) as `TextInputEvent`s.

## Consequences

- One field for every app on the fork, so a fix reaches them all. Aera's own
  copy can move onto it.
- The fork carries the field through every rebase, as API of its own.
- The window has a focus root of its own, so its key bindings (Ctrl+F) work
  when no field has the caret. Typing over the library starts a search
  wherever the keyboard is, unless a field has it (the `TextInput` key
  context).

## Alternatives

- **A copy in each app**, as at first: two copies drifted, each missing
  word movement, undo and a blinking caret.
- **A widget library such as gpui-component.** Its own look and its own
  dependencies, against Skiff's rule of GPUI's own elements styled to the
  design.
