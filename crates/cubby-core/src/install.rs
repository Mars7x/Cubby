use crate::{ByteCount, GameId, Platform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where a new install of `game`, called `title`, goes: its store's folder
/// inside `root` (the install folder), then a folder named after it, as in
/// `~/Games/Epic Games/Sludge Life`.
///
/// The name holds on any drive a game may go on (exFAT and NTFS ones too):
/// characters those refuse (`/ \ : * ? " < > |`, controls) become `-`,
/// trailing dots and spaces go, and it's kept to [`NAME_MAX`] bytes. A name
/// left empty, or only dots, is the game's key.
pub fn install_path(root: &Path, game: &GameId, title: &str) -> PathBuf {
    let cleaned: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut name = String::new();
    for c in cleaned.chars() {
        if name.len() + c.len_utf8() > NAME_MAX {
            break;
        }
        name.push(c);
    }
    let mut name = name.trim_end_matches(['.', ' ']).to_owned();
    if name.chars().all(|c| c == '.') {
        name = game.key().to_owned();
    }
    root.join(game.source().folder()).join(name)
}

/// The longest folder name [`install_path`] gives, in bytes: well inside
/// any file system's limit (255), leaving room for a game's own paths.
const NAME_MAX: usize = 120;

/// Whether a game is on disk.
///
/// Only settled facts live here. Work in flight (downloading, verifying,
/// uninstalling) is a [`crate::Job`]; a frontend combines the two.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallState {
    /// Owned, or imported and since removed, but not on disk.
    #[default]
    NotInstalled,
    /// On disk and ready to launch.
    Installed(Installation),
}

impl InstallState {
    /// The installation, if there is one.
    pub fn installation(&self) -> Option<&Installation> {
        match self {
            InstallState::NotInstalled => None,
            InstallState::Installed(installation) => Some(installation),
        }
    }
}

/// A game on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    /// The game's folder.
    pub path: PathBuf,
    /// Which build is installed.
    pub platform: Platform,
    /// The store's version string for the installed build. Empty for imported
    /// games, which have no version.
    pub version: String,
    /// Space used on disk.
    pub size: ByteCount,
    /// The optional parts chosen when it was installed (a build's selective
    /// downloads), by the store's identifier.
    #[serde(default)]
    pub options: Vec<String>,
    /// The install tags installed; `None` is the whole build.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// The newer version the store offers, if any.
    pub update: Option<String>,
}

/// How far a running job has got.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// What the job is doing now.
    pub phase: ProgressPhase,
    /// Work done in this phase.
    pub done: ByteCount,
    /// Work in this phase in all.
    pub total: ByteCount,
    /// Recent download speed, per second.
    pub network_per_second: ByteCount,
}

impl Progress {
    /// A job that has just started its `phase`.
    pub const fn starting(phase: ProgressPhase, total: ByteCount) -> Progress {
        Progress {
            phase,
            done: ByteCount::ZERO,
            total,
            network_per_second: ByteCount::ZERO,
        }
    }

    /// Whether there's anything to count yet: past preparing (the build's
    /// file list on its way), with a total.
    pub fn counting(&self) -> bool {
        self.phase != ProgressPhase::Preparing && self.total.0 > 0
    }

    /// How far through the phase, from 0.0 to 1.0; 0.0 until it's
    /// [`counting`](Progress::counting), so getting ready never reads as
    /// done.
    pub fn fraction(&self) -> f32 {
        if self.counting() {
            self.done.fraction_of(self.total)
        } else {
            0.0
        }
    }
}

/// The stages a job passes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressPhase {
    /// Fetching manifests and planning what to download.
    Preparing,
    /// Downloading and writing files.
    Downloading,
    /// Checking files on disk against the manifest.
    Verifying,
    /// Moving files into place and recording the result.
    Finishing,
    /// Copying an installed game to another drive.
    Moving,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn installs_go_in_their_stores_folder() {
        let game = GameId::new(Source::Epic, "Morganite").unwrap();
        let root = Path::new("/home/me/Games");
        assert_eq!(
            install_path(root, &game, "Sludge Life"),
            PathBuf::from("/home/me/Games/Epic Games/Sludge Life")
        );
        assert_eq!(
            install_path(root, &game, "Half/Life"),
            PathBuf::from("/home/me/Games/Epic Games/Half-Life")
        );
        assert_eq!(
            install_path(root, &game, ".."),
            PathBuf::from("/home/me/Games/Epic Games/Morganite")
        );
        // What exFAT and NTFS refuse.
        assert_eq!(
            install_path(root, &game, "Who: \"Me\"? <Yes> | No*. "),
            PathBuf::from("/home/me/Games/Epic Games/Who- -Me-- -Yes- - No-")
        );
        let long = "A".repeat(300);
        let path = install_path(root, &game, &long);
        assert_eq!(path.file_name().unwrap().len(), NAME_MAX);
    }
}
