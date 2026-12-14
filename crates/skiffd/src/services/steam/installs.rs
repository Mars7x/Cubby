//! Steam's side of installing (decision 0021, phase 3): a game's current
//! build from its product info and its depots' manifests, its chunks from
//! Steam's content servers, and the manifests kept as the build's record.
//! Writing, checking and removing files are the daemon's own engine's, as
//! for Epic.

use super::{Steam, steam_error};
use crate::Service;
use crate::services::{Build, BuildFiles, InstallSizes, Installs};
use serde::{Deserialize, Serialize};
use skiff_core::{GameId, Platform};
use skiff_install::{Part, Plan, PlanChunk, PlanFile};
use skiff_proto::{Error, ErrorKind};
use skiff_steam::content::Content;
use skiff_steam::depot::{self, Chunk, DepotKey, Manifest, Server};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

/// What's kept of an installed build: enough to check, update and remove
/// it without asking Steam.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SteamRecord {
    /// Steam's build id.
    pub(super) version: String,
    /// The system it's for.
    pub(super) windows: bool,
    /// The program that starts it, relative to its folder.
    pub(super) launch: Option<String>,
    /// Its arguments.
    #[serde(default)]
    pub(super) arguments: String,
    /// Each depot's files.
    pub(super) manifests: Vec<Manifest>,
}

/// What installing one game's build took when last measured, kept
/// between runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeptSizes {
    appid: u32,
    platform: Platform,
    download: u64,
    size: u64,
    parts: Vec<skiff_proto::OptionalPart>,
}

/// Recognize an unambiguous top-level Unity or Unreal launcher in a Windows depot.
fn windows_player<'a>(paths: impl Iterator<Item = &'a str>) -> Option<String> {
    let files: BTreeSet<_> = paths.collect();
    let mut candidates = files.iter().filter_map(|&path| {
        let stem = path.strip_suffix(".exe")?;
        if stem.contains(['/', '\\', ':']) || stem.is_empty() {
            return None;
        }
        let unity = files.contains("UnityPlayer.dll")
            && files.contains(format!("{stem}_Data/globalgamemanagers").as_str());
        let unreal =
            files.contains(format!("{stem}/Binaries/Win64/{stem}-Win64-Shipping.exe").as_str());
        (unity || unreal).then_some(path)
    });
    let player = candidates.next()?;
    candidates.next().is_none().then(|| player.to_owned())
}

impl SteamRecord {
    fn infer_windows_player(&self) -> Option<String> {
        if !self.windows {
            return None;
        }
        windows_player(
            self.manifests
                .iter()
                .flat_map(|m| &m.files)
                .filter(|f| !f.is_folder() && !f.is_link())
                .map(|f| f.path.as_str()),
        )
    }

    /// Its files, as the install engine plans them: chunks shared between
    /// files (and depots) fetched once; its folders and symbolic links
    /// made as they are. A path in two depots is taken from the first.
    /// Paths that differ only in case are two files, as Steam installs
    /// them on Linux: native builds can rely on it.
    pub(super) fn files(&self) -> Result<(BuildFiles, Vec<(u32, Chunk)>), String> {
        let mut chunks: Vec<(u32, Chunk)> = Vec::new();
        let mut index_of: HashMap<[u8; 20], usize> = HashMap::new();
        let mut files: Vec<PlanFile> = Vec::new();
        let mut links: Vec<(String, String)> = Vec::new();
        let mut folders: Vec<String> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for manifest in &self.manifests {
            for file in &manifest.files {
                if !seen.insert(file.path.clone()) {
                    continue;
                }
                if file.is_folder() {
                    folders.push(file.path.clone());
                    continue;
                }
                if file.is_link() {
                    if let Some(target) = &file.link {
                        links.push((file.path.clone(), target.clone()));
                    }
                    continue;
                }
                let mut parts = Vec::with_capacity(file.chunks.len());
                let mut at = 0u64;
                for chunk in &file.chunks {
                    if chunk.offset != at {
                        return Err(format!("{} has a gap in its chunks", file.path));
                    }
                    let index = *index_of.entry(chunk.sha).or_insert_with(|| {
                        chunks.push((manifest.depot, *chunk));
                        chunks.len() - 1
                    });
                    parts.push(Part {
                        chunk: index,
                        offset: 0,
                        size: chunk.size,
                    });
                    at += u64::from(chunk.size);
                }
                if at != file.size {
                    return Err(format!("{}'s chunks don't add up to it", file.path));
                }
                files.push(PlanFile {
                    path: file.path.clone(),
                    sha1: file.sha1,
                    parts,
                    // Native programs are made runnable: those Steam marks,
                    // and the one that starts the game, which it often
                    // doesn't. Proton runs Windows ones as they are.
                    executable: !self.windows
                        && (file.is_executable()
                            || self
                                .launch
                                .as_deref()
                                .is_some_and(|launch| launch.eq_ignore_ascii_case(&file.path))),
                });
            }
        }
        let tags = vec![Vec::new(); files.len()];
        let plan = Plan {
            files,
            links,
            folders,
            chunks: chunks
                .iter()
                .map(|(_, chunk)| PlanChunk {
                    sha1: Some(chunk.sha),
                    size: chunk.size,
                    download_size: u64::from(chunk.compressed),
                    ..PlanChunk::default()
                })
                .collect(),
            local_files: Vec::new(),
        };
        Ok((
            BuildFiles {
                version: self.version.clone(),
                plan,
                tags,
                launch: self.launch.clone(),
            },
            chunks,
        ))
    }
}

