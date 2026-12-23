//! The Epic account: its session in the system keyring (`keyring.rs`),
//! signing in and out, and keeping the library's Epic games in step with
//! what the account owns.
//!
//! Requests to Epic block, so they never run under the service's locks: the
//! session and client are copied out, the requests made, and the results
//! applied after. The library sync runs on its own thread ([`start_sync`]),
//! after signing in, when a client asks ([`cubby_proto::Request::Refresh`]),
//! and every hour.

pub(crate) mod achievements;
pub(crate) mod friends;
mod installs;
pub(crate) mod presence;
pub(crate) mod record;
mod saves;
mod service;

pub(crate) use service::Epic;

/// What Epic keeps while the daemon runs: the account, and presence on
/// Epic's chat.
#[derive(Debug)]
pub(crate) struct State {
    pub(crate) account: Mutex<EpicAccount>,
    pub(crate) presences: Mutex<presence::Presences>,
}

impl Default for State {
    fn default() -> Self {
        State {
            account: Mutex::new(EpicAccount::in_memory()),
            presences: Mutex::default(),
        }
    }
}

impl State {
    /// The account as kept in `data`, its session from the keyring.
    pub(crate) fn open(folders: &crate::Folders) -> io::Result<State> {
        Ok(State {
            account: Mutex::new(EpicAccount::open(folders)?),
            presences: Mutex::default(),
        })
    }

    /// Kept in `folder`, for tests that need the account's folders.
    #[cfg(test)]
    pub(crate) fn in_folder(folder: &Path) -> State {
        State {
            account: Mutex::new(EpicAccount::in_folder(folder)),
            presences: Mutex::default(),
        }
    }
}

impl Service {
    pub(crate) fn epic(&self) -> std::sync::MutexGuard<'_, EpicAccount> {
        // Changes to the account roll back on failure, as the library's.
        crate::util::lock(&self.services.epic.account)
    }
}

use crate::Service;
use crate::library::Entry;
use crate::util::{extension, file_safe, in_parallel, kind, unix_now};
use cubby_core::{Artwork, Game, GameId, InstallState, Platform, Playtime, Source};
use cubby_epic::{Client, Details, Images, LibraryItem, Session};
use cubby_proto::{Account, Error, ErrorKind, Event, Response};
use record::{Catalog, EpicItem, SaveFolder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// The format version of `epic.json`; see [`crate::Library`]'s.
const FORMAT: u32 = 1;
const FILE_NAME: &str = "epic.json";
/// The session's place in the system keyring.
const KEYRING: crate::keyring::Item = crate::keyring::Item {
    account: "epic",
    label: "Cubby: Epic Games sign-in",
};
/// How often the library is checked against Epic without being asked.
const SYNC_EVERY: Duration = Duration::from_secs(60 * 60);
/// How many requests to Epic run at once during a sync.
/// The rule deciding which owned items are games. When it changes, the next
/// sync asks the catalogue about everything once more, so items the new
/// rule leaves out (Spotify, under rule 1) leave the library.
///
/// Rule 2 also notes each game's DLC, so items already filed as not games
/// are asked about once more; rule 3 asks every game again for its
/// description (falling back to the catalogue item's) and store page.
const GAME_RULE: u32 = 3;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    format: u32,
    /// The signed-in account's tokens: kept in the keyring, never here.
    #[serde(skip)]
    session: Option<Session>,
    /// App names the account owns that aren't games (DLC, add-ons), so a
    /// sync doesn't ask the catalogue about them again.
    #[serde(default)]
    not_games: BTreeSet<String>,
    /// The [`GAME_RULE`] the library was last fully checked under.
    #[serde(default)]
    rule: u32,
}

/// The Epic account the service signs in with, its session in the system
/// keyring and what a sync remembers in `epic.json`, and the client that
/// talks to Epic.
#[derive(Debug)]
pub(crate) struct EpicAccount {
    saved: Saved,
    file: Option<PathBuf>,
    /// Whether the session lives in the system keyring; tests keep it in
    /// memory.
    keyring: bool,
    /// Where Epic games' pictures are kept; `None` keeps none (tests).
    pub(crate) art: Option<PathBuf>,
    /// Where installed games' manifests are kept, for verifying, updating
    /// and removing them; `None` keeps none (tests).
    manifests: Option<PathBuf>,
    client: Client,
    /// Wakes the sync thread, once one runs.
    sync: Option<mpsc::Sender<()>>,
    /// Why it was signed out without the user asking, until signed in
    /// again or the user signs out.
    pub(crate) signed_out: Option<String>,
}

impl EpicAccount {
    /// The account: its session from the system keyring, what a sync
    /// remembers from the data folder; pictures go in the cache's
    /// `art/epic`. Signed out
    /// if the keyring has no session, or can't be used (the service says
    /// why on its error output, and signing in then says why too).
    ///
    /// Blocks on the keyring: call it off async threads.
    pub(crate) fn open(folders: &crate::Folders) -> io::Result<EpicAccount> {
        let mut account = EpicAccount::open_with(folders, true)?;
        match crate::keyring::load(KEYRING) {
            Ok(session) => account.saved.session = session,
            Err(err) => {
                eprintln!("cubbyd: signed out of Epic: {err}");
                account.signed_out = Some(crate::services::KEYRING_FAILED.into());
            }
        }
        Ok(account)
    }

