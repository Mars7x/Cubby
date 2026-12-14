# Steam social and per-game services for a third-party client (friends, presence, chat, playtime, achievements, Cloud, Workshop)

Scope: what Skiff (`skiffd`, Rust) would have to send and receive on the Steam CM connection (and Web API / HTTP CDN) to match its Epic feature set. Field numbers come from SteamDatabase/Protobufs (master, fetched 2026-11-29). Working reference implementations: SteamKit2 (C#), node-steam-user (JS), DepotDownloader (C#), ASFAchievementManager (C#), and a GPL-3.0 Rust CM client, `wn-steam-client` from WinNative, vendored as `bl-steam-client` in Bannerlator. That last one is the closest prior art to Skiff: Rust, a CM client plus a Wine bridge, and achievement sync-back.

Source shorthand:
- [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)
- [PB-cs](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver.proto)
- [PB-userstats](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_userstats.proto)
- [PB-cloud](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_cloud.steamclient.proto)
- [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)
- [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)
- [NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js)
- [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)

## Friends and presence

### Takeaway
Everything Skiff needs for a friends panel is on the CM: the server pushes the friends list and persona-state messages, and Skiff asks for more with `ClientRequestFriendData`. It sets its own status with `ClientChangeStatus`. Adding and removing friends use the legacy `ClientAddFriend` / `ClientRemoveFriend` EMsgs, and invite links go through the unified `UserAccount.*FriendInviteToken` methods. None of this depends on a game running.

### Cited Findings
**Friends list.** `CMsgClientFriendsList` has these fields:
- `bincremental`=1
- `friends`=2, each with `ulfriendid` (fixed64)=1 and `efriendrelationship`=2
- `max_friend_count`=3, `active_friend_count`=4, `friends_limit_hit`=5

The list is pushed after logon. Incremental updates are flagged by `bincremental`. — [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

node-steam-user exposes the list as `myFriends`, mapping SteamID to `EFriendRelationship`, and fills it once the `friendsList` event fires. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

**Persona state.** `CMsgClientPersonaState.Friend` has these fields:

| Area | Fields |
|---|---|
| Identity and status | `friendid`=1, `persona_state`=2, `persona_state_flags`=6, `player_name`=15, `avatar_hash` (bytes)=31 |
| Times | `last_logoff`=45, `last_logon`=46, `last_seen_online`=47 |
| Game | `game_played_app_id`=3, `game_server_ip`=4, `game_server_port`=5, `game_name`=55, `gameid` (fixed64)=56, `game_data_blob`=60, `game_lobby_id`=73 |
| Rich presence | `rich_presence` (repeated KV key/value)=71 |
| Clan | `clan_data`=64, `clan_tag`=65 |
| Broadcast | `broadcast_id`=72, `watching_broadcast_*`=74–77 |
| Moderation | `is_community_banned`=78, `player_name_pending_review`=79, `avatar_pending_review`=80 |
| Device | `on_steam_deck`=81, `other_game_data` (gameid plus rich_presence)=82, `gaming_device_type`=83 |

— [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

**Requesting persona data.** Skiff sends `CMsgClientRequestFriendData` with `persona_state_requested` (a flags bitmask)=1 and `friends` (repeated fixed64)=2. — [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

The bits in that mask come from `EClientPersonaStateFlag`:

| Flag | Value |
|---|---|
| Status | 1 |
| PlayerName | 2 |
| QueryPort | 4 |
| SourceID | 8 |
| Presence | 16 |
| Metadata (removed) | 32 |
| LastSeen | 64 |
| UserClanRank | 128 |
| GameExtraInfo | 256 |
| GameDataBlob | 512 |
| ClanData | 1024 |
| Facebook | 2048 |
| RichPresence | 4096 |
| Broadcast | 8192 |
| Watching | 16384 |

`getPersonas()` in node-steam-user ORs most of these flags into the request. — [NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js), [EClientPersonaStateFlag.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/enums/EClientPersonaStateFlag.js)

WinNative's Rust client also calls the unified method `Chat.RequestFriendPersonaStates#1` with an empty body to have every friend's persona state pushed. — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)

**Own status.** `CMsgClientChangeStatus` has these fields:
- `persona_state`=1, `player_name`=2, `is_auto_generated_name`=3, `high_priority`=4
- `persona_set_by_user`=5, `persona_state_flags`=6, `need_persona_response`=7, `is_client_idle`=8

— [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

node-steam-user says you must call `setPersona(state)` after logon "or you'll appear offline". — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

**Avatars.** node-steam-user turns `avatar_hash` into URLs like this:
1. Hex-encode the 20-byte hash.
2. If it is all zeros, use the default avatar hash `fef49e7fa7e1997310d705b2a6158ff8dc1cdfeb`.
3. Build `https://steamcdn-a.akamaihd.net/steamcommunity/public/images/avatars/{hash[0..2]}/{hash}.jpg`. The medium and full sizes add `_medium.jpg` and `_full.jpg`.

Game icons use `.../images/apps/{appid}/{img_icon_url}.jpg`. — [NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js) (lines ~994–1005, ~862)

**Nicknames.**
- Setting one sends `CMsgClientSetPlayerNickname {steamid=1, nickname=2}`.
- The list arrives as `CMsgClientPlayerNicknameList {removal=1, incremental=2, nicknames=3 {steamid=1, nickname=3}}`.
- The unified `Player.GetNicknameList` also exists.

— [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto), [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

node-steam-user warns that Steam may report success for `setNickname` without saving it, so verify with `getNicknames`. An empty string removes the nickname. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

**Add and remove friends.**
- Adding sends `CMsgClientAddFriend {steamid_to_add=1, accountname_or_email_to_add=2}`. The reply is `CMsgClientAddFriendResponse {eresult=1, steam_id_added=2, persona_name_added=3}`.
- Removing sends `CMsgClientRemoveFriend {friendid=1}`.

— [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

node-steam-user notes:
- `addFriend` sends a request, or accepts one if the other person already sent it.
- EResult 14 means a duplicate request, and 40 means the other person blocked you.
- `removeFriend` also ignores any pending request.

— [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

**Invite links.** node-steam-user uses these unified methods:
- `UserAccount.CreateFriendInviteToken#1`, `GetFriendInviteTokens#1`, `ViewFriendInviteToken#1`, `RedeemFriendInviteToken#1` and `RevokeFriendInviteToken#1`.

It wraps them as `createQuickInviteLink` (options `inviteLimit`, default 1, and `inviteDuration`), `checkQuickInviteLinkValidity`, `redeemQuickInviteLink` and `revokeQuickInviteLink`. `getQuickInviteLinkSteamID` decodes a link offline. — [NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js), [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

**Rich presence.**
- Reading: node-steam-user sends `EMsg.ClientRichPresenceRequest` (body `steamid_request`, header `routing_appid`=appid).
- Writing: it sends `EMsg.ClientRichPresenceUpload` with `rich_presence_kv`, a binary KeyValues blob (type byte 1 = string, terminated by 8, 8).
- Localising: it calls the unified `Community.GetAppRichPresenceLocalization#1`.

— [NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js)

Rich presence is also pushed inside persona state (`rich_presence`=71, needs the RichPresence flag 4096). — [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)

Uploading rich presence requires the `steam_display` key, whose value must be a localization key. `%placeholders%` are filled from the other uploaded keys, and the user should be playing the app. `requestRichPresence` does not require friendship, and `localizedString` is null when no translation exists. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

Valve's rich presence format:
- Tokens live in a `"lang"` → `"Language"` / `"Tokens"` file.
- Strings can nest tokens (`{#Status_%gamestatus%}`) and substitute values (`%SCORE%`).
- `steam_player_group` and `steam_player_group_size` group friends who are playing together.

— [Steamworks: Enhanced Rich Presence](https://partner.steamgames.com/doc/features/enhancedrichpresence)

### Inferences
- To render "Playing X: <status>", Skiff fetches the token table once per (app, language) with `Community.GetAppRichPresenceLocalization`. It then resolves `steam_display` locally: replace `%key%` values, then expand `{#token}` recursively.
- Avatars: the akamaihd host is what node-steam-user hard-codes. Valve also serves the same paths from `avatars.steamstatic.com` / `avatars.akamai.steamstatic.com`, but I did not verify that host in a primary source this session. Make the host configurable.

### Gaps
- The `IFriendsListService` unified methods (for example GetFriendsList with friend-since dates) were not fetched. Their fields are unverified, and `CMsgClientFriendsList` covers the core need.
- I found no authoritative limits on rich presence (number of keys, value length). The Valve page fetched does not state them.

## Chat

### Takeaway
1:1 chat uses the unified `FriendMessages.SendMessage`. Incoming messages arrive as the server-pushed `FriendMessagesClient.IncomingMessage` notification, and history comes from `FriendMessages.GetRecentMessages`. Group chat is the separate `ChatRoom` service, which node-steam-user wraps as `SteamChatRoomClient`. The legacy `ClientFriendMsg` EMsgs still exist, but node-steam-user marks them deprecated.

### Cited Findings
- `FriendMessages` RPCs:
  - GetRecentMessages, GetActiveMessageSessions, SendMessage, AckMessage
  - IsInFriendsUIBeta, GetPartnerSharedChatGroup
  - UpdateMessageReaction, ReportMessage, ResolveReport, DismissSessionNotice

  `FriendMessagesClient` (server→client notifications): IncomingMessage, NotifyAckMessageEcho, MessageReaction, SessionNotice. — [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- `CFriendMessages_SendMessage_Request` has `steamid`, `chat_entry_type`, `message`, `contains_bbcode`, `echo_to_sender`, `low_priority` and `client_message_id`. — [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- WinNative sends `FriendMessages.SendMessage#1` with an explicit `EChatEntryType`: 1 is text, 2 is typing. — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)
- `CFriendMessages_IncomingMessage_Notification` has `steamid_friend`, `chat_entry_type`, `from_limited_account`, `message`, `rtime32_server_timestamp`, `ordinal`, `local_echo`, `message_no_bbcode` and `low_priority`. — [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- `GetRecentMessages` takes these request fields:
  - `steamid1`, `steamid2`, `count`, `most_recent_conversation`, `rtime32_start_time`
  - `bbcode_format`, `start_ordinal`, `time_last`, `ordinal_last`

  Paging uses `time_last` and `ordinal_last`. — [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- `GetActiveMessageSessions` takes `lastmessage_since` and `only_sessions_with_messages`, which is enough for an unread list.
- `AckMessage` is a notification with `steamid_partner` and `timestamp`; it marks a conversation read. — [PB-fm](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_friendmessages.steamclient.proto)
- Legacy 1:1 chat: `CMsgClientFriendMsg {steamid, chat_entry_type, message (bytes), rtime32_server_timestamp, echo_to_sender}` and `CMsgClientFriendMsgIncoming`. — [PB-friends](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_friends.proto)
- node-steam-user deprecates `chatMessage` and `getChatHistory` in favour of the `chat` property (a `SteamChatRoomClient`). — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

### Inferences
- Messages carry BBCode (`contains_bbcode`, `message_no_bbcode`). For a first version, Skiff can render `message_no_bbcode` and send plain text.
- Set `echo_to_sender=true` so the user's other sessions see what Skiff sent.

### Gaps
- I did not fetch the ChatRoom service protos (group lists, `ChatRoom.SendChatMessage`, `GetMessageHistory`). Use steammessages_chat.steamclient.proto when implementing groups.

## Reporting a game as played

### Takeaway
Skiff sends `CMsgClientGamesPlayed` (WinNative uses EMsg `ClientGamesPlayedWithDataBlob`) with a `game_id`. That alone makes friends see "In-Game" and starts server-side playtime. It works from a third-party client while the game runs with no Steam client at all; idlers and node-steam-user's `gamesPlayed` depend on exactly this. To stop, send an empty list. Only one session per account can be "playing": a second one fails unless the first is kicked (`ClientKickPlayingSession`).

### Cited Findings
`CMsgClientGamesPlayed` has `games_played`=1, `client_os_type`=2, `cloud_gaming_platform`=3 and `recent_reauthentication`=4. — [PB-cs](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver.proto)

`GamePlayed` has these fields:

| Area | Fields |
|---|---|
| Game | `game_id` (fixed64)=2, `game_extra_info` (string, for non-Steam games' names)=7, `game_data_blob`=8, `game_flags`=11, `owner_id`=12 |
| Game server | `steam_id_gs`=1, `game_port`=4, `is_secure`=5, `token`=6, `game_ip_address`=23 |
| Process | `process_id`=9, `process_id_list` (`process_id`, `process_id_parent`, `parent_is_steam`)=32 |
| Launch | `launch_option_type`=15, `launch_source`=21 |
| Build and OS | `game_os_platform`=25, `game_build_id`=26, `beta_name`=30, `dlc_context`=31 |
| Compatibility tool | `compat_tool_id`=27, `compat_tool_cmd`=28, `compat_tool_build_id`=29 |
| Controllers | controller fields 16–20 and 24 |
| VR | `vr_hmd_*` fields 13, 14 and 22 |

— [PB-cs](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver.proto)

node-steam-user's `gamesPlayed(apps[, force])` behaves like this:
- It accepts an AppID, a string (a non-Steam game shown by name), or `{game_id, game_extra_info}`.
- `[]` stops all games.
- `force` calls `kickPlayingSession` first if the account is playing elsewhere.

— [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)

WinNative's Rust client builds `CMsgClientGamesPlayed` with `game_id`, `process_id`, `owner_id`, `launch_source`, `game_build_id` and `process_id_list` plus `client_os_type`. It sends this as EMsg `CLIENT_GAMES_PLAYED_WITH_DATA_BLOB`, and has a separate `CMsgClientKickPlayingSession {only_stop_game}`. — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs) (`build_notify_games_played_full`, `build_kick_playing_session`)

It also tracks an `is_playing_blocked` state, set when another session holds the playing lock. — same file.

### Inferences
- For Skiff: on launch, send GamesPlayed with `game_id`=appid (`owner_id` = family-share owner if relevant) and `process_id` = the game's PID. Filling `compat_tool_id` is optional. On exit, send an empty `games_played`.
- Watch for `ClientPlayingSessionState` / logoff on a playing-session conflict. That is the "playing on another computer" case.
- Steam counts the session from GamesPlayed alone; nothing proves the game binary ran. Playtime therefore accrues whether or not the game uses Steamworks, the same way hour idlers work.
- The CM does not check a ticket, so a game that calls `SteamAPI_Init` still needs some steamclient implementation (see the achievements section). Reporting play and running Steamworks are independent.

### Gaps
- I found no primary source stating whether Valve treats sessions differently by `launch_source` or `process_id_list.parent_is_steam` (for example for anti-idle or Steam Replay).

## Playtime

### Takeaway
Playtime is computed server-side from GamesPlayed sessions. Read it in bulk with `Player.ClientGetLastPlayedTimes` (the client's own method, with per-OS, Deck, first and last times) or with `Player.GetOwnedGames` / the `IPlayerService/GetOwnedGames` Web API (`playtime_forever` in minutes, `rtime_last_played`).

### Cited Findings
- `Player.ClientGetLastPlayedTimes` uses `CPlayer_GetLastPlayedTimes`. The request is `min_last_played`=1. Each response `Game` has these fields:
  - `appid`=1, `last_playtime`=2, `playtime_2weeks`=3, `playtime_forever`=4, `first_playtime`=5
  - `playtime_{windows,mac,linux}_forever`=6–8, `first_*_playtime`=9–11, `last_*_playtime`=12–14
  - `playtime_disconnected`=15
  - `playtime_deck_forever`=16, `first_deck_playtime`=17, `last_deck_playtime`=18

  — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)
- `Player.GetOwnedGames`:
  - Request: `steamid`, `include_appinfo`, `include_played_free_games`, `appids_filter`, `include_free_sub`, `skip_unvetted_apps` (default true), `language`, `include_extended_appinfo`, `include_family_licenses`, `include_all_free_games`.
  - Game: `appid`, `name`, `playtime_2weeks`, `playtime_forever`, `img_icon_url`, `has_community_visible_stats`, per-OS `playtime_*_forever`, `rtime_last_played`=11, `playtime_disconnected`=19, `playtime_deck_forever`=20, `family_shared`=21, among others.

  — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)
- WinNative calls `Player.GetOwnedGames#1` over the CM. — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)
- node-steam-user's `getUserOwnedApps` returns `playtime_2weeks`, `playtime_forever` and per-OS fields. It needs the target's game details to be public. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)
- `playtime_disconnected` suggests Steam has a notion of offline playtime. — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

### Inferences
- Skiff should show the server value as the source of truth and refresh it after each session ends.
- Skiff's own local timer only matters when it cannot reach the CM. Steam's official client uploads offline sessions; I found no documented message for a third party to submit offline playtime, so treat it as unsupported.

### Gaps
- I found no source for how (or whether) a third-party client can report offline or disconnected playtime.

## Achievements and stats

### Takeaway
- **Reading** is easy. Over the CM, `ClientGetUserStats` returns the schema as a binary KeyValues blob plus the user's stat values and unlock times. Unified `Player.GetGameAchievements` gives localized names, icons and global percentages. The Web API (`GetSchemaForGame`, `GetPlayerAchievements`, `GetGlobalAchievementPercentagesForApp`) is an alternative.
- **Writing** is `ClientStoreUserStats2`. A third-party CM client can send it: ASF's achievement manager and WinNative's Rust client both do.
- **Capture.** The open problem is getting the game's unlocks. A Steamworks game calls `ISteamUserStats` inside its own process, so Skiff must supply a steamclient implementation and turn those calls into CM messages. There are two routes: a forwarding bridge (WinNative listens on loopback ports for Wine-side traffic), or an offline emulator (Goldberg/GSE) whose `achievements.json` Skiff reads back after the session and pushes (GameNative's approach).

### Cited Findings
**Reading over the CM.**
- `CMsgClientGetUserStats` fields: `game_id`=1, `crc_stats`=2, `schema_local_version`=3, `steam_id_for_user`=4.
- `CMsgClientGetUserStatsResponse` fields: `game_id`=1, `eresult`=2, `crc_stats`=3, `schema` (bytes)=4, `stats` {`stat_id`, `stat_value`}=5, `achievement_blocks` {`achievement_id`, `unlock_time` repeated fixed32}=6.

— [PB-userstats](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_userstats.proto)

**Schema blob layout.** ASFAchievementManager parses the blob like this:
1. Read it as binary KeyValues. Under `stats`, each child is a stat id.
2. A stat whose `type` is `4` / `ACHIEVEMENTS` holds a `bits` map. Each bit number is one achievement.
3. An achievement is unlocked when `(stat_value >> bit) & 1` is set.
4. Display text sits under `display/name/<language>` (same for `desc`), with an `english` fallback.
5. `permission` marks achievements the client cannot set. Progress achievements reference an INT stat (`type` 1) via `progress/value/operand1` and `max_val`.

— [ASFAchievementManager AchievementHandler.cs](https://github.com/CatPoweredPlugins/ASFAchievementManager/blob/main/ASFAchievementManager/AchievementHandler.cs)

**Writing.**
- `CMsgClientStoreUserStats2` fields: `game_id`, `settor_steam_id`, `settee_steam_id`, `crc_stats`, `explicit_reset`, `stats` {`stat_id`, `stat_value`}.
- `CMsgClientStoreUserStatsResponse` fields: `eresult`, `crc_stats`, `stats_failed_validation` {`stat_id`, `reverted_stat_value`}, `stats_out_of_date`.
- `CMsgClientStatsUpdated` (push) fields: `steam_id`, `game_id`, `crc_stats`, `updated_stats`.

— [PB-userstats](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_userstats.proto)

ASF fetches stats first, then sends StoreUserStats2 with settor = settee = own SteamID, the `crc_stats` from the GetUserStats response, and the whole 32-bit stat word with the bit set. It refuses achievements marked protected. — [ASFAchievementManager](https://github.com/CatPoweredPlugins/ASFAchievementManager/blob/main/ASFAchievementManager/AchievementHandler.cs)

WinNative's Rust client has `build_store_user_stats_job`, a job-tracked ClientStoreUserStats2 with `routing_appid` set. Its comment reads: "the achievement sync-back needs the verdict" (EResult plus refused stats). — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)

zevnda/steam-game-idler's AchievementHandler also uses "ClientGetUserStats/ClientStoreUserStats2 protobuf messages directly". — [GitHub code search result](https://github.com/zevnda/steam-game-idler/blob/main/libs/SteamUtility/Daemon/Bot/AchievementHandler.cs)

**Unified reading.** `Player.GetGameAchievements` takes `appid`, `language` and `hash_only`. It returns, per achievement:
- `internal_name`, `localized_name`, `localized_desc`, `hidden`
- `icon`, `icon_gray`, `player_percent_unlocked`
- progress min and max (int and float), `groupid`

It also returns `schema_version`, `schema_hash` and achievement `groups` (DLC sets). Related methods: `Player.GetAchievementsProgress` (per-app unlocked/total/percentage for a steamid), `GetUserAchievements`, `GetGlobalAchievementPercentages`, `GetTopAchievementsForGames`. — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

**Web API.** `ISteamUserStats` provides:
- `GetSchemaForGame/v2` (key, appid, l)
- `GetPlayerAchievements/v1` (key, steamid, appid, l)
- `GetUserStatsForGame/v2`
- `GetGlobalAchievementPercentagesForApp/v2` (gameid; no key listed)
- `SetUserStatsForGame`, which needs the publisher key from a secure server, so it is not usable by clients.

— [Steamworks Web API: ISteamUserStats](https://partner.steamgames.com/doc/webapi/ISteamUserStats)

**Capture prior art.**
- WinNative's `wine_bridge.rs` binds TCP listeners on `127.0.0.1:57343` ("steam3") and `57344` ("client_svc") so traffic from inside Wine reaches the Rust CM client. — [wine_bridge.rs](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/wine_bridge.rs)
- Bannerlator did not port WinNative's in-app `libsteamclient` bridge facades. — [Bannerlator NOTICE.md](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/NOTICE.md)
- GameNative 0.8.1 added Steam achievements that "sync with the user's Steam account". — [Android Authority](https://www.androidauthority.com/gamenative-pc-emulator-android-steam-achievements-3649260), [Generation Amiga](https://www.generationamiga.com/2026/03/14/gamenative-update-makes-windows-gaming-on-android-even-better-with-steam-achievements/)
- A GameNative PR says it writes "Goldberg-compatible achievements files so games don't re-trigger achievements" and that Goldberg needs `achievements.json` in the GSE save locations. — [GameNative PR #1254 (mirror)](https://gh.r-mj.com/utkarshdalal/GameNative/pull/1254)

**Comparing with friends.** Use `ClientGetUserStats` with `steam_id_for_user` = the friend, or `Player.GetAchievementsProgress` / `GetUserAchievements` with the friend's steamid. — [PB-userstats](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_userstats.proto), [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

### Inferences
Recommended Skiff path, mirroring its Epic achievements:
1. Before launch, `ClientGetUserStats` writes the schema and current unlocks into the emulator's `achievements.json` / `stats` so the game does not re-pop old achievements.
2. Run the game against a Goldberg/GSE-style steam_api.
3. After exit, diff the emulator's unlocked set against the server's and push the new bits with job-tracked `ClientStoreUserStats2` (fresh `crc_stats`).
4. Honour `stats_failed_validation`.

A live forwarding steamclient (WinNative-style) is more faithful, giving the overlay-time unlock and stats server validation, but it is far more work.

Risks:
- The game must still be "played" (GamesPlayed) while stats are written. ASF works without that, so it is not strictly required.
- Writing stats from outside the game is the same mechanism Steam Achievement Manager-style tools use. Only forward unlocks the game itself produced, never arbitrary edits.

### Gaps
- I did not verify the exact Goldberg/GSE `achievements.json` format.
- I did not verify whether the CM rejects StoreUserStats2 for stats marked "Set By: GS / Official GS" beyond the `permission` flag.
- I did not verify the CDN path for achievement icons (`icon` is a filename; the commonly used base is `.../steamcommunity/public/images/apps/{appid}/{icon}`, unverified this session).

## Steam Cloud

### Takeaway
There are two kinds of Cloud. Steamworks Remote Storage (`ISteamRemoteStorage`) is written by the game through Steam. Auto-Cloud is file globs from appinfo `ufs.savefiles` that the client syncs before and after play. Both end up in the same per-app file store, reachable through the unified `Cloud.*` service:
- Download: `ClientFileDownload` gives a signed HTTP URL to GET.
- Upload: `BeginAppUploadBatch` → per file `ClientBeginFileUpload` (block URLs to PUT/POST) → `ClientCommitFileUpload` → `CompleteAppUploadBatchBlocking`.
- Change tracking: `GetAppFileChangelist` (change numbers).

SteamKit2 has the generated messages; working implementations exist in C#, Swift and Rust.

### Cited Findings
**What Valve documents.**
- The Cloud API needs code changes and isolates each user's files. Auto-Cloud needs no code: you define root/subdirectory/pattern groups. — [Steamworks: Steam Cloud](https://partner.steamgames.com/doc/features/cloud)
- Auto-Cloud roots:

  | Platform | Roots |
  |---|---|
  | All | App Install Directory, SteamCloudDocuments |
  | Windows | WinMyDocuments, WinAppDataLocal, WinAppDataLocalLow, WinAppDataRoaming, WinSavedGames |
  | macOS | MacHome, MacAppSupport, MacDocuments |
  | Linux | LinuxHome, LinuxXdgDataHome |

  Subdirectories accept `{64BitSteamID}` and `{Steam3AccountID}`. Each group also has a pattern, an OS restriction and a recursive flag. Root overrides have Original Root, OS, New Root, Add/Replace Path and Replace Path, and the original root must be set to Cross-Platform to use them. — [Steamworks: Steam Cloud](https://partner.steamgames.com/doc/features/cloud)
- Sync timing: "Steam syncs files before and after each session". Dynamic Cloud Sync (Deck suspend) uploads at suspend and downloads at launch. Single writes are capped at 100 MB, and quotas are per game per user. — [Steamworks: Steam Cloud](https://partner.steamgames.com/doc/features/cloud)

**Appinfo `ufs` keys** (as parsed by Ludusavi's manifest generator):
- `savefiles[]` entries have `root`, `path`, `pattern`, `platforms` and `recursive`.
- `rootoverrides` entries have `root`, `os`, `oscompare`, `useinstead`, `addpath`, `pathtransforms` {`find`, `replace`}, `platforms` and `recursive`.

Root names seen in real appinfo include `gameinstall`, `WinAppDataRoaming`, `WindowsHome`, `LinuxXdgConfigHome` and `LinuxXdgDataConfig` (the last two are not on Valve's doc page). — [ludusavi-manifest src/steam.rs](https://github.com/mtkennerly/ludusavi-manifest/blob/master/src/steam.rs)

**Cloud service.** It has 28 RPCs. The client-relevant ones are below, with field numbers. — [PB-cloud](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_cloud.steamclient.proto)

*Quota and listing*
- `ClientGetAppQuotaUsage(appid)` → `existing_files`, `existing_bytes`, `max_num_files`, `max_num_bytes`.
- `EnumerateUserFiles(appid, extended_details, count, start_index)` → `files[]` (`CCloud_UserFile`), `total_files`.

*Download*
- `ClientFileDownload` → `file_size`, `raw_file_size`, `sha_file`, `time_stamp`, `is_explicit_delete`, `url_host`, `url_path`, `use_https`, `request_headers[]`, `encrypted`.

*Upload*
- `ClientBeginFileUpload` request: `appid`, `file_size`, `raw_file_size`, `file_sha`, `time_stamp`, `filename`, `platforms_to_sync` (default 0xFFFFFFFF), `cell_id`, `can_encrypt`, `is_shared_file`, `upload_batch_id`.
- `ClientBeginFileUpload` response: `encrypt_file`, plus `block_requests[]` with `url_host`, `url_path`, `use_https`, `http_method`, `request_headers`, `block_offset`, `block_length`, `explicit_body_data` and `may_parallelize`.
- `ClientCommitFileUpload(transfer_succeeded, appid, file_sha, filename)` → `file_committed`.
- `ClientDeleteFile`.

*Batches*
- `BeginAppUploadBatch(appid, machine_name, files_to_upload[], files_to_delete[], client_id, app_build_id)` → `batch_id`, `app_change_number`.
- `CompleteAppUploadBatch` comes as a notification, or as `CompleteAppUploadBatchBlocking`. Both take `appid`, `batch_id` and `batch_eresult`.

*Change tracking*
- `GetAppFileChangelist(appid, synced_change_number)` → `current_change_number`, `files[]` (`CCloud_AppFileInfo`), `is_only_delta`, `path_prefixes[]`, `machine_names[]`, `app_buildid_hwm`.

*Sessions and conflicts*
- `SignalAppLaunchIntent(appid, client_id, machine_name, ignore_pending_operations, os_type, device_type)` → `pending_remote_operations[]` (another device is mid-session).
- `SignalAppExitSyncDone(appid, client_id, uploads_completed, uploads_required)`.
- `SuspendAppSession` / `ResumeAppSession`.
- `ClientConflictResolution(appid, chose_local_files)`.

**A working C# implementation over SteamKit2** (StS2-Launcher):
- Download: `ClientFileDownload`, then GET `{scheme}://{url_host}{url_path}` with the returned headers. Unzip only when `raw_file_size != file_size` and the body starts with `PK\x03\x04`.
- Upload: `BeginAppUploadBatch` (`machine_name`), then the SHA-1 of the file, then `ClientBeginFileUpload`. Each block is sent with PUT, or POST when `http_method == 2`. Then `ClientCommitFileUpload`, then `CompleteAppUploadBatchBlocking`.

— [SteamKit2CloudSaveStore.cs](https://github.com/Ekyso/StS2-Launcher/blob/main/src/STS2Mobile/Steam/SteamKit2CloudSaveStore.cs)

**Libraries.**
- SteamKit2 ships generated `CCloud_*` classes (`SteamMsgCloud.cs`). Its `SteamCloud` handler only covers UGC details, `GetSingleFileInfo` and `ShareFile`, so you call the unified methods yourself. — [SteamKit2 SteamCloud.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Handlers/SteamCloud/SteamCloud.cs); [GitHub code search](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Base/Generated/SteamMsgCloud.cs)
- node-steam-user ships the cloud proto, but its README documents no cloud methods. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)
- ValvePython/steam has the protos. A Swift client (willfaust/Madeira `SteamCloud.swift`) implements it. — [GitHub code search results](https://github.com/willfaust/Madeira/blob/main/app/Madeira/SteamCloud.swift)

**Proton.** Proton games keep Windows user data under `compatdata/<appid>/pfx/drive_c/users/steamuser/`. Saves only there are lost if compatdata is deleted. — [GamingOnLinux guide](https://www.gamingonlinux.com/guides/view/how-to-find-where-steam-stores-proton-game-files/page=1/), [steamtinkerlaunch wiki: SteamUser](https://github.com/frostworx/steamtinkerlaunch/wiki/SteamUser)

**Cross-OS sync.** A save root pinned to Windows uploads but never syncs down to Linux. — [fosslinux guide](https://www.fosslinux.com/164252/sync-game-saves-linux-windows-steam-deck.htm) (secondary source)

### Inferences
**Root mapping for Proton.** For Windows games run under Proton, map Windows roots into the prefix:

| Root | Path in the prefix |
|---|---|
| WinMyDocuments | `…/steamuser/Documents` (older Wine used `My Documents`) |
| WinAppDataLocal | `…/steamuser/AppData/Local` |
| WinAppDataLocalLow | `…/steamuser/AppData/LocalLow` |
| WinAppDataRoaming | `…/steamuser/AppData/Roaming` |
| WinSavedGames | `…/steamuser/Saved Games` |
| gameinstall | the install dir |

Apply `rootoverrides` only when the *running* OS (Windows under Proton) matches `os`/`oscompare`. The Steam client treats a Proton title as Windows.

**Cloud file names.** For Auto-Cloud, the cloud filename is the root-prefixed path. `EnumerateUserFiles` / `GetAppFileChangelist` `path_prefixes` carry tokens such as `%WinAppDataLocal%`, which Skiff maps back through the table above.

**Conflict model** (mirrors Skiff's Epic sync):
1. Keep `synced_change_number` per app.
2. Before launch, call `SignalAppLaunchIntent` (warn if there are `pending_remote_operations`), then `GetAppFileChangelist`.
3. If the remote changed since the last sync *and* local files changed (compare SHA-1 and timestamps), ask the user and report the choice with `ClientConflictResolution`.
4. After exit, upload in one batch and send `SignalAppExitSyncDone`.
5. Back up before any overwrite.

**Remote Storage games.** Games using `ISteamRemoteStorage` write through the steamclient. With an emulator, the files land in the emulator's save directory, so Skiff syncs that directory as the cloud namespace. Those files are not root-prefixed.

### Gaps
- I did not get the `CCloud_AppFileInfo` / `CCloud_UserFile` field lists or the exact `%Root%` filename prefix format from a primary source in this session. Check the proto and real responses.
- I found no primary source (Valve or Proton source) for how the Steam client maps Auto-Cloud roots into the Proton prefix. The table above is an inference from the prefix layout. Proton's own source does not do the mapping; the Steam client does.
- I found no source on encrypted cloud files (`encrypted`, `GetClientEncryptionKey`) or how common they are.

## Workshop

### Takeaway
Workshop items are published files.
- **Listing:** `PublishedFile.GetUserFiles` (subscriptions) or `GetDetails` gives `hcontent_file` (or a legacy `file_url`).
- **Downloading:** fetch the item through the depot pipeline as depot = appid, manifest = `hcontent_file`. DepotDownloader does exactly this.
- **Where games find it:** games locate items only by asking `ISteamUGC` (`GetSubscribedItems` / `GetItemInstallInfo`), and Valve says the Steam client downloads them. Without the client, Skiff must download items itself and give the game a steam_api that answers those calls with Skiff's folders. The conventional path is `steamapps/workshop/content/<appid>/<publishedfileid>`.

### Cited Findings
- Games enumerate items with `GetNumSubscribedItems` / `GetSubscribedItems`, check them with `GetItemState` (`k_EItemStateInstalled`, `k_EItemStateNeedsUpdate`), and call `GetItemInstallInfo` "to get the installed location and read the data directly from that folder". `DownloadItem` and `ItemInstalled_t` also exist. Valve: "Workshop item downloads are executed via the Steam Client and happen automatically". — [Steamworks: Workshop implementation](https://partner.steamgames.com/doc/features/workshop/implementation)
- DepotDownloader supports `-app <id> -pubfile <id>`, which "will automatically resolve to UGC id", and `-ugc <id>`. — [DepotDownloader README](https://github.com/SteamRE/DepotDownloader/blob/master/README.md)
- DepotDownloader's `ProcessPublishedFileAsync` works like this:
  1. Call GetPublishedFileDetails and recurse into children (collections).
  2. If `file_url` is set, download it over HTTP.
  3. Otherwise, if `hcontent_file > 0`, call `DownloadAppAsync(appId, [(appId, hcontent_file)])`, using the app id as the depot id and `hcontent_file` as the manifest id.

  — [DepotDownloader ContentDownloader.cs](https://github.com/SteamRE/DepotDownloader/blob/master/DepotDownloader/ContentDownloader.cs)
- node-steam-user has `getPublishedFileDetails(ids)`. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)
- `Player.GetOwnedGames` returns `has_workshop` per game, which tells Skiff when to show a Workshop tab. — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

### Inferences
- Skiff can reuse its Steam depot downloader for Workshop items once it has manifest request codes for the UGC manifest.
- With a Goldberg/GSE-style emulator, mods go in the emulator's configured workshop/mods directory so its `ISteamUGC` reports them.

### Gaps
- I did not fetch the `IPublishedFileService` protos (`GetUserFiles` subscription filter `type=mysubscriptions`, `GetDetails` fields), so their exact field names are unverified.
- I did not verify the `steamapps/workshop/content/<appid>/<id>` layout or `appworkshop_<appid>.acf` in a primary source this session.

## Other: notifications, profile, web session, Steam Input

### Takeaway
- **Profile:** level, badges and profile items come from unified `Player.*` methods.
- **Web session:** a steamcommunity/store session for the in-app store web view comes from the logged-on CM session (node-steam-user `webLogOn` → `sessionID` plus cookies).
- **Notifications:** not researched in depth.
- **Steam Input:** out of scope, because it runs inside the Steam client process rather than on any server protocol.

### Cited Findings
- Profile:
  - `Player.GetGameBadgeLevels(appid)` → `player_level` and badges {`level`, `series`, `border_color`}.
  - Level also appears in `GetMiniprofileData`.
  - Badges: `GetCommunityBadgeProgress`, `GetFavoriteBadge` / `SetFavoriteBadge`.
  - Profile items: `GetProfileItemsOwned` / `GetProfileItemsEquipped`.
  - Social: `GetFriendsGameplayInfo` ("friends who play this").

  — [PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)
- node-steam-user: `getSteamLevels(steamids)` works for non-friends; `getEquippedProfileItems`; `webLogOn()` emits `webSession` with `sessionID` and a `cookies` array, automatically on logon unless a `webLogonToken` was used. — [NSU-README](https://github.com/DoctorMcKay/node-steam-user/blob/master/README.md)
- WinNative uses `Player.GetProfileItemsEquipped#1` for the avatar frame and profile background. — [WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)

### Inferences
- **Steam Input is out of scope.** Steam Input is the client remapping physical controllers (via its own HID access and a virtual gamepad), configured from Workshop-hosted controller configs. The CM only carries metadata such as `controller_workshop_file_id` and controller counts in GamesPlayed ([PB-cs](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver.proto)). Reimplementing it would mean a full input-remapping stack, not a protocol client.
- **Web view cookies:** inject the `webSession` cookies (steamLoginSecure, sessionid) into the embedded web view's cookie store for both steamcommunity.com and store.steampowered.com.

### Gaps
- **Notifications:** I did not research the SteamNotification service (`SteamNotificationClient` / `GetSteamNotifications`) protos. Friend requests and chat can be driven from FriendsList relationship changes and IncomingMessage instead.

### Cross-cutting note (conflict)
- WinNative's Rust client sends rich presence with the unified `Player.SetRichPresence#1` ([WN-cm_client](https://github.com/The412Banner/Bannerlator/blob/main/app/src/main/cpp/bl-steam-client/rust/src/cm_client.rs)), but `steammessages_player.steamclient.proto` on master has no SetRichPresence RPC ([PB-player](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)). node-steam-user uses the legacy `ClientRichPresenceUpload` EMsg ([NSU-friends](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/friends.js)). Prefer the EMsg, which is documented in more than one implementation.
