//! A Steam game's Workshop (`Request::Workshop`): the items the account
//! subscribes to, downloaded and kept up to date by Cubby itself, in
//! Steam's own layout (`workshop/content/<app>/<item>`) under Cubby's data.
//! An item no longer subscribed to is taken away.

use super::installs::{SteamChunks, SteamRecord};
use super::{appid, steam_error};
use crate::Service;
use cubby_core::{GameId, UnixTime};
use cubby_proto::{Error, ErrorKind, Event, Response, Workshop, WorkshopItem, WorkshopState};
use cubby_steam::depot;
use cubby_steam::workshop::{self as steam_workshop, Files, Item};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the Workshop keeps while the daemon runs.
#[derive(Debug, Default)]
pub(crate) struct WorkshopKept {
    /// Each game's subscribed items, as last asked.
    items: Mutex<HashMap<u32, Vec<Item>>>,
    /// Whether each game has a Workshop (its depot), once looked up.
    depots: Mutex<HashMap<u32, Option<u32>>>,
    /// Items downloading, waiting to, or failed: by game and item.
    states: Mutex<HashMap<(u32, u64), WorkshopState>>,
    /// Games whose items are being downloaded.
    syncing: Mutex<HashSet<u32>>,
}

/// What was downloaded of an item: kept beside its folder.
#[derive(Debug, Serialize, Deserialize)]
struct Downloaded {
    /// When the item was last updated, as of the download.
    updated: u64,
    /// Its files, to take away those an update leaves out.
    files: Vec<String>,
    /// Their size.
    #[serde(default)]
    size: u64,
}

/// How often a download's progress is told.
const TELL_EVERY: Duration = Duration::from_millis(500);

impl Service {
    fn workshop(&self) -> &WorkshopKept {
        &self.services.steam.workshop
    }

    /// The folder `appid`'s items are kept in.
    fn workshop_folder(&self, appid: u32) -> Result<PathBuf, Error> {
        let data = self
            .data()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no data folder"))?;
        Ok(data
            .join("workshop")
            .join("content")
            .join(appid.to_string()))
    }

    /// Where what was downloaded of each of `appid`'s items is noted.
    fn workshop_notes(&self, appid: u32) -> Result<PathBuf, Error> {
        let data = self
            .data()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no data folder"))?;
        Ok(data
            .join("workshop")
            .join("downloaded")
            .join(appid.to_string()))
    }

    fn workshop_downloaded(&self, appid: u32, item: u64) -> Option<Downloaded> {
        let note = self
            .workshop_notes(appid)
            .ok()?
            .join(format!("{item}.json"));
        serde_json::from_slice(&fs::read(note).ok()?).ok()
    }