    /// The account remembered in `folders`, its session in the keyring only
    /// if `keyring`.
    fn open_with(folders: &crate::Folders, keyring: bool) -> io::Result<EpicAccount> {
        let file = folders.data.join(FILE_NAME);
        let saved = match std::fs::read(&file) {
            Ok(bytes) => {
                let saved: Saved = serde_json::from_slice(&bytes).map_err(|err| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{} is damaged: {err}", file.display()),
                    )
                })?;
                if saved.format != FORMAT {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "{} is format {}, and this cubbyd reads format {FORMAT}",
                            file.display(),
                            saved.format
                        ),
                    ));
                }
                saved
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Saved {
                format: FORMAT,
                ..Saved::default()
            },
            Err(err) => return Err(err),
        };
        Ok(EpicAccount {
            saved,
            file: Some(file),
            keyring,
            art: Some(folders.cache.join("art").join("epic")),
            manifests: Some(folders.data.join("manifests").join("epic")),
            client: Client::new(),
            sync: None,
            signed_out: None,
        })
    }

    /// Kept in `folder`, the session out of the keyring: for tests that
    /// need its folders (manifests, pictures).
    #[cfg(test)]
    pub(crate) fn in_folder(folder: &Path) -> EpicAccount {
        EpicAccount::open_with(&crate::Folders::under(folder), false).expect("a test folder opens")
    }

    /// Signed out, never saved, keeping no pictures: for tests.
    pub(crate) fn in_memory() -> EpicAccount {
        EpicAccount {
            saved: Saved {
                format: FORMAT,
                ..Saved::default()
            },
            file: None,
            keyring: false,
            art: None,
            manifests: None,
            client: Client::new(),
            sync: None,
            signed_out: None,
        }
    }

    fn account(&self) -> Option<Account> {
        self.saved.session.as_ref().map(|session| Account {
            id: session.account_id.clone(),
            name: session.display_name.clone(),
        })
    }

    /// Keeps `session` (or forgets it, for `None`) in the keyring, and
    /// then in memory; nothing changes if the keyring fails.
    fn set_session(&mut self, session: Option<Session>) -> Result<(), String> {
        if self.keyring {
            match &session {
                Some(session) => crate::keyring::save(KEYRING, session)?,
                None => crate::keyring::delete(KEYRING)?,
            }
        }
        self.saved.session = session;
        Ok(())
    }

    /// Remembers `app_names` as not being games, and that the library was
    /// checked under `rule`, or nothing if saving fails.
    fn remember(&mut self, app_names: Vec<String>, rule: u32) -> io::Result<()> {
        let before = (self.saved.not_games.clone(), self.saved.rule);
        self.saved.not_games.extend(app_names);
        self.saved.rule = rule;
        self.save()
            .inspect_err(|_| (self.saved.not_games, self.saved.rule) = before)
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(&self.saved).map_err(io::Error::other)?;
        crate::disk::write_privately(file, &bytes)
    }
}

