//! Cloud saves around a launch: the game's service's copy brought down
//! before the game starts when it's newer, and the local saves sent up after it exits when
//! they changed (`docs/decisions/0012-cloud-saves.md`).
//!
//! Each game's last sync is kept in `saves/GAME.json`: the cloud save it
//! matched and a fingerprint of the local files then. Comparing both with
//! now says which side changed. Local files are copied to
//! `save-backups/GAME/` before anything overwrites them, and nothing in the
//! cloud is ever deleted, so neither side's saves are lost. A sync that
//! fails never stops the game: it starts, and its log says why. One that
//! failed around playing (offline) is tried again every little while,
//! until it works ([`start_retries`]).

use crate::Service;
use crate::services::CloudSave;
use crate::util::unix;
use serde::{Deserialize, Serialize};
use skiff_core::{ByteCount, GameId, SaveFile, SaveRules, UnixTime};
use skiff_proto::{
    BackupReason, Error, ErrorKind, Event, Response, SaveBackup, SaveNotice, SaveState, SaveStatus,
};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

/// Each game's save status as last known.
pub(crate) type KeptStatuses = Vec<(GameId, Option<SaveStatus>)>;

/// One sync at a time, so a quick relaunch waits for the last upload.
static SYNCING: Mutex<()> = Mutex::new(());
/// Saves made within this long of each other count as the same.
const SAME_TIME: u64 = 60;
/// How long to wait, after a game exits, for its store's client to send
/// its saves up.
const CLIENT_UPLOAD_WITHIN: Duration = Duration::from_secs(60);
/// Backups kept per game.
const BACKUPS_KEPT: usize = 10;
/// How long after starting every game's save status is looked at ahead:
/// time enough for the services to have signed in.
const WARM_AFTER: Duration = Duration::from_secs(20);
/// How often a sync that failed around playing is tried again.
const RETRY_EVERY: Duration = Duration::from_secs(120);

/// Starts the thread that tries failed syncs again: a game quit offline
/// sends its saves up once the connection's back, without waiting for its
/// next launch.
pub fn start_retries(service: std::sync::Arc<Service>) {
    // Held weakly, so it ends with the service.
    let weak = std::sync::Arc::downgrade(&service);
    let started = std::thread::Builder::new()
        .name("save retries".into())
        .spawn(move || {
            // Once signed in to the services: every game's save status,
            // looked at ahead, so its page has it at once.
            std::thread::sleep(WARM_AFTER);
            let Some(service) = weak.upgrade() else {
                return;
            };
            service.warm_save_statuses();
            drop(service);
            loop {
                std::thread::sleep(RETRY_EVERY);
                let Some(service) = weak.upgrade() else {
                    return;
                };
                service.retry_failed_syncs();
            }
        });
    if let Err(err) = started {
        eprintln!("skiffd: couldn't start retrying save syncs: {err}");
    }
}

/// A game's last sync.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    /// The cloud save the local files matched, by its manifest name.
    pub(crate) cloud: Option<String>,
    /// The local files' fingerprint then ([`fingerprint`]).
    pub(crate) local: String,
    /// The last cloud save sent from here, by Skiff or its store's own
    /// client beside it, by its manifest name.
    #[serde(default)]
    pub(crate) sent: Option<String>,
    /// The cloud save whose contents were found to be the local files'
    /// ([`Service::settled`]), by its manifest name.
    #[serde(default)]
    pub(crate) same: Option<String>,
    /// When the last sync finished, in Unix seconds.
    #[serde(default)]
    pub(crate) synced: Option<u64>,
    /// Why the last sync failed, if it did.
    #[serde(default)]
    pub(crate) problem: Option<String>,
    /// What the player should hear about a recent sync, until dismissed.
    #[serde(default)]
    pub(crate) notice: Option<Notice>,
}

impl Record {
    /// Whether `local`, the saves here, are the cloud save they were last
    /// synced with: not changed since, and not newer than it, unless they
    /// were sent from here or their contents were compared
    /// ([`Service::settled`]). Newer with neither, the sync that noted them
    /// may be wrong (Steam's client missing them, [`Exit::Missed`]): they
    /// count as changed.
    fn in_step(&self, local: &[LocalFile]) -> bool {
        let Some(cloud) = &self.cloud else {
            return false;
        };
        let newest = local.iter().map(|file| file.modified).max().unwrap_or(0);
        // Only a name that is a time says when: Steam's.
        let newer = skiff_core::stamp_time(cloud).is_some_and(|made| newest > made + SAME_TIME);
        self.local == fingerprint(local)
            && (!newer || [&self.sent, &self.same].contains(&&self.cloud))
    }
}

/// A sync the player should hear about, as kept in the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Notice {
    /// The cloud's newer save replaced the local one, which was backed up.
    UsedNewer {
        /// When, in Unix seconds.
        at: u64,
        /// When the replaced local saves were last saved.
        replaced: Option<u64>,
    },
    /// A sync around playing failed.
    Failed {
        /// When, in Unix seconds.
        at: u64,
        /// Why.
        problem: String,
    },
}

impl From<Notice> for SaveNotice {
    fn from(notice: Notice) -> SaveNotice {
        match notice {
            Notice::UsedNewer { at, replaced } => SaveNotice::UsedNewer {
                at: UnixTime(at),
                replaced: replaced.map(UnixTime),
            },
            Notice::Failed { at, problem } => SaveNotice::Failed {
                at: UnixTime(at),
                problem,
            },
        }
    }
}

/// What a backup's folder name says it was made for.
const BEFORE_DOWNLOAD: &str = "before download";
const BEFORE_RESTORE: &str = "before restore";
const BY_HAND: &str = "by hand";

/// The backups in `folder`, newest first. Each is a folder named by when
/// it was made and why ([`back_up`]).
pub(crate) fn list_backups(folder: &Path) -> Vec<SaveBackup> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut backups: Vec<SaveBackup> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.to_owned();
            let (stamp, why) = id.split_once(' ').unwrap_or((id.as_str(), ""));
            let made = skiff_core::stamp_time(stamp)?;
            let reason = match why {
                BEFORE_DOWNLOAD => BackupReason::Download,
                BEFORE_RESTORE => BackupReason::Restore,
                BY_HAND => BackupReason::ByHand,
                _ => BackupReason::Other,
            };
            let (files, size) = tally(&entry.path());
            Some(SaveBackup {
                id,
                made: UnixTime(made),
                reason,
                files,
                size: ByteCount(size),
            })
        })
        .collect();
    backups.sort_by(|a, b| b.made.cmp(&a.made).then_with(|| b.id.cmp(&a.id)));
    backups
}

/// How many files are under `folder`, and their size.
fn tally(folder: &Path) -> (u32, u64) {
    let mut found = (0, 0);
    let Ok(entries) = std::fs::read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let (files, size) = tally(&entry.path());
            found = (found.0 + files, found.1 + size);
        } else if kind.is_file() {
            let size = entry.metadata().map_or(0, |meta| meta.len());
            found = (found.0 + 1, found.1 + size);
        }
    }
    found
}

/// Every file under `folder`, by its path inside it with `/` between
/// folders, with its contents.
fn read_tree(folder: &Path) -> std::io::Result<Vec<SaveFile>> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<SaveFile>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(at)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file()
                && let Some(name) = relative_name(root, &path)
            {
                out.push(SaveFile {
                    name,
                    data: std::fs::read(&path)?,
                });
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(folder, folder, &mut out)?;
    Ok(out)
}

/// A local save file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalFile {
    /// Its path in the save folder, with `/` between folders.
    pub(crate) name: String,
    pub(crate) size: u64,
    /// When it last changed, in Unix seconds.
    pub(crate) modified: u64,
}

