use cubby_core::{Game, GameId, GameSettings, Platform};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// The format version of `library.json`. Bump it when a change to the saved
/// types can't be read by the previous code, and add a migration in
/// [`Library::open`].
const FORMAT: u32 = 1;
const FILE_NAME: &str = "library.json";

/// Every game the service knows, what it needs to run each one, and the
/// user's per-game settings, kept on disk.
///
/// The file is JSON, so a person can read it when something goes wrong. It is
/// rewritten whole on each change, through a temporary file and a rename, so a
/// crash leaves either the old file or the new one.
#[derive(Debug)]
pub struct Library {
    entries: BTreeMap<GameId, Entry>,
    file: Option<PathBuf>,
}

/// One game, with what the service keeps about it beyond what clients see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// What clients see.
    pub(crate) game: Game,
    /// The program to run, for games whose store doesn't say (imported ones).
    pub(crate) executable: Option<PathBuf>,
    /// The user's launch settings, if they changed the defaults.
    pub(crate) settings: Option<GameSettings>,
    /// What its service keeps about it (Epic: its place in the catalogue),
    /// each service's under its own key, as `library.json` always had it.
    #[serde(flatten)]
    pub(crate) services: crate::services::Records,
    /// Where the user said its saves are, when no service syncs them and
    /// Ludusavi's list doesn't know (`Request::SetSavesFolder`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) saves_folder: Option<PathBuf>,
    /// The Flatpak it is, by application id: it starts with `flatpak run`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) flatpak: Option<String>,
    /// The Windows program that opens its window, by file name in lower
    /// case, as learned while it was last played (`app_grid.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window_program: Option<String>,
    /// The name its window went by when last started, if its Proton build
    /// named it by its Steam app id (`steam_app_1030300`) rather than by
    /// its program (`app_grid.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window_app_id: Option<String>,
    /// The window name (`StartupWMClass`) its launcher in the app grid
    /// carries, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) launcher: Option<String>,
}