/// Starts the thread that keeps the library's Epic games in step with the
/// account: now, whenever [`Service::request_sync`] asks, and every hour.
pub(crate) fn start_sync(service: Arc<Service>) {
    let (wake, woken) = mpsc::channel();
    service.epic().sync = Some(wake);
    // Held weakly, so it ends with the service.
    let weak = Arc::downgrade(&service);
    let started = std::thread::Builder::new()
        .name("epic-sync".into())
        .spawn(move || {
            loop {
                let Some(service) = weak.upgrade() else {
                    return;
                };
                if let Err(err) = service.sync_epic() {
                    eprintln!("cubbyd: couldn't sync the Epic library: {err}");
                }
                drop(service);
                match woken.recv_timeout(SYNC_EVERY) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Requests that piled up during that sync are one.
                        while woken.try_recv().is_ok() {}
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    if let Err(err) = started {
        eprintln!("cubbyd: couldn't start keeping Epic games in step: {err}");
    }
}

impl Service {
    pub(crate) fn sign_in_url(&self, source: Source) -> Result<Response, Error> {
        epic_only(source)?;
        Ok(Response::SignInUrl(cubby_epic::sign_in_url()))
    }

    /// Signs in with the code from Epic's page (or the whole page, pasted).
    pub(crate) fn sign_in(&self, source: Source, pasted: &str) -> Result<Response, Error> {
        epic_only(source)?;
        let code = cubby_epic::authorization_code(pasted).ok_or_else(|| {
            Error::new(
                ErrorKind::Invalid,
                "Epic's page didn't end on a sign-in code. Sign in again",
            )
        })?;
        let client = self.epic().client.clone();
        let session = client.sign_in(&code).map_err(|err| match err {
            cubby_epic::Error::SignedOut(_) => Error::new(
                ErrorKind::Store,
                "Epic didn't accept that code: each one works once, for a few minutes. \
                 Sign in again for a new one",
            ),
            err => store_error(err),
        })?;
        self.epic().set_session(Some(session)).map_err(|err| {
            Error::new(ErrorKind::Io, format!("couldn't keep the sign-in: {err}"))
        })?;
        self.epic().signed_out = None;
        self.account_changed(Source::Epic);
        self.request_sync();
        Ok(Response::Account(
            crate::services::find(Source::Epic)?.account(self),
        ))
    }

    /// Signs out: ends the session at Epic, forgets its tokens, and takes
    /// the Epic games that aren't installed out of the library.
    pub(crate) fn sign_out(&self, source: Source) -> Result<Response, Error> {
        epic_only(source)?;
        let (session, client) = {
            let epic = self.epic();
            (epic.saved.session.clone(), epic.client.clone())
        };
        if let Some(session) = session {
            // The tokens are forgotten either way.
            let _ = client.sign_out(&session);
        }
        self.epic().set_session(None).map_err(|err| {
            Error::new(ErrorKind::Io, format!("couldn't forget the sign-in: {err}"))
        })?;
        let removed = self.edit_library(|entries| {
            let gone: Vec<GameId> = entries
                .values()
                .filter(|entry| {
                    entry.game.id.source() == Source::Epic
                        && entry.game.install == InstallState::NotInstalled
                })
                .map(|entry| entry.game.id.clone())
                .collect();
            for id in &gone {
                entries.remove(id);
            }
            gone
        })?;
        for id in removed {
            self.publish(Event::GameRemoved(id));
        }
        self.epic().signed_out = None;
        self.account_changed(Source::Epic);
        Ok(Response::Done)
    }

    /// Asks the sync thread to check the library against Epic now.
    pub(crate) fn request_sync(&self) {
        if let Some(wake) = &self.epic().sync {
            let _ = wake.send(());
        }
    }

    /// The Epic client, cloned so no lock is held while it waits on the
    /// network.
    pub(crate) fn epic_client(&self) -> Client {
        self.epic().client.clone()
    }

    /// The session, refreshed if it's about to run out; `None` when signed
    /// out, or when Epic no longer takes the session (the user is told, by
    /// the account changing).
    pub(crate) fn fresh_session(&self) -> Result<Option<Session>, Error> {
        let (session, client) = {
            let epic = self.epic();
            (epic.saved.session.clone(), epic.client.clone())
        };
        let Some(session) = session else {
            return Ok(None);
        };
        let now = unix_now();
        if !session.needs_refresh(now) {
            return Ok(Some(session));
        }
        if !session.can_refresh(now) {
            self.session_ended();
            return Ok(None);
        }
        match client.refresh(&session) {
            Ok(fresh) => {
                self.epic()
                    .set_session(Some(fresh.clone()))
                    .map_err(|err| {
                        Error::new(ErrorKind::Io, format!("couldn't keep the sign-in: {err}"))
                    })?;
                Ok(Some(fresh))
            }
            Err(cubby_epic::Error::SignedOut(_)) => {
                self.session_ended();
                Ok(None)
            }
            Err(err) => Err(store_error(err)),
        }
    }

    /// Epic no longer takes the session: forget it, keeping the games, so
    /// signing in again picks up where it was.
    fn session_ended(&self) {
        {
            let mut epic = self.epic();
            let _ = epic.set_session(None);
            epic.signed_out = Some("Your sign-in expired".into());
        }
        self.account_changed(Source::Epic);
    }

    /// Brings the library's Epic games in step with what the account owns:
    /// new games added (and their pictures fetched), builds noted, and games
    /// no longer owned removed unless they're installed.
    pub(crate) fn sync_epic(&self) -> Result<(), Error> {
        let Some(session) = self.fresh_session()? else {
            return Ok(());
        };
        let (client, art, not_games, recheck) = {
            let epic = self.epic();
            (
                epic.client.clone(),
                epic.art.clone(),
                epic.saved.not_games.clone(),
                epic.saved.rule < GAME_RULE,
            )
        };
        let owned = match client.library(&session) {
            Ok(owned) => owned,
            Err(cubby_epic::Error::SignedOut(_)) => {
                self.session_ended();
                return Ok(());
            }
            Err(err) => return Err(store_error(err)),
        };
        let builds = client.windows_builds(&session).map_err(store_error)?;
        let owned = unique(owned);

        // The catalogue is asked about items not yet in the library, games
        // still without their box or key art (a picture that failed last
        // time), and games Epic has published a new build of since it was
        // last asked (their details, art, description and save folder may
        // have changed with it); about everything, once, after the game
        // rule changes.
        let wanted: Vec<LibraryItem> = {
            let library = self.library();
            owned
                .iter()
                .filter(|item| recheck || !not_games.contains(&item.app_name))
                .filter(|item| {
                    epic_id(&item.app_name).is_some_and(|id| {
                        recheck
                            || library.get(&id).is_none_or(|entry| {
                                let build = builds.get(&item.app_name).cloned().unwrap_or_default();
                                entry.game.art.cover.is_none()
                                    || entry.game.art.hero.is_none()
                                    || entry
                                        .services
                                        .epic
                                        .as_ref()
                                        .and_then(|epic| epic.catalog.as_ref())
                                        .is_none_or(|catalog| {
                                            catalog.build != build
                                                || catalog.ownership_token.is_none()
                                        })
                            })
                    })
                })
                .cloned()
                .collect()
        };
        let details: Vec<(LibraryItem, Result<Details, cubby_epic::Error>)> =
            in_parallel(wanted, |item| {
                let details = client.details(&session, &item);
                (item, details)
            });

        let found_not_games: Vec<String> = details
            .iter()
            .filter(|(_, details)| details.as_ref().is_ok_and(|details| !details.is_game))
            .map(|(item, _)| item.app_name.clone())
            .collect();
        let all_answered = details.iter().all(|(_, details)| details.is_ok());
        if !found_not_games.is_empty() || (recheck && all_answered) {
            let rule = if recheck && all_answered {
                GAME_RULE
            } else {
                self.epic().saved.rule
            };
            let _ = self.epic().remember(found_not_games.clone(), rule);
        }
        let answered: Vec<(LibraryItem, Details)> = details
            .into_iter()
            .filter_map(|(item, details)| details.ok().map(|details| (item, details)))
            .collect();
        // DLC names the game it belongs to.
        let dlc: Vec<(LibraryItem, Details)> = answered
            .iter()
            .filter(|(_, details)| !details.is_game && details.main_game.is_some())
            .cloned()
            .collect();
        let games: Vec<(LibraryItem, Details)> = answered
            .into_iter()
            .filter(|(_, details)| details.is_game)
            .collect();

        let owned_ids: HashSet<GameId> = owned
            .iter()
            .filter_map(|item| epic_id(&item.app_name))
            .collect();
        let (changed, removed) = self.edit_library(|entries| {
            let (mut changed, removed) = apply_ownership(
                entries,
                &owned,
                &owned_ids,
                &games,
                &found_not_games,
                &builds,
            );
            for game in note_dlc(entries, &dlc, &builds) {
                if !changed.iter().any(|held: &Game| held.id == game.id) {
                    changed.push(game);
                }
            }
            (changed, removed)
        })?;
        for game in changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        for id in removed {
            self.publish(Event::GameRemoved(id));
        }
        self.queue_updates();

        // Descriptions: with the rest of the catalogue's details (a new game,
        // a new build), and for games never described. One the store has
        // none for keeps an empty one; a failed request keeps what was there
        // and is retried at the next sync. A game changes only if its text
        // did.
        let asked: HashSet<&str> = games
            .iter()
            .map(|(item, _)| item.app_name.as_str())
            .collect();
        let undescribed: Vec<(LibraryItem, String)> = {
            let library = self.library();
            owned
                .iter()
                .filter_map(|item| {
                    let entry = library.get(&epic_id(&item.app_name)?)?;
                    (asked.contains(item.app_name.as_str()) || entry.game.description.is_none())
                        .then(|| (item.clone(), entry.game.title.clone()))
                })
                .collect()
        };
        // An offer describes a game best; some (Fortnite) have only the
        // catalogue item's own. The store page is asked for alongside.
        type Described = (String, Option<String>, Option<Option<String>>);
        let described: Vec<Described> = in_parallel(undescribed, |(item, title)| {
            let description = client
                .description(&session, &item, &title)
                .and_then(|text| {
                    if text.is_empty() {
                        client
                            .details(&session, &item)
                            .map(|details| details.description)
                    } else {
                        Ok(text)
                    }
                })
                .ok();
            let page = client.store_page(&item.namespace).ok();
            (item.app_name, description, page)
        });
        if !described.is_empty() {
            let changed = self.edit_library(|entries| {
                described
                    .into_iter()
                    .filter_map(|(app_name, description, page)| {
                        let entry = entries.get_mut(&epic_id(&app_name)?)?;
                        let before = (
                            entry.game.description.clone(),
                            entry.game.store_page.clone(),
                        );
                        if let Some(description) = description {
                            entry.game.description = Some(description);
                        }
                        if let Some(page) = page {
                            entry.game.store_page = page;
                        }
                        (before
                            != (
                                entry.game.description.clone(),
                                entry.game.store_page.clone(),
                            ))
                            .then(|| entry.game.clone())
                    })
                    .collect::<Vec<Game>>()
            })?;
            for game in changed {
                self.publish(Event::GameChanged(Box::new(game)));
            }
        }

        // Pictures last: the games show at once, their art as it arrives.
        let Some(art) = art else {
            return Ok(());
        };
        let pictures: Vec<(GameId, Artwork)> = in_parallel(games, |(item, details)| {
            let id = epic_id(&item.app_name);
            let artwork = fetch_art(&client, &art, &item.app_name, &details.images);
            (id, artwork)
        })
        .into_iter()
        .filter_map(|(id, artwork)| Some((id?, artwork)))
        .filter(|(_, artwork)| *artwork != Artwork::default())
        .collect();
        let changed = self.edit_library(|entries| {
            pictures
                .into_iter()
                .filter_map(|(id, artwork)| {
                    let entry = entries.get_mut(&id)?;
                    // A picture that failed this time keeps the one before.
                    let art = &mut entry.game.art;
                    let before = art.clone();
                    art.cover = artwork.cover.or(before.cover.clone());
                    art.hero = artwork.hero.or(before.hero.clone());
                    (*art != before).then(|| entry.game.clone())
                })
                .collect::<Vec<Game>>()
        })?;
        for game in changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        Ok(())
    }
}

/// What installing or updating an Epic game needs: the client, where the
/// current build is, and its manifest, raw and read.
pub(crate) struct EpicBuild {
    pub(crate) client: Client,
    pub(crate) build: cubby_epic::Build,
    pub(crate) bytes: Vec<u8>,
    pub(crate) manifest: cubby_epic::Manifest,
}

impl Service {
    /// The current Windows build of `game`, with its manifest.
    pub(crate) fn epic_build(&self, game: &GameId) -> Result<EpicBuild, Error> {
        let session = self.fresh_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "sign in to Epic to install its games",
            )
        })?;
        let place = self
            .library()
            .get(game)
            .and_then(|entry| entry.services.epic.clone())
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::Store,
                    "Cubby hasn't found this game in Epic's catalogue yet; try again after \
                     the library refreshes",
                )
            })?;
        let item = LibraryItem {
            app_name: game.key().to_owned(),
            namespace: place.namespace,
            catalog_item_id: place.catalog_item_id,
        };
        let client = self.epic().client.clone();
        let build = client.build(&session, &item).map_err(store_error)?;
        // The install dialog's sizes read this build's manifest moments
        // before its install asks again: big games' are tens of megabytes.
        let (bytes, manifest) = match recent_manifest(game, &build.version) {
            Some(known) => known,
            None => {
                let (bytes, manifest) = client.manifest(&build).map_err(store_error)?;
                keep_manifest(game, &build.version, &bytes, &manifest);
                (bytes, manifest)
            }
        };
        Ok(EpicBuild {
            client,
            build,
            bytes,
            manifest,
        })
    }

    /// The arguments Epic's launcher gives a game when it starts it: a
    /// one-time sign-in code and who's playing, as legendary passes them;
    /// for a game whose DRM checks it, an ownership token, in a file named
    /// by `-epicovt` (as `windows` sees it, under Proton); then the build's
    /// own. Without a session (signed out, offline) only the build's: games
    /// that need Epic online then say so themselves. Also returns notes for
    /// the game's log.
    /// The store's own arguments for an installed Epic game, from the
    /// manifest it was installed from.
    pub(crate) fn installed_launch_command(&self, game: &GameId) -> Option<String> {
        let bytes = std::fs::read(self.manifest_file(game)?).ok()?;
        Some(cubby_epic::Manifest::parse(&bytes).ok()?.launch_command)
    }

    pub(crate) fn epic_launch_arguments(
        &self,
        game: &GameId,
        launch_command: &str,
        windows: bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut arguments = Vec::new();
        let mut notes = Vec::new();
        let session = self.fresh_session().ok().flatten();
        let client = self.epic().client.clone();
        let item = self
            .library()
            .get(game)
            .and_then(|entry| entry.services.epic.clone());
        if let Some(session) = session {
            match client.exchange_code(&session) {
                Ok(code) => {
                    arguments.extend([
                        "-AUTH_LOGIN=unused".to_owned(),
                        format!("-AUTH_PASSWORD={code}"),
                        "-AUTH_TYPE=exchangecode".to_owned(),
                        format!("-epicapp={}", game.key()),
                        "-epicenv=Prod".to_owned(),
                        "-EpicPortal".to_owned(),
                        format!("-epicusername={}", session.display_name),
                        format!("-epicuserid={}", session.account_id),
                        format!("-epiclocale={}", epic_locale()),
                    ]);
                    if let Some(item) = &item {
                        arguments.push(format!("-epicsandboxid={}", item.namespace));
                    }
                }
                Err(err) => notes.push(format!("starting without Epic's sign-in: {err}")),
            }
            let needs_token = item
                .as_ref()
                .and_then(|item| item.catalog.as_ref())
                .and_then(|catalog| catalog.ownership_token)
                .unwrap_or(false);
            if needs_token && let Some(item) = &item {
                match self.ownership_token_file(game, &client, &session, item) {
                    Ok(file) => {
                        arguments.push(format!("-epicovt={}", game_path(&file, windows)));
                        notes.push("passed an ownership token (-epicovt)".to_owned());
                    }
                    Err(err) => notes.push(format!(
                        "couldn't get the ownership token this game's DRM checks, so it may not start: {err}"
                    )),
                }
            }
        }
        arguments.extend(launch_command.split_whitespace().map(str::to_owned));
        (arguments, notes)
    }

    /// Fetches `game`'s ownership token and writes it where the game can
    /// read it, readable by the user alone: `tokens/` in the data folder,
    /// removed when the game exits ([`Service::forget_ownership_token`]).
    fn ownership_token_file(
        &self,
        game: &GameId,
        client: &Client,
        session: &Session,
        item: &EpicItem,
    ) -> Result<PathBuf, String> {
        let file = self
            .ownership_token_path(game)
            .ok_or("this service has no data folder")?;
        let token = client
            .ownership_token(
                session,
                &LibraryItem {
                    app_name: game.key().to_owned(),
                    namespace: item.namespace.clone(),
                    catalog_item_id: item.catalog_item_id.clone(),
                },
            )
            .map_err(|err| err.to_string())?;
        crate::disk::write_privately(&file, &token).map_err(|err| err.to_string())?;
        Ok(file)
    }

    fn ownership_token_path(&self, game: &GameId) -> Option<PathBuf> {
        self.state().map(|state| {
            state
                .join("tokens")
                .join(format!("{}.ovt", file_safe(&game.to_string())))
        })
    }

    /// Removes `game`'s ownership token, once it has exited.
    pub(crate) fn forget_ownership_token(&self, game: &GameId) {
        if let Some(file) = self.ownership_token_path(game) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Where an installed Epic game's manifest is kept.
    pub(crate) fn manifest_file(&self, game: &GameId) -> Option<PathBuf> {
        self.epic()
            .manifests
            .as_ref()
            .map(|folder| folder.join(format!("{}.manifest", file_safe(game.key()))))
    }
}

