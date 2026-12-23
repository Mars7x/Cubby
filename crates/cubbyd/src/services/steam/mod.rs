//! Steam (decision 0021), through Cubby's own client of Steam's servers
//! (`cubby-steam`).
//!
//! - **Signing in:** in the window, with the account's name and password or
//!   a QR code the Steam app scans; Steam Guard's code or approval after.
//!   The refresh token goes in the system keyring, never a file.
//! - **The library:** the account's games and their playtime from Steam,
//!   their pictures and descriptions from its store; checked hourly, and
//!   when asked.
//! - **Installed games:** those Cubby installed itself, from Steam's
//!   content servers, on the branch chosen for each (`branches`), checked
//!   for updates with the library; and those the Steam client on this
//!   computer has, read from its own files every [`LOCAL_EVERY`].
//! - **Playing:** games Cubby installed run beside Steam's client, which
//!   Cubby runs hidden in its Flatpak (`client`, decision 0023). Games the
//!   user's own client installed start in place; online games with
//!   anti-cheat among them are handed to that client.

mod achievements;
mod anti_cheat_runtimes;
mod branches;
mod client;
mod friends;
mod installs;
mod launcher;
mod news;
mod redist;
mod saves;
mod service;
mod shaders;
mod sign_in;
mod tools;
mod workshop;
mod x86_linux;

pub(crate) use service::Steam;

use crate::Service;
use crate::library::Entry;
use crate::util::{extension, in_parallel, kind};
use cubby_core::{
    Artwork, ByteCount, Game, GameId, InstallState, Installation, Platform, Playtime, Source,
};
use cubby_proto::{Account, Error, ErrorKind, Event};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const FORMAT: u32 = 1;
const FILE_NAME: &str = "steam.json";
/// The sign-in's place in the system keyring.
const KEYRING: crate::keyring::Item = crate::keyring::Item {
    account: "steam",
    label: "Cubby: Steam sign-in",
};
/// How often the library is checked against Steam without being asked.
const SYNC_EVERY: Duration = Duration::from_secs(60 * 60);
/// How often the Steam client's installed games are read again.
const LOCAL_EVERY: Duration = Duration::from_secs(20);

/// What Steam keeps while the daemon runs.
#[derive(Debug, Default)]
pub(crate) struct State {
    account: Mutex<SteamAccount>,
    /// The session with Steam's servers, while it lasts.
    session: Mutex<Option<cubby_steam::Session>>,
    /// Held while signing on, so two callers don't sign on twice.
    signing_on: Mutex<()>,
    /// A sign-in under way.
    sign_in: Mutex<sign_in::Flow>,
    /// Where each game keeps its cloud saves (by game and whether it runs
    /// natively), once asked.
    save_locations: Mutex<HashMap<(GameId, bool), saves::SavePlaces>>,
    /// The account's friends, as the session says.
    people: Mutex<friends::People>,
    /// What installing a game's build for a system takes (download, size),
    /// once measured.
    sizes: Mutex<HashMap<(GameId, Platform), (u64, u64)>>,
    /// How each game is rated for Linux, once asked.
    compatibility: Mutex<HashMap<GameId, cubby_proto::Compatibility>>,
    /// Each game's news, kept a while (`news.rs`).
    news: news::NewsKept,
    /// Each game's Workshop items (`workshop.rs`).
    workshop: workshop::WorkshopKept,
    /// The Steam client Cubby runs hidden (`client.rs`).
    hidden: client::HiddenSteam,
    /// The anti-cheat runtimes checked this run (`anti_cheat_runtimes.rs`).
    tools_checked: tools::Checked,
    /// Launch metadata resolved for a compatible game installed by another
    /// Steam client. It stays in that installation and uses its existing
    /// prefix; no game files or client manifests are changed.
    external_launches: Mutex<HashMap<GameId, ExternalLaunch>>,
    /// The ratings kept from the last run have been read back.
    compatibility_read: std::sync::atomic::AtomicBool,
    /// The DLC a game's build for a system has that the account owns, as
    /// add-ons, once measured.
    dlc: Mutex<HashMap<(GameId, Platform), Vec<cubby_proto::OptionalPart>>>,
    /// The DLC the account was found to own (by app id): never asked again
    /// while the daemon runs. Those it didn't are asked each time, as it
    /// may have bought them since.
    dlc_owned: Mutex<BTreeSet<u32>>,
    /// The sizes and DLC kept from the last run have been read back.
    sizes_read: std::sync::atomic::AtomicBool,
    /// Every Steam game's sizes and DLC have been measured ahead this run.
    sizes_warmed: std::sync::atomic::AtomicBool,
}

#[derive(Debug, Clone)]
struct ExternalLaunch {
    launch: cubby_steam::content::Launch,
    prefix: Option<PathBuf>,
    proton: Option<PathBuf>,
    options: Option<String>,
}

