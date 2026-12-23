//! What the library keeps of an Epic game (`library.json`'s `epic` key):
//! its place in Epic's catalogue, its DLC, and what the catalogue said of
//! it at a build.

use serde::{Deserialize, Serialize};

/// An Epic game's place in Epic's catalogue, and what the catalogue said
/// of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EpicItem {
    pub(crate) namespace: String,
    pub(crate) catalog_item_id: String,
    /// The catalogue's details as of a build: asked for again when Epic
    /// publishes a new one. `None` until first asked.
    #[serde(default)]
    pub(crate) catalog: Option<Catalog>,
    /// The game's DLC the account owns.
    #[serde(default)]
    pub(crate) dlc: Vec<Dlc>,
}

/// A DLC of a game, owned by the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Dlc {
    /// The store's name for it (its app name), as for a game.
    pub(crate) app_name: String,
    pub(crate) title: String,
    pub(crate) namespace: String,
    pub(crate) catalog_item_id: String,
    /// It has files of its own to install into the game's folder; else
    /// it's an unlock the game reads from the account.
    pub(crate) installable: bool,
}

/// What the catalogue said of an Epic game, and for which build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Catalog {
    /// The build it was asked for at (empty: the game had no Windows
    /// build).
    pub(crate) build: String,
    /// Where it keeps its saves, if Epic syncs them.
    pub(crate) saves: Option<SaveFolder>,
    /// What installing this build takes, once its manifest has been read.
    #[serde(default)]
    pub(crate) sizes: Option<Sizes>,
    /// Whether it needs an ownership token to start; `None` in a record
    /// from before Cubby asked, which the next sync asks again.
    #[serde(default)]
    pub(crate) ownership_token: Option<bool>,
}

/// What installing a build takes: its required parts, and each optional
/// part besides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sizes {
    /// Bytes to download.
    pub(crate) download: u64,
    /// Bytes on disk once installed.
    pub(crate) size: u64,
    /// The optional parts a player may add.
    #[serde(default)]
    pub(crate) parts: Vec<cubby_proto::OptionalPart>,
    /// Worked out with the build's optional parts in mind; sizes kept
    /// before Cubby knew of them counted the whole build, and are worked
    /// out again.
    #[serde(default)]
    pub(crate) selective: bool,
}

/// A game's save folder, as the catalogue names it
/// (`cubby_core::SaveRules`, kept).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SaveFolder {
    pub(crate) folder: String,
    #[serde(default)]
    pub(crate) include: Vec<String>,
    #[serde(default)]
    pub(crate) exclude: Vec<String>,
}

impl From<cubby_core::SaveRules> for SaveFolder {
    fn from(saves: cubby_core::SaveRules) -> SaveFolder {
        SaveFolder {
            folder: saves.folder,
            include: saves.include,
            exclude: saves.exclude,
        }
    }
}

impl From<SaveFolder> for cubby_core::SaveRules {
    fn from(saves: SaveFolder) -> cubby_core::SaveRules {
        cubby_core::SaveRules {
            folder: saves.folder,
            include: saves.include,
            exclude: saves.exclude,
        }
    }
}
