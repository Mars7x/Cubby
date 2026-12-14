# 0014: Achievements

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | When Epic documents an achievements API, or a store other than Epic awards them |
| Amended | Steam's achievements fill the same tab ([0021](0021-steam.md)); every Steam and Epic game now has the tab from the start, saying so when a game has none ([design.md](../design.md)), in place of showing it only once Epic says a game has some |

## Context

Epic shows a game's achievements on its store site and in its launcher.
Epic's help pages say there is no achievements web API. The store site reads
them from its GraphQL service (`website.graphql.epicgames.com/graphql`; the
older `graphql.epicgames.com/ue/graphql` now redirects there), and those
queries are recorded by woctezuma/epic-games-achievements:

- `Achievement.productAchievementsRecordBySandbox(sandboxId, locale)`: a
  game's list, public. Each has unlocked and locked names, descriptions and
  pictures, whether it's hidden, its XP, and how many players have it
  (`rarity.percent`). The sandbox is the game's namespace.
- `PlayerAchievement.playerAchievementGameRecordsBySandbox(epicAccountId,
  sandboxId)`: an account's progress, with each unlocked achievement's
  time. It answers only with the account's own bearer token (the launcher
  session Skiff already holds); without it, or for a game never played, it
  has no record.

Tried on a real account on 2026-11-29: a game played there listed its
achievements with its unlocks; another had none on Epic.

## Decision

The window asks for a game's achievements (`Request::Achievements`) when
its page opens and when the game exits. The service answers with the list,
the account's unlocks, and a local picture for each (unlocked or locked, as
it stands):

- The list is kept a day in `achievements/NAMESPACE.json` so the page
  doesn't wait on Epic each time, and is used past that if Epic can't be
  reached. Progress is asked each time.
- Pictures are fetched once, eight at a time, into
  `art/epic/achievements/NAMESPACE/`, named by their link's last part.
- Signed out, or if progress can't be read, the list comes back with
  `progress_known` false, so nothing shows as unlocked.

The Achievements tab shows only once Epic says a game has some. It follows
option AB from the mockups: a progress card (how many unlocked, the XP, the
share as a bar), then Unlocked (newest first, with the day) and Locked (most
common first, so the rarest come last). Each row has its picture, name,
description and how many players have it, in gold when an unlocked one is
held by fewer than 5%. A hidden achievement still locked shows as "Hidden
achievement", with no name, picture or rarity.

## Consequences

- Achievements follow the Epic account, unlocked in Skiff, Epic's launcher
  or Heroic alike.
- Neither query is documented. If Epic changes them, the tab says it
  couldn't load achievements and the rest of Skiff is unaffected.
- `skiff-epic/src/achievements.rs` (the queries and reading their replies,
  and the store page query that shares the service), `client.rs`;
  `skiffd/src/services/epic/achievements.rs`; the window's `store.rs` and
  `view/game/achievements.rs`.
- Steam's achievements come from Steam's servers and fill the same tab
  ([0021](0021-steam.md)).

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Epic's achievements from its website's GraphQL | `skiff-epic/src/achievements.rs` | Epic offers achievements through an API for launchers |

## Alternatives

- **Epic Online Services' achievements interface.** It's for a game's own
  code, signed in through the game, not for a launcher.
- **Ask Epic for the list each time.** It rarely changes, and the page would
  wait on a request for every visit.
- **Show the tab for every Epic game.** Most games in a library have no
  achievements on Epic, and a tab that only says so is noise.
