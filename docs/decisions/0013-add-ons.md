# 0013: Add-ons: optional parts and DLC

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If Epic stops publishing selective download files, or a store with its own add-ons joins |

## Context

Two kinds of extra content come with Epic games. A build may have parts a
player can leave out (selective downloads): Fortnite's build is 163 GB in
full, but most of it (on-demand content, high-quality textures) is meant to
be streamed by the game, not installed. And an account may own DLC: some an
unlock the game reads from the account, some with files of their own
(Fortnite's Save the World and LEGO Fortnite content, 4.6 GB and 9 GB).

Legendary keeps a hand-made table of each game's optional parts on its own
server; it goes stale (its built-in one names tags Fortnite no longer has)
and covers only the games someone added. Epic's own launcher reads, for any
build that has them, a selective download file (`.sdmeta`, "SelDlMeta")
that the build's asset reply names: groups of the build's install tags,
each with a title and description (translated), whether it's required and
whether it's chosen by default.

## Decision

Skiff reads Epic's own selective download file for every build that has
one. A build installs its required parts, plus the optional ones the player
ticks (defaulting as Epic says); a file is installed when one of its install
tags is in a chosen part, and files with no tag go with the empty tag. A
build without the file installs whole. The parts chosen, and the tags they
made, are kept with the installation: updates resolve the same parts in the
new build's file (tag names change between builds), and repairs check only
what was installed.

Owned DLC is noted under its game during the library sync (the catalogue
names its main game). DLC with a build installs into the game's folder from
its own manifest, kept beside the game's, after the game in the same job;
it's removed with its own manifest, updated with the game, and removed when
the game is.

Both are a game's add-ons (a DLC's identifier starts `dlc:`): ticked in the
install dialog, and installed or removed later on the game's Add-ons tab
(`ChangeAddOns`).

## Consequences

- A default Fortnite install is 39.8 GB, not 163 GB; Epic Quality Assets
  (29.5 GB) is a tick away.
- Any game with selective downloads works without Skiff knowing it.
- Sizes per part are worked out from the manifest (a chunk shared by files
  counts once) and kept per build.
- Steam's DLC became add-ons the same way ([0021](0021-steam.md)).
- Code: `skiff-epic/src/selective.rs`, `client.rs` (`optional_parts`),
  `catalog.rs` (`main_game`); `skiffd/src/installs.rs` (tags, DLC jobs),
  `drives.rs` (sizes), `services/epic/installs.rs` and `services/epic/mod.rs`
  (noting DLC); the window's install dialog and Add-ons tab.

## Alternatives

- **Legendary's tables.** Hand-made, stale, and a third party's server.
- **Install everything.** What Skiff did: 163 GB for Fortnite, most of it
  never read.
