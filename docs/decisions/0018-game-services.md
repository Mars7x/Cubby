# 0018: Game services behind one boundary

| Status | Accepted |
| --- | --- |
| Date | 2026-11-29 |
| Revisit | When a third service is added, or a service needs something no capability below describes |

## Context

Epic was the only service, and it shows. Outside `skiff-epic`, it is wired into:

- **The daemon:** it has no boundary. `Service::handle` sends each request
  straight to Epic code. Epic's catalogue data lives inside the shared
  library record (`Entry.epic`). The keyring, presence thread and startup
  hold one Epic account.
- **The protocol:** friends, profiles, status, presence and the store's web
  sign-in take no service, so they assume one Epic account. Achievement
  comparison takes Epic's catalogue `namespace`.
- **The window:** it decides what a game offers by matching `Source::Epic`
  (Verify, Uninstall, Saves, Add-ons, Achievements). It names Epic in places
  (`Place::Epic`, `Place::Store`), in dozens of strings, and in its colours
  (`Theme::store`).
- **The web helper:** Epic's page selectors, launcher link scheme and allowed
  hosts are compiled in.

Steam is next. Adding it today means editing every one of those places, and
removing Epic would mean the same.

## Decision

A **service** is one source of games (Epic, later Steam). Everything
specific to it lives in its own crate and one module of the daemon. The
protocol and the window know services only by what the daemon says about
them.