/// What to do before the game starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Before {
    /// Nothing to bring down: the local saves are as new as the cloud's,
    /// or newer, or there's no cloud save.
    Keep,
    /// Bring the cloud save down, backing up the local files first.
    Download,
}

/// The contents of `local`, files in `folder`.
fn read_files(folder: &Path, local: &[LocalFile]) -> Result<Vec<SaveFile>, String> {
    let read = |file: &LocalFile| {
        let data = std::fs::read(folder.join(&file.name))
            .map_err(|err| format!("couldn't read {}: {err}", file.name))?;
        Ok(SaveFile {
            name: file.name.clone(),
            data,
        })
    };
    local.iter().map(read).collect()
}

/// Which way to sync before a launch, given the last sync, the local
/// files and the newest cloud save.
pub(crate) fn before(
    record: Option<&Record>,
    local: &[LocalFile],
    cloud: Option<&CloudSave>,
) -> Before {
    let Some(cloud) = cloud else {
        return Before::Keep;
    };
    if local.is_empty() {
        return Before::Download;
    }
    let newest = local.iter().map(|file| file.modified).max().unwrap_or(0);
    let cloud_newer = cloud.made > newest + SAME_TIME;
    let Some(record) = record else {
        // Never synced here: the newer side wins.
        return if cloud_newer {
            Before::Download
        } else {
            Before::Keep
        };
    };
    let cloud_changed = record.cloud.as_deref() != Some(cloud.name.as_str());
    let local_changed = !record.in_step(local);
    match (cloud_changed, local_changed) {
        (false, _) => Before::Keep,
        (true, false) => Before::Download,
        // Both changed since the last sync (played elsewhere and here):
        // the newer wins; the other stays in the cloud's history or the
        // backups.
        (true, true) if cloud_newer => Before::Download,
        (true, true) => Before::Keep,
    }
}

/// What became of saves changed while playing, as the store's own client
/// ends its sync.
#[derive(Debug, PartialEq, Eq)]
enum Exit {
    /// The client sent them up: the cloud's newest is this one.
    Sent(String),
    /// The client isn't done.
    Waiting,
    /// The client is done, and the cloud still has only what was there
    /// before the game started. Steam's looks where the game's Linux build
    /// keeps its saves when it has one, even while its Windows build is
    /// played. Nothing in the cloud changed, so sending them up replaces
    /// no one's; files it has already aren't sent again.
    Missed,
}

/// [`Exit`], given whether the client says it's `done`, the cloud's
/// `newest` save now and the one it had `before` the game started.
fn exit(done: bool, newest: Option<String>, before: Option<&str>) -> Exit {
    match newest {
        Some(newest) if Some(newest.as_str()) != before => Exit::Sent(newest),
        _ if done => Exit::Missed,
        _ => Exit::Waiting,
    }
}

/// A fingerprint of the local files, which changes when any file is
/// added, removed, resized or modified: FNV-1a over their names, sizes and
/// times, stable across builds.
pub(crate) fn fingerprint(files: &[LocalFile]) -> String {
    let mut sorted: Vec<&LocalFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for file in sorted {
        for byte in file
            .name
            .bytes()
            .chain([0])
            .chain(file.size.to_le_bytes())
            .chain(file.modified.to_le_bytes())
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01B3);
        }
    }
    format!("{hash:016x}")
}

/// Where the save folder `cloud.folder` is for a game installed in
/// `install`, run in the Proton prefix `prefix`, by an account the
/// service's `account` variable stands for (its name in lower case, and the
/// account's value). `None` if it names a place Skiff doesn't know, or
/// lands outside the prefix and the install folder.
pub(crate) fn save_folder(
    cloud: &SaveRules,
    prefix: &Path,
    install: &Path,
    account: Option<(&str, &str)>,
) -> Option<PathBuf> {
    // Steam passes Proton's compatibility-data root, whose Wine prefix is
    // below `pfx`. UMU prefixes put `drive_c` at the configured path itself.
    // Prefer the real Proton prefix when both happen to exist: a failed tool
    // invocation may have left a stray root-level `drive_c` behind.
    let wine_prefix = if prefix.join("pfx/drive_c").is_dir() {
        prefix.join("pfx")
    } else {
        prefix.to_owned()
    };
    let user = wine_prefix.join("drive_c/users/steamuser");
    // A native game's saves are in the home folder: allowed there, under
    // the root named.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    // As the game sees them (`util::game_folder`).
    let xdg = crate::util::game_folder;
    let mut home_root: Option<PathBuf> = None;
    let mut path = PathBuf::new();
    for (index, part) in cloud.folder.split(['/', '\\']).enumerate() {
        let lower = part.to_lowercase();
        if let Some((_, id)) = account.filter(|(variable, _)| *variable == lower) {
            path.push(id);
            continue;
        }
        let variable = match lower.as_str() {
            "{installdir}" => Some(install.to_owned()),
            "{appdata}" => Some(user.join("AppData/Local")),
            "{userdir}" => Some(user.join("Documents")),
            "{userprofile}" => Some(user.clone()),
            "{usersavedgames}" => Some(user.join("Saved Games")),
            "{home}" | "{xdgdata}" | "{xdgconfig}" => {
                let place = match lower.as_str() {
                    "{home}" => home.clone(),
                    "{xdgdata}" => xdg("XDG_DATA_HOME", ".local/share"),
                    _ => xdg("XDG_CONFIG_HOME", ".config"),
                };
                home_root = place.clone();
                Some(place?)
            }
            other if other.starts_with('{') && other.ends_with('}') => return None,
            _ => None,
        };
        if let Some(place) = variable {
            if index != 0 {
                return None;
            }
            path = place;
            continue;
        }
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            name => path.push(existing_name(&path, name)),
        }
    }
    if path.as_os_str().is_empty() || path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let inside = path.starts_with(prefix)
        || path.starts_with(install)
        || home_root
            .as_ref()
            .is_some_and(|root| path.starts_with(root) && path != *root);
    inside.then_some(path)
}

/// `name` as spelled in `folder` if a file there matches it ignoring case
/// (Windows games name folders loosely), otherwise as given.
fn existing_name(folder: &Path, name: &str) -> String {
    let wanted = name.to_lowercase();
    std::fs::read_dir(folder)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .find(|found| found.to_lowercase() == wanted)
        .unwrap_or_else(|| name.to_owned())
}

/// The save files in `folder`: every regular file the catalogue's filters
/// take, at any depth.
pub(crate) fn scan(folder: &Path, cloud: &SaveRules) -> Vec<LocalFile> {
    let mut files = Vec::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let Some(name) = relative_name(folder, &path) else {
                    continue;
                };
                if !cloud.is_save(&name) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                files.push(LocalFile {
                    name,
                    size: meta.len(),
                    modified: meta.modified().map(unix).unwrap_or(0),
                });
            }
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}

fn relative_name(folder: &Path, path: &Path) -> Option<String> {
    let parts: Vec<String> = path
        .strip_prefix(folder)
        .ok()?
        .components()
        .map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    Some(parts.join("/"))
}

fn now() -> u64 {
    crate::util::unix_now()
}

