//! Steam Cloud as the daemon's cloud saves (`CloudSaves`): where a game
//! keeps its saves, from its Auto-Cloud rules (`ufs`), and its files in the
//! cloud. Deciding which side is newer, backing up and writing are the
//! save engine's (`saves.rs`), as for Epic.
//!
//! Steam keeps a game's cloud as files, not saves: the files whose cloud
//! names start with the game's save folder (`%WinAppDataLocalLow%Studio/Game/`)
//! are its one save, made when the newest of them was written. Files are
//! sent up, never deleted from the cloud.
//!
//! Every Steam game runs beside the hidden client (decision 0023), the
//! user's own Steam's installs too. Cubby brings its saves down before it
//! starts, the client's included where it keeps them through Steam's API
//! (`bring_down_other_saves`); the client sends them up as it exits, and
//! Cubby waits for that (`client_uploads`), sending them itself only if the
//! client is done and missed them (`saves.rs`, `Exit`).

use super::{Steam, appid, steam_error};
use crate::Service;
use crate::services::{CloudSave, CloudSaves};
use cubby_core::{GameId, Platform, SaveFile, SaveRules};
use cubby_steam::cloud::{self, Location};
use std::path::Path;

/// Where Steam says a game's saves are.
#[derive(Debug, Clone, Default)]
pub(crate) struct SavePlaces {
    /// Each of its save rules.
    locations: Vec<Location>,
    /// Its folder's name under Steam's own `steamapps/common`.
    folder: Option<String>,
}

impl Service {
    /// Where `game` keeps the saves its Auto-Cloud syncs, for the build
    /// installed: the first of its save rules, which Cubby's save engine
    /// syncs (the rest, `bring_down_other_saves`).
    fn steam_save_location(&self, game: &GameId) -> Result<Option<Location>, String> {
        Ok(self.steam_save_locations(game)?.into_iter().next())
    }

    /// Each of `game`'s save rules, for the build installed; kept once
    /// asked.
    fn steam_save_locations(&self, game: &GameId) -> Result<Vec<Location>, String> {
        Ok(self.steam_save_places(game)?.locations)
    }

    /// `game`'s save rules, and the name Steam gives its folder.
    fn steam_save_places(&self, game: &GameId) -> Result<SavePlaces, String> {
        let linux = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.platform))
            == Some(Platform::Linux);
        let key = (game.clone(), linux);
        if let Some(known) = crate::util::lock(&self.services.steam.save_locations).get(&key) {
            return Ok(known.clone());
        }
        let appid = appid(game).map_err(|err| err.to_string())?;
        let session = self
            .steam_session()
            .map_err(|err| err.to_string())?
            .ok_or("signed out of Steam")?;
        let places = cubby_steam::pics::app_info(&session, &[appid])
            .map_err(|err| err.to_string())?
            .first()
            .map(|info| SavePlaces {
                locations: local_rules(cloud::locations(info, linux)),
                folder: info
                    .info
                    .block("config")
                    .and_then(|config| config.text("installdir"))
                    .map(str::to_owned),
            })
            .unwrap_or_default();
        crate::util::lock(&self.services.steam.save_locations).insert(key, places.clone());
        Ok(places)
    }

    fn steam_cloud_files(
        &self,
        game: &GameId,
    ) -> Result<(cubby_steam::Session, u32, Location, Vec<cloud::CloudFile>), String> {
        let mut location = self
            .steam_save_location(game)?
            .ok_or("this game keeps no saves in Steam Cloud")?;
        let appid = appid(game).map_err(|err| err.to_string())?;
        let session = self
            .steam_session()
            .map_err(|err| err.to_string())?
            .ok_or("signed out of Steam")?;
        location.cloud_prefix = account_path(&location.cloud_prefix, session.steamid);
        let prefix = location.cloud_prefix.to_lowercase();
        let files = cloud::files(&session, appid)
            .map_err(|err| steam_error(err).to_string())?
            .into_iter()
            .filter(|file| file.name.to_lowercase().starts_with(&prefix))
            .collect();
        Ok((session, appid, location, files))
    }
}