/// `path` as a game sees it: under Proton (`windows`), through Wine's `Z:`
/// drive, which is the whole file system; otherwise as it is.
fn game_path(path: &Path, windows: bool) -> String {
    if windows {
        format!("Z:{}", path.display().to_string().replace('/', "\\"))
    } else {
        path.display().to_string()
    }
}

/// The last few build manifests read, by game and build version, so a
/// manifest read for the install dialog's sizes isn't downloaded again for
/// the install itself.
type KeptManifest = (GameId, String, Arc<(Vec<u8>, cubby_epic::Manifest)>);
static MANIFESTS: Mutex<Vec<KeptManifest>> = Mutex::new(Vec::new());
/// How many are kept: they can be tens of megabytes each.
const MANIFESTS_KEPT: usize = 2;

pub(crate) fn recent_manifest(
    game: &GameId,
    version: &str,
) -> Option<(Vec<u8>, cubby_epic::Manifest)> {
    let kept = MANIFESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.iter()
        .find(|(id, build, _)| id == game && build == version)
        .map(|(_, _, held)| (held.0.clone(), held.1.clone()))
}

pub(crate) fn keep_manifest(
    game: &GameId,
    version: &str,
    bytes: &[u8],
    manifest: &cubby_epic::Manifest,
) {
    let mut kept = MANIFESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    kept.retain(|(id, _, _)| id != game);
    kept.push((
        game.clone(),
        version.to_owned(),
        Arc::new((bytes.to_vec(), manifest.clone())),
    ));
    let surplus = kept.len().saturating_sub(MANIFESTS_KEPT);
    kept.drain(..surplus);
}