/// Each build's stated (download, size), and the DLC the account owns.
/// Each build's sizes as the product info states them (download, on
/// disk), and its DLC as add-ons.
type StatedSizes = HashMap<Platform, ((u64, u64), Vec<skiff_proto::OptionalPart>)>;

/// How many of the content servers Steam lists first a download is spread
/// over: the rest only stand in for one that fails.
const SPREAD: usize = 4;

/// The chunks of a Steam build, from Steam's content servers.
pub(super) struct SteamChunks {
    pub(super) session: skiff_steam::Session,
    pub(super) app: u32,
    pub(super) servers: Vec<Server>,
    pub(super) keys: HashMap<u32, DepotKey>,
    pub(super) chunks: Vec<(u32, Chunk)>,
    /// Tokens servers asked for, by depot and server.
    pub(super) tokens: Mutex<HashMap<(u32, usize), String>>,
}

impl skiff_install::Source for SteamChunks {
    fn fetch(&self, index: usize) -> Result<Vec<u8>, String> {
        self.fetch_from(index, 0)
    }

    // From the next server along: the one first asked is slow.
    fn fetch_again(&self, index: usize) -> Result<Vec<u8>, String> {
        self.fetch_from(index, 1)
    }
}

impl SteamChunks {
    /// Chunk `index`, from the servers in turn starting `first` along from
    /// its own.
    fn fetch_from(&self, index: usize, first: usize) -> Result<Vec<u8>, String> {
        let (depot, chunk) = self.chunks.get(index).ok_or("no such chunk")?;
        let key = self.keys.get(depot).ok_or("no key for the chunk's depot")?;
        let mut last = String::from("Steam listed no content servers");
        // Spread over the few least loaded servers (Steam lists them best
        // first), and on to the next if one fails.
        let spread = self.servers.len().min(SPREAD);
        for attempt in 0..self.servers.len().min(4) {
            let at = if attempt == 0 {
                (index + first) % spread
            } else {
                (index + first + attempt) % self.servers.len()
            };
            let server = &self.servers[at];
            let token = crate::util::lock(&self.tokens).get(&(*depot, at)).cloned();
            match depot::chunk(server, *depot, chunk, key, token.as_deref()) {
                Ok(data) => return Ok(data),
                // Some servers want a token for the depot first.
                Err(skiff_steam::Error::Refused { message, .. })
                    if token.is_none() && message.contains("403") =>
                {
                    if let Ok(token) = depot::cdn_token(&self.session, self.app, *depot, server) {
                        crate::util::lock(&self.tokens).insert((*depot, at), token.clone());
                        match depot::chunk(server, *depot, chunk, key, Some(&token)) {
                            Ok(data) => return Ok(data),
                            Err(err) => last = err.to_string(),
                        }
                    }
                }
                Err(err) => last = err.to_string(),
            }
        }
        Err(last)
    }
}

/// Which of a game's content a build is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// The game's own depots.
    Game,
    /// One DLC's depots, by its app id: an add-on, installed into the
    /// game's folder.
    Dlc(u32),
}

impl Service {
    /// The current build of a Steam tool (`appid`, not a game in the
    /// library) for `platform`: Valve's anti-cheat runtimes for Proton.
    pub(super) fn steam_tool_build(
        &self,
        appid: u32,
        platform: Platform,
    ) -> Result<(Build, u64), Error> {
        let tool = GameId::new(skiff_core::Source::Steam, appid.to_string())
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        self.steam_build(&tool, platform, Piece::Game)
    }

