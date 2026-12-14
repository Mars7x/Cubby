use crate::{GameId, InstallState, UnixTime};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// One game in the library, as a frontend shows it.
///
/// This is the summary the library grid needs. Per-game launch settings are
/// separate ([`crate::GameSettings`]), and so are running jobs
/// ([`crate::Job`]): a game being downloaded is still [`InstallState::NotInstalled`]
/// until its install job finishes, so each fact has one owner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Game {
    /// Which game this is.
    pub id: GameId,
    /// The title to show.
    pub title: String,
    /// The builds the store offers, best first. Empty if unknown.
    pub platforms: Vec<Platform>,
    /// Pictures of the game, already on local disk.
    pub art: Artwork,
    /// Whether and where it is installed.
    pub install: InstallState,
    /// How much it has been played.
    pub playtime: Playtime,
    /// Whether the user marked it as a favourite.
    pub favourite: bool,
    /// The store's short description: `None` until it's been asked for,
    /// empty if the store has none.
    #[serde(default)]
    pub description: Option<String>,
    /// The game's page in its store, to open in the browser, if it has one.
    #[serde(default)]
    pub store_page: Option<String>,
    /// What the store says the game has beyond itself, once it's said: its
    /// page shows those tabs from the start, rather than when asked.
    #[serde(default)]
    pub extras: Extras,
    /// Whether it has a launcher of its own in the desktop's app grid.
    #[serde(default)]
    pub app_grid: AppGrid,
}

/// A game's launcher in the desktop's app grid (decision 0025).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppGrid {
    /// It has none.
    #[default]
    Absent,
    /// It has one, which knows the game's window.
    Added,
    /// It has one made before Skiff learned which program opens the game's
    /// window: the dock may show the game under Skiff until it's made
    /// again.
    Outdated,
}

/// What a game has beyond itself, each `None` until its store has said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extras {
    /// Optional parts or DLC to choose.
    pub add_ons: Option<bool>,
    /// A Steam Workshop.
    pub workshop: Option<bool>,
}

/// An operating system a game build targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Platform {
    /// Runs directly.
    Linux,
    /// Runs through Proton (see [`crate::Runner`]).
    Windows,
}

/// A game's pictures, as files on local disk.
///
/// The daemon downloads and caches artwork; frontends only ever read files.
/// That keeps networking (and TLS) out of the interface process entirely, and
/// matches Skaera as Skiff builds it, which loads images from files and refuses
/// URLs (see `docs/decisions/0003-shared-gpui-fork.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artwork {
    /// Portrait box art, about 3:4.
    pub cover: Option<PathBuf>,
    /// Wide key art for the game page, about 16:9 or wider.
    pub hero: Option<PathBuf>,
    /// A small square icon.
    pub icon: Option<PathBuf>,
}

/// Time spent in a game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playtime {
    /// Total time played, across every session Skiff has seen.
    pub total: Duration,
    /// When the last session ended, if there has been one.
    pub last_played: Option<UnixTime>,
}
