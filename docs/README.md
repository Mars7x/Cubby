# Skiff's documentation

What each page covers, and how the pages are written. Start with the
[README](../README.md) for what Skiff is and how to install it.

## Pages

| Page | What it covers |
| --- | --- |
| [design.md](design.md) | Skiff's human interface guidelines: how the interface looks and behaves, and why |
| [engineering.md](engineering.md) | How the code is split into programs and crates, how to build and test it, and the rules each part follows |
| [workarounds.md](workarounds.md) | Every workaround and guess in the code, and what would remove it |
| [decisions/](decisions/README.md) | One record per significant choice, with its reasons and costs |
| [../packaging/flatpak/README.md](../packaging/flatpak/README.md) | Building the Flatpak, and what to update when its inputs change |
| [../CHANGELOG.md](../CHANGELOG.md) | What changed, for people using or building Skiff |

Skiff's interface also follows
[Skaera's guidelines](https://github.com/Mars7x/skaera/blob/main/docs/hig.md),
which every app on Skaera shares.

The research under `reports/` and `research_notes/` is background from
before decisions were made. It isn't kept up to date; the decision records
say what Skiff actually does.

## Words used throughout

| Word | Means |
| --- | --- |
| The window | `skiff`, the program you see |
| The service | `skiffd`, the background program that does the work: downloads, installs, sign-ins, starting games |
| The store's helper | `skiff-web`, the program that draws a shop's website with Chromium |
| A service (or store) | Epic Games or Steam |
| Local games | Games you added yourself |
| Proton | Valve's build of Wine, which runs Windows games on Linux |
| umu-launcher | The tool that runs Proton outside Steam |
| A prefix | The folder holding one game's Windows files |
| Skaera | The UI toolkit Skiff is built on, shared with Aera |

## How the pages are written

- **One subject per page.** A page opens by saying what it covers. If a
  paragraph belongs on another page, it moves there and is linked.
- **Say what is true now.** Plans go under a "Roadmap" or "Not yet"
  heading, never mixed into a description of what exists.
- **Plain, short sentences.** Explain a term the first time it's used. No
  marketing words, no "simply" or "just". British spelling ("colour",
  "licence").
- **Sentence-case headings:** "How the pages are written", not "How The
  Pages Are Written".
- **Lists and tables for choices and maps**; prose for anything that needs
  an argument.
- **Code names in backticks**, paths from the repository root:
  `crates/skiff-core/src/game.rs`.
- **Values live in code, reasons live here.** A page names the file that
  holds a number rather than copying it, unless the number is the point.
- **Every exception is recorded.** Anything that isn't pure Rust, or that
  works around Skaera or a missing feature elsewhere, gets a decision
  record or an entry in [workarounds.md](workarounds.md), and the code
  links it in a comment.