impl State {
    /// The account as kept in `data`, its sign-in from the keyring.
    pub(crate) fn open(folders: &crate::Folders) -> io::Result<State> {
        Ok(State {
            account: Mutex::new(SteamAccount::open(folders)?),
            ..State::default()
        })
    }
}

/// The secret part of the sign-in, kept in the keyring.
#[derive(Clone, Serialize, Deserialize)]
struct Secret {
    refresh_token: String,
    account_name: String,
    /// Remembers this computer, so Steam doesn't email a code next time.
    #[serde(default)]
    guard_data: Option<String>,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("account_name", &self.account_name)
            .finish_non_exhaustive()
    }
}

/// What `steam.json` keeps.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    format: u32,
    /// Which of the account's sessions this computer's is, so Cubby stays
    /// signed on beside the Steam client.
    logon_id: u32,
    /// The account signed in, if one is.
    #[serde(default)]
    account: Option<Account>,
    /// Apps the account owns that the store says aren't games.
    #[serde(default)]
    not_games: BTreeSet<u32>,
    /// The status the user chose to show friends.
    #[serde(default)]
    status: Option<cubby_proto::Status>,
    /// The branch each game installs from, where it isn't the public one,
    /// and the keys beta codes gave.
    #[serde(default)]
    branches: std::collections::BTreeMap<u32, branches::Choice>,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            format: FORMAT,
            logon_id: random_u32(),
            account: None,
            not_games: BTreeSet::new(),
            status: None,
            branches: std::collections::BTreeMap::new(),
        }
    }
}

/// The account, its sign-in, and where its things are kept.
#[derive(Debug, Default)]
pub(crate) struct SteamAccount {
    saved: Saved,
    /// Why it was signed out without the user asking, until signed in
    /// again or the user signs out.
    pub(crate) signed_out: Option<String>,
    secret: Option<Secret>,
    file: Option<PathBuf>,
    /// Whether the sign-in lives in the keyring; tests keep it in memory.
    keyring: bool,
    /// Where Steam games' pictures are kept.
    art: Option<PathBuf>,
    /// Wakes the sync thread.
    sync: Option<mpsc::Sender<()>>,
}

impl SteamAccount {
    fn open(folders: &crate::Folders) -> io::Result<SteamAccount> {
        let file = folders.data.join(FILE_NAME);
        let saved = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is damaged: {err}", file.display()),
                )
            })?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => Saved::default(),
            Err(err) => return Err(err),
        };
        let mut account = SteamAccount {
            saved,
            secret: None,
            file: Some(file),
            keyring: true,
            art: Some(folders.cache.join("art").join("steam")),
            sync: None,
            signed_out: None,
        };
        if account.saved.account.is_some() {
            match crate::keyring::load::<Secret>(KEYRING) {
                Ok(Some(secret)) => account.secret = Some(secret),
                Ok(None) => account.saved.account = None,
                Err(err) => {
                    eprintln!("cubbyd: signed out of Steam: {err}");
                    account.saved.account = None;
                    account.signed_out = Some(crate::services::KEYRING_FAILED.into());
                }
            }
        }
        Ok(account)
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(&self.saved).map_err(io::Error::other)?;
        crate::disk::write_privately(file, &bytes)
    }

    /// Keeps the sign-in (or forgets it, for `None`) in the keyring, then
    /// here; nothing changes if the keyring fails.
    fn set_secret(
        &mut self,
        secret: Option<Secret>,
        account: Option<Account>,
    ) -> Result<(), String> {
        if self.keyring {
            match &secret {
                Some(secret) => crate::keyring::save(KEYRING, secret)?,
                None => crate::keyring::delete(KEYRING)?,
            }
        }
        self.secret = secret;
        self.saved.account = account;
        self.save().map_err(|err| err.to_string())
    }
}