impl Service {
    /// Brings down `game`'s cloud files that Cubby's save engine doesn't
    /// (it syncs those of the first save rule), before it starts beside
    /// the hidden client, which brings them down only for games it starts
    /// itself and sends them up as the game exits (decision 0023):
    /// - those of its other save rules, into their folders, as Steam
    ///   places them (`prefix`: its Wine prefix);
    /// - those it keeps through Steam’s API or in a root only the client
    ///   knows, through Steam’s own sync so it records the result.
    ///
    /// Each one missing there, or older than the cloud's.
    fn bring_down_other_saves(
        &self,
        game: &GameId,
        root: &Path,
        prefix: &Path,
    ) -> Result<String, String> {
        let appid = appid(game).map_err(|err| err.to_string())?;
        let session = self
            .steam_session()
            .map_err(|err| err.to_string())?
            .ok_or("signed out of Steam")?;
        let install = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()))
            .ok_or("it isn’t installed")?;
        // Each save rule's folder here, by what starts its files' names in
        // the cloud; the first's is the save engine's.
        let places = self.steam_save_places(game)?;
        // The client looks for saves kept in the game's folder in its own.
        let in_install = places
            .locations
            .iter()
            .any(|location| location.root.eq_ignore_ascii_case("gameinstall"));
        let linked = !in_install
            || match places
                .folder
                .as_deref()
                .ok_or_else(|| "Steam doesn’t name its folder".to_owned())
                .and_then(|name| {
                    super::client::link_install(root, name, &install).map_err(|e| e.to_string())
                }) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("cubbyd: Steam’s client can’t be shown the folder of {appid}: {err}");
                    false
                }
            };
        let mut rules = places.locations.into_iter();
        let engines = rules
            .next()
            .map(|first| account_path(&first.cloud_prefix, session.steamid).to_lowercase());
        let others: Vec<(String, std::path::PathBuf)> = rules
            .filter_map(|location| {
                let rules = SaveRules {
                    folder: folder(&location, session.steamid)?,
                    include: Vec::new(),
                    exclude: Vec::new(),
                };
                let here = crate::saves::save_folder(&rules, prefix, &install, None)?;
                Some((
                    account_path(&location.cloud_prefix, session.steamid).to_lowercase(),
                    here,
                ))
            })
            .collect();
        let files = cloud::files(&session, appid).map_err(|err| steam_error(err).to_string())?;
        // Steam owns both its API files and the record of their last sync.
        // A manual fallback copy after a conflict or timeout would leave the
        // record stale. Offer the usual "play without saves" choice instead.
        let needs_client = files.iter().any(|file| {
            let lower = file.name.to_lowercase();
            !engines.as_deref().is_some_and(|at| lower.starts_with(at))
                && !others.iter().any(|(at, _)| lower.starts_with(at))
        });
        if needs_client {
            // A missing install link would look like a deletion to Steam.
            if !linked {
                return Err("Steam couldn’t find the game folder to sync its saves".into());
            }
            if !super::client::sync_down(root, appid) {
                return Err(
                    "Steam couldn’t confirm the cloud sync. Check Steam for a save conflict".into(),
                );
            }
        }
        let mut brought = 0;
        for file in files {
            let lower = file.name.to_lowercase();
            if engines
                .as_deref()
                .is_some_and(|prefix| lower.starts_with(prefix))
            {
                continue;
            }
            let path = match others.iter().find(|(prefix, _)| lower.starts_with(prefix)) {
                Some((prefix, here)) => file
                    .name
                    .get(prefix.len()..)
                    .and_then(|rest| inside(here, rest)),
                // The client handles its own files and unrecognised roots.
                None => None,
            };
            let Some(path) = path else {
                continue;
            };
            let here = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
                .map(crate::util::unix);
            if here.is_some_and(|here| here >= file.written) {
                continue;
            }
            let data = cloud::download(&session, appid, &file.name)
                .map_err(|err| steam_error(err).to_string())?;
            check_download(&file, &data)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            }
            crate::disk::write_atomically(&path, &data).map_err(|err| err.to_string())?;
            // Dated as the cloud's, so the client sees it unchanged.
            let written = std::time::UNIX_EPOCH + std::time::Duration::from_secs(file.written);
            if let Ok(out) = std::fs::File::options().write(true).open(&path) {
                let _ = out.set_modified(written);
            }
            brought += 1;
        }
        Ok(match brought {
            0 => String::new(),
            1 => "saves: brought 1 more file down".into(),
            n => format!("saves: brought {n} more files down"),
        })
    }
}

/// Rules the save engine can place. The client handles all unmatched
/// cloud files, even when none of the rules has a local mapping.
fn local_rules(mut rules: Vec<Location>) -> Vec<Location> {
    rules.retain(|rule| folder(rule, 0).is_some());
    rules
}

/// Do not replace a local save with a partial or changed download.
fn check_download(file: &cloud::CloudFile, data: &[u8]) -> Result<(), String> {
    if file.sha1.as_deref().is_some_and(|sum| !sum.is_empty()) && !file.holds(data) {
        return Err(format!(
            "Steam’s copy of {} changed while downloading. Try again",
            file.name
        ));
    }
    Ok(())
}