impl Entry {
    /// The settings to launch with: the user's, or `defaults` for the
    /// build installed (else the game's best).
    pub(crate) fn settings(&self, defaults: &cubby_core::NewGameDefaults) -> GameSettings {
        self.settings.clone().unwrap_or_else(|| {
            let platform = self
                .game
                .install
                .installation()
                .map(|installation| installation.platform)
                .or_else(|| self.game.platforms.first().copied());
            defaults.settings_for(platform.unwrap_or(Platform::Windows))
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    games: Vec<Entry>,
}

impl Library {
    /// The library kept in `folder`, creating an empty one if there is none
    /// yet.
    pub fn open(folder: &Path) -> io::Result<Library> {
        let file = folder.join(FILE_NAME);
        let entries = match std::fs::read(&file) {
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
                    .games
                    .into_iter()
                    .map(|entry| (entry.game.id.clone(), entry))
                    .collect()
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(err) => return Err(err),
        };
        Ok(Library {
            entries,
            file: Some(file),
        })
    }

    /// An empty library that is never saved, for tests.
    pub fn in_memory() -> Library {
        Library {
            entries: BTreeMap::new(),
            file: None,
        }
    }

    pub(crate) fn get(&self, id: &GameId) -> Option<&Entry> {
        self.entries.get(id)
    }

    pub(crate) fn contains(&self, id: &GameId) -> bool {
        self.entries.contains_key(id)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub(crate) fn games(&self) -> impl Iterator<Item = &Game> {
        self.entries.values().map(|entry| &entry.game)
    }

    /// Changes one entry with `change` and saves. The change is undone if
    /// saving fails, so memory never holds what the disk doesn't.
    pub(crate) fn update<T>(
        &mut self,
        id: &GameId,
        change: impl FnOnce(&mut Entry) -> T,
    ) -> Option<io::Result<T>> {
        let entry = self.entries.get_mut(id)?;
        let before = entry.clone();
        let result = change(entry);
        Some(self.save().map(|()| result).inspect_err(|_| {
            self.entries.insert(id.clone(), before);
        }))
    }

    /// Adds an entry and saves, or changes nothing if saving fails.
    pub(crate) fn insert(&mut self, entry: Entry) -> io::Result<()> {
        let id = entry.game.id.clone();
        let before = self.entries.insert(id.clone(), entry);
        self.save().inspect_err(|_| match before {
            Some(before) => {
                self.entries.insert(id, before);
            }
            None => {
                self.entries.remove(&id);
            }
        })
    }

    /// Changes any number of entries with `change` and saves once; all of it
    /// is undone if saving fails.
    pub(crate) fn edit<T>(
        &mut self,
        change: impl FnOnce(&mut BTreeMap<GameId, Entry>) -> T,
    ) -> io::Result<T> {
        let before = self.entries.clone();
        let result = change(&mut self.entries);
        self.save().map(|()| result).inspect_err(|_| {
            self.entries = before;
        })
    }

    /// Removes an entry and saves, or changes nothing if saving fails.
    pub(crate) fn remove(&mut self, id: &GameId) -> Option<io::Result<Entry>> {
        let entry = self.entries.remove(id)?;
        Some(match self.save() {
            Ok(()) => Ok(entry),
            Err(err) => {
                self.entries.insert(id.clone(), entry);
                Err(err)
            }
        })
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let saved = Saved {
            format: FORMAT,
            games: self.entries.values().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&saved).map_err(io::Error::other)?;
        crate::disk::write_atomically(file, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::{Artwork, InstallState, Playtime, Source};

    #[test]
    fn the_installed_build_decides_how_it_starts() {
        let mut game = entry("hike");
        game.game.platforms = vec![Platform::Linux, Platform::Windows];
        let defaults = cubby_core::NewGameDefaults::default();
        assert_eq!(game.settings(&defaults).runner, cubby_core::Runner::Native);
        game.game.install = InstallState::Installed(cubby_core::Installation {
            path: "/games/hike".into(),
            platform: Platform::Windows,
            version: "1".into(),
            size: cubby_core::ByteCount(1),
            options: Vec::new(),
            tags: None,
            update: None,
        });
        assert!(matches!(
            game.settings(&defaults).runner,
            cubby_core::Runner::Proton { .. }
        ));
    }

    fn entry(key: &str) -> Entry {
        Entry {
            game: Game {
                id: GameId::new(Source::Imported, key).unwrap(),
                title: key.into(),
                platforms: vec![Platform::Linux],
                art: Artwork::default(),
                install: InstallState::NotInstalled,
                playtime: Playtime::default(),
                favourite: false,
                description: None,
                store_page: None,
                extras: Default::default(),
                app_grid: Default::default(),
            },
            executable: Some("/games/run".into()),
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
    fn survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let mut library = Library::open(folder.path()).unwrap();
        library.insert(entry("a")).unwrap();
        library
            .update(&entry("a").game.id, |entry| entry.game.favourite = true)
            .unwrap()
            .unwrap();

        let reopened = Library::open(folder.path()).unwrap();
        let game = reopened.get(&entry("a").game.id).unwrap();
        assert!(game.game.favourite);
        assert_eq!(reopened.games().count(), 1);
    }

    #[test]
    fn reads_games_with_an_old_launch_block() {
        let mut game = serde_json::to_value(entry("old")).unwrap();
        game["game"]["blocked"] = "Its DRM only answers to the Steam client".into();
        let restored: Entry = serde_json::from_value(game).unwrap();
        assert_eq!(restored.executable, Some("/games/run".into()));
        let saved = serde_json::to_value(restored).unwrap();
        assert!(saved["game"].get("blocked").is_none());
    }

    #[test]
    fn refuses_a_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(FILE_NAME), b"{").unwrap();
        let err = Library::open(folder.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn rolls_back_when_saving_fails() {
        let folder = tempfile::tempdir().unwrap();
        // A folder where the library file should be makes the rename fail.
        let mut library = Library::open(folder.path()).unwrap();
        std::fs::create_dir(folder.path().join(FILE_NAME)).unwrap();
        std::fs::write(folder.path().join(FILE_NAME).join("x"), b"").unwrap();
        assert!(library.insert(entry("a")).is_err());
        assert_eq!(library.games().count(), 0);
    }

    #[test]
    fn default_settings_follow_the_platform() {
        assert_eq!(
            entry("a").settings(&Default::default()).runner,
            cubby_core::Runner::Native
        );
    }
}