    /// `game`'s current build for `platform`: its depots' manifests, with
    /// the keys and servers to fetch its chunks; the game's own, or one
    /// DLC's (`piece`).
    fn steam_build(
        &self,
        game: &GameId,
        platform: Platform,
        piece: Piece,
    ) -> Result<(Build, u64), Error> {
        let appid = super::appid(game)?;
        let session = self.steam_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "Sign in to Steam to install its games",
            )
        })?;
        let info = skiff_steam::pics::app_info(&session, &[appid])
            .map_err(steam_error)?
            .into_iter()
            .next()
            .ok_or_else(|| Error::new(ErrorKind::Store, "Steam has no details of that game"))?;
        let content = self.steam_content(&session, &info)?;
        let windows = platform == Platform::Windows;
        let system = if windows { "windows" } else { "linux" };
        let language = self.steam_language(appid);
        let depots: Vec<&skiff_steam::content::Depot> = match piece {
            // The game's own depots; and, for an install from before DLC
            // were add-ons, the DLC's its record still holds, so an update
            // doesn't take them away before they're split off.
            Piece::Game => {
                let held: BTreeSet<u32> = self
                    .steam_record(game)
                    .map(|record| record.manifests.iter().map(|m| m.depot).collect())
                    .unwrap_or_default();
                let mut depots = content.depots_for(system, &language);
                depots.extend(
                    content
                        .dlc_depots_for(system, &language)
                        .into_iter()
                        .filter(|depot| held.contains(&depot.id)),
                );
                depots
            }
            Piece::Dlc(dlc) => content
                .dlc_depots_for(system, &language)
                .into_iter()
                .filter(|depot| depot.dlc == Some(dlc))
                .collect(),
        };
        if depots.is_empty() {
            return Err(Error::new(
                ErrorKind::Store,
                match piece {
                    Piece::Game => format!("Steam has no {system} build of it"),
                    Piece::Dlc(_) => format!("That DLC has no {system} files"),
                },
            ));
        }
        let servers = depot::servers(&session, appid).map_err(steam_error)?;
        eprintln!(
            "skiffd: Steam content servers for region {}: {}",
            session.cell,
            servers
                .iter()
                .take(SPREAD)
                .map(|server| server.host.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        if servers.is_empty() {
            return Err(Error::new(
                ErrorKind::Store,
                "Steam listed no content servers",
            ));
        }
        // Those the account owns: Steam gives a key, and a request code,
        // only for those.
        let mut keys = HashMap::new();
        let mut manifests = Vec::new();
        for depot in depots {
            let Some(gid) = depot.manifest else {
                continue;
            };
            // A depot the account doesn't own (a DLC's, a region's) has no
            // key: it isn't part of this install.
            let key = match depot::depot_key(&session, appid, depot.id) {
                Ok(key) => key,
                Err(skiff_steam::Error::Refused { .. }) => continue,
                Err(err) => return Err(steam_error(err)),
            };
            let code = match depot::request_code(&session, appid, depot.id, gid, &content.branch) {
                Ok(code) => code,
                Err(skiff_steam::Error::Refused { .. }) if depot.dlc.is_some() => continue,
                Err(err) => return Err(steam_error(err)),
            };
            let mut fetched = Err(Error::new(ErrorKind::Store, "no server had it"));
            for server in servers.iter().take(3) {
                match depot::manifest(server, depot.id, gid, code, &key) {
                    Ok(manifest) => {
                        fetched = Ok(manifest);
                        break;
                    }
                    Err(err) => fetched = Err(steam_error(err)),
                }
            }
            manifests.push(fetched?);
            keys.insert(depot.id, key);
        }
        if manifests.is_empty() {
            return Err(Error::new(
                ErrorKind::Store,
                "Steam gave no key for any of its files: does this account own it?",
            ));
        }
        // A DLC starts nothing: the game does.
        let launches = match piece {
            Piece::Game => content.launches_for(system),
            Piece::Dlc(_) => Vec::new(),
        };
        // The best launch option whose program was installed.
        let installed: std::collections::HashSet<String> = manifests
            .iter()
            .flat_map(|manifest| manifest.files.iter())
            .map(|file| file.path.to_lowercase())
            .collect();
        let launch = launches
            .iter()
            .find(|launch| installed.contains(&launch.executable.replace('\\', "/").to_lowercase()))
            .or(launches.first())
            .copied();
        let mut record = SteamRecord {
            version: content.build.clone(),
            windows,
            launch: launch.map(|launch| launch.executable.replace('\\', "/")),
            arguments: launch
                .map(|launch| launch.arguments.clone())
                .unwrap_or_default(),
            manifests,
        };
        if piece == Piece::Game && record.launch.is_none() {
            record.launch = record.infer_windows_player();
        }
        let (files, chunks) = record
            .files()
            .map_err(|err| Error::new(ErrorKind::Store, err))?;
        let download = files.plan.download_size();
        let bytes = serde_json::to_vec(&record)
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        Ok((
            Build {
                files,
                chunks: Box::new(SteamChunks {
                    session,
                    app: appid,
                    servers,
                    keys,
                    chunks,
                    tokens: Mutex::new(HashMap::new()),
                }),
                record: bytes,
                handle: Box::new(()),
            },
            download,
        ))
    }

    /// What each of `game`'s builds takes (download, size), as its product
    /// info states for its depots (a build whose depots don't all say is
    /// left out), and the DLC of its `platform` build the account owns: one
    /// look at its product info for both.
    /// What installing each of `game`'s builds takes, from one look at its
    /// product info, so choosing the other build (Linux or Proton) in the
    /// install dialog is known already. `platform`'s DLC is listed even if
    /// its size isn't stated.
    fn steam_stated_sizes(&self, game: &GameId, platform: Platform) -> Result<StatedSizes, Error> {
        let appid = super::appid(game)?;
        let session = self.steam_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "Sign in to Steam to install its games",
            )
        })?;
        let info = skiff_steam::pics::app_info(&session, &[appid])
            .map_err(steam_error)?
            .into_iter()
            .next()
            .ok_or_else(|| Error::new(ErrorKind::Store, "Steam has no details of that game"))?;
        let language = self.steam_language(appid);
        let content = self.steam_content(&session, &info)?;
        let sizes = stated_sizes(&content, &language);
        let mut platforms: Vec<Platform> = sizes.keys().copied().collect();
        if !platforms.contains(&platform) {
            platforms.push(platform);
        }
        Ok(platforms
            .into_iter()
            .map(|each| {
                let parts = self.steam_dlc_parts(&session, appid, &content, each);
                let stated = sizes.get(&each).copied().unwrap_or_default();
                (each, (stated, parts))
            })
            .collect())
    }

    /// Where an installed Steam DLC's record is kept, beside its game's.
    fn steam_dlc_record_file(&self, game: &GameId, dlc: u32) -> Option<PathBuf> {
        self.steam_record_file(game).map(|file| {
            file.with_file_name(format!(
                "{}.dlc-{dlc}.json",
                crate::util::file_safe(game.key())
            ))
        })
    }

    /// The DLC of `game`'s build for `platform` that the account owns and
    /// that has files, as add-ons: named, with what each takes, ticked as
    /// Steam's client installs them. Ownership is Steam's word: it gives a
    /// DLC's depot key only to an owner.
    fn steam_dlc_parts(
        &self,
        session: &skiff_steam::Session,
        appid: u32,
        content: &Content,
        platform: Platform,
    ) -> Vec<skiff_proto::OptionalPart> {
        let system = if platform == Platform::Windows {
            "windows"
        } else {
            "linux"
        };
        let language = self.steam_language(appid);
        let mut by_dlc: std::collections::BTreeMap<u32, Vec<&skiff_steam::content::Depot>> =
            std::collections::BTreeMap::new();
        for depot in content.dlc_depots_for(system, &language) {
            if let Some(dlc) = depot.dlc {
                by_dlc.entry(dlc).or_default().push(depot);
            }
        }
        // Those known to be owned aren't asked again; the rest are asked
        // together, a batch at a time: a game may have dozens.
        let known = crate::util::lock(&self.services.steam.dlc_owned).clone();
        let candidates: Vec<(u32, Vec<&skiff_steam::content::Depot>)> =
            by_dlc.into_iter().collect();
        let mut owned = Vec::new();
        for batch in candidates.chunks(16) {
            let found: Vec<bool> = std::thread::scope(|scope| {
                let asked: Vec<_> = batch
                    .iter()
                    .map(|(dlc, depots)| {
                        let first = depots.first().map(|depot| depot.id);
                        let already = known.contains(dlc);
                        scope.spawn(move || {
                            already
                                || first.is_some_and(|depot| {
                                    depot::depot_key(session, appid, depot).is_ok()
                                })
                        })
                    })
                    .collect();
                asked
                    .into_iter()
                    .map(|answer| answer.join().unwrap_or(false))
                    .collect()
            });
            for ((dlc, depots), yes) in batch.iter().zip(found) {
                if yes {
                    owned.push((*dlc, depots.clone()));
                }
            }
        }
        crate::util::lock(&self.services.steam.dlc_owned).extend(owned.iter().map(|(dlc, _)| *dlc));
        if owned.is_empty() {
            return Vec::new();
        }
        let apps: Vec<u32> = owned.iter().map(|(dlc, _)| *dlc).collect();
        let names: HashMap<u32, String> = skiff_steam::pics::app_info(session, &apps)
            .map(|infos| {
                infos
                    .into_iter()
                    .filter_map(|info| {
                        let name = info.info.block("common")?.text("name")?.to_owned();
                        Some((info.appid, name))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut parts: Vec<skiff_proto::OptionalPart> = owned
            .into_iter()
            .map(|(dlc, depots)| {
                let size: u64 = depots.iter().map(|depot| depot.size).sum();
                let download: u64 = depots
                    .iter()
                    .map(|depot| {
                        if depot.download > 0 {
                            depot.download
                        } else {
                            depot.size
                        }
                    })
                    .sum();
                skiff_proto::OptionalPart {
                    id: format!("{}{dlc}", crate::installs::DLC_PREFIX),
                    title: names
                        .get(&dlc)
                        .cloned()
                        .unwrap_or_else(|| format!("DLC {dlc}")),
                    description: "DLC".to_owned(),
                    default: true,
                    download: skiff_core::ByteCount(download),
                    size: skiff_core::ByteCount(size),
                    dlc: true,
                    installable: true,
                }
            })
            .collect();
        parts.sort_by_key(|part| part.title.to_lowercase());
        parts
    }

    /// Installs from before DLC were add-ons, whose record holds their DLC's
    /// files with the game's: each DLC's split off into a record of its own
    /// and noted as an add-on installed, so it shows ticked and updates
    /// and removes on its own. Nothing on disk changes. `infos` says which
    /// depot is whose.
    pub(crate) fn split_steam_dlc(&self, infos: &[skiff_steam::pics::AppInfo]) {
        for info in infos {
            let Some(game) = super::steam_id(info.appid) else {
                continue;
            };
            let busy = self
                .jobs()
                .list()
                .iter()
                .any(|job| job.kind.game() == Some(&game) && !job.state.is_over());
            if busy {
                continue;
            }
            let (Some(file), Some(record)) =
                (self.steam_record_file(&game), self.steam_record(&game))
            else {
                continue;
            };
            let owner: HashMap<u32, u32> = Content::of(info)
                .depots
                .iter()
                .filter_map(|depot| depot.dlc.map(|dlc| (depot.id, dlc)))
                .collect();
            let (kept, split) = split_manifests(&record.manifests, &owner);
            if split.is_empty() || kept.is_empty() {
                continue;
            }
            let mut written = Vec::new();
            for (dlc, manifests) in split {
                let Some(dlc_file) = self.steam_dlc_record_file(&game, dlc) else {
                    continue;
                };
                let dlc_record = SteamRecord {
                    version: record.version.clone(),
                    windows: record.windows,
                    launch: None,
                    arguments: String::new(),
                    manifests,
                };
                let Ok(bytes) = serde_json::to_vec(&dlc_record) else {
                    continue;
                };
                if crate::disk::write_atomically(&dlc_file, &bytes).is_ok() {
                    written.push(dlc);
                }
            }
            if written.is_empty() {
                continue;
            }
            let main = SteamRecord {
                manifests: kept
                    .into_iter()
                    .chain(
                        record
                            .manifests
                            .iter()
                            .filter(|m| {
                                owner
                                    .get(&m.depot)
                                    .is_some_and(|dlc| !written.contains(dlc))
                            })
                            .cloned(),
                    )
                    .collect(),
                ..record
            };
            let Ok(bytes) = serde_json::to_vec(&main) else {
                continue;
            };
            if crate::disk::write_atomically(&file, &bytes).is_err() {
                continue;
            }
            let changed = self.edit_library(|entries| {
                entries.get_mut(&game).map(|entry| {
                    if let skiff_core::InstallState::Installed(installation) =
                        &mut entry.game.install
                    {
                        for dlc in &written {
                            let id = format!("{}{dlc}", crate::installs::DLC_PREFIX);
                            if !installation.options.contains(&id) {
                                installation.options.push(id);
                            }
                        }
                    }
                    entry.game.clone()
                })
            });
            if let Ok(Some(changed)) = changed {
                self.publish(skiff_proto::Event::GameChanged(Box::new(changed)));
            }
        }
    }

    /// Where what installing each Steam game takes is kept between runs.
    fn steam_sizes_file(&self) -> Option<PathBuf> {
        Some(self.cache()?.join("steam-install-sizes.json"))
    }

    /// Reads back, once a run, what installing each game took when last
    /// measured: answered at once, and measured again in the background.
    fn read_steam_sizes(&self) {
        use std::sync::atomic::Ordering;
        let steam = &self.services.steam;
        if steam.sizes_read.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(kept) = self
            .steam_sizes_file()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<Vec<KeptSizes>>(&bytes).ok())
        else {
            return;
        };
        let mut sizes = crate::util::lock(&steam.sizes);
        let mut dlc = crate::util::lock(&steam.dlc);
        for kept in kept {
            let Some(game) = super::steam_id(kept.appid) else {
                continue;
            };
            let key = (game, kept.platform);
            sizes
                .entry(key.clone())
                .or_insert((kept.download, kept.size));
            dlc.entry(key).or_insert(kept.parts);
        }
    }

    /// Keeps what installing each game takes, as measured, for next run.
    fn write_steam_sizes(&self) {
        let Some(file) = self.steam_sizes_file() else {
            return;
        };
        let kept: Vec<KeptSizes> = {
            let steam = &self.services.steam;
            let sizes = crate::util::lock(&steam.sizes);
            let dlc = crate::util::lock(&steam.dlc);
            sizes
                .iter()
                .filter_map(|((game, platform), (download, size))| {
                    Some(KeptSizes {
                        appid: super::appid(game).ok()?,
                        platform: *platform,
                        download: *download,
                        size: *size,
                        parts: dlc.get(&(game.clone(), *platform))?.clone(),
                    })
                })
                .collect()
        };
        if let Ok(bytes) = serde_json::to_vec(&kept) {
            let _ = crate::disk::write_atomically(&file, &bytes);
        }
    }

    /// Notes what installing `game`'s `platform` build takes.
    fn note_steam_sizes(
        &self,
        game: &GameId,
        platform: Platform,
        sizes: (u64, u64),
        parts: Vec<skiff_proto::OptionalPart>,
    ) {
        let steam = &self.services.steam;
        crate::util::lock(&steam.sizes).insert((game.clone(), platform), sizes);
        crate::util::lock(&steam.dlc).insert((game.clone(), platform), parts);
    }

    /// Notes what `game` has beyond itself, as its product info says, so
    /// its page shows those tabs from the start; `None` leaves a fact
    /// unknown, to be learnt when its page asks.
    fn note_extras(&self, game: &GameId, add_ons: Option<bool>, workshop: bool) {
        let changed = self.edit_library(|entries| {
            let entry = entries.get_mut(game)?;
            let extras = skiff_core::Extras {
                add_ons: add_ons.or(entry.game.extras.add_ons),
                workshop: Some(workshop),
            };
            (entry.game.extras != extras).then(|| {
                entry.game.extras = extras;
                entry.game.clone()
            })
        });
        if let Ok(Some(changed)) = changed {
            self.publish(skiff_proto::Event::GameChanged(Box::new(changed)));
        }
    }

    /// Measures ahead, once a run and in the background, what installing
    /// each Steam game in the library takes and the DLC it has, so the
    /// install dialog and Add-ons answer at once: product info asked for
    /// many games at a time, sizes from what it states (a game whose depots
    /// don't say is left to be measured when asked), then kept on disk.
    pub(crate) fn warm_steam_sizes(&self) {
        use std::sync::atomic::Ordering;
        if self
            .services
            .steam
            .sizes_warmed
            .swap(true, Ordering::SeqCst)
        {
            return;
        }
        let Some(service) = self.this().upgrade() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("steam-sizes".into())
            .spawn(move || {
                service.read_steam_sizes();
                let Ok(Some(session)) = service.steam_session() else {
                    return;
                };
                let appids: Vec<u32> = service
                    .library()
                    .entries()
                    .filter_map(|entry| super::appid(&entry.game.id).ok())
                    .collect();
                for batch in appids.chunks(50) {
                    let Ok(infos) = skiff_steam::pics::app_info(&session, batch) else {
                        continue;
                    };
                    for info in infos {
                        let Some(game) = super::steam_id(info.appid) else {
                            continue;
                        };
                        let workshop = super::workshop::visible(&info);
                        let Ok(content) = service.steam_content(&session, &info) else {
                            service.note_extras(&game, None, workshop);
                            continue;
                        };
                        let language = service.steam_language(info.appid);
                        let mut add_ons = None;
                        for (platform, sizes) in stated_sizes(&content, &language) {
                            let parts =
                                service.steam_dlc_parts(&session, info.appid, &content, platform);
                            *add_ons.get_or_insert(false) |= !parts.is_empty();
                            service.note_steam_sizes(&game, platform, sizes, parts);
                        }
                        service.note_extras(&game, add_ons, workshop);
                    }
                }
                service.write_steam_sizes();
                service.refresh_steam_ratings();
            });
    }

    /// Where an installed Steam game's record is kept.
    pub(crate) fn steam_record_file(&self, game: &GameId) -> Option<PathBuf> {
        let data = self.data()?;
        Some(
            data.join("manifests")
                .join("steam")
                .join(format!("{}.json", crate::util::file_safe(game.key()))),
        )
    }

    /// The installed build's arguments, from its record.
    pub(crate) fn steam_arguments(&self, game: &GameId) -> String {
        self.steam_record_file(game)
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<SteamRecord>(&bytes).ok())
            .map(|record| record.arguments)
            .unwrap_or_default()
    }

    /// Where a game Skiff installed is, and how it stands, from its record
    /// and its program (whose path ends in the record's launch program):
    /// for a game marked not installed by mistake.
    pub(crate) fn steam_install_from_record(
        &self,
        game: &GameId,
        executable: &std::path::Path,
    ) -> Option<skiff_core::InstallState> {
        let bytes = std::fs::read(self.steam_record_file(game)?).ok()?;
        let record: SteamRecord = serde_json::from_slice(&bytes).ok()?;
        let launch = record.launch.as_deref()?;
        let folder = executable
            .to_str()?
            .strip_suffix(launch)?
            .trim_end_matches('/')
            .to_owned();
        let folder = std::path::PathBuf::from(folder);
        if !folder.is_dir() {
            return None;
        }
        let (files, _) = record.files().ok()?;
        Some(skiff_core::InstallState::Installed(
            skiff_core::Installation {
                path: folder,
                platform: if record.windows {
                    Platform::Windows
                } else {
                    Platform::Linux
                },
                version: record.version.clone(),
                size: skiff_core::ByteCount(files.plan.size()),
                options: Vec::new(),
                tags: None,
                update: None,
            },
        ))
    }

    /// Games Skiff installed without knowing what starts them (an earlier
    /// Skiff passed over launch options of type "none"): their program is
    /// found again from `infos` and the installed files, and kept.
    pub(crate) fn repair_steam_launches(&self, infos: &[skiff_steam::pics::AppInfo]) {
        for info in infos {
            let Some(game) = super::steam_id(info.appid) else {
                continue;
            };
            let Some(file) = self.steam_record_file(&game) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&file) else {
                continue;
            };
            let Ok(mut record) = serde_json::from_slice::<SteamRecord>(&bytes) else {
                continue;
            };
            if record.launch.is_some() {
                continue;
            }
            let Some(folder) = self
                .library()
                .get(&game)
                .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()))
            else {
                continue;
            };
            let system = if record.windows { "windows" } else { "linux" };
            let content = Content::of(info);
            let launch = content
                .launches_for(system)
                .into_iter()
                .map(|launch| {
                    (
                        launch.executable.replace('\\', "/"),
                        launch.arguments.clone(),
                    )
                })
                .find(|(program, _)| folder.join(program).is_file())
                .or_else(|| {
                    record
                        .infer_windows_player()
                        .filter(|program| folder.join(program).is_file())
                        .map(|program| (program, String::new()))
                });
            let Some((program, arguments)) = launch else {
                continue;
            };
            record.launch = Some(program.clone());
            record.arguments = arguments;
            let Ok(bytes) = serde_json::to_vec(&record) else {
                continue;
            };
            if crate::disk::write_atomically(&file, &bytes).is_err() {
                continue;
            }
            let changed = self.edit_library(|entries| {
                entries.get_mut(&game).map(|entry| {
                    entry.executable = Some(folder.join(&program));
                    entry.game.clone()
                })
            });
            if let Ok(Some(game)) = changed {
                self.publish(skiff_proto::Event::GameChanged(Box::new(game)));
            }
        }
    }

    /// The installed build's record, if Skiff installed it.
    pub(super) fn steam_record(&self, game: &GameId) -> Option<SteamRecord> {
        let bytes = std::fs::read(self.steam_record_file(game)?).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Whether Skiff installed `game` (rather than the Steam client).
    pub(crate) fn steam_installed_here(&self, game: &GameId) -> bool {
        self.steam_record_file(game)
            .is_some_and(|file| file.is_file())
    }
}