/// `name`, a cloud file's path, under `folder`: `None` if it would land
/// outside it.
fn inside(folder: &Path, name: &str) -> Option<std::path::PathBuf> {
    let relative = Path::new(name);
    relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        .then(|| folder.join(relative))
}

/// Whether each of `files` is in `cloud` under `prefix` with the same
/// contents. Others in the cloud don't matter: Cubby never deletes any.
fn all_held(cloud: &[cloud::CloudFile], prefix: &str, files: &[SaveFile]) -> bool {
    files.iter().all(|file| {
        let name = format!("{prefix}{}", file.name);
        cloud
            .iter()
            .any(|kept| kept.name.eq_ignore_ascii_case(&name) && kept.holds(&file.data))
    })
}

fn account_path(template: &str, steamid: u64) -> String {
    template
        .replace("{64BitSteamID}", &steamid.to_string())
        .replace("{Steam3AccountID}", &(steamid & 0xffff_ffff).to_string())
}

/// A save folder in the save engine's variables, from a Steam root and the
/// folder under it; `None` for a root Cubby doesn't place (macOS's, Steam's
/// own documents).
fn folder(location: &Location, steamid: u64) -> Option<String> {
    let root = match location.root.to_lowercase().as_str() {
        "gameinstall" => "{InstallDir}",
        "winmydocuments" => "{UserDir}",
        "winappdatalocal" => "{AppData}",
        "winappdatalocallow" => "{AppData}/../LocalLow",
        "winappdataroaming" => "{AppData}/../Roaming",
        "winsavedgames" => "{UserSavedGames}",
        "windowshome" => "{UserProfile}",
        "linuxhome" => "{Home}",
        "linuxxdgdatahome" => "{XdgData}",
        "linuxxdgconfighome" | "linuxxdgdataconfig" => "{XdgConfig}",
        _ => return None,
    };
    let path = account_path(&location.path, steamid);
    Some(if path.is_empty() {
        root.to_owned()
    } else {
        format!("{root}/{path}")
    })
}

impl CloudSaves for Steam {
    fn rules(&self, service: &Service, game: &GameId) -> Result<Option<SaveRules>, String> {
        let Some(location) = service.steam_save_location(game)? else {
            return Ok(None);
        };
        let steamid: u64 = service
            .steam_account()
            .and_then(|account| account.id.parse().ok())
            .ok_or("signed out of Steam")?;
        Ok(folder(&location, steamid).map(|folder| SaveRules {
            folder,
            include: if location.pattern == "*" {
                Vec::new()
            } else {
                vec![location.pattern.clone()]
            },
            exclude: Vec::new(),
        }))
    }

    fn account_variable(&self, _service: &Service) -> Result<Option<(String, String)>, String> {
        Ok(None)
    }

    fn holds(
        &self,
        service: &Service,
        game: &GameId,
        files: &[SaveFile],
    ) -> Result<Option<bool>, String> {
        let (_, _, location, cloud) = service.steam_cloud_files(game)?;
        Ok(Some(all_held(&cloud, &location.cloud_prefix, files)))
    }

    // Beside the hidden client, it runs Auto-Cloud as the game exits: two
    // uploads of one save would each find the other's change, a conflict.
    fn client_uploads(&self, service: &Service, game: &GameId) -> bool {
        service.runs_beside_hidden_steam(game)
    }

    fn client_synced_on_exit(&self, service: &Service, game: &GameId) -> bool {
        service.hidden_steam_synced_on_exit(game)
    }

    fn bring_down_for_client(
        &self,
        service: &Service,
        game: &GameId,
        client: &Path,
        prefix: &Path,
    ) -> Result<String, String> {
        service.bring_down_other_saves(game, client, prefix)
    }

    fn saves(&self, service: &Service, game: &GameId) -> Result<Vec<CloudSave>, String> {
        let (_, _, _, files) = service.steam_cloud_files(game)?;
        let Some(newest) = files.iter().map(|file| file.written).max() else {
            return Ok(Vec::new());
        };
        Ok(vec![CloudSave {
            name: cubby_core::stamp(newest),
            made: newest,
        }])
    }

    fn download(
        &self,
        service: &Service,
        game: &GameId,
        _save: &CloudSave,
    ) -> Result<Vec<SaveFile>, String> {
        let (session, appid, location, files) = service.steam_cloud_files(game)?;
        let cut = location.cloud_prefix.len();
        files
            .iter()
            .map(|file| {
                let data = cloud::download(&session, appid, &file.name)
                    .map_err(|err| steam_error(err).to_string())?;
                check_download(file, &data)?;
                Ok(SaveFile {
                    name: file.name.get(cut..).unwrap_or(&file.name).to_owned(),
                    data,
                })
            })
            .collect()
    }

