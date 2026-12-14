# 0016: Friends from Epic's services

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | When Epic publishes a friends or profile API, if these services change, or when a second store with friends is added |
| Amended | 2026-11-29: status and live presence over Epic's chat; your own profile; a game's achievements compared. Since then the frosted panel and people button described below have given way to a Friends place in the sidebar and an account card at the header's end ([design.md](../design.md)); Steam's friends sit beside Epic's ([0021](0021-steam.md)) |

## Context

Skiff is signed in to Epic with a launcher session, which Epic's own
launcher uses for its friends list. Epic documents none of the services
involved:

- the friends service lists the account's friends and requests by account
  identifier, with when each began and how many friends are shared
  (`/friends/api/v1/ACCOUNT/summary`), and accepts, sends, declines and
  removes (`POST` and `DELETE` on `/friends/ACCOUNT/friends/OTHER`);
- the account service gives display names, a hundred accounts at a time,
  and an account by its name; an account made on a console may have no Epic
  name, only its linked Xbox or PlayStation one;
- the presence service gives when each friend was last online. Whether
  someone is online now, or what they're playing, comes only over Epic's
  chat connection (XMPP), which Skiff doesn't hold;
- the store site's GraphQL (`PlayerProfile.playerProfile`) gives a profile:
  picture, name, and achievements in each game, as Epic's own profile pages
  show. A private profile is refused (a 403 inside the answer); in testing,
  a third of the profiles tried were private. The service's list of
  mutual friends comes back empty, though the count is right.

## Decision

The people button in every header opens a frosted panel of the account's
friends (option AT), grouped by when each was last online, never claiming
anyone is online now; its Requests side accepts, declines and cancels (AW),
and + sends a request by display name. A friend opens as a page of its own
(AZ): picture, last online, friends since, mutual friends, then the games
both have (matched by namespace to the library) with each one's
achievement progress beside the user's, or every game they have. A
private profile says so, with what's still known (BA). Each is asked of
Epic when shown; only profile pictures are kept (`art/epic/profiles`).

## Consequences

- Friends work without Epic's launcher; live status needs the chat
  connection (amendment below).
- A friend is called by the name the user gave them, else theirs, else
  their console name, else "Epic player".
- Protocol 15: `Friends`, `Profile`, `Befriend`, `Unfriend`, `AddFriend`,
  and the `FriendsChanged` event.
- `skiff-epic/src/friends.rs` (the answers), `client.rs` (the calls);
  `skiffd/src/services/epic/friends.rs`; `skiff/src/view/friends.rs`;
  `skiff friends` opens with the panel (now: on the Friends place).

### Amendment: status, your profile, comparisons

- **Status and live presence.** The service keeps a connection to Epic's
  chat (XMPP over a WebSocket, `xmpp-service-prod.ol.epicgames.com`,
  RFC 7395), signed in with the session's token (SASL PLAIN). Epic takes
  only resource names of apps it knows, so Skiff signs in as the launcher
  it already is to Epic, on Linux (`V2:launcher:LNX::…`). It asks for the
  contact list, sends the user's status (Online, Away, Do not disturb; for
  Appear offline, none), pings each minute and answers the server's, and
  reads friends' presence: their status and what they say they're doing.
  Friends then show "Online now" with their activity, and a dot of their
  status's colour. The chosen status is kept in `status.json`. While Skiff
  runs, friends see the user as that status. Whether Epic's launcher
  itself still shows presence this way (rather than over Epic Online
  Services) wasn't seen: no friend was on when it was built.
- **Pictures**: Epic's generated ones (a letter on a colour of its own,
  `epic-profile-icon` addresses) are left out, so an account is drawn the
  same, in Skiff's colour for it, wherever it appears; a picture the person
  chose is shown on their profile.
- **Your own profile** (BE): the same page, with the status menu and every
  game you have achievements in. Your card tops the friends panel (BD).
- **A game compared** (BG): a game on either profile opens its
  achievements, the friend's unlocks beside the user's (`CompareAchievements`):
  Epic's list as a game's page has it, the user's as there, and the
  friend's from their profile by the game's store product id
  (`Catalog.catalogNs.mappings.productId`, then
  `playerProfile.productAchievements`); nothing for a private profile.
- `skiffd/src/services/epic/presence.rs`; `skiff/src/view/profile.rs`,
  `status.rs`. Protocol 16.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Epic profiles from its website's GraphQL | `skiff-epic/src/friends.rs` | Epic offers profiles through an API for launchers |
| Epic's chat bound as Epic's launcher (`V2:launcher:LNX`) | `skiffd/src/services/epic/presence.rs` | Epic accepts other clients' resources |

## Alternatives

- **No chat connection**: friends shown only by when they were last
  online, and no status. Was the first version; the user asked for both.
- **Opening profiles on Epic's site.** Less to build, but the user wanted
  them in Skiff, with the games they share.