/// Adds the owned games not yet in `entries`, notes each Epic game's builds,
/// and removes Epic games no longer owned unless installed. Returns the
/// games added or changed, and the games removed.
fn apply_ownership(
    entries: &mut std::collections::BTreeMap<GameId, Entry>,
    owned: &[LibraryItem],
    owned_ids: &HashSet<GameId>,
    games: &[(LibraryItem, Details)],
    not_games: &[String],
    builds: &HashMap<String, String>,
) -> (Vec<Game>, Vec<GameId>) {
    let platforms = |app_name: &str| {
        if builds.contains_key(app_name) {
            vec![Platform::Windows]
        } else {
            Vec::new()
        }
    };
    let mut changed = Vec::new();
    for (item, details) in games {
        let Some(id) = epic_id(&item.app_name) else {
            continue;
        };
        let build = builds.get(&item.app_name).cloned().unwrap_or_default();
        // The sizes read from a build's manifest hold while the build does.
        let sizes = entries
            .get(&id)
            .and_then(|entry| entry.services.epic.as_ref())
            .and_then(|epic| epic.catalog.as_ref())
            .filter(|catalog| catalog.build == build)
            .and_then(|catalog| catalog.sizes.clone());
        let catalog = Catalog {
            build,
            saves: details.cloud_saves.clone().map(SaveFolder::from),
            sizes,
            ownership_token: Some(details.ownership_token),
        };
        let place = EpicItem {
            namespace: item.namespace.clone(),
            catalog_item_id: item.catalog_item_id.clone(),
            catalog: Some(catalog),
            dlc: entries
                .get(&id)
                .and_then(|entry| entry.services.epic.as_ref())
                .map(|epic| epic.dlc.clone())
                .unwrap_or_default(),
        };
        match entries.get_mut(&id) {
            Some(entry) => {
                entry.services.epic = Some(place);
                if entry.game.title != details.title {
                    entry.game.title = details.title.clone();
                    changed.push(entry.game.clone());
                }
            }
            None => {
                let game = Game {
                    id: id.clone(),
                    title: details.title.clone(),
                    platforms: platforms(&item.app_name),
                    art: Artwork::default(),
                    install: InstallState::NotInstalled,
                    playtime: Playtime::default(),
                    favourite: false,
                    description: None,
                    store_page: None,
                    extras: Default::default(),
                    app_grid: Default::default(),
                };
                changed.push(game.clone());
                entries.insert(
                    id,
                    Entry {
                        game,
                        executable: None,
                        settings: None,
                        services: crate::services::Records { epic: Some(place) },
                        saves_folder: None,
                        flatpak: None,
                        window_program: None,
                        window_app_id: None,
                        launcher: None,
                    },
                );
            }
        }
    }
    for item in owned {
        let Some(entry) = epic_id(&item.app_name).and_then(|id| entries.get_mut(&id)) else {
            continue;
        };
        // Its place, keeping what the catalogue said, and its DLC, if the
        // place holds.
        let (catalog, dlc) = entry
            .services
            .epic
            .take()
            .filter(|epic| {
                epic.namespace == item.namespace && epic.catalog_item_id == item.catalog_item_id
            })
            .map(|epic| (epic.catalog, epic.dlc))
            .unwrap_or_default();
        entry.services.epic = Some(EpicItem {
            namespace: item.namespace.clone(),
            catalog_item_id: item.catalog_item_id.clone(),
            catalog,
            dlc,
        });
        let before = entry.game.clone();
        entry.game.platforms = platforms(&item.app_name);
        // An installed game whose build Epic has moved on from has an
        // update waiting.
        if let InstallState::Installed(installation) = &mut entry.game.install {
            installation.update = builds
                .get(&item.app_name)
                .filter(|latest| **latest != installation.version)
                .cloned();
        }
        if entry.game != before && !changed.iter().any(|game| game.id == entry.game.id) {
            changed.push(entry.game.clone());
        }
    }
    let removed: Vec<GameId> = entries
        .values()
        .filter(|entry| {
            let key = entry.game.id.key();
            entry.game.id.source() == Source::Epic
                && (!owned_ids.contains(&entry.game.id) || not_games.iter().any(|app| app == key))
                && entry.game.install == InstallState::NotInstalled
        })
        .map(|entry| entry.game.id.clone())
        .collect();
    for id in &removed {
        entries.remove(id);
    }
    (changed, removed)
}