/// Copies `files` from `folder` into a new backup under `backups`, named
/// by the time and `why`, then keeps only the newest few.
fn back_up(
    folder: &Path,
    files: &[LocalFile],
    backups: &Path,
    why: &str,
) -> std::io::Result<PathBuf> {
    let target = backups.join(format!("{} {why}", skiff_core::stamp(now())));
    for file in files {
        let to = target.join(&file.name);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(folder.join(&file.name), &to)?;
    }
    let mut kept: Vec<PathBuf> = std::fs::read_dir(backups)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    kept.sort();
    let surplus = kept.len().saturating_sub(BACKUPS_KEPT);
    for old in &kept[..surplus] {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(target)
}

/// Writes a downloaded save into `folder`, each file whole or not at all,
/// dated to when the save was made. Files not in the save are left alone.
fn write_save(folder: &Path, files: &[SaveFile], made: u64) -> std::io::Result<()> {
    let when = UNIX_EPOCH + Duration::from_secs(made);
    for file in files {
        if file
            .name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            continue;
        }
        let to = folder.join(&file.name);
        crate::disk::write_atomically(&to, &file.data)?;
        std::fs::File::options()
            .write(true)
            .open(&to)?
            .set_modified(when)?;
    }
    Ok(())
}

/// Which side is newer, for the window: as [`before`] decides, and whether
/// the local files changed since the last sync.
pub(crate) fn state(
    record: Option<&Record>,
    local: &[LocalFile],
    cloud: Option<&CloudSave>,
) -> SaveState {
    if local.is_empty() && cloud.is_none() {
        return SaveState::Empty;
    }
    let Some(record) = record else {
        return SaveState::NotSynced;
    };
    if before(Some(record), local, cloud) == Before::Download {
        return SaveState::CloudNewer;
    }
    if !local.is_empty() && !record.in_step(local) {
        return SaveState::LocalNewer;
    }
    SaveState::InSync
}

/// Everything a sync needs to know about one game.
pub(crate) struct Place {
    pub(crate) game: GameId,
    pub(crate) cloud: SaveRules,
    pub(crate) folder: PathBuf,
    record_file: PathBuf,
    backups: PathBuf,
}

impl Place {
    fn record(&self) -> Option<Record> {
        let bytes = std::fs::read(&self.record_file).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn keep(&self, record: &Record) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(record).unwrap_or_default();
        crate::disk::write_atomically(&self.record_file, &bytes)
    }

    /// Notes how a sync ended: when, and why it failed if it did. A
    /// failure around playing (`around_play`) is also a notice, which a
    /// later sync that works takes back.
    fn finished(&self, result: &Result<String, String>, around_play: bool) {
        let mut record = self.record().unwrap_or_default();
        match result {
            Ok(_) => {
                record.synced = Some(now());
                record.problem = None;
                if matches!(record.notice, Some(Notice::Failed { .. })) {
                    record.notice = None;
                }
            }
            Err(err) => {
                record.problem = Some(err.clone());
                if around_play {
                    record.notice = Some(Notice::Failed {
                        at: now(),
                        problem: err.clone(),
                    });
                }
            }
        }
        let _ = self.keep(&record);
    }
}

impl Service {
    /// The prefix `game` runs in: the one its settings name, or Skiff's
    /// default for it.
    pub(crate) fn prefix_for(&self, game: &GameId) -> Option<PathBuf> {
        let data = self.data().map(std::path::Path::to_path_buf)?;
        let defaults = self.preferences().get().new_games.clone();
        let settings = self.library().get(game)?.settings(&defaults);
        Some(
            settings
                .prefix
                .unwrap_or_else(|| default_prefix(&data, game)),
        )
    }

    /// Where `game` keeps its saves and what a sync needs, if it can sync
    /// them: an installed game whose service keeps saves (with cloud saves
    /// on, unless `anyway`), signed in, and a save folder the service
    /// names. May ask the service, so it waits on the network.
    pub(crate) fn save_place(
        &self,
        game: &GameId,
        prefix: &Path,
        anyway: bool,
    ) -> Result<Option<Place>, String> {
        let (entry, defaults) = {
            let library = self.library();
            let Some(entry) = library.get(game).cloned() else {
                return Ok(None);
            };
            (entry, self.preferences().get().new_games.clone())
        };
        let Some(cloud_saves) = crate::services::cloud_saves(game.source()) else {
            return Ok(None);
        };
        // A game beside its store's client always syncs: the client sends
        // its saves up whatever Skiff does (decision 0023).
        let always = cloud_saves.client_uploads(self, game);
        if !(anyway || always || entry.settings(&defaults).sync_saves) {
            return Ok(None);
        }
        let (Some(installation), Some(data)) = (
            entry.game.install.installation(),
            self.data().map(std::path::Path::to_path_buf),
        ) else {
            return Ok(None);
        };
        let Some(cloud) = cloud_saves.rules(self, game)? else {
            return Ok(None);
        };
        let account = cloud_saves.account_variable(self)?;
        let account = account
            .as_ref()
            .map(|(variable, id)| (variable.as_str(), id.as_str()));
        let folder = save_folder(&cloud, prefix, &installation.path, account)
            .ok_or_else(|| format!("Skiff can't place the save folder {}", cloud.folder))?;
        let name = crate::util::file_safe(&game.to_string());
        Ok(Some(Place {
            game: game.clone(),
            cloud,
            folder,
            record_file: data.join("saves").join(format!("{name}.json")),
            backups: data.join("save-backups").join(name),
        }))
    }

    /// Where a game not installed stands: whether its service keeps its
    /// saves, and its newest there.
    fn uninstalled_status(
        &self,
        game: &GameId,
        cloud_saves: &dyn crate::services::CloudSaves,
    ) -> Result<Response, Error> {
        let store = |err| Error::new(ErrorKind::Store, err);
        if cloud_saves.rules(self, game).map_err(store)?.is_none() {
            return Ok(Response::SaveStatus(None));
        }
        let saves = cloud_saves.saves(self, game).map_err(store)?;
        let backups = self
            .data()
            .map(std::path::Path::to_path_buf)
            .map(|data| {
                data.join("save-backups")
                    .join(crate::util::file_safe(&game.to_string()))
            })
            .unwrap_or_default();
        Ok(Response::SaveStatus(Some(SaveStatus {
            state: SaveState::NotInstalled,
            local_saved: None,
            local_files: 0,
            cloud_saved: saves.last().map(|save| UnixTime(save.made)),
            cloud_from_here: false,
            cloud_saves: saves.len() as u32,
            backups: list_backups(&backups),
            folder: PathBuf::new(),
            backups_folder: backups,
            synced: None,
            problem: None,
            notice: None,
        })))
    }

    fn syncing(&self, game: &GameId, syncing: bool) {
        // What was last known of it no longer stands: asked next, it's
        // looked at afresh.
        if !syncing {
            self.forget_save_status(game);
        }
        self.publish(Event::SavesSyncing {
            game: game.clone(),
            syncing,
        });
    }

    /// Before a launch: brings the cloud save down if it's newer, calling
    /// `downloading` first. Returns what happened, for the game's log.
    pub(crate) fn sync_before(
        &self,
        place: &Place,
        downloading: &mut dyn FnMut(),
    ) -> Result<String, String> {
        self.syncing(&place.game, true);
        let result = {
            let _one = SYNCING
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.bring_down(place, downloading).map(|(note, _)| note)
        };
        place.finished(&result, true);
        self.syncing(&place.game, false);
        result
    }

    /// After the game exits: sends the local saves up if they changed since
    /// the last sync. Returns what happened, for the game's log.
    pub(crate) fn sync_after(&self, place: &Place) -> Result<String, String> {
        self.syncing(&place.game, true);
        let result = {
            let _one = SYNCING
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.send_up(place)
        };
        place.finished(&result, true);
        self.syncing(&place.game, false);
        result
    }

    /// After the game exits, where its store's own client sends its saves
    /// up ([`crate::services::CloudSaves::client_uploads`]): waits for the
    /// cloud to have them, then notes them as in step. Sends them itself
    /// only if the client is done and missed them ([`Exit::Missed`]).
    /// Returns what happened, for the game's log.
    pub(crate) fn sync_after_client(&self, place: &Place) -> Result<String, String> {
        self.syncing(&place.game, true);
        // Waiting on the client, not syncing: other games' syncs go on.
        let result = self.note_client_upload(place);
        place.finished(&result, true);
        self.syncing(&place.game, false);
        result
    }