1. **One service per crate and daemon module.**
   - The service's API client stays its own crate (`skiff-epic`, later
     `skiff-steam`).
   - In `skiffd`, `services/epic/` implements the `GameService` trait:
     - account and sign-in
     - library sync and art
     - an install plan and its chunk source
     - launch arguments
   - Optional parts are traits of their own, which a service returns if it
     has them:
     - `CloudSaves` (beneath the generic backup engine)
     - `Achievements`
     - `Social` (friends, profiles, presence)
     - `ShopSite` (its site's address, hosts, page rules and sign-in)
   - `Service` holds the registered services, keyed by `Source`. It
     dispatches by the game's source, or by the source a request names.
   - Each service is a Cargo feature of `skiffd` (`epic` and `steam`, on by
     default).
     Removing one takes three steps:
     - turn its feature off;
     - delete its crate and module;
     - remove its registration line.
2. **Service-neutral protocol (version 17).**
   - `Request::Services` answers with each service's `ServiceInfo`:
     - its source, name and badge;
     - its capabilities (verify, uninstall, add-ons, cloud saves,
       achievements, friends);
     - its web store, if it has one (home address, allowed hosts, launcher
       link scheme, page rules, colours).
   - The social requests and events (`Friends`, `Profile`, the status
     requests, `Befriend`, `Unfriend`, `AddFriend`), `WebSignIn` and
     `CompareAchievements` name their source.
   - The service's own ids are opaque strings: `namespace` becomes
     `achievement_set`.
   - The Chromium download is renamed for what it is:
     - `SetUpStore` becomes `SetUpWebRuntime`;
     - `StoreSetup` becomes `WebRuntimeSetup`.
3. **Per-service data out of the shared library record.**
   - `Entry.epic` moves to the service's own file next to the library
     (`library/epic.json`), read and written only by that service.
   - The service's library record is migrated once on first start.
4. **The window draws from capabilities.**
   - The sidebar's places come from the services:
     - `Place::Games(source)` replaces `Place::Epic`;
     - `Place::Shop(source)` replaces `Place::Store`.
   - A game's tabs, menu items and badge come from its service's
     capabilities.
   - Strings use the service's name, not "Epic".
   - Settings lists an account row per service.
   - The store's colours are the service's web palette.
   - `store_page.rs` splits into a generic web view (`web.rs`) and the
     shop's page (`shop_page.rs`), from what the protocol says about the
     site.
   - No file outside a service's own crate and module names a service.
5. **A service counts only while signed in.** There's no switch for the
   whole service: signing in turns it on, and signing out turns it off.
   Signed in, each part it has gets a switch of its own under its row
   (option BJ), kept in the preferences (`Preferences::services`, all on
   until changed):
   - games in your library;
   - shop in the sidebar;
   - friends and status. Off, Skiff also leaves the service's chat, so
     friends see you as offline. Signed out, or
   never signed in, the window shows nothing of it:
   - no shop;
   - no people button or friends;
   - no Saves, Add-ons or Achievements tabs.

   Its place in the sidebar stays only while games of it are still
   installed, and those can still be uninstalled. Someone who uses Skiff
   only for their own games sees only those.
6. **Social and achievements are per service, shown together.** Steam's
   friends and achievements will sit beside Epic's, so neither is "the"
   account.
   - Each service with `Social` keeps its own account, friends and
     presence connection.
   - A friend is `(source, account id)`.
   - The window's friends panel (now the Friends place) lists every service's friends together:
     - each friend carries its service's badge;
     - requests are grouped by service;
     - your status is set per service, or for all at once.
   - A profile is `(source, account id)`. Its games compare against your
     library on that service.
   - Achievements are per game and come from its service. A game owned on
     two services is two games, as it is in the library.
   - The UI's state holds accounts, friends and own status keyed by
     source, never in one Epic slot.
7. **The web helper takes its rules from the window.**
   - `ToWeb::Open` carries the site's allowed hosts, its launcher scheme and
     its page rules (CSS to hide, and the hand-off script).
   - The helper's script keeps only the generic parts: scrollbar, selection
     colour and scroll reports.
8. **Housekeeping, done first, with no change in behaviour.**
   - Helpers shared across the daemon leave `epic.rs` for `util.rs`:
     - `file_safe`, `unix_now`, `in_parallel`, `store_error`;
     - one picture cache in place of three.
   - "Store" keeps one meaning (the window's state). The web shop becomes
     "shop".
   - `view/game.rs` (2,100 lines) splits by tab into `view/game/`.
   - Navigation types leave `root.rs` for `navigation.rs`.

Each step is its own commit, and the tests pass after each. Step 8 comes
first, then 2, 3 and 1 together (the trait needs the protocol), then 4
to 7.

## Consequences

- **Adding Steam** means a crate, a module implementing the traits it can,
  and a registration line. The window needs no change for anything the
  capabilities already describe.
- **Removing Epic** means turning off a feature and deleting its crate and
  module. A test build without the feature keeps that honest.
- **The protocol version moves to 17.** Window and daemon are built
  together, so nothing outside this repository is affected.
- **Library migration:** the record migration is one-way. A backup of the
  old library file is kept beside it.
- **More indirection:** dyn traits and capability checks instead of direct
  calls. The cost is negligible next to network and disk work.

## Progress

Done (2026-11-29):

- **Housekeeping:**
  - `util.rs` holds the shared helpers;
  - the web shop is "shop" throughout;
  - `view/game/` has a file per tab;
  - `view/navigation.rs` holds the places and history.
- **Protocol 17:**
  - `Services`, with `Features` and `Shop`;
  - `Person`, with each `Friend` carrying its source;
  - the social requests and events name their source;
  - `achievement_set` replaces `namespace`;
  - `ShopLink` and `WebSignIn(source)`;
  - `SetUpWebRuntime`.
- **Daemon:**
  - `services/` holds the `GameService`, `Social` and `ShopSite` traits and the list of services.
  - Epic lives in `services/epic/`: its account, sync, friends, presence and achievements, and its shop's rules and link parsing.
  - The account, social, shop and achievements requests go through the list.
  - Launch arguments and umu's store name come from the game's service.
- **Window:**
  - The sidebar's service and shop places, the Settings account rows, and a game's tabs, menu items and badge come from the services' features.
  - Accounts, friends, status, profiles and comparisons are kept per source; friends are merged for the panel.
  - Strings use the service's name.
  - The shop's colours are made from its page colour.
  - A UI test shows a build without the service shows none of it.
- **Cloud saves:**
  - `SaveRules`, `SaveFile` and the time stamps saves are named by moved to `skiff-core`.
  - The `CloudSaves` trait gives a service's side: the rules, an account folder variable, list, download and upload.
  - Epic's part is `services/epic/saves.rs`; `saves.rs` names no service.
- **Installs and sizes:**
  - The `Installs` trait gives a service's builds as a neutral `Build`: the engine's plan, each file's install tags, a chunk source, and a record to keep.
  - It also reads kept records back, chooses optional parts' tags, and measures sizes.
  - `installs.rs` and `drives.rs` name no service.
  - Epic's side is `services/epic/installs.rs`: manifests, CDN chunks, selective downloads, DLC builds and the kept sizes.
  - Kept records stay where they were (`manifests/epic/`), so installed games are untouched.
- **Integrations (Settings):**
  - A row per service.
  - Signed in, a switch per part: games, shop, friends and status.
  - Protocol 18.
- **Web helper:** it takes the site's hosts, launcher scheme, hidden parts and hand-off script from the window (`skiff_web::Site`), and names no service.

- **Startup, keyring and library record:**
  - `States` holds each service's running state (Epic's account and chat).
  - `GameService::start`, `refresh` and `game_exited` replace calls by name.
  - The keyring is shared by the services that sign in (`keyring.rs`, the
    `keyring` feature).
  - A library entry's service data is `Records`, flattened under the service's key, so `library.json` reads and writes as before. A copy of a real library round-tripped exactly.
- **The `epic` feature:**
  - It makes `skiff-epic` and what only Epic uses (the keyring, its chat's WebSocket, TLS and XML) optional.
  - `cargo test -p skiffd --no-default-features` builds and passes with no service.

Nothing names Epic outside `services/epic/` and `skiff-epic` but the list of services (`services/mod.rs`) and tests that use Epic's data as fixtures. Steam is a module beside it (`services/steam/`, [0021](0021-steam.md)).
