# 0020: Save locations from Ludusavi's list

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | If the list's licence changes, or a service starts saying where its games keep their saves |

## Context

Skiff knows where an Epic game keeps its saves only when Epic syncs them:
the catalogue then names a cloud save folder ([0012](0012-cloud-saves.md)).
For other games, Skiff had no save folder to open, back up or restore.
That covers Epic games without cloud saves, and every game the user adds
themselves.

Ludusavi, a save backup tool, keeps a community list of where games keep
their saves: `ludusavi-manifest`, compiled from PCGamingWiki.

- **Coverage:** about 53,600 games, 22,700 of them with save paths.
- **Paths:** Windows, Linux and Mac paths, with placeholders (`<base>`,
  `<winDocuments>`, `<xdgData>`), marked by system and store.
- **Licence:** MIT. Its data comes from PCGamingWiki, whose own text is
  share-alike. Save locations are facts, and Ludusavi already
  redistributes them under MIT.
- **Size:** 17 MB of YAML, 2.3 MB to download compressed, with an ETag
  so an unchanged list downloads nothing.

The list has no Epic ids. Matched by title (letters and digits, lower
case), 18 of the 19 Epic games in a real library were found. 14 of them
list saves; the other 4 are online games that keep progress on their
servers.

## Decision

- **Fetched, not shipped:**
  - the daemon fetches the list when it's a week old, asking whether it
    changed (`save_finder.rs`), and keeps it in the cache folder
    (`ludusavi/manifest.yaml`, decision 0024);
  - nothing about the user is sent: it's a public file;
  - the window credits it where it's used ("Found from Ludusavi's list of
    save locations, compiled from PCGamingWiki").
- **Only the library's games are read:**
  - one pass over the list's lines finds each game's entry by its title
    (aliases followed), and only those entries are parsed (`serde_norway`);
  - the result is kept as a small index (`ludusavi/index.json`, a few KB),
    built again when the list changes or a game it hasn't looked for asks;
  - parsing the whole list would take seconds and over a hundred MB.
- **Paths as the game runs:**
  - **Proton:** a Windows game's paths are placed in its prefix
    (`drive_c/users/steamuser`: `AppData/Roaming`, `AppData/Local`,
    `AppData/LocalLow`, `Documents`), and names match regardless of case,
    as on Windows;
  - **Native:** a Linux game uses the home folder (`<xdgData>`,
    `<xdgConfig>`);
  - **Store-only paths:** paths for another store (Steam's `userdata`)
    are skipped;
  - **Unknowns:** an account's id is `*`;
  - **Which folder:** the first folder that exists, the deepest first;
  - **Named files:** when the list names files, not a folder, only those
    files are the saves (Sludge Life's is one `save.txt` in its install
    folder).
- **A game's Saves tab** (`Request::LocalSaves`): for a game whose
  service keeps no cloud saves, or that has no service:
  - it shows where its saves are, with Open folder and Back up now
    (`Request::BackUpSaves`);
  - its backups, restorable as cloud saves' are (the same engine,
    `saves.rs`);
  - its folder, which the user can change (`Request::SetSavesFolder`,
    kept with the game) or set back to the list's;
  - where neither knows, it says so and offers Choose folder.

## Consequences

- **Coverage:** most games gain a save folder, backups and restore,
  including ones Epic doesn't sync and ones the user added. A game not in
  the list, or not yet played, needs its folder chosen once.
- **Disk:** 18 MB in the cache folder (the list and its index).
- **Network:** 2.3 MB a week at most, nothing when unchanged.
- **Matching:** by title, a game the list names differently goes
  unmatched until its folder is chosen.
- **Automatic backups:** backups are by hand. Saves under Epic's cloud are
  still backed up before a newer one replaces them.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Save locations matched by the game's title in Ludusavi's list | `skiffd/src/save_finder.rs` | The list carries stores' ids for every game |