    /// `game`'s Workshop; starts downloading what's missing or out of date.
    pub(crate) fn steam_workshop(&self, game: &GameId) -> Result<Response, Error> {
        let appid = appid(game)?;
        let session = self.steam_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "Sign in to Steam to see its Workshop",
            )
        })?;
        let known = crate::util::lock(&self.workshop().depots)
            .get(&appid)
            .copied();
        let depot = match known {
            Some(depot) => depot,
            None => {
                let info = cubby_steam::pics::app_info(&session, &[appid])
                    .map_err(steam_error)?
                    .into_iter()
                    .next()
                    .ok_or_else(|| Error::new(ErrorKind::Store, "Steam has no details of it"))?;
                let depot = visible(&info).then(|| steam_workshop::depot(&info));
                crate::util::lock(&self.workshop().depots).insert(appid, depot);
                depot
            }
        };
        let items = steam_workshop::subscribed(&session, appid).map_err(steam_error)?;
        // A game that doesn't say it has a Workshop, with nothing subscribed.
        if depot.is_none() && items.is_empty() {
            return Ok(Response::Workshop(None));
        }
        crate::util::lock(&self.workshop().items).insert(appid, items);
        let workshop = self.workshop_now(appid)?;
        let behind = workshop
            .items
            .iter()
            .any(|item| item.state == WorkshopState::Waiting);
        if behind || self.workshop_unsubscribed(appid).next().is_some() {
            self.sync_workshop(game.clone(), appid, depot.unwrap_or(appid));
        }
        Ok(Response::Workshop(Some(workshop)))
    }

    /// Where `appid`'s items stand now.
    fn workshop_now(&self, appid: u32) -> Result<Workshop, Error> {
        let items = crate::util::lock(&self.workshop().items)
            .get(&appid)
            .cloned()
            .unwrap_or_default();
        let states = crate::util::lock(&self.workshop().states);
        let items = items
            .into_iter()
            .map(|item| {
                let downloaded = self.workshop_downloaded(appid, item.id);
                let state = if item.files == Files::None {
                    WorkshopState::NoFiles
                } else if let Some(state) = states.get(&(appid, item.id)) {
                    state.clone()
                } else if downloaded
                    .as_ref()
                    .is_some_and(|downloaded| downloaded.updated >= item.updated)
                {
                    WorkshopState::Ready
                } else {
                    WorkshopState::Waiting
                };
                WorkshopItem {
                    id: item.id,
                    title: item.title,
                    // Steam states none for some: what was downloaded says.
                    size: match item.size {
                        0 => downloaded.map_or(0, |downloaded| downloaded.size),
                        size => size,
                    },
                    updated: UnixTime(item.updated),
                    state,
                }
            })
            .collect();
        Ok(Workshop {
            items,
            folder: self.workshop_folder(appid)?.display().to_string(),
        })
    }

    /// Items downloaded for `appid` no longer subscribed to.
    fn workshop_unsubscribed(&self, appid: u32) -> impl Iterator<Item = u64> {
        let subscribed: HashSet<u64> = crate::util::lock(&self.workshop().items)
            .get(&appid)
            .map(|items| items.iter().map(|item| item.id).collect())
            .unwrap_or_default();
        let downloaded: Vec<u64> = self
            .workshop_notes(appid)
            .ok()
            .and_then(|notes| fs::read_dir(notes).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                entry
                    .file_name()
                    .to_str()?
                    .strip_suffix(".json")?
                    .parse()
                    .ok()
            })
            .collect();
        downloaded
            .into_iter()
            .filter(move |item| !subscribed.contains(item))
    }

    fn workshop_state(&self, appid: u32, item: u64, state: Option<WorkshopState>) {
        let mut states = crate::util::lock(&self.workshop().states);
        match state {
            Some(state) => states.insert((appid, item), state),
            None => states.remove(&(appid, item)),
        };
    }

    fn tell_workshop(&self, game: &GameId, appid: u32) {
        if let Ok(workshop) = self.workshop_now(appid) {
            self.publish(Event::WorkshopChanged {
                game: game.clone(),
                workshop,
            });
        }
    }

    /// Downloads `appid`'s items that are missing or out of date, one at a
    /// time, and takes away those no longer subscribed to; once at a time
    /// for each game.
    fn sync_workshop(&self, game: GameId, appid: u32, depot: u32) {
        if !crate::util::lock(&self.workshop().syncing).insert(appid) {
            return;
        }
        let Some(service) = self.this().upgrade() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("workshop".into())
            .spawn(move || {
                for item in service.workshop_unsubscribed(appid).collect::<Vec<_>>() {
                    let _ = service.remove_workshop_item(appid, item);
                }
                loop {
                    // The next one behind, as things stand now: the list may
                    // have changed since.
                    let next = service
                        .workshop_now(appid)
                        .ok()
                        .and_then(|workshop| {
                            workshop
                                .items
                                .into_iter()
                                .find(|item| item.state == WorkshopState::Waiting)
                        })
                        .and_then(|shown| {
                            crate::util::lock(&service.workshop().items)
                                .get(&appid)?
                                .iter()
                                .find(|item| item.id == shown.id)
                                .cloned()
                        });
                    let Some(item) = next else {
                        break;
                    };
                    service.workshop_state(
                        appid,
                        item.id,
                        Some(WorkshopState::Downloading {
                            done: 0,
                            total: item.size,
                        }),
                    );
                    service.tell_workshop(&game, appid);
                    match service.download_workshop_item(&game, appid, depot, &item) {
                        Ok(()) => service.workshop_state(appid, item.id, None),
                        Err(err) => {
                            eprintln!("cubbyd: Workshop item {} of {appid}: {err}", item.id);
                            service.workshop_state(
                                appid,
                                item.id,
                                Some(WorkshopState::Failed(err.message.clone())),
                            )
                        }
                    }
                    service.tell_workshop(&game, appid);
                }
                crate::util::lock(&service.workshop().syncing).remove(&appid);
            });
        if spawned.is_err() {
            crate::util::lock(&self.workshop().syncing).remove(&appid);
        }
    }

    /// Downloads one item into its folder, replacing what was there.
    fn download_workshop_item(
        self: &Arc<Self>,
        game: &GameId,
        appid: u32,
        depot: u32,
        item: &Item,
    ) -> Result<(), Error> {
        let folder = self.workshop_folder(appid)?.join(item.id.to_string());
        let (files, size) = match &item.files {
            Files::None => return Ok(()),
            Files::Url { name, url } => {
                let bytes = steam_workshop::download(url).map_err(steam_error)?;
                fs::create_dir_all(&folder).map_err(io)?;
                let part = folder.join(format!("{name}.part"));
                fs::write(&part, &bytes).map_err(io)?;
                fs::rename(&part, folder.join(name)).map_err(io)?;
                (vec![name.clone()], bytes.len() as u64)
            }
            Files::Manifest(gid) => {
                self.download_workshop_build(game, appid, depot, *gid, item, &folder)?
            }
        };
        // Files an update left out go.
        if let Some(before) = self.workshop_downloaded(appid, item.id) {
            let now: HashSet<String> = files.iter().map(|file| file.to_lowercase()).collect();
            for file in before.files {
                if !now.contains(&file.to_lowercase()) && safe(&file) {
                    let _ = fs::remove_file(folder.join(&file));
                }
            }
        }
        let notes = self.workshop_notes(appid)?;
        fs::create_dir_all(&notes).map_err(io)?;
        let note = serde_json::to_vec(&Downloaded {
            updated: item.updated,
            files,
            size,
        })
        .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        fs::write(notes.join(format!("{}.json", item.id)), note).map_err(io)
    }

    /// An item's depot build, into `folder`: its files, as named there.
    fn download_workshop_build(
        &self,
        game: &GameId,
        appid: u32,
        depot: u32,
        gid: u64,
        item: &Item,
        folder: &Path,
    ) -> Result<(Vec<String>, u64), Error> {
        let session = self
            .steam_session()?
            .ok_or_else(|| Error::new(ErrorKind::NotSignedIn, "Signed out of Steam"))?;
        let key = depot::depot_key(&session, appid, depot).map_err(steam_error)?;
        let code = depot::request_code(&session, appid, depot, gid, "public").ok();
        let servers = depot::servers(&session, appid).map_err(steam_error)?;
        let mut fetched = Err(Error::new(
            ErrorKind::Store,
            "Steam listed no content servers",
        ));
        for server in servers.iter().take(3) {
            match depot::manifest(server, depot, gid, code.unwrap_or(0), &key) {
                Ok(manifest) => {
                    fetched = Ok(manifest);
                    break;
                }
                Err(err) => fetched = Err(steam_error(err)),
            }
        }
        let manifest = fetched?;
        let record = SteamRecord {
            version: gid.to_string(),
            // Nothing in it is run as a native program.
            windows: true,
            launch: None,
            arguments: String::new(),
            manifests: vec![manifest],
        };
        let (files, chunks) = record
            .files()
            .map_err(|err| Error::new(ErrorKind::Store, err))?;
        let names: Vec<String> = files
            .plan
            .files
            .iter()
            .map(|file| file.path.clone())
            .collect();
        let total = files.plan.files.iter().map(|file| file.size()).sum::<u64>();
        let source = SteamChunks {
            session,
            app: appid,
            servers,
            keys: HashMap::from([(depot, key)]),
            chunks,
            tokens: Mutex::new(HashMap::new()),
        };
        crate::installs::check_space(&files.plan, folder)?;
        let control = crate::installs::limited_control();
        let ended = std::thread::scope(|scope| {
            let run =
                scope.spawn(|| cubby_install::install(&files.plan, folder, &source, &control));
            while !run.is_finished() {
                std::thread::sleep(TELL_EVERY);
                self.workshop_state(
                    appid,
                    item.id,
                    Some(WorkshopState::Downloading {
                        done: control.done(),
                        total,
                    }),
                );
                self.tell_workshop(game, appid);
            }
            run.join()
        });
        match ended {
            Ok(Ok(_)) => Ok((names, total)),
            Ok(Err(err)) => Err(Error::new(ErrorKind::Store, err.0)),
            Err(_) => Err(Error::new(ErrorKind::Internal, "its download stopped")),
        }
    }

    /// Takes away an item no longer subscribed to: its files, and its folder
    /// if they leave it empty.
    fn remove_workshop_item(&self, appid: u32, item: u64) -> Result<(), Error> {
        let folder = self.workshop_folder(appid)?.join(item.to_string());
        if let Some(downloaded) = self.workshop_downloaded(appid, item) {
            for file in downloaded.files.iter().filter(|file| safe(file)) {
                let _ = fs::remove_file(folder.join(file));
            }
        }
        // Folders the files leave empty, deepest first; the progress the
        // download kept goes too.
        let _ = fs::remove_dir_all(folder.join(".cubby"));
        remove_empty(&folder);
        let note = self.workshop_notes(appid)?.join(format!("{item}.json"));
        fs::remove_file(note).map_err(io)
    }
}