/// Notes each owned DLC under its game (the library entry whose catalogue
/// item it names as its main game), with whether it has files of its own.
/// Returns the games whose DLC changed.
fn note_dlc(
    entries: &mut std::collections::BTreeMap<GameId, Entry>,
    dlc: &[(LibraryItem, Details)],
    builds: &HashMap<String, String>,
) -> Vec<Game> {
    let mut changed = Vec::new();
    for (item, details) in dlc {
        let Some(main) = &details.main_game else {
            continue;
        };
        let Some(entry) = entries.values_mut().find(|entry| {
            entry
                .services
                .epic
                .as_ref()
                .is_some_and(|epic| epic.catalog_item_id == *main)
        }) else {
            continue;
        };
        let Some(epic) = entry.services.epic.as_mut() else {
            continue;
        };
        let noted = record::Dlc {
            app_name: item.app_name.clone(),
            title: details.title.clone(),
            namespace: item.namespace.clone(),
            catalog_item_id: item.catalog_item_id.clone(),
            installable: builds.contains_key(&item.app_name),
        };
        match epic
            .dlc
            .iter_mut()
            .find(|held| held.app_name == noted.app_name)
        {
            Some(held) if *held == noted => continue,
            Some(held) => *held = noted,
            None => epic.dlc.push(noted),
        }
        changed.push(entry.game.clone());
    }
    changed
}

/// Each app name once: an account's library can list one twice.
fn unique(items: Vec<LibraryItem>) -> Vec<LibraryItem> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.app_name.clone()))
        .collect()
}

fn epic_id(app_name: &str) -> Option<GameId> {
    GameId::new(Source::Epic, app_name).ok()
}

