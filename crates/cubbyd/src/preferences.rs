use cubby_core::{Preferences, Tool};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// The format version of `preferences.json`; see [`crate::Library`]'s.
const FORMAT: u32 = 1;
const FILE_NAME: &str = "preferences.json";

/// The user's preferences, kept on disk.
#[derive(Debug)]
pub struct Stored {
    preferences: Preferences,
    file: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    preferences: Preferences,
}

impl Stored {
    /// The preferences kept in `folder`, or the defaults if there are none.
    pub fn open(folder: &Path) -> io::Result<Stored> {
        let file = folder.join(FILE_NAME);
        let preferences = match std::fs::read(&file) {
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
                saved.preferences
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Preferences::default(),
            Err(err) => return Err(err),
        };
        Ok(Stored {
            preferences,
            file: Some(file),
        })
    }

    /// The defaults, never saved, for tests.
    pub fn in_memory() -> Stored {
        Stored {
            preferences: Preferences::default(),
            file: None,
        }
    }

    pub(crate) fn get(&self) -> &Preferences {
        &self.preferences
    }

    /// Replaces the preferences and saves them, or changes nothing.
    pub(crate) fn set(&mut self, preferences: Preferences) -> io::Result<()> {
        if let Some(file) = &self.file {
            let bytes = serde_json::to_vec_pretty(&Saved {
                format: FORMAT,
                preferences: preferences.clone(),
            })
            .map_err(io::Error::other)?;
            crate::disk::write_atomically(file, &bytes)?;
        }
        self.preferences = preferences;
        Ok(())
    }
}

/// The tools that run alongside games, found on `path` (the `PATH`
/// variable's folders). Each is named as people know it, and found by its
/// program's name.
///
/// Flathub has no MangoHud for ARM, so there it's named only if it's found:
/// the window offers what's named.
pub(crate) fn find_tools(path: Option<&std::ffi::OsStr>) -> Vec<Tool> {
    find_tools_on(path, cfg!(target_arch = "aarch64"))
}

fn find_tools_on(path: Option<&std::ffi::OsStr>, arm: bool) -> Vec<Tool> {
    let folders: Vec<PathBuf> = path
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    let mut tools: Vec<Tool> = [("Gamescope", "gamescope"), ("MangoHud", "mangohud")]
        .into_iter()
        .map(|(name, program)| {
            let path = folders
                .iter()
                .map(|folder| folder.join(program))
                .find(|candidate| candidate.is_file());
            Tool {
                name: name.to_owned(),
                installed: path.is_some(),
                path,
            }
        })
        .filter(|tool| tool.installed || !arm || tool.name != "MangoHud")
        .collect();
    // Asked through its portal, so it's there when GameMode is installed
    // outside the sandbox (`game_mode.rs`).
    tools.push(Tool {
        name: "GameMode".to_owned(),
        path: None,
        installed: crate::game_mode::available(),
    });
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_survive_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let mut stored = Stored::open(folder.path()).unwrap();
        let mut preferences = stored.get().clone();
        preferences.update_automatically = false;
        stored.set(preferences.clone()).unwrap();
        assert_eq!(Stored::open(folder.path()).unwrap().get(), &preferences);
    }

    #[test]
    fn tools_are_found_on_the_path() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("mangohud"), b"").unwrap();
        let tools = find_tools(Some(folder.path().as_os_str()));
        let found: Vec<_> = tools.iter().map(|tool| tool.installed).collect();
        assert_eq!(found, [false, true, false]);
        assert!(find_tools(None).iter().all(|tool| tool.path.is_none()));
    }

    #[test]
    fn mangohud_is_offered_on_arm_only_where_it_is_installed() {
        let named = |path: Option<&std::ffi::OsStr>, arm| {
            find_tools_on(path, arm)
                .iter()
                .any(|tool| tool.name == "MangoHud")
        };
        assert!(named(None, false) && !named(None, true));
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("mangohud"), b"").unwrap();
        assert!(named(Some(folder.path().as_os_str()), true));
    }
}