impl Installs for Steam {
    fn build(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
        platform: Platform,
    ) -> Result<Build, Error> {
        let piece = match add_on {
            None => Piece::Game,
            Some(dlc) => Piece::Dlc(
                dlc.parse()
                    .map_err(|_| Error::new(ErrorKind::Invalid, format!("no DLC {dlc}")))?,
            ),
        };
        service
            .steam_build(game, platform, piece)
            .map(|(build, _)| build)
    }

    fn read_record(&self, record: &[u8]) -> Result<BuildFiles, String> {
        let record: SteamRecord = serde_json::from_slice(record).map_err(|err| err.to_string())?;
        record.files().map(|(files, _)| files)
    }

    fn record_file(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
    ) -> Option<PathBuf> {
        match add_on {
            None => service.steam_record_file(game),
            Some(dlc) => service.steam_dlc_record_file(game, dlc.parse().ok()?),
        }
    }

    fn chosen_tags(
        &self,
        _build: &Build,
        _options: &[String],
    ) -> Result<Option<BTreeSet<String>>, Error> {
        Ok(None)
    }

    fn install_sizes(
        &self,
        service: &Service,
        game: &GameId,
        platform: Platform,
    ) -> Result<InstallSizes, Error> {
        if let Some(sizes) = self.known_sizes(service, game, platform) {
            return Ok(sizes);
        }
        // Every build's sizes and add-ons from the product info at once,
        // which says each depot's: switching builds in the install dialog
        // then needs nothing more. The files' lists only where it doesn't.
        let mut stated = service.steam_stated_sizes(game, platform)?;
        for (each, (sizes, parts)) in &stated {
            if sizes.1 > 0 {
                service.note_steam_sizes(game, *each, *sizes, parts.clone());
            }
        }
        let (stated_sizes, parts) = stated.remove(&platform).unwrap_or_default();
        let sizes = if stated_sizes.1 > 0 {
            stated_sizes
        } else {
            let (build, download) = service.steam_build(game, platform, Piece::Game)?;
            let sizes = (download, build.files.plan.size());
            service.note_steam_sizes(game, platform, sizes, parts.clone());
            sizes
        };
        service.write_steam_sizes();
        Ok(InstallSizes {
            download: sizes.0,
            size: sizes.1,
            parts,
        })
    }