/// Downloads a game's pictures into `folder/APP_NAME/`, sized for how the
/// window shows them. A picture that fails is left out, and tried again on
/// the next sync.
fn fetch_art(client: &Client, folder: &Path, app_name: &str, images: &Images) -> Artwork {
    let folder = folder.join(file_safe(app_name));
    let fetch = |url: &Option<String>, name: &str, (width, height): (u32, u32)| {
        let url = url.as_ref()?;
        let bytes = client
            .picture(&sized(url, width, height))
            .or_else(|_| client.picture(url))
            .ok()?;
        let path = folder.join(format!(
            "{name}.{}",
            kind(&bytes).unwrap_or(extension(url).as_str())
        ));
        crate::disk::write_atomically(&path, &bytes).ok()?;
        Some(path)
    };
    Artwork {
        // Twice the window's sizes, for high-density screens.
        cover: fetch(&images.cover, "cover", (360, 480)),
        hero: fetch(&images.hero, "hero", (1920, 1080)),
        icon: None,
    }
}

/// `url` asking Epic's image server for a picture `width` by `height`.
fn sized(url: &str, width: u32, height: u32) -> String {
    let joiner = if url.contains('?') { '&' } else { '?' };
    format!("{url}{joiner}w={width}&h={height}&resize=1")
}

fn epic_only(source: Source) -> Result<(), Error> {
    match source {
        Source::Epic => Ok(()),
        _ => Err(Error::new(
            ErrorKind::Unsupported,
            "imported games have no account to sign in to",
        )),
    }
}

pub(crate) fn store_error(err: cubby_epic::Error) -> Error {
    let kind = match err {
        cubby_epic::Error::SignedOut(_) => ErrorKind::NotSignedIn,
        _ => ErrorKind::Store,
    };
    Error::new(kind, err.to_string())
}

