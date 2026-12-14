# Skiff's documentation

What each page covers, and the rules every page follows.

## Pages

| Page | Covers |
| --- | --- |
| [design.md](design.md) | The interface's rules and the reasons behind them |
| [engineering.md](engineering.md) | Building and running, the repository's layout, how the code is split, what each part may depend on, and how it is verified |
| [workarounds.md](workarounds.md) | Every workaround and guess in the code, and what would remove it |
| [decisions/](decisions/README.md) | One record per significant or non-obvious choice, including every exception to pure Rust and every use of something Skaera doesn't provide |
| [../CHANGELOG.md](../CHANGELOG.md) | What changed, for people using or building Skiff |
| [../packaging/flatpak/README.md](../packaging/flatpak/README.md) | Building the Flatpak, and what to update when its inputs change |

## How the pages are written

- **One subject per page.** A page opens with a sentence or two saying what it
  covers and links its neighbours. If a paragraph belongs to another page, it
  moves there and the first page links to it.
- **Say what is true now.** Plans go under a "Roadmap" or "Not yet" heading,
  never mixed into a description of what exists.
- **Plain, short sentences.** No marketing words, no "simply" or "just". British
  spelling ("colour", "licence"), as in Aera.
- **Sentence-case headings.** "How the pages are written", not "How The Pages
  Are Written".
- **Tables for choices and maps.** A decision and its reason, a path and its
  contents. Prose for anything that needs an argument.
- **Code names in backticks**, paths relative to the repository root:
  `crates/skiff-core/src/game.rs`.
- **Values live in code, reasons live here.** A page names the file that holds a
  number instead of copying the number, unless the number is the point.
- **Every exception is recorded.** Anything that isn't pure Rust, or that works
  around or adds to Skaera, gets a decision record, and the code that relies on it
  links that record in a comment.