    fn upload(
        &self,
        service: &Service,
        game: &GameId,
        _rules: &SaveRules,
        files: &[SaveFile],
        made: u64,
    ) -> Result<String, String> {
        let location = service
            .steam_save_location(game)?
            .ok_or("this game keeps no saves in Steam Cloud")?;
        let appid = appid(game).map_err(|err| err.to_string())?;
        let session = service
            .steam_session()
            .map_err(|err| err.to_string())?
            .ok_or("signed out of Steam")?;
        let prefix = account_path(&location.cloud_prefix, session.steamid);
        let named: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|file| (format!("{prefix}{}", file.name), file.data.clone()))
            .collect();
        let machine = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .map(|host| format!("Cubby on {}", host.trim()))
            .unwrap_or_else(|_| "Cubby".into());
        cloud::upload(&session, appid, &named, made, &machine)
            .map_err(|err| steam_error(err).to_string())?;
        // The save as the cloud now has it: a file Steam had already (the
        // same bytes) keeps its own time, so the cloud's newest names it.
        let (_, _, _, now) = service.steam_cloud_files(game)?;
        Ok(now
            .iter()
            .map(|file| file.written)
            .max()
            .map_or_else(|| cubby_core::stamp(made), cubby_core::stamp))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_root_does_not_hide_supported_rules() {
        let at = |root: &str| Location {
            root: root.into(),
            path: "saves".into(),
            pattern: "*".into(),
            cloud_prefix: format!("%{root}%saves/"),
        };
        let rules = local_rules(vec![at("Unknown"), at("WinMyDocuments"), at("GameInstall")]);
        assert_eq!(rules[0].root, "WinMyDocuments");
        assert_eq!(rules[1].root, "GameInstall");
        assert!(local_rules(vec![at("Unknown")]).is_empty());
        assert!(local_rules(Vec::new()).is_empty());
    }

    #[test]
    fn a_changed_download_does_not_replace_a_save() {
        let file = cloud::CloudFile {
            name: "save.dat".into(),
            written: 1,
            size: 3,
            sha1: Some("A9993E364706816ABA3E25717850C26C9CD0D89D".into()),
        };
        assert!(check_download(&file, b"abc").is_ok());
        assert!(check_download(&file, b"abd").is_err());
    }

    #[test]
    fn cloud_prefix_matches_the_signed_in_accounts_slots() {
        assert_eq!(
            account_path("%WinMyDocuments%Game/Steam/{64BitSteamID}/", 123),
            "%WinMyDocuments%Game/Steam/123/"
        );
    }

    #[test]
    fn the_same_contents_are_known_whatever_their_date() {
        let kept = |name: &str, sha1: Option<&str>| cloud::CloudFile {
            name: name.into(),
            written: 1,
            size: 3,
            sha1: sha1.map(str::to_owned),
        };
        // "abc", whose SHA-1 is well known.
        let abc = Some("A9993E364706816ABA3E25717850C26C9CD0D89D");
        let file = |data: &[u8]| SaveFile {
            name: "user1.dat".into(),
            data: data.to_vec(),
        };
        let cloud = [
            kept("%Root%Game/user1.dat", abc),
            kept("%Root%Game/old", None),
        ];
        let held = |files: &[SaveFile]| all_held(&cloud, "%Root%Game/", files);
        assert!(held(&[file(b"abc")]));
        assert!(!held(&[file(b"abd")]), "one byte differs");
        let missing = SaveFile {
            name: "user2.dat".into(),
            data: b"abc".to_vec(),
        };
        assert!(!held(&[file(b"abc"), missing]));
    }

    #[test]
    fn steams_roots_become_the_save_engines_places() {
        let at = |root: &str, path: &str| Location {
            root: root.into(),
            path: path.into(),
            pattern: "*".into(),
            cloud_prefix: String::new(),
        };
        assert_eq!(
            folder(&at("WinAppDataLocalLow", "Team Cherry/Game"), 1).as_deref(),
            Some("{AppData}/../LocalLow/Team Cherry/Game")
        );
        assert_eq!(
            folder(&at("LinuxXdgConfigHome", "unity3d/Team Cherry/Game"), 1).as_deref(),
            Some("{XdgConfig}/unity3d/Team Cherry/Game")
        );
        assert_eq!(
            folder(
                &at("gameinstall", "saves/{Steam3AccountID}"),
                76561197960287930
            )
            .as_deref(),
            Some("{InstallDir}/saves/22202")
        );
        assert_eq!(folder(&at("MacHome", "x"), 1), None);
    }
}