    fn note_client_upload(&self, place: &Place) -> Result<String, String> {
        let local = scan(&place.folder, &place.cloud);
        let record = place.record().unwrap_or_default();
        let print = fingerprint(&local);
        if local.is_empty() || record.in_step(&local) {
            return Ok("saves: unchanged".into());
        }
        let cloud_saves = crate::services::cloud_saves(place.game.source())
            .ok_or("its service keeps no saves")?;
        // The client's log says when it's done, in a second or so; the
        // cloud is asked once, after.
        let began = std::time::Instant::now();
        let synced = loop {
            if cloud_saves.client_synced_on_exit(self, &place.game) {
                break true;
            }
            if began.elapsed() > CLIENT_UPLOAD_WITHIN {
                break false;
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let newest = cloud_saves
            .saves(self, &place.game)?
            .into_iter()
            .max_by_key(|save| save.made)
            .map(|save| save.name);
        match exit(synced, newest, record.cloud.as_deref()) {
            Exit::Sent(sent) => {
                let note = format!("saves: the store's client sent up {sent}");
                let _ = place.keep(&Record {
                    cloud: Some(sent.clone()),
                    local: print,
                    sent: Some(sent),
                    ..record
                });
                Ok(note)
            }
            // Left as changed here: its client sends them up after the next
            // start, and the next sync sees this side newer.
            Exit::Waiting => Ok("saves: the store's client hasn't sent them up yet".into()),
            Exit::Missed => {
                let _one = SYNCING
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                self.send_up(place)
            }
        }
    }

    /// Where `game`'s cloud saves stand (`Request::SaveStatus`): what was
    /// last known, at once, looked at afresh in the background, and told
    /// ([`Event::SaveStatusChanged`]) if it changed; asked fresh the first
    /// time, and after a sync.
    pub(crate) fn save_status(&self, game: &GameId) -> Result<Response, Error> {
        let known = self.kept_save_status(game);
        let Some(known) = known else {
            let fresh = self.fresh_save_status(game)?;
            if let Response::SaveStatus(status) = &fresh {
                self.keep_save_status(game, status.clone());
            }
            return Ok(fresh);
        };
        self.check_save_status(game, known.clone());
        Ok(Response::SaveStatus(known))
    }

    /// Looks at `game`'s save status afresh in the background, once at a
    /// time, keeping and telling what it found if it isn't `known`.
    fn check_save_status(&self, game: &GameId, known: Option<SaveStatus>) {
        if !crate::util::lock(&self.save_checks).insert(game.clone()) {
            return;
        }
        let Some(service) = self.this().upgrade() else {
            return;
        };
        let game = game.clone();
        let _ = std::thread::Builder::new()
            .name("save-status".into())
            .spawn(move || {
                if let Ok(Response::SaveStatus(status)) = service.fresh_save_status(&game)
                    && status != known
                {
                    service.keep_save_status(&game, status.clone());
                    service.publish(Event::SaveStatusChanged {
                        game: game.clone(),
                        status,
                    });
                }
                crate::util::lock(&service.save_checks).remove(&game);
            });
    }

    /// Where the save statuses last known are kept between runs.
    fn save_statuses_file(&self) -> Option<PathBuf> {
        Some(self.cache()?.join("save-statuses.json"))
    }

    /// The save statuses last known, read from disk the first time.
    fn save_statuses(&self) -> std::sync::MutexGuard<'_, Option<KeptStatuses>> {
        let mut kept = crate::util::lock(&self.save_statuses);
        if kept.is_none() {
            *kept = Some(
                self.save_statuses_file()
                    .and_then(|file| std::fs::read(file).ok())
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default(),
            );
        }
        kept
    }

    /// `game`'s save status as last known, if it is.
    fn kept_save_status(&self, game: &GameId) -> Option<Option<SaveStatus>> {
        self.save_statuses()
            .iter()
            .flatten()
            .find(|(kept, _)| kept == game)
            .map(|(_, status)| status.clone())
    }

    /// Keeps `game`'s save status as now known, for next time.
    fn keep_save_status(&self, game: &GameId, status: Option<SaveStatus>) {
        self.edit_save_statuses(|kept| {
            kept.retain(|(kept, _)| kept != game);
            kept.push((game.clone(), status));
        });
    }

    /// Forgets `game`'s save status, so it's looked at afresh.
    pub(crate) fn forget_save_status(&self, game: &GameId) {
        self.edit_save_statuses(|kept| kept.retain(|(kept, _)| kept != game));
    }

    fn edit_save_statuses(&self, change: impl FnOnce(&mut KeptStatuses)) {
        let mut kept = self.save_statuses();
        let kept = kept.get_or_insert_with(Vec::new);
        change(kept);
        if let (Some(file), Ok(bytes)) = (self.save_statuses_file(), serde_json::to_vec(&*kept)) {
            let _ = crate::disk::write_atomically(&file, &bytes);
        }
    }

    /// Looks at every game's save status whose service keeps saves, a few
    /// at a time, and keeps what's found (telling windows of any change).
    pub(crate) fn warm_save_statuses(&self) {
        let games: Vec<GameId> = self
            .library()
            .entries()
            .map(|entry| entry.game.id.clone())
            .filter(|game| crate::services::cloud_saves(game.source()).is_some())
            .collect();
        for batch in games.chunks(4) {
            std::thread::scope(|scope| {
                for game in batch {
                    scope.spawn(move || {
                        let known = self.kept_save_status(game);
                        if let Ok(Response::SaveStatus(status)) = self.fresh_save_status(game)
                            && known.as_ref() != Some(&status)
                        {
                            self.keep_save_status(game, status.clone());
                            if known.is_some() {
                                self.publish(Event::SaveStatusChanged {
                                    game: game.clone(),
                                    status,
                                });
                            }
                        }
                    });
                }
            });
        }
    }

    /// The record of `place`'s last sync. If `local`, its files here, seem
    /// changed since, their contents are compared with the cloud's first,
    /// where the service can tell: the same, they're in step whatever
    /// their dates.
    fn settled(
        &self,
        place: &Place,
        local: &[LocalFile],
        latest: Option<&CloudSave>,
    ) -> Option<Record> {
        let record = place.record()?;
        // Only against the save they were synced with: a newer one is
        // [`before`]'s to weigh.
        let theirs = record.cloud.is_some()
            && record.cloud.as_deref() == latest.map(|save| save.name.as_str());
        if local.is_empty() || !theirs || record.in_step(local) {
            return Some(record);
        }
        let same = crate::services::cloud_saves(place.game.source())
            .zip(read_files(&place.folder, local).ok())
            .and_then(|(cloud, files)| cloud.holds(self, &place.game, &files).ok()?);
        if same != Some(true) {
            return Some(record);
        }
        let record = Record {
            local: fingerprint(local),
            same: record.cloud.clone(),
            ..record
        };
        let _ = place.keep(&record);
        Some(record)
    }

    /// Where `game`'s cloud saves stand, asking its service now.
    fn fresh_save_status(&self, game: &GameId) -> Result<Response, Error> {
        let installed = {
            let library = self.library();
            let entry = library
                .get(game)
                .ok_or_else(|| crate::service::unknown(game))?;
            entry.game.install.installation().is_some()
        };
        let Some(cloud_saves) = crate::services::cloud_saves(game.source()) else {
            return Ok(Response::SaveStatus(None));
        };
        if !installed {
            return self.uninstalled_status(game, cloud_saves);
        }
        let place = self.place_for(game)?;
        let Some(place) = place else {
            return Ok(Response::SaveStatus(None));
        };
        let saves = cloud_saves
            .saves(self, game)
            .map_err(|err| Error::new(ErrorKind::Store, err))?;
        let latest = saves.last();
        let local = scan(&place.folder, &place.cloud);
        let record = self.settled(&place, &local, latest);
        Ok(Response::SaveStatus(Some(SaveStatus {
            state: state(record.as_ref(), &local, latest),
            local_saved: local.iter().map(|file| file.modified).max().map(UnixTime),
            local_files: local.len() as u32,
            cloud_saved: latest.map(|save| UnixTime(save.made)),
            cloud_from_here: latest.is_some_and(|save| {
                record
                    .as_ref()
                    .and_then(|record| record.sent.as_deref())
                    .is_some_and(|sent| sent == save.name)
            }),
            cloud_saves: saves.len() as u32,
            backups: list_backups(&place.backups),
            folder: place.folder.clone(),
            backups_folder: place.backups.clone(),
            synced: record
                .as_ref()
                .and_then(|record| record.synced)
                .map(UnixTime),
            problem: record.as_ref().and_then(|record| record.problem.clone()),
            notice: record
                .and_then(|record| record.notice)
                .map(SaveNotice::from),
        })))
    }

    /// Syncs `game`'s saves now, whichever way is due
    /// (`Request::SyncSaves`).
    pub(crate) fn sync_saves_now(&self, game: &GameId) -> Result<Response, Error> {
        if self.running().contains_key(game) {
            return Err(Error::new(
                ErrorKind::WrongState,
                "its saves sync when it exits",
            ));
        }
        if self
            .library()
            .get(game)
            .is_some_and(|entry| entry.game.install.installation().is_none())
        {
            return Err(Error::new(
                ErrorKind::WrongState,
                "its saves sync once it's installed",
            ));
        }
        let place = self
            .place_for(game)?
            .ok_or_else(|| Error::new(ErrorKind::Unsupported, "its store keeps no saves for it"))?;
        self.sync_either(&place)
            .map(|_| Response::Done)
            .map_err(|err| Error::new(ErrorKind::Store, err))
    }

    /// Syncs `place` whichever way is due: the cloud's save down if it's
    /// newer, else the local saves up if they changed.
    fn sync_either(&self, place: &Place) -> Result<String, String> {
        self.syncing(&place.game, true);
        let result = {
            let _one = SYNCING
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match self.bring_down(place, &mut || {}) {
                Ok((note, true)) => Ok(note),
                Ok((_, false)) => self.send_up(place),
                Err(err) => Err(err),
            }
        };
        place.finished(&result, false);
        self.syncing(&place.game, false);
        result
    }

    /// Tries again each installed game's sync that failed around playing
    /// ([`Notice::Failed`]), unless it's running or its saves no longer
    /// sync. Still offline, each fails quietly and its notice stays; one
    /// that works takes the notice back.
    pub(crate) fn retry_failed_syncs(&self) {
        let Some(data) = self.data().map(std::path::Path::to_path_buf) else {
            return;
        };
        let installed: Vec<GameId> = self
            .library()
            .entries()
            .filter(|entry| entry.game.install.installation().is_some())
            .map(|entry| entry.game.id.clone())
            .collect();
        for game in installed {
            let name = crate::util::file_safe(&game.to_string());
            let record_file = data.join("saves").join(format!("{name}.json"));
            if !failed_around_play(&record_file) || self.running().contains_key(&game) {
                continue;
            }
            let Some(prefix) = self.prefix_for(&game) else {
                continue;
            };
            if let Ok(Some(place)) = self.save_place(&game, &prefix, false) {
                let _ = self.sync_either(&place);
            }
        }
    }

    /// Puts backup `id` of `game`'s saves back in its save folder, backing
    /// up what's there first (`Request::RestoreBackup`). The restored
    /// files are dated now, so they count as this computer's newest and go
    /// up after the next session.
    pub(crate) fn restore_backup(&self, game: &GameId, id: &str) -> Result<Response, Error> {
        if self.running().contains_key(game) {
            return Err(Error::new(
                ErrorKind::WrongState,
                "quit the game before restoring its saves",
            ));
        }
        if id.is_empty() || id.contains('/') || id.starts_with('.') {
            return Err(Error::new(ErrorKind::Invalid, "no such backup"));
        }
        // Its service's saves, else those on this computer alone.
        let place = match self.place_for(game)? {
            Some(place) => Some(place),
            None => self.local_place(game)?.map(|(place, _)| place),
        }
        .ok_or_else(|| {
            Error::new(
                ErrorKind::WrongState,
                "its saves can be restored once it's installed",
            )
        })?;
        let source = place.backups.join(id);
        if !source.is_dir() {
            return Err(Error::new(ErrorKind::Invalid, "that backup is gone"));
        }
        self.syncing(game, true);
        let result = {
            let _one = SYNCING
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            restore(&place, &source)
        };
        self.syncing(game, false);
        result
            .map(|()| Response::Done)
            .map_err(|err| Error::new(ErrorKind::Store, err))
    }

    /// Where an installed `game` keeps its saves on this computer, when no
    /// service syncs them: the folder the user chose, else the first that
    /// Ludusavi's list puts them in that exists (decision 0020), with
    /// whether it was chosen. `None` if it isn't installed; a place with no
    /// folder if neither knows.
    fn local_place(&self, game: &GameId) -> Result<Option<(Place, bool)>, Error> {
        let Some(data) = self.data().map(std::path::Path::to_path_buf) else {
            return Ok(None);
        };
        let (entry, settings) = {
            let library = self.library();
            let entry = library
                .get(game)
                .cloned()
                .ok_or_else(|| crate::service::unknown(game))?;
            let defaults = self.preferences().get().new_games.clone();
            let settings = entry.settings(&defaults);
            (entry, settings)
        };
        let Some(installation) = entry.game.install.installation().cloned() else {
            return Ok(None);
        };
        let name = crate::util::file_safe(&game.to_string());
        // Everything in the folder is a save, unless only some files are.
        let place = |folder: PathBuf, files: Vec<String>| Place {
            game: game.clone(),
            cloud: SaveRules {
                folder: String::new(),
                include: files,
                exclude: Vec::new(),
            },
            folder,
            record_file: data.join("saves").join(format!("{name}.local.json")),
            backups: data.join("save-backups").join(&name),
        };
        if let Some(folder) = entry.saves_folder.clone() {
            return Ok(Some((place(folder, Vec::new()), true)));
        }
        let title = crate::save_finder::normalise(&entry.game.title);
        let Some(cache) = self.cache().map(Path::to_path_buf) else {
            return Ok(None);
        };
        let mut index = crate::save_finder::index(&cache);
        if !index.looked_for.contains(&title) {
            let titles: Vec<String> = self
                .library()
                .games()
                .map(|game| game.title.clone())
                .collect();
            if let Ok(built) = crate::save_finder::build_index(&cache, &titles) {
                index = built;
            }
        }
        let prefix = matches!(settings.runner, skiff_core::Runner::Proton { .. })
            .then(|| self.prefix_for(game))
            .flatten();
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        // As the game sees them (`util::game_folder`).
        let xdg = |variable: &str, otherwise: &str| {
            crate::util::game_folder(variable, otherwise).unwrap_or_else(|| home.join(otherwise))
        };
        let (data_home, config_home) = (
            xdg("XDG_DATA_HOME", ".local/share"),
            xdg("XDG_CONFIG_HOME", ".config"),
        );
        let running = crate::save_finder::Running {
            prefix: prefix.as_deref(),
            install: Some(&installation.path),
            home: &home,
            data_home: &data_home,
            config_home: &config_home,
            store: (game.source() != skiff_core::Source::Imported).then(|| game.source().key()),
        };
        let found = index
            .games
            .get(&title)
            .map(|rules| crate::save_finder::save_folders(rules, &running))
            .and_then(|found| found.into_iter().next());
        Ok(Some(match found {
            Some(found) => (place(found.folder, found.files.unwrap_or_default()), false),
            None => (place(PathBuf::new(), Vec::new()), false),
        }))
    }

    /// An installed game's saves on this computer (`Request::LocalSaves`).
    pub(crate) fn local_saves(&self, game: &GameId) -> Result<Response, Error> {
        let Some((place, chosen)) = self.local_place(game)? else {
            return Ok(Response::LocalSaves(None));
        };
        let known = !place.folder.as_os_str().is_empty();
        let local = if known {
            scan(&place.folder, &place.cloud)
        } else {
            Vec::new()
        };
        Ok(Response::LocalSaves(Some(skiff_proto::LocalSaves {
            folder: known.then(|| place.folder.clone()),
            chosen,
            files: local.len() as u32,
            saved: local.iter().map(|file| file.modified).max().map(UnixTime),
            backups: list_backups(&place.backups),
            backups_folder: place.backups.clone(),
        })))
    }

    /// Backs up an installed game's saves on this computer now
    /// (`Request::BackUpSaves`).
    pub(crate) fn back_up_saves(&self, game: &GameId) -> Result<Response, Error> {
        let (place, _) = self
            .local_place(game)?
            .filter(|(place, _)| !place.folder.as_os_str().is_empty())
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::WrongState,
                    "Skiff doesn't know where this game keeps its saves",
                )
            })?;
        let local = scan(&place.folder, &place.cloud);
        if local.is_empty() {
            return Err(Error::new(
                ErrorKind::WrongState,
                "there are no saves to back up yet",
            ));
        }
        self.syncing(game, true);
        let result = {
            let _one = SYNCING
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            back_up(&place.folder, &local, &place.backups, BY_HAND)
        };
        self.syncing(game, false);
        result
            .map(|_| Response::Done)
            .map_err(|err| Error::new(ErrorKind::Io, format!("couldn't back up the saves: {err}")))
    }

    /// Keeps `game`'s saves in `folder`, or where Ludusavi's list says
    /// (`Request::SetSavesFolder`).
    pub(crate) fn set_saves_folder(
        &self,
        game: &GameId,
        folder: Option<PathBuf>,
    ) -> Result<Response, Error> {
        if folder.as_ref().is_some_and(|folder| !folder.is_absolute()) {
            return Err(Error::new(
                ErrorKind::Invalid,
                "the folder must be given whole",
            ));
        }
        self.edit_library(|entries| {
            if let Some(entry) = entries.get_mut(game) {
                entry.saves_folder = folder;
            }
        })?;
        self.syncing(game, false);
        Ok(Response::Done)
    }

    /// Stops showing `game`'s save notice (`Request::DismissSaveNotice`).
    pub(crate) fn dismiss_save_notice(&self, game: &GameId) -> Result<Response, Error> {
        let Some(data) = self.data().map(std::path::Path::to_path_buf) else {
            return Ok(Response::Done);
        };
        let name = crate::util::file_safe(&game.to_string());
        let file = data.join("saves").join(format!("{name}.json"));
        let Some(mut record) = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
        else {
            return Ok(Response::Done);
        };
        if record.notice.take().is_some() {
            let bytes = serde_json::to_vec_pretty(&record).unwrap_or_default();
            crate::disk::write_atomically(&file, &bytes)
                .map_err(|err| Error::new(ErrorKind::Io, err.to_string()))?;
        }
        Ok(Response::Done)
    }

    /// The save place for `game`, its switch aside, for the window.
    fn place_for(&self, game: &GameId) -> Result<Option<Place>, Error> {
        let prefix = self
            .prefix_for(game)
            .ok_or_else(|| crate::service::unknown(game))?;
        self.save_place(game, &prefix, true)
            .map_err(|err| Error::new(ErrorKind::Store, err))
    }

    /// Brings the cloud save down if [`before`] says to. Returns what
    /// happened and whether it did.
    fn bring_down(
        &self,
        place: &Place,
        downloading: &mut dyn FnMut(),
    ) -> Result<(String, bool), String> {
        let cloud_saves = crate::services::cloud_saves(place.game.source())
            .ok_or("its service keeps no saves")?;
        let latest = cloud_saves.saves(self, &place.game)?.pop();
        let local = scan(&place.folder, &place.cloud);
        let record = place.record();
        match before(record.as_ref(), &local, latest.as_ref()) {
            Before::Keep => {
                let Some(latest) = latest else {
                    return Ok(("saves: none in the cloud yet".into(), false));
                };
                if record.is_none() {
                    // Never synced, and local is as new: they match.
                    let newest = local.iter().map(|file| file.modified).max().unwrap_or(0);
                    if latest.made + SAME_TIME >= newest {
                        let _ = place.keep(&Record {
                            cloud: Some(latest.name.clone()),
                            local: fingerprint(&local),
                            ..Record::default()
                        });
                    }
                }
                Ok((
                    format!(
                        "saves: kept the local saves (cloud's newest is {})",
                        latest.name
                    ),
                    false,
                ))
            }
            Before::Download => {
                let latest = latest.ok_or("no cloud save")?;
                downloading();
                let save = cloud_saves.download(self, &place.game, &latest)?;
                let mut note = format!("saves: brought down {}", latest.name);
                let mut notice = record.as_ref().and_then(|record| record.notice.clone());
                if !local.is_empty() {
                    notice = Some(Notice::UsedNewer {
                        at: now(),
                        replaced: local.iter().map(|file| file.modified).max(),
                    });
                    let backup = back_up(&place.folder, &local, &place.backups, BEFORE_DOWNLOAD)
                        .map_err(|err| format!("couldn't back up the local saves: {err}"))?;
                    note.push_str(&format!(
                        "; the local saves are backed up in {}",
                        backup.display()
                    ));
                }
                write_save(&place.folder, &save, latest.made)
                    .map_err(|err| format!("couldn't write the save: {err}"))?;
                let _ = place.keep(&Record {
                    cloud: Some(latest.name),
                    local: fingerprint(&scan(&place.folder, &place.cloud)),
                    notice,
                    ..record.unwrap_or_default()
                });
                Ok((note, true))
            }
        }
    }

    /// Sends the local saves up if they changed since the last sync.
    fn send_up(&self, place: &Place) -> Result<String, String> {
        let local = scan(&place.folder, &place.cloud);
        let record = place.record().unwrap_or_default();
        if local.is_empty() {
            return Ok("saves: no local saves to send".into());
        }
        let print = fingerprint(&local);
        if record.in_step(&local) {
            return Ok("saves: unchanged, nothing to send".into());
        }
        let cloud_saves = crate::services::cloud_saves(place.game.source())
            .ok_or("its service keeps no saves")?;
        let files = read_files(&place.folder, &local)?;
        let made = now();
        let name = cloud_saves.upload(self, &place.game, &place.cloud, &files, made)?;
        let _ = place.keep(&Record {
            cloud: Some(name.clone()),
            local: print,
            sent: Some(name.clone()),
            ..record
        });
        Ok(format!("saves: sent up {name} ({} files)", local.len()))
    }
}

