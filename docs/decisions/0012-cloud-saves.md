# 0012: Cloud saves

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | When Skiff can ask the player which save to keep, or a store other than Epic syncs saves |
| Amended | 2026-11-29: restoring a backup from the window, and notices about syncs. Steam Cloud uses the same engine ([0021](0021-steam.md)) |

## Context

Epic keeps saves for the games that support it: a save folder named in the
game's catalogue entry (`CloudSaveFolder`, with variables such as
`{AppData}` and `{InstallDir}`, and optional include and exclude lists),
and per account a history of uploads, each a manifest named by its time and
the chunks it lists, in the same formats as a game's build. Epic documents
none of this; legendary's `core.py` and `utils/savegame_helper.py` do, and
Heroic relies on them. In one library of 18 Epic games, 4 list a save folder.

A sync can lose a player's progress two ways: overwriting local saves with
an older cloud copy, or the other way round. Both sides can also have
changed (played on another machine, then here before syncing).

## Decision

With a game's cloud saves switch on, Skiff syncs around each launch:

- **Before the game starts**, it compares the newest cloud save, the local
  save files, and its record of the last sync (`saves/GAME.json`: the cloud
  save matched, and a fingerprint of the local files' names, sizes and
  times). If only the cloud changed, or both changed and the cloud's is
  newer, or there are no local saves, it brings the cloud save down;
  otherwise it keeps the local files. Never synced before, the newer side
  wins (within a minute counts as the same).
- **After the game exits**, if the local files changed since the last sync,
  it uploads them as a new save: chunks first, the manifest last, so a save
  in the cloud is never half there.
- **Nothing is lost.** Local files are copied to `save-backups/GAME/` before
  a download overwrites them (the newest ten are kept). Skiff never deletes
  anything in the cloud, so an older cloud save stays in its history. A
  download writes only the files the save holds and leaves others.
- **A failed sync never stops the game.** It starts, and its log says why.
  If the sync before the start failed, the saves aren't sent up after it
  either, since the cloud may hold newer ones this side never saw.

The save folder resolves inside the game's Proton prefix (Proton's
`steamuser` folders) or its install folder, matching folder names without
regard to case; a folder that resolves anywhere else, or names a variable
Skiff doesn't know, isn't synced.

## Consequences

- Saves follow the player between Skiff, Epic's launcher and Heroic.
- A conflict is settled by time, not by the player: the losing side is kept
  (in the backups, or in the cloud's history). The Saves tab lists the
  backups, newest first, and restores one (`RestoreBackup`): it backs up the
  saves there now first ("before restore"), reads the whole backup before
  that (making a backup can drop the oldest), writes its files dated now,
  so they count as this computer's newest and go up after the next session.
  Not while the game runs.
- The player hears when a sync did something they'd want to know, from a
  notice under the game's title (`SaveStatus::notice`) until they dismiss it
  (`DismissSaveNotice`): when a newer cloud save replaced this computer's
  (which went into a backup), and when a sync around playing failed. A
  later sync that works takes back the failure. Both are kept in the game's
  record.
- A game whose cloud save can't be brought down before it starts isn't
  started (`ErrorKind::SavesUnavailable`). The window asks (option SA): try
  again, play anyway from the saves here (`LaunchWithoutSaves`, after which
  Skiff sends nothing up), or leave it.
- The window asks where a game's saves stand (`SaveStatus`) when its page
  opens, and can sync them on demand (`SyncSaves`); `SavesSyncing` events
  say when a sync runs. The last sync's time and any failure are kept in the
  same record, and which cloud save Skiff sent, so the window can say
  whether the newest came from this computer.
- The save folder is the catalogue's answer kept by the library sync,
  asked for again when Epic publishes a new build of the game. Each launch
  of a game with cloud saves waits on Epic for the save list, and on a
  download when there is one.
- `skiff-epic/src/saves.rs` (packing, the listing, reading saves back),
  `client.rs` (the save storage calls), `catalog.rs` (the save folder);
  `skiffd/src/saves.rs` (the rules, folders, backups) and `launch.rs`.

## Alternatives

- **Always ask when both sides changed.** Safer in principle, but needs a
  prompt in the window before the game starts; kept for later, and the
  backups mean the automatic choice can be undone by hand meanwhile.
- **Compare file contents with the cloud manifest.** Exact, but each launch
  would download the manifest and hash every save file; the fingerprint and
  times are enough to tell which side moved.
- **Mirror deletions.** Removing local files the cloud save doesn't have
  would follow a deleted save slot, but a wrong guess deletes progress.