impl Service {
    pub(crate) fn steam(&self) -> std::sync::MutexGuard<'_, SteamAccount> {
        crate::util::lock(&self.services.steam.account)
    }

    fn steam_session_slot(&self) -> std::sync::MutexGuard<'_, Option<cubby_steam::Session>> {
        crate::util::lock(&self.services.steam.session)
    }

    /// The session with Steam's servers: the one open, or a new one signed
    /// on with the saved sign-in; `None` when signed out, or when Steam no
    /// longer takes the sign-in (the user is told, by the account changing).
    fn steam_session(&self) -> Result<Option<cubby_steam::Session>, Error> {
        // Open: used at once, never waiting on a sign-on under way elsewhere.
        if let Some(session) = self.steam_session_slot().as_ref()
            && session.connection.is_open()
        {
            return Ok(Some(session.clone()));
        }
        let _signing_on = crate::util::lock(&self.services.steam.signing_on);
        if let Some(session) = self.steam_session_slot().as_ref()
            && session.connection.is_open()
        {
            return Ok(Some(session.clone()));
        }
        let (secret, logon_id) = {
            let steam = self.steam();
            (steam.secret.clone(), steam.saved.logon_id)
        };
        let Some(secret) = secret else {
            return Ok(None);
        };
        match cubby_steam::session::sign_on(&secret.refresh_token, &secret.account_name, logon_id) {
            Ok(session) => {
                *self.steam_session_slot() = Some(session.clone());
                self.steam_session_started(&session);
                Ok(Some(session))
            }
            Err(cubby_steam::Error::SignedOut(why)) => {
                eprintln!("cubbyd: {why}");
                self.steam_session_ended();
                Ok(None)
            }
            Err(err) => Err(steam_error(err)),
        }
    }

    /// Games Cubby installed that are marked not installed, though their
    /// record and files are there (an earlier Cubby's mistake), installed
    /// again.
    fn restore_cubby_installs(&self) {
        let lost: Vec<(GameId, PathBuf)> = {
            let library = self.library();
            library
                .entries()
                .filter(|entry| entry.game.id.source() == Source::Steam)
                .filter(|entry| entry.game.install == InstallState::NotInstalled)
                .filter_map(|entry| Some((entry.game.id.clone(), entry.executable.clone()?)))
                .filter(|(id, _)| self.steam_installed_here(id))
                .collect()
        };
        for (id, executable) in lost {
            let Some(install) = self.steam_install_from_record(&id, &executable) else {
                continue;
            };
            let changed = self.edit_library(|entries| {
                entries.get_mut(&id).map(|entry| {
                    entry.game.install = install;
                    entry.game.clone()
                })
            });
            if let Ok(Some(game)) = changed {
                self.publish(Event::GameChanged(Box::new(game)));
            }
        }
    }

    /// The Steam games Cubby installed itself (it keeps their records).
    fn steam_installed_by_cubby(&self) -> BTreeSet<GameId> {
        let library = self.library();
        library
            .games()
            .filter(|game| game.id.source() == Source::Steam)
            .filter(|game| game.install.installation().is_some())
            .map(|game| game.id.clone())
            .filter(|id| self.steam_installed_here(id))
            .collect()
    }

    /// Steam no longer takes the sign-in: forget it, keeping the games.
    fn steam_session_ended(&self) {
        {
            let mut steam = self.steam();
            let _ = steam.set_secret(None, None);
            steam.signed_out = Some("Steam ended your sign-in".into());
        }
        self.account_changed(Source::Steam);
    }

    pub(crate) fn steam_account(&self) -> Option<Account> {
        self.steam().saved.account.clone()
    }

    /// How Steam's store opens signed in: the account's session cookie
    /// (`steamLoginSecure`, its SteamID and a fresh access token) on each of
    /// Steam's sites, then the store (`Request::WebSignIn`).
    pub(crate) fn steam_web_sign_in(&self) -> Result<cubby_proto::Response, Error> {
        let Some(session) = self.steam_session()? else {
            return Ok(cubby_proto::Response::WebSignIn(None));
        };
        let Some(secret) = self.steam().secret.clone() else {
            return Ok(cubby_proto::Response::WebSignIn(None));
        };
        let token = cubby_steam::auth::access_token(
            &session.connection,
            &secret.refresh_token,
            session.steamid,
        )
        .map_err(steam_error)?;
        let login = format!("{}%7C%7C{token}", session.steamid);
        let session_id: String = (0..12)
            .map(|_| format!("{:02x}", random_u32() as u8))
            .collect();
        let cookies = [
            "https://store.steampowered.com",
            "https://steamcommunity.com",
            "https://help.steampowered.com",
            "https://checkout.steampowered.com",
        ]
        .into_iter()
        .flat_map(|site| {
            [
                cubby_proto::ShopCookie {
                    url: site.into(),
                    name: "steamLoginSecure".into(),
                    value: login.clone(),
                    secure: true,
                },
                cubby_proto::ShopCookie {
                    url: site.into(),
                    name: "sessionid".into(),
                    value: session_id.clone(),
                    secure: false,
                },
            ]
        })
        .collect();
        Ok(cubby_proto::Response::WebSignIn(Some(
            cubby_proto::ShopSignIn {
                url: "https://store.steampowered.com/".into(),
                cookies,
            },
        )))
    }

    /// Signs out: signs off, forgets the sign-in, and takes the Steam games
    /// that aren't installed out of the library.
    pub(crate) fn steam_sign_out(&self) -> Result<(), Error> {
        // Steam's client too, so no account stays signed in (option CA).
        self.sign_out_hidden_steam()?;
        self.cancel_steam_sign_in();
        if let Some(session) = self.steam_session_slot().take() {
            session.sign_off();
        }
        self.steam().set_secret(None, None).map_err(|err| {
            Error::new(ErrorKind::Io, format!("couldn't forget the sign-in: {err}"))
        })?;
        let removed = self.edit_library(|entries| {
            let gone: Vec<GameId> = entries
                .values()
                .filter(|entry| {
                    entry.game.id.source() == Source::Steam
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
        self.steam().signed_out = None;
        self.account_changed(Source::Steam);
        Ok(())
    }

    /// Asks the sync thread to check the library against Steam now.
    pub(crate) fn request_steam_sync(&self) {
        if let Some(wake) = &self.steam().sync {
            let _ = wake.send(());
        }
    }

    /// The account's wishlist (`Request::Wishlist`), each game's small
    /// picture fetched (several at once) and kept.
    pub(crate) fn steam_wishlist(&self) -> Result<cubby_proto::Response, Error> {
        let Some(session) = self.steam_session()? else {
            return Ok(cubby_proto::Response::Wishlist(None));
        };
        let wished = cubby_steam::library::wishlist(&session).map_err(steam_error)?;
        let folder = self
            .cache()
            .map(|cache| cache.join("art").join("steam-wishlist"));
        let pictures = in_parallel(wished.clone(), |item| {
            let (Some(folder), Some(url)) = (folder.as_ref(), item.picture.as_ref()) else {
                return None;
            };
            let path = folder.join(format!("{}.jpg", item.appid));
            let marker = path.with_extension("url");
            let current = std::fs::read_to_string(&marker).is_ok_and(|kept| kept == *url);
            if current && path.is_file() {
                return Some(path);
            }
            let bytes = cubby_steam::library::picture(url).ok()?;
            crate::disk::write_atomically(&path, &bytes).ok()?;
            let _ = crate::disk::write_atomically(&marker, url.as_bytes());
            Some(path)
        });
        Ok(cubby_proto::Response::Wishlist(Some(
            wished
                .into_iter()
                .zip(pictures)
                .filter_map(|(item, picture)| {
                    Some(cubby_proto::Wished {
                        game: steam_id(item.appid)?,
                        title: item.name,
                        added: cubby_core::UnixTime(u64::from(item.added)),
                        price: item.price,
                        was: item.was,
                        discount: item.discount,
                        sale_ends: item.sale_ends.map(|at| cubby_core::UnixTime(u64::from(at))),
                        picture,
                        store_page: format!("https://store.steampowered.com/app/{}/", item.appid),
                    })
                })
                .collect(),
        )))
    }

    /// Where each game's ProtonDB rating is kept between runs.
    fn steam_ratings_file(&self) -> Option<PathBuf> {
        Some(self.cache()?.join("steam-protondb.json"))
    }

    /// Reads back, once a run, the ratings kept from the last: answered at
    /// once, and asked for again in the background.
    fn read_steam_ratings(&self) {
        use std::sync::atomic::Ordering;
        let steam = &self.services.steam;
        if steam.compatibility_read.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(kept) = self
            .steam_ratings_file()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<HashMap<u32, Option<String>>>(&bytes).ok())
        else {
            return;
        };
        let mut known = crate::util::lock(&steam.compatibility);
        for (appid, protondb) in kept {
            if let Some(game) = steam_id(appid) {
                known
                    .entry(game)
                    .or_insert(cubby_proto::Compatibility { protondb });
            }
        }
    }

    /// Keeps each game's rating, as known, for next run.
    fn write_steam_ratings(&self) {
        let Some(file) = self.steam_ratings_file() else {
            return;
        };
        let kept: HashMap<u32, Option<String>> =
            crate::util::lock(&self.services.steam.compatibility)
                .iter()
                .filter_map(|(game, found)| Some((appid(game).ok()?, found.protondb.clone())))
                .collect();
        if let Ok(bytes) = serde_json::to_vec(&kept) {
            let _ = crate::disk::write_atomically(&file, &bytes);
        }
    }

    /// Asks ProtonDB again for every Steam game in the library, a few at a
    /// time, and keeps the answers: called in the background after signing
    /// in.
    pub(crate) fn refresh_steam_ratings(&self) {
        self.read_steam_ratings();
        let appids: Vec<u32> = self
            .library()
            .entries()
            .filter_map(|entry| appid(&entry.game.id).ok())
            .collect();
        for batch in appids.chunks(8) {
            let found: Vec<(u32, Option<String>)> = std::thread::scope(|scope| {
                let asked: Vec<_> = batch
                    .iter()
                    .map(|appid| {
                        let appid = *appid;
                        scope.spawn(move || {
                            cubby_steam::library::protondb_tier(appid).map(|tier| (appid, tier))
                        })
                    })
                    .collect();
                asked
                    .into_iter()
                    .filter_map(|answer| answer.join().ok()?.ok())
                    .collect()
            });
            let mut known = crate::util::lock(&self.services.steam.compatibility);
            for (appid, protondb) in found {
                if let Some(game) = steam_id(appid) {
                    known.insert(game, cubby_proto::Compatibility { protondb });
                }
            }
        }
        self.write_steam_ratings();
    }

    /// How `game` is rated for Linux (`Request::Compatibility`): ProtonDB's
    /// rating, left out if it can't be had. Kept between runs.
    pub(crate) fn steam_compatibility(
        &self,
        game: &GameId,
    ) -> Result<cubby_proto::Response, Error> {
        self.read_steam_ratings();
        if let Some(known) = crate::util::lock(&self.services.steam.compatibility).get(game) {
            return Ok(cubby_proto::Response::Compatibility(known.clone()));
        }
        let appid = appid(game)?;
        let protondb = cubby_steam::library::protondb_tier(appid).ok().flatten();
        let found = cubby_proto::Compatibility { protondb };
        crate::util::lock(&self.services.steam.compatibility).insert(game.clone(), found.clone());
        self.write_steam_ratings();
        Ok(cubby_proto::Response::Compatibility(found))
    }

    /// Brings the library's Steam games in step with what the account owns
    /// and what the Steam client has installed.
    fn sync_steam(&self) -> Result<(), Error> {
        let Some(session) = self.steam_session()? else {
            return Ok(());
        };
        if let Some(persona) = session.persona_name.clone() {
            let changed = {
                let mut steam = self.steam();
                match steam.saved.account.as_mut() {
                    Some(account) if account.name != persona => {
                        account.name = persona;
                        let _ = steam.save();
                        steam.saved.account.clone()
                    }
                    _ => None,
                }
            };
            if changed.is_some() {
                self.account_changed(Source::Steam);
            }
        }
        let mut owned = cubby_steam::library::owned_games(&session).map_err(steam_error)?;
        // With the games the account's licenses hold that Steam's list
        // leaves out (free games never played). If they can't be read, the
        // list goes on without them.
        let known: std::collections::HashSet<u32> =
            self.steam().saved.not_games.iter().copied().collect();
        match cubby_steam::library::licensed_games(&session, &owned, &known) {
            Ok((licensed, not_games)) => {
                owned.extend(licensed);
                if !not_games.is_empty() {
                    let mut steam = self.steam();
                    steam.saved.not_games.extend(not_games);
                    let _ = steam.save();
                }
            }
            Err(err) => eprintln!("cubbyd: couldn't read the account's Steam licenses: {err}"),
        }
        let shared = owned.iter().filter(|game| game.family_shared).count();
        if shared > 0 {
            eprintln!("cubbyd: {shared} Steam games shared by the account's family");
        }
        let not_games = self.steam().saved.not_games.clone();
        let owned: Vec<cubby_steam::OwnedGame> = owned
            .into_iter()
            .filter(|game| !not_games.contains(&game.appid))
            .collect();

        // The store is asked about games new to the library, or still
        // without their pictures or description.
        let asked: Vec<u32> = {
            let library = self.library();
            owned
                .iter()
                .filter(|game| {
                    steam_id(game.appid).is_some_and(|id| {
                        library.get(&id).is_none_or(|entry| {
                            entry.game.art.cover.is_none() || entry.game.description.is_none()
                        })
                    })
                })
                .map(|game| game.appid)
                .collect()
        };
        let details: HashMap<u32, cubby_steam::StoreDetails> = if asked.is_empty() {
            HashMap::new()
        } else {
            cubby_steam::library::store_details(&session, &asked, session.country.as_deref())
                .map_err(steam_error)?
                .into_iter()
                .map(|details| (details.appid, details))
                .collect()
        };
        let found_not_games: Vec<u32> = details
            .values()
            .filter(|details| !details.is_game)
            .map(|details| details.appid)
            .collect();
        if !found_not_games.is_empty() {
            let mut steam = self.steam();
            steam
                .saved
                .not_games
                .extend(found_not_games.iter().copied());
            let _ = steam.save();
        }
        let local = installed_locally();
        let here = self.steam_installed_by_cubby();
        let (changed, removed) = self.edit_library(|entries| {
            apply_owned(entries, &owned, &details, &found_not_games, &local, &here)
        })?;
        for game in changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        for id in removed {
            self.publish(Event::GameRemoved(id));
        }
        if let Err(err) = self.check_steam_updates(&session) {
            eprintln!("cubbyd: couldn't check Steam games for updates: {err}");
        }
        self.warm_steam_sizes();

        // Pictures last: the games show at once, their art as it arrives.
        let Some(folder) = self.steam().art.clone() else {
            return Ok(());
        };
        let wanted: Vec<(cubby_steam::OwnedGame, Option<cubby_steam::StoreDetails>)> = {
            let library = self.library();
            owned
                .iter()
                .filter(|game| {
                    steam_id(game.appid)
                        .and_then(|id| library.get(&id))
                        .is_some_and(|entry| {
                            entry.game.art.cover.is_none() || entry.game.art.icon.is_none()
                        })
                })
                .map(|game| (game.clone(), details.get(&game.appid).cloned()))
                .collect()
        };
        let pictures: Vec<(GameId, Artwork)> = in_parallel(wanted, |(game, details)| {
            (
                steam_id(game.appid),
                fetch_art(&folder, &game, details.as_ref()),
            )
        })
        .into_iter()
        .filter_map(|(id, art)| Some((id?, art)))
        .filter(|(_, art)| *art != Artwork::default())
        .collect();
        let changed = self.edit_library(|entries| {
            pictures
                .into_iter()
                .filter_map(|(id, artwork)| {
                    let entry = entries.get_mut(&id)?;
                    let art = &mut entry.game.art;
                    let before = art.clone();
                    art.cover = artwork.cover.or(before.cover.clone());
                    art.hero = artwork.hero.or(before.hero.clone());
                    art.icon = artwork.icon.or(before.icon.clone());
                    (*art != before).then(|| entry.game.clone())
                })
                .collect::<Vec<Game>>()
        })?;
        for game in changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        Ok(())
    }

    /// Brings Steam games' install state in step with the Steam client's
    /// files: a game it installed or removed since.
    fn sync_installed(&self) {
        self.restore_cubby_installs();
        let local = installed_locally();
        let here = self.steam_installed_by_cubby();
        let changed = self.edit_library(|entries| {
            entries
                .values_mut()
                .filter(|entry| entry.game.id.source() == Source::Steam)
                // What Cubby installed is its own to keep track of.
                .filter(|entry| !here.contains(&entry.game.id))
                .filter_map(|entry| {
                    let appid: u32 = entry.game.id.key().parse().ok()?;
                    let install = install_state(local.get(&appid));
                    (entry.game.install != install).then(|| {
                        entry.game.install = install;
                        entry.game.clone()
                    })
                })
                .collect::<Vec<Game>>()
        });
        for game in changed.unwrap_or_default() {
            self.publish(Event::GameChanged(Box::new(game)));
        }
    }
}

/// Starts the thread that keeps the library's Steam games in step: with the
/// account now, when asked and hourly; with the Steam client's installs
/// every [`LOCAL_EVERY`].
pub(crate) fn start_sync(service: Arc<Service>) {
    let (wake, woken) = mpsc::channel();
    service.steam().sync = Some(wake);
    // Held weakly, so it ends with the service.
    let weak = Arc::downgrade(&service);
    let started = std::thread::Builder::new()
        .name("steam-sync".into())
        .spawn(move || {
            let mut synced: Option<Instant> = None;
            loop {
                let Some(service) = weak.upgrade() else {
                    return;
                };
                if synced.is_none_or(|at| at.elapsed() >= SYNC_EVERY) {
                    if let Err(err) = service.sync_steam() {
                        eprintln!("cubbyd: couldn't sync the Steam library: {err}");
                    }
                    synced = Some(Instant::now());
                } else {
                    service.sync_installed();
                    // Friends want the session kept: signed on again if it
                    // dropped.
                    if service.steam().secret.is_some()
                        && service.preferences().get().parts(Source::Steam).friends
                        && let Err(err) = service.steam_session()
                    {
                        eprintln!("cubbyd: couldn't sign on to Steam: {err}");
                    }
                }
                drop(service);
                match woken.recv_timeout(LOCAL_EVERY) {
                    Ok(()) => {
                        while woken.try_recv().is_ok() {}
                        synced = None;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    if let Err(err) = started {
        eprintln!("cubbyd: couldn't start keeping Steam games in step: {err}");
    }
}

impl Service {
    /// Looks for the Steam client where the user chose its folder (option
    /// FA), if they did; else in its usual places.
    pub(crate) fn use_chosen_steam_folder(&self) {
        let chosen = self.preferences().get().steam_client_folder.clone();
        cubby_steam::local::choose(chosen.map(|folder| (folder.path, folder.host)));
    }
}

/// The Steam client's games on this computer, by app id.
fn installed_locally() -> HashMap<u32, cubby_steam::LocalGame> {
    cubby_steam::local::find()
        .map(|steam| {
            steam
                .games()
                .into_iter()
                .filter(|game| game.installed)
                .map(|game| (game.appid, game))
                .collect()
        })
        .unwrap_or_default()
}

fn install_state(local: Option<&cubby_steam::LocalGame>) -> InstallState {
    match local {
        Some(local) => InstallState::Installed(Installation {
            path: local.folder.clone(),
            platform: if local.through_proton {
                Platform::Windows
            } else {
                Platform::Linux
            },
            version: local.build.clone(),
            size: ByteCount(local.size),
            options: Vec::new(),
            tags: None,
            update: None,
        }),
        None => InstallState::NotInstalled,
    }
}

/// The library after a sync: owned games added or updated (title,
/// playtime, store details, install state), games found not to be games
/// and games no longer owned removed unless installed. What changed, and
/// what went.
fn apply_owned(
    entries: &mut std::collections::BTreeMap<GameId, Entry>,
    owned: &[cubby_steam::OwnedGame],
    details: &HashMap<u32, cubby_steam::StoreDetails>,
    not_games: &[u32],
    local: &HashMap<u32, cubby_steam::LocalGame>,
    here: &BTreeSet<GameId>,
) -> (Vec<Game>, Vec<GameId>) {
    let mut changed = Vec::new();
    for game in owned {
        if not_games.contains(&game.appid) {
            continue;
        }
        let Some(id) = steam_id(game.appid) else {
            continue;
        };
        let details = details.get(&game.appid);
        let entry = entries.entry(id.clone()).or_insert_with(|| Entry {
            game: Game {
                id: id.clone(),
                title: game.name.clone(),
                platforms: vec![Platform::Windows],
                art: Artwork::default(),
                install: InstallState::NotInstalled,
                playtime: Playtime::default(),
                favourite: false,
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
        });
        let before = entry.game.clone();
        let game_now = &mut entry.game;
        if !game.name.is_empty() {
            game_now.title = game.name.clone();
        }
        game_now.playtime = Playtime {
            total: Duration::from_secs(u64::from(game.minutes_played) * 60),
            last_played: (game.last_played > 0)
                .then(|| cubby_core::UnixTime(u64::from(game.last_played))),
        };
        if let Some(details) = details {
            let mut platforms = Vec::new();
            if details.linux {
                platforms.push(Platform::Linux);
            }
            if details.windows {
                platforms.push(Platform::Windows);
            }
            if !platforms.is_empty() {
                game_now.platforms = platforms;
            }
            game_now.description = Some(details.description.clone().unwrap_or_default());
            if details.store_page.is_some() {
                game_now.store_page = details.store_page.clone();
            }
        }
        // Cubby's own installs are its own to keep track of; the Steam
        // client's are read from its files.
        if !here.contains(&id) {
            game_now.install = install_state(local.get(&game.appid));
        }
        if *game_now != before {
            changed.push(game_now.clone());
        }
    }
    let owned_ids: BTreeSet<GameId> = owned
        .iter()
        .filter(|game| !not_games.contains(&game.appid))
        .filter_map(|game| steam_id(game.appid))
        .collect();
    let removed: Vec<GameId> = entries
        .values()
        .filter(|entry| {
            entry.game.id.source() == Source::Steam
                && !owned_ids.contains(&entry.game.id)
                && entry.game.install == InstallState::NotInstalled
        })
        .map(|entry| entry.game.id.clone())
        .collect();
    for id in &removed {
        entries.remove(id);
    }
    (changed, removed)
}

/// Downloads a game's pictures into `folder/APPID/`: the store's, else
/// where they were before the store hashed their names. A picture that
/// fails is left out, and tried again on the next sync.
fn fetch_art(
    folder: &Path,
    game: &cubby_steam::OwnedGame,
    details: Option<&cubby_steam::StoreDetails>,
) -> Artwork {
    let folder = folder.join(game.appid.to_string());
    let (old_covers, old_heroes) = cubby_steam::library::unhashed_pictures(game.appid);
    let fetch = |urls: Vec<&String>, name: &str| {
        let (url, bytes) = urls.into_iter().find_map(|url| {
            let bytes = cubby_steam::library::picture(url).ok()?;
            Some((url, bytes))
        })?;
        let path = folder.join(format!(
            "{name}.{}",
            kind(&bytes).unwrap_or(extension(url).as_str())
        ));
        crate::disk::write_atomically(&path, &bytes).ok()?;
        Some(path)
    };
    let store = |url: Option<&String>, fallback: &[String]| -> Vec<String> {
        url.into_iter()
            .cloned()
            .chain(fallback.iter().cloned())
            .collect()
    };
    let covers = store(
        details.and_then(|details| details.cover_url.as_ref()),
        &old_covers,
    );
    let heroes = store(
        details.and_then(|details| details.hero_url.as_ref()),
        &old_heroes,
    );
    Artwork {
        cover: fetch(covers.iter().collect(), "cover"),
        hero: fetch(heroes.iter().collect(), "hero"),
        icon: fetch(game.icon_url.iter().collect(), "icon"),
    }
}

/// A Steam game's app id.
pub(crate) fn appid(game: &GameId) -> Result<u32, Error> {
    game.key()
        .parse()
        .map_err(|_| Error::new(ErrorKind::Invalid, format!("{game} isn't a Steam app")))
}

/// A Steam game's identifier: `steam:APPID`.
pub(crate) fn steam_id(appid: u32) -> Option<GameId> {
    GameId::new(Source::Steam, appid.to_string()).ok()
}

pub(crate) fn steam_error(err: cubby_steam::Error) -> Error {
    let kind = match err {
        cubby_steam::Error::SignedOut(_) => ErrorKind::NotSignedIn,
        _ => ErrorKind::Store,
    };
    Error::new(kind, err.to_string())
}

/// Random bytes from the kernel, as a number.
fn random_u32() -> u32 {
    use std::io::Read;
    let mut bytes = [0u8; 4];
    let _ = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    u32::from_le_bytes(bytes).max(1)
}

/// What a request needing Steam's account answers while signed out.
pub(super) fn signed_out() -> Error {
    Error::new(ErrorKind::NotSignedIn, "Sign in to Steam first")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(appid: u32, name: &str) -> cubby_steam::OwnedGame {
        cubby_steam::OwnedGame {
            appid,
            name: name.into(),
            minutes_played: 90,
            last_played: 1_800_000_000,
            icon_url: None,
            family_shared: false,
            has_stats: true,
        }
    }

    #[test]
    fn a_sync_adds_owned_games_and_drops_what_isnt_owned() {
        let mut entries = std::collections::BTreeMap::new();
        let gone = steam_id(10).unwrap();
        let (_, _) = apply_owned(
            &mut entries,
            &[owned(10, "Old")],
            &HashMap::new(),
            &[],
            &HashMap::new(),
            &BTreeSet::new(),
        );
        assert!(entries.contains_key(&gone));

        let details = HashMap::from([(
            620,
            cubby_steam::StoreDetails {
                appid: 620,
                name: "Portal 2".into(),
                is_game: true,
                description: Some("Puzzles".into()),
                linux: true,
                windows: true,
                ..Default::default()
            },
        )]);
        let (changed, removed) = apply_owned(
            &mut entries,
            &[owned(620, "Portal 2"), owned(7, "Soundtrack")],
            &details,
            &[7],
            &HashMap::new(),
            &BTreeSet::new(),
        );
        assert_eq!(removed, [gone]);
        assert_eq!(changed.len(), 1);
        let portal = &entries[&steam_id(620).unwrap()].game;
        assert_eq!(portal.platforms, [Platform::Linux, Platform::Windows]);
        assert_eq!(portal.playtime.total, Duration::from_secs(90 * 60));
        assert_eq!(portal.description.as_deref(), Some("Puzzles"));
        assert!(!entries.contains_key(&steam_id(7).unwrap()));
    }

    #[test]
    fn a_game_cubby_installed_stays_installed_though_steam_hasnt_it() {
        let mut entries = std::collections::BTreeMap::new();
        apply_owned(
            &mut entries,
            &[owned(620, "Portal 2")],
            &HashMap::new(),
            &[],
            &HashMap::new(),
            &BTreeSet::new(),
        );
        let id = steam_id(620).unwrap();
        let mine = install_state(Some(&cubby_steam::LocalGame {
            appid: 620,
            name: "Portal 2".into(),
            folder: "/home/me/Games/Steam/Portal 2".into(),
            size: 1,
            build: "1".into(),
            installed: true,
            through_proton: true,
        }));
        entries.get_mut(&id).unwrap().game.install = mine.clone();
        apply_owned(
            &mut entries,
            &[owned(620, "Portal 2")],
            &HashMap::new(),
            &[],
            &HashMap::new(),
            &BTreeSet::from([id.clone()]),
        );
        assert_eq!(entries[&id].game.install, mine);
    }

    #[test]
    fn a_game_the_steam_client_installed_shows_installed() {
        let mut entries = std::collections::BTreeMap::new();
        let local = HashMap::from([(
            413150,
            cubby_steam::LocalGame {
                appid: 413150,
                name: "Stardew Valley".into(),
                folder: "/games/steamapps/common/Stardew Valley".into(),
                size: 1000,
                build: "16826371".into(),
                installed: true,
                through_proton: false,
            },
        )]);
        apply_owned(
            &mut entries,
            &[owned(413150, "Stardew Valley")],
            &HashMap::new(),
            &[],
            &local,
            &BTreeSet::new(),
        );
        let game = &entries[&steam_id(413150).unwrap()].game;
        let installation = game.install.installation().unwrap();
        assert_eq!(installation.platform, Platform::Linux);
        assert_eq!(installation.version, "16826371");
    }
}