/// Whether the sync kept in `record_file` failed around playing, and the
/// player hasn't dismissed that: one to try again.
fn failed_around_play(record_file: &Path) -> bool {
    std::fs::read(record_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok())
        .is_some_and(|record| matches!(record.notice, Some(Notice::Failed { .. })))
}

/// Puts the backup in `source` back in `place`'s save folder: read whole
/// first (backing up may drop the oldest backup, which could be this one),
/// then the saves there now backed up, then written, dated now.
fn restore(place: &Place, source: &Path) -> Result<(), String> {
    let files = read_tree(source).map_err(|err| format!("couldn't read the backup: {err}"))?;
    if files.is_empty() {
        return Err("that backup holds no files".into());
    }
    let local = scan(&place.folder, &place.cloud);
    if !local.is_empty() {
        back_up(&place.folder, &local, &place.backups, BEFORE_RESTORE)
            .map_err(|err| format!("couldn't back up the saves there now: {err}"))?;
    }
    write_save(&place.folder, &files, now())
        .map_err(|err| format!("couldn't write the saves: {err}"))?;
    let mut record = place.record().unwrap_or_default();
    record.notice = None;
    let _ = place.keep(&record);
    Ok(())
}

/// Skiff's own prefix for `game`, under the service's data folder.
pub(crate) fn default_prefix(data: &Path, game: &GameId) -> PathBuf {
    data.join("prefixes").join(format!(
        "{}-{}",
        game.source().key(),
        crate::util::file_safe(game.key())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, modified: u64) -> LocalFile {
        LocalFile {
            name: name.into(),
            size: 10,
            modified,
        }
    }

    fn cloud_at(made: u64) -> CloudSave {
        CloudSave {
            name: format!("{}.manifest", skiff_core::stamp(made)),
            made,
        }
    }

    #[test]
    fn saves_noted_as_synced_but_never_sent_count_as_changed() {
        // Played at 100,000; the cloud still has the save made at 1,000.
        let local = [file("user1.dat", 100_000)];
        let cloud = CloudSave {
            name: skiff_core::stamp(1_000),
            made: 1_000,
        };
        let wrong = Record {
            cloud: Some(cloud.name.clone()),
            local: fingerprint(&local),
            ..Record::default()
        };
        assert_eq!(
            state(Some(&wrong), &local, Some(&cloud)),
            SaveState::LocalNewer
        );
        // The cloud changing too isn't a reason to replace them.
        let elsewhere = CloudSave {
            name: skiff_core::stamp(50_000),
            made: 50_000,
        };
        assert_eq!(before(Some(&wrong), &local, Some(&elsewhere)), Before::Keep);
        // Sent from here, the cloud's having the same bytes under an older
        // time is fine.
        let sent = Record {
            sent: wrong.cloud.clone(),
            ..wrong.clone()
        };
        assert_eq!(state(Some(&sent), &local, Some(&cloud)), SaveState::InSync);
        // So it is once their contents were found the same.
        let same = Record {
            same: wrong.cloud.clone(),
            ..wrong
        };
        assert_eq!(state(Some(&same), &local, Some(&cloud)), SaveState::InSync);
    }

    #[test]
    fn saves_the_stores_client_missed_are_seen() {
        let old = || Some("old".to_owned());
        assert_eq!(
            exit(true, Some("new".into()), Some("old")),
            Exit::Sent("new".into())
        );
        // Sent, though the client never said it was done.
        assert_eq!(
            exit(false, Some("new".into()), Some("old")),
            Exit::Sent("new".into())
        );
        assert_eq!(exit(false, old(), Some("old")), Exit::Waiting);
        assert_eq!(exit(true, old(), Some("old")), Exit::Missed);
        // The game's first save ever.
        assert_eq!(exit(true, None, None), Exit::Missed);
        assert_eq!(
            exit(true, Some("new".into()), None),
            Exit::Sent("new".into())
        );
    }

    #[test]
    fn the_newer_side_wins_the_first_time() {
        let local = [file("save.txt", 1_000)];
        assert_eq!(before(None, &local, None), Before::Keep);
        assert_eq!(before(None, &[], Some(&cloud_at(1_000))), Before::Download);
        assert_eq!(
            before(None, &local, Some(&cloud_at(5_000))),
            Before::Download
        );
        assert_eq!(before(None, &local, Some(&cloud_at(1_030))), Before::Keep);
        assert_eq!(before(None, &local, Some(&cloud_at(500))), Before::Keep);
    }

    #[test]
    fn after_a_sync_only_the_side_that_changed_moves() {
        let local = [file("save.txt", 1_000)];
        let synced = cloud_at(1_000);
        let record = Record {
            cloud: Some(synced.name.clone()),
            local: fingerprint(&local),
            ..Record::default()
        };
        // Nothing changed.
        assert_eq!(before(Some(&record), &local, Some(&synced)), Before::Keep);
        // Played elsewhere: the cloud has a newer save.
        let elsewhere = cloud_at(9_000);
        assert_eq!(
            before(Some(&record), &local, Some(&elsewhere)),
            Before::Download
        );
        // Played here only (the upload failed): keep, and send it after.
        let changed = [file("save.txt", 2_000)];
        assert_eq!(before(Some(&record), &changed, Some(&synced)), Before::Keep);
        // Both: the newer wins.
        assert_eq!(
            before(Some(&record), &changed, Some(&elsewhere)),
            Before::Download
        );
        let older_elsewhere = cloud_at(1_500);
        assert_eq!(
            before(Some(&record), &changed, Some(&older_elsewhere)),
            Before::Keep
        );
    }

    #[test]
    fn the_window_hears_which_side_is_newer() {
        let local = [file("save.txt", 1_000)];
        let synced = cloud_at(1_000);
        let record = Record {
            cloud: Some(synced.name.clone()),
            local: fingerprint(&local),
            ..Record::default()
        };
        assert_eq!(state(None, &[], None), SaveState::Empty);
        assert_eq!(state(None, &local, Some(&synced)), SaveState::NotSynced);
        assert_eq!(
            state(Some(&record), &local, Some(&synced)),
            SaveState::InSync
        );
        assert_eq!(
            state(Some(&record), &local, Some(&cloud_at(9_000))),
            SaveState::CloudNewer
        );
        let played = [file("save.txt", 2_000)];
        assert_eq!(
            state(Some(&record), &played, Some(&synced)),
            SaveState::LocalNewer
        );
        // Synced once with nothing in the cloud, then played: it goes up.
        let nothing_up = Record {
            local: fingerprint(&local),
            ..Record::default()
        };
        assert_eq!(
            state(Some(&nothing_up), &local, None),
            SaveState::LocalNewer
        );
    }

    #[test]
    fn records_from_before_the_window_knew_still_read() {
        let old: Record = serde_json::from_str(r#"{"cloud":"x.manifest","local":"ab"}"#).unwrap();
        assert_eq!(old.cloud.as_deref(), Some("x.manifest"));
        assert_eq!((old.sent, old.synced, old.problem), (None, None, None));
    }

    #[test]
    fn fingerprints_change_with_any_file() {
        let one = [file("a", 1), file("b", 2)];
        assert_eq!(
            fingerprint(&one),
            fingerprint(&[file("b", 2), file("a", 1)])
        );
        assert_ne!(fingerprint(&one), fingerprint(&[file("a", 1)]));
        assert_ne!(
            fingerprint(&one),
            fingerprint(&[file("a", 1), file("b", 3)])
        );
    }

    fn saves(folder: &str) -> SaveRules {
        SaveRules {
            folder: folder.into(),
            include: vec![],
            exclude: vec![],
        }
    }

    #[test]
    fn save_folders_resolve_in_the_prefix_or_install_folder() {
        let prefix = Path::new("/p");
        let install = Path::new("/games/G");
        let place =
            |folder: &str| save_folder(&saves(folder), prefix, install, Some(("{epicid}", "acct")));
        assert_eq!(place("{InstallDir}"), Some(PathBuf::from("/games/G")));
        assert_eq!(
            place("{AppData}/../LocalLow/Studio/Game"),
            Some(PathBuf::from(
                "/p/drive_c/users/steamuser/AppData/LocalLow/Studio/Game"
            ))
        );
        assert_eq!(
            place("{UserDir}\\My Games\\G\\{EpicId}"),
            Some(PathBuf::from(
                "/p/drive_c/users/steamuser/Documents/My Games/G/acct"
            ))
        );
        assert_eq!(
            place("{usersavedgames}/G"),
            Some(PathBuf::from("/p/drive_c/users/steamuser/Saved Games/G"))
        );
        assert_eq!(place("{InstallDir}/../../etc"), None);
        assert_eq!(place("{UserLibrary}/G"), None);
        assert_eq!(place("/etc/G"), None);
        assert_eq!(place("G/{AppData}"), None);
        // A native game's, in the home folder, and nowhere above it.
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(place("{Home}/.game/saves"), Some(home.join(".game/saves")));
        assert_eq!(place("{Home}/../elsewhere"), None);
        assert!(place("{XdgConfig}/unity3d/G").is_some_and(|path| path.ends_with("unity3d/G")));
    }

    #[test]
    fn folders_are_matched_ignoring_case_and_filters_apply() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("prefix");
        let real = prefix.join("drive_c/users/steamuser/AppData/LocalLow/Studio");
        std::fs::create_dir_all(real.join("Slots")).unwrap();
        std::fs::write(real.join("Slots/one.sav"), b"1").unwrap();
        std::fs::write(real.join("Player.log"), b"log").unwrap();
        let mut cloud = saves("{AppData}/../locallow/STUDIO");
        cloud.exclude = vec!["*.log".into()];
        let folder = save_folder(&cloud, &prefix, Path::new("/games/G"), None).unwrap();
        assert_eq!(folder, real);
        let found: Vec<String> = scan(&folder, &cloud).into_iter().map(|f| f.name).collect();
        assert_eq!(found, ["Slots/one.sav"]);
    }

    #[test]
    fn steam_compatdata_uses_its_proton_prefix_for_windows_roots() {
        let dir = tempfile::tempdir().unwrap();
        let compatdata = dir.path().join("compatdata/413150");
        std::fs::create_dir_all(compatdata.join("pfx/drive_c/users/steamuser/AppData/Roaming"))
            .unwrap();
        // A stray root made by another runner must not win over Proton's pfx.
        std::fs::create_dir_all(compatdata.join("drive_c/users/steamuser/AppData/Roaming"))
            .unwrap();
        assert_eq!(
            save_folder(
                &saves("{AppData}/../Roaming/StardewValley/Saves"),
                &compatdata,
                Path::new("/games/Stardew Valley"),
                None,
            ),
            Some(
                compatdata.join("pfx/drive_c/users/steamuser/AppData/Roaming/StardewValley/Saves")
            )
        );
    }

    #[test]
    fn a_kept_save_status_answers_at_once_until_a_sync() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Service::new(
                crate::Library::in_memory(),
                crate::Jobs::in_memory(),
                crate::StoredPreferences::in_memory(),
            )
            .with_folders(crate::Folders::under(dir.path()))
            .shared()
        };
        // Not in the library: asking afresh would fail, so an answer is
        // what was kept.
        let game: GameId = "epic:gone".parse().unwrap();
        let first = open();
        assert!(first.save_status(&game).is_err(), "nothing kept yet");
        first.keep_save_status(&game, None);
        assert_eq!(
            first.save_status(&game).unwrap(),
            Response::SaveStatus(None)
        );
        // Kept between runs.
        let next = open();
        assert_eq!(next.save_status(&game).unwrap(), Response::SaveStatus(None));
        // A sync finished: looked at afresh from then on.
        next.syncing(&game, false);
        assert!(next.save_status(&game).is_err());
    }

    #[test]
    fn only_a_sync_that_failed_around_playing_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            game: "epic:test".parse().unwrap(),
            cloud: saves("{InstallDir}"),
            folder: dir.path().join("save"),
            record_file: dir.path().join("record.json"),
            backups: dir.path().join("backups"),
        };
        assert!(!failed_around_play(&place.record_file), "never synced");
        // Quit offline: the upload fails, and says so.
        place.finished(&Err("no connection".into()), true);
        assert!(failed_around_play(&place.record_file));
        // Still offline when tried again: it stays to try.
        place.finished(&Err("no connection".into()), false);
        assert!(failed_around_play(&place.record_file));
        // Back online: it works, and that's the end of it.
        place.finished(&Ok("saves: sent up".into()), false);
        assert!(!failed_around_play(&place.record_file));
        // A failure only seen from the saves page isn't one to chase.
        place.finished(&Err("no connection".into()), false);
        assert!(!failed_around_play(&place.record_file));
    }

    #[test]
    fn a_download_writes_whole_files_and_backups_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("save");
        write_save(
            &folder,
            &[
                SaveFile {
                    name: "Slots/one.sav".into(),
                    data: b"cloud".to_vec(),
                },
                SaveFile {
                    name: "../outside".into(),
                    data: b"no".to_vec(),
                },
            ],
            1_000_000,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(folder.join("Slots/one.sav")).unwrap(),
            b"cloud"
        );
        assert!(!dir.path().join("outside").exists());
        let local = scan(&folder, &saves("{InstallDir}"));
        assert_eq!(local[0].modified, 1_000_000);
        let backups = dir.path().join("backups");
        for i in 0..12 {
            std::fs::create_dir_all(backups.join(format!("2000.01.01-00.00.{i:02} old"))).unwrap();
        }
        let made = back_up(&folder, &local, &backups, "before download").unwrap();
        assert_eq!(std::fs::read(made.join("Slots/one.sav")).unwrap(), b"cloud");
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), BACKUPS_KEPT);
        assert!(made.exists());
    }

    #[test]
    fn backups_list_newest_first_and_a_restore_backs_up_first() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("save");
        let backups = dir.path().join("backups");
        let place = Place {
            game: "epic:test".parse().unwrap(),
            cloud: saves("{InstallDir}"),
            folder: folder.clone(),
            record_file: dir.path().join("record.json"),
            backups: backups.clone(),
        };
        let old = backups.join("2026.01.02-03.04.05 before download");
        std::fs::create_dir_all(old.join("Slots")).unwrap();
        std::fs::write(old.join("Slots/one.sav"), b"old").unwrap();
        std::fs::create_dir_all(backups.join("2025.01.01-00.00.00 something")).unwrap();
        std::fs::create_dir_all(backups.join("not a backup")).unwrap();
        let listed = list_backups(&backups);
        assert_eq!(listed.len(), 2, "folders without a time aren't backups");
        assert_eq!(listed[0].reason, BackupReason::Download);
        assert_eq!((listed[0].files, listed[0].size), (1, ByteCount(3)));
        assert_eq!(listed[1].reason, BackupReason::Other);

        write_save(
            &folder,
            &[SaveFile {
                name: "Slots/one.sav".into(),
                data: b"now".to_vec(),
            }],
            1_000_000,
        )
        .unwrap();
        place
            .keep(&Record {
                notice: Some(Notice::UsedNewer {
                    at: 1,
                    replaced: None,
                }),
                ..Record::default()
            })
            .unwrap();
        restore(&place, &old).unwrap();
        assert_eq!(std::fs::read(folder.join("Slots/one.sav")).unwrap(), b"old");
        let local = scan(&folder, &place.cloud);
        assert!(
            local[0].modified > 1_000_000,
            "restored saves are dated now"
        );
        let listed = list_backups(&backups);
        assert_eq!(listed[0].reason, BackupReason::Restore);
        assert_eq!(
            std::fs::read(backups.join(&listed[0].id).join("Slots/one.sav")).unwrap(),
            b"now",
            "what was there is kept"
        );
        assert_eq!(place.record().unwrap().notice, None);
    }
}