    fn known_sizes(
        &self,
        service: &Service,
        game: &GameId,
        platform: Platform,
    ) -> Option<InstallSizes> {
        service.read_steam_sizes();
        let (download, size) =
            *crate::util::lock(&service.services.steam.sizes).get(&(game.clone(), platform))?;
        let parts = crate::util::lock(&service.services.steam.dlc)
            .get(&(game.clone(), platform))?
            .clone();
        Some(InstallSizes {
            download,
            size,
            parts,
        })
    }
}

/// A record's manifests split by whose they are: the game's own, and each
/// DLC's (by its app id), as `owner` (depot to DLC) says.
fn split_manifests(
    manifests: &[Manifest],
    owner: &HashMap<u32, u32>,
) -> (
    Vec<Manifest>,
    std::collections::BTreeMap<u32, Vec<Manifest>>,
) {
    let mut kept = Vec::new();
    let mut split: std::collections::BTreeMap<u32, Vec<Manifest>> =
        std::collections::BTreeMap::new();
    for manifest in manifests.iter().cloned() {
        match owner.get(&manifest.depot) {
            Some(dlc) => split.entry(*dlc).or_default().push(manifest),
            None => kept.push(manifest),
        }
    }
    (kept, split)
}

/// Each build's sizes (download, size) from its depots' stated ones, for
/// the builds whose depots all state theirs.
fn stated_sizes(content: &Content, language: &str) -> HashMap<Platform, (u64, u64)> {
    [(Platform::Linux, "linux"), (Platform::Windows, "windows")]
        .into_iter()
        .filter(|(_, system)| content.runs_on(system))
        .filter_map(|(platform, system)| {
            let depots = content.depots_for(system, language);
            if depots.is_empty() || depots.iter().any(|depot| depot.size == 0) {
                return None;
            }
            let size: u64 = depots.iter().map(|depot| depot.size).sum();
            // A depot that doesn't say its download is counted whole.
            let download: u64 = depots
                .iter()
                .map(|depot| {
                    if depot.download > 0 {
                        depot.download
                    } else {
                        depot.size
                    }
                })
                .sum();
            Some((platform, (download, size)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What product info says a game has is kept on it, once, and windows
    /// hear; a fact it doesn't give stays as it was.
    #[test]
    fn product_info_says_what_a_game_has() {
        let service = crate::installs::tests::service_with(&[("620", skiff_core::Source::Steam)]);
        let game: GameId = "steam:620".parse().unwrap();
        let mut events = service.subscribe();
        service.note_extras(&game, Some(true), true);
        let extras = |service: &Service| service.library().get(&game).unwrap().game.extras;
        assert_eq!(
            extras(&service),
            skiff_core::Extras {
                add_ons: Some(true),
                workshop: Some(true),
            }
        );
        assert!(matches!(
            events.try_recv(),
            Ok(skiff_proto::Event::GameChanged(_))
        ));
        service.note_extras(&game, None, true);
        assert_eq!(extras(&service).add_ons, Some(true));
        assert!(events.try_recv().is_err(), "nothing changed");
    }

    #[test]
    fn sizes_and_dlc_measured_last_run_answer_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Service::new(
                crate::Library::in_memory(),
                crate::Jobs::in_memory(),
                crate::StoredPreferences::in_memory(),
            )
            .with_folders(crate::Folders::under(dir.path()))
        };
        let game: GameId = "steam:206440".parse().unwrap();
        let part = skiff_proto::OptionalPart {
            id: "dlc:338250".into(),
            title: "Sigmund Minisode 1".into(),
            description: "DLC".into(),
            default: true,
            download: skiff_core::ByteCount(1),
            size: skiff_core::ByteCount(2),
            dlc: true,
            installable: true,
        };
        let first = open();
        first.note_steam_sizes(&game, Platform::Windows, (10, 20), vec![part.clone()]);
        first.write_steam_sizes();
        // The next run knows them without asking Steam.
        let next = open();
        let known = Steam
            .known_sizes(&next, &game, Platform::Windows)
            .expect("kept from last run");
        assert_eq!((known.download, known.size), (10, 20));
        assert_eq!(known.parts, [part]);
        assert!(Steam.known_sizes(&next, &game, Platform::Linux).is_none());
    }

    #[test]
    fn a_rating_kept_last_run_answers_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Service::new(
                crate::Library::in_memory(),
                crate::Jobs::in_memory(),
                crate::StoredPreferences::in_memory(),
            )
            .with_folders(crate::Folders::under(dir.path()))
        };
        let game: GameId = "steam:945360".parse().unwrap();
        let first = open();
        first.services.steam.compatibility.lock().unwrap().insert(
            game.clone(),
            skiff_proto::Compatibility {
                protondb: Some("platinum".into()),
            },
        );
        first.write_steam_ratings();
        // The next run answers from what was kept, without asking ProtonDB.
        match open().steam_compatibility(&game) {
            Ok(skiff_proto::Response::Compatibility(found)) => {
                assert_eq!(found.protondb.as_deref(), Some("platinum"))
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_old_records_dlc_files_split_off_by_whose_they_are() {
        let manifest = |depot| Manifest {
            depot,
            gid: 1,
            files: Vec::new(),
        };
        // Depots 11 and 12 are DLC 200's, 13 DLC 300's; 10 the game's.
        let owner: HashMap<u32, u32> = [(11, 200), (12, 200), (13, 300)].into();
        let (kept, split) = split_manifests(
            &[manifest(10), manifest(11), manifest(12), manifest(13)],
            &owner,
        );
        assert_eq!(kept.iter().map(|m| m.depot).collect::<Vec<_>>(), [10]);
        assert_eq!(
            split[&200].iter().map(|m| m.depot).collect::<Vec<_>>(),
            [11, 12]
        );
        assert_eq!(
            split[&300].iter().map(|m| m.depot).collect::<Vec<_>>(),
            [13]
        );
        // A record with no DLC's files has nothing to split.
        let (kept, split) = split_manifests(&[manifest(10)], &owner);
        assert_eq!(kept.len(), 1);
        assert!(split.is_empty());
    }

    #[test]
    fn each_builds_size_is_its_depots_stated_sizes() {
        let depot = |id, systems: &[&str], size, download| skiff_steam::content::Depot {
            id,
            manifest: Some(1),
            size,
            download,
            systems: systems.iter().map(|os| os.to_string()).collect(),
            ..Default::default()
        };
        let content = Content {
            depots: vec![
                depot(1, &["linux"], 300, 200),
                depot(2, &["windows"], 290, 0),
                depot(3, &[], 40, 20),
            ],
            ..Default::default()
        };
        let sizes = stated_sizes(&content, "english");
        assert_eq!(sizes[&Platform::Linux], (220, 340));
        // A depot that doesn't say its download counts whole.
        assert_eq!(sizes[&Platform::Windows], (310, 330));
        let unstated = Content {
            depots: vec![depot(1, &["linux"], 0, 0)],
            ..Default::default()
        };
        assert!(stated_sizes(&unstated, "english").is_empty());
    }
    use skiff_steam::depot::File;

    fn chunk(sha: u8, offset: u64, size: u32) -> Chunk {
        Chunk {
            sha: [sha; 20],
            adler: 0,
            offset,
            size,
            compressed: size / 2,
        }
    }

    #[test]
    fn windows_player_requires_one_matching_root_player() {
        let unreal = [
            "Dungeons.exe",
            "Dungeons/Binaries/Win64/Dungeons-Win64-Shipping.exe",
            "Engine/Binaries/Win64/CrashReportClient.exe",
        ];
        assert_eq!(
            windows_player(unreal.into_iter()).as_deref(),
            Some("Dungeons.exe")
        );
        assert_eq!(windows_player(unreal[1..].iter().copied()), None);
        let files = [
            "UnityPlayer.dll",
            "Before Your Eyes.exe",
            "Before Your Eyes_Data/globalgamemanagers",
            "UnityCrashHandler64.exe",
        ];
        assert_eq!(
            windows_player(files.into_iter()).as_deref(),
            Some("Before Your Eyes.exe")
        );
        assert_eq!(
            windows_player(
                files
                    .into_iter()
                    .chain(["Other.exe", "Other_Data/globalgamemanagers"])
            ),
            None
        );
    }

    #[test]
    fn a_records_files_share_chunks_and_leave_out_folders() {
        let record = SteamRecord {
            version: "7".into(),
            windows: false,
            launch: Some("game.sh".into()),
            arguments: String::new(),
            manifests: vec![Manifest {
                depot: 101,
                gid: 1,
                files: vec![
                    File {
                        path: "bin".into(),
                        size: 0,
                        flags: 64,
                        sha1: [0; 20],
                        chunks: Vec::new(),
                        link: None,
                    },
                    File {
                        path: "bin/game".into(),
                        size: 30,
                        flags: 32,
                        sha1: [1; 20],
                        chunks: vec![chunk(1, 0, 10), chunk(2, 10, 20)],
                        link: None,
                    },
                    File {
                        path: "copy".into(),
                        size: 10,
                        flags: 0,
                        sha1: [2; 20],
                        chunks: vec![chunk(1, 0, 10)],
                        link: None,
                    },
                ],
            }],
        };
        let (files, chunks) = record.files().unwrap();
        assert_eq!(files.plan.files.len(), 2);
        assert_eq!(chunks.len(), 2);
        assert!(files.plan.files[0].executable);
        assert!(!files.plan.files[1].executable);
        // The launch program is made runnable, marked or not.
        let unmarked = SteamRecord {
            launch: Some("copy".into()),
            ..record.clone()
        };
        assert!(unmarked.files().unwrap().0.plan.files[1].executable);
        assert_eq!(files.plan.files[1].parts[0].chunk, 0);
        assert_eq!(files.plan.download_size(), 15);
        assert_eq!(files.launch.as_deref(), Some("game.sh"));
    }
}