/// Removes `folder`'s empty folders, and it if that leaves it empty.
fn remove_empty(folder: &Path) {
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    let _ = fs::remove_dir(folder);
}

/// A file's path stays inside its item's folder.
fn safe(path: &str) -> bool {
    !path.is_empty()
        && !Path::new(path).is_absolute()
        && Path::new(path)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

fn io(err: std::io::Error) -> Error {
    Error::new(ErrorKind::Internal, err.to_string())
}

/// Whether a game's product info says it has a Workshop.
pub(crate) fn visible(info: &cubby_steam::pics::AppInfo) -> bool {
    info.info
        .block("common")
        .and_then(|common| common.text("workshop_visible"))
        == Some("1")
}

/// Workaround: games that scan the Workshop path can use Cubby's downloads
/// directly. Never replace Steam's own files or edit its subscription records.
fn link_workshop(root: &Path, app: u32, items: &Path) -> std::io::Result<()> {
    let content = root.join("steamapps/workshop/content");
    let link = content.join(app.to_string());
    if !items.is_dir() || fs::read_link(&link).is_ok_and(|target| target == items) {
        return Ok(());
    }
    fs::create_dir_all(content)?;
    std::os::unix::fs::symlink(items, link)
}

impl Service {
    pub(super) fn show_workshop_folder(&self, game: &GameId, root: &Path) {
        if let Ok(app) = appid(game)
            && let Ok(items) = self.workshop_folder(app)
            && let Err(err) = link_workshop(root, app, &items)
        {
            eprintln!("cubbyd: couldn’t show the Workshop folder of {app}: {err}");
        }
    }
}

/// Games that read where their Workshop items are from a setting of their
/// own: the settings file (from the game's folder), its section and its
/// key. Workaround: a game beside the hidden Steam client asks the client
/// where its items are, and the client knows nothing of those Cubby
/// downloads, so such a game is told Cubby's folder instead. Goes once the
/// hidden client knows Cubby's Workshop items.
const OWN_WORKSHOP_SETTING: [(u32, &str, &str, &str); 1] = [
    // Palworld reads `WorkshopRootDir`; its mods still need turning on in
    // its own mod menu.
    (
        1623730,
        "Mods/PalModSettings.ini",
        "PalModSettings",
        "WorkshopRootDir",
    ),
];

impl Service {
    /// Before `game` starts: if it reads its Workshop folder from its own
    /// settings, they name Cubby's, as Wine sees it. A note for the game's
    /// log, if anything was done or couldn't be.
    pub(crate) fn tell_game_its_workshop(&self, game: &GameId, installed: &Path) -> Option<String> {
        let app = appid(game).ok()?;
        let (_, file, section, key) = OWN_WORKSHOP_SETTING
            .iter()
            .find(|(known, ..)| *known == app)?;
        let items = self.workshop_folder(app).ok()?;
        let value = format!("Z:{}", items.display().to_string().replace('/', "\\"));
        let path = installed.join(file);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let changed = with_setting(&text, section, key, &value)?;
        if let Some(folder) = path.parent()
            && let Err(err) = fs::create_dir_all(folder)
        {
            return Some(format!(
                "workshop: couldn’t make {}: {err}",
                folder.display()
            ));
        }
        Some(
            match crate::disk::write_atomically(&path, changed.as_bytes()) {
                Ok(()) => format!("workshop: {file} points the game at Cubby’s items"),
                Err(err) => format!("workshop: couldn’t write {file}: {err}"),
            },
        )
    }
}

/// `text`, an INI file, with `key` in `section` set to `value`: the line
/// replaced where it is, else added to the section, else the section
/// added. `None` if it's already so.
fn with_setting(text: &str, section: &str, key: &str, value: &str) -> Option<String> {
    let wanted = format!("{key}={value}");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let header = format!("[{section}]");
    let start = lines.iter().position(|line| line.trim() == header);
    let Some(start) = start else {
        if !lines.is_empty() && !lines.last().is_some_and(|line| line.is_empty()) {
            lines.push(String::new());
        }
        lines.push(header);
        lines.push(wanted);
        return Some(lines.join("\n") + "\n");
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |at| start + 1 + at);
    let existing = lines[start + 1..end].iter().position(|line| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
    });
    match existing {
        Some(at) if lines[start + 1 + at] == wanted => return None,
        Some(at) => lines[start + 1 + at] = wanted,
        None => lines.insert(start + 1, wanted),
    }
    Some(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_files_appear_in_the_standard_path_without_replacing_steams() {
        let temp = tempfile::tempdir().unwrap();
        let items = temp.path().join("items");
        fs::create_dir_all(items.join("42")).unwrap();
        fs::write(items.join("42/mod"), b"mod").unwrap();
        let root = temp.path().join("Steam");
        let content = root.join("steamapps/workshop/content");
        link_workshop(&root, 1, &items).unwrap();
        link_workshop(&root, 1, &items).unwrap();
        assert_eq!(fs::read(content.join("1/42/mod")).unwrap(), b"mod");
        fs::create_dir(content.join("2")).unwrap();
        assert!(link_workshop(&root, 2, &items).is_err());
        assert!(!content.join("2").is_symlink());
    }

    #[test]
    fn a_game_s_own_setting_names_cubby_s_workshop() {
        let palworld =
            "[PalModSettings]\nbGlobalEnableMod=False\nWorkshopRootDir=\nConfigVersion=1.0\n";
        assert_eq!(
            with_setting(palworld, "PalModSettings", "WorkshopRootDir", "Z:\\w").as_deref(),
            Some(
                "[PalModSettings]\nbGlobalEnableMod=False\nWorkshopRootDir=Z:\\w\nConfigVersion=1.0\n"
            )
        );
        let set = "[PalModSettings]\nWorkshopRootDir=Z:\\w\n";
        assert_eq!(
            with_setting(set, "PalModSettings", "WorkshopRootDir", "Z:\\w"),
            None
        );
        assert_eq!(
            with_setting("", "PalModSettings", "WorkshopRootDir", "Z:\\w").as_deref(),
            Some("[PalModSettings]\nWorkshopRootDir=Z:\\w\n")
        );
        assert_eq!(
            with_setting(
                "[Other]\na=1\n",
                "PalModSettings",
                "WorkshopRootDir",
                "Z:\\w"
            )
            .as_deref(),
            Some("[Other]\na=1\n\n[PalModSettings]\nWorkshopRootDir=Z:\\w\n")
        );
    }

    #[test]
    fn only_paths_inside_an_items_folder_are_touched() {
        assert!(safe("maps/one.bsp"));
        assert!(!safe("../one.bsp"));
        assert!(!safe("/etc/passwd"));
        assert!(!safe(""));
    }
}