/// The picture `fetch` gives, kept as `folder/name` (made file-safe) and
/// fetched only the first time; `None` if it can't be fetched.
pub(super) fn kept_picture(
    folder: &std::path::Path,
    name: &str,
    fetch: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<std::path::PathBuf> {
    let file = folder.join(crate::util::file_safe(name));
    if !file.exists() {
        let bytes = fetch()?;
        crate::disk::write_atomically(&file, &bytes).ok()?;
    }
    Some(file)
}

/// The desktop's language as Epic's launcher tells a game (`-epiclocale`):
/// its language code (`de`, from `de_DE.UTF-8`), as Legendary does;
/// English where none is set.
fn epic_locale() -> String {
    locale_language(
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .as_deref(),
    )
}

fn locale_language(locale: Option<&str>) -> String {
    let language = locale
        .and_then(|locale| locale.split(['_', '.', '@']).next())
        .filter(|language| {
            !language.is_empty()
                && *language != "C"
                && *language != "POSIX"
                && language.chars().all(|c| c.is_ascii_alphabetic())
        });
    language.unwrap_or("en").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_told_the_desktop_s_language() {
        assert_eq!(locale_language(Some("de_DE.UTF-8")), "de");
        assert_eq!(locale_language(Some("pt_BR")), "pt");
        assert_eq!(locale_language(Some("C.UTF-8")), "en");
        assert_eq!(locale_language(Some("POSIX")), "en");
        assert_eq!(locale_language(None), "en");
    }

    #[test]
    fn a_token_file_is_named_as_the_game_sees_it() {
        let file = Path::new("/home/me/.local/share/cubby/tokens/epic_Game.ovt");
        assert_eq!(
            game_path(file, true),
            "Z:\\home\\me\\.local\\share\\cubby\\tokens\\epic_Game.ovt"
        );
        assert_eq!(game_path(file, false), file.display().to_string());
    }

    #[test]
    fn a_manifest_just_read_is_reused_for_the_same_build() {
        let manifest = || {
            cubby_epic::Manifest::parse(&cubby_epic::pack("G", "a", "", 0, &[]).last().unwrap().1)
                .unwrap()
        };
        let game = |key: &str| GameId::new(Source::Epic, key).unwrap();
        keep_manifest(&game("Kept1"), "1.0", b"one", &manifest());
        assert_eq!(recent_manifest(&game("Kept1"), "1.0").unwrap().0, b"one");
        // Another build of it isn't this one.
        assert!(recent_manifest(&game("Kept1"), "2.0").is_none());
        // Only the last few are kept.
        keep_manifest(&game("Kept2"), "1.0", b"two", &manifest());
        keep_manifest(&game("Kept3"), "1.0", b"three", &manifest());
        assert!(recent_manifest(&game("Kept1"), "1.0").is_none());
        assert!(recent_manifest(&game("Kept3"), "1.0").is_some());
    }
    use std::collections::BTreeMap;

    fn item(app_name: &str) -> LibraryItem {
        LibraryItem {
            app_name: app_name.into(),
            namespace: "ns".into(),
            catalog_item_id: format!("{app_name}-id"),
        }
    }

    fn details(title: &str) -> Details {
        Details {
            title: title.into(),
            is_game: true,
            images: Images::default(),
            cloud_saves: None,
            ownership_token: false,
            main_game: None,
            description: String::new(),
        }
    }

    fn entry(id: &GameId, install: InstallState) -> Entry {
        Entry {
            game: Game {
                id: id.clone(),
                title: id.key().into(),
                platforms: Vec::new(),
                art: Artwork::default(),
                install,
                playtime: Playtime::default(),
                favourite: true,
                description: None,
                store_page: None,
                extras: Default::default(),
                app_grid: Default::default(),
            },
            executable: None,
            settings: None,
            services: Default::default(),
            saves_folder: None,
            flatpak: None,
            window_program: None,
            window_app_id: None,
            launcher: None,
        }
    }

    #[test]
    fn a_sync_adds_new_games_notes_builds_and_drops_what_isnt_owned() {
        let kept = epic_id("Kept").unwrap();
        let gone = epic_id("Gone").unwrap();
        let installed = epic_id("Installed").unwrap();
        let mut entries = BTreeMap::from([
            (kept.clone(), entry(&kept, InstallState::NotInstalled)),
            (gone.clone(), entry(&gone, InstallState::NotInstalled)),
            (
                installed.clone(),
                entry(
                    &installed,
                    InstallState::Installed(cubby_core::Installation {
                        path: "/games/installed".into(),
                        platform: Platform::Windows,
                        version: "1.0".into(),
                        size: cubby_core::ByteCount::ZERO,
                        update: None,
                        options: Vec::new(),
                        tags: None,
                    }),
                ),
            ),
        ]);
        let owned = [item("Kept"), item("New")];
        let owned_ids: HashSet<GameId> = owned
            .iter()
            .filter_map(|item| epic_id(&item.app_name))
            .collect();
        let games = [(item("New"), details("A New Game"))];
        let builds = HashMap::from([("Kept".to_owned(), "1.0".to_owned())]);

        let (changed, removed) =
            apply_ownership(&mut entries, &owned, &owned_ids, &games, &[], &builds);

        let new = &entries[&epic_id("New").unwrap()].game;
        assert_eq!(new.title, "A New Game");
        assert!(new.platforms.is_empty());
        // The kept game gains its Windows build and keeps its favourite.
        assert_eq!(entries[&kept].game.platforms, [Platform::Windows]);
        assert!(entries[&kept].game.favourite);
        // Not owned any more: gone unless it's on disk.
        assert_eq!(removed, std::slice::from_ref(&gone));
        assert!(!entries.contains_key(&gone));
        assert!(entries.contains_key(&installed));
        assert_eq!(changed.len(), 2);
    }

    #[test]
    fn the_catalogues_answer_is_kept_with_its_build() {
        let id = epic_id("Game").unwrap();
        let mut entries = BTreeMap::new();
        let owned = [item("Game")];
        let owned_ids = HashSet::from([id.clone()]);
        let mut described = details("Game");
        described.cloud_saves = Some(cubby_core::SaveRules {
            folder: "{AppData}/Game".into(),
            include: vec![],
            exclude: vec![],
        });
        let builds = HashMap::from([("Game".to_owned(), "1.0".to_owned())]);
        let games = [(item("Game"), described)];
        apply_ownership(&mut entries, &owned, &owned_ids, &games, &[], &builds);
        let catalog = entries[&id]
            .services
            .epic
            .as_ref()
            .unwrap()
            .catalog
            .clone()
            .unwrap();
        assert_eq!(catalog.build, "1.0");
        assert_eq!(catalog.saves.unwrap().folder, "{AppData}/Game");
        // A later sync that doesn't ask the catalogue keeps its answer.
        let newer = HashMap::from([("Game".to_owned(), "2.0".to_owned())]);
        apply_ownership(&mut entries, &owned, &owned_ids, &[], &[], &newer);
        let kept = entries[&id]
            .services
            .epic
            .as_ref()
            .unwrap()
            .catalog
            .clone()
            .unwrap();
        assert_eq!(
            kept.build, "1.0",
            "still as asked: the next sync asks again"
        );
    }

    #[test]
    fn an_owned_app_found_not_to_be_a_game_leaves_the_library() {
        let app = epic_id("Spotify").unwrap();
        let mut entries = BTreeMap::from([(app.clone(), entry(&app, InstallState::NotInstalled))]);
        let owned = [item("Spotify")];
        let owned_ids: HashSet<GameId> = [app.clone()].into();
        let (_, removed) = apply_ownership(
            &mut entries,
            &owned,
            &owned_ids,
            &[],
            &["Spotify".to_owned()],
            &HashMap::new(),
        );
        assert_eq!(removed, [app]);
        assert!(entries.is_empty());
    }

    #[test]
    fn pictures_are_sized() {
        assert_eq!(
            sized("https://cdn1.epicgames.com/a.jpg", 360, 480),
            "https://cdn1.epicgames.com/a.jpg?w=360&h=480&resize=1"
        );
        assert_eq!(
            sized("https://x/a?v=1", 1, 2),
            "https://x/a?v=1&w=1&h=2&resize=1"
        );
    }

    #[test]
    fn the_session_never_reaches_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        // Off the keyring: the test keeps the session in memory.
        let mut account =
            EpicAccount::open_with(&crate::Folders::under(folder.path()), false).unwrap();
        assert_eq!(account.account(), None);
        let session = Session {
            account_id: "id".into(),
            display_name: "Skipper".into(),
            access_token: "secret-access".into(),
            access_expires: 10,
            refresh_token: "secret-refresh".into(),
            refresh_expires: 20,
        };
        account.set_session(Some(session)).unwrap();
        assert_eq!(
            account.account(),
            Some(Account {
                id: "id".into(),
                name: "Skipper".into()
            })
        );
        account.remember(vec!["SomeDlc".into()], 1).unwrap();
        let file = folder.path().join("data").join(FILE_NAME);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("secret"), "{text}");
        assert!(text.contains("SomeDlc"));
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let reopened =
            EpicAccount::open_with(&crate::Folders::under(folder.path()), false).unwrap();
        assert_eq!(reopened.saved.session, None);
        assert!(reopened.saved.not_games.contains("SomeDlc"));
    }

    #[test]
    fn signing_in_to_imported_games_is_refused() {
        assert!(epic_only(Source::Imported).is_err());
        assert!(epic_only(Source::Epic).is_ok());
    }
}
