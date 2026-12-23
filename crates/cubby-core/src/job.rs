use crate::{GameId, Platform, Progress, UnixTime};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Identifies a job for as long as the daemon keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub u64);

/// A piece of long-running work in the daemon's queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// Which job this is.
    pub id: JobId,
    /// What it does.
    pub kind: JobKind,
    /// Where it has got to.
    pub state: JobState,
    /// When it finished or failed, if it has.
    #[serde(default)]
    pub ended: Option<UnixTime>,
}

/// What a job does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobKind {
    /// Download and install a game.
    Install {
        /// The game.
        game: GameId,
        /// The build to install.
        platform: Platform,
        /// The folder to install into.
        path: PathBuf,
        /// The optional parts to include (a build's selective downloads),
        /// by the store's identifier; its required parts always are.
        #[serde(default)]
        options: Vec<String>,
    },
    /// Change an installed game's add-ons to `options`: those in it are
    /// installed, the rest it has removed.
    ChangeAddOns {
        /// The game.
        game: GameId,
        /// The add-ons it should have, by identifier.
        options: Vec<String>,
    },
    /// Bring an installed game up to the store's latest version.
    Update {
        /// The game.
        game: GameId,
    },
    /// Check an installed game's files and repair any that differ.
    Verify {
        /// The game.
        game: GameId,
    },
    /// Move an installed game into another folder: `to`, the folder its
    /// own goes into (a drive's games folder).
    Move {
        /// The game.
        game: GameId,
        /// The folder to move it into.
        to: PathBuf,
    },
    /// Remove a game from disk.
    Uninstall {
        /// The game.
        game: GameId,
        /// Its data goes too: its Windows prefix (Cubby's own) and shader
        /// cache.
        #[serde(default)]
        with_data: bool,
    },
    /// Download a Proton build or umu itself.
    Runner {
        /// The runner's name, for example "GE-Proton10-25".
        name: String,
    },
}

impl JobKind {
    /// The game the job acts on, if it acts on one.
    pub fn game(&self) -> Option<&GameId> {
        match self {
            JobKind::Install { game, .. }
            | JobKind::ChangeAddOns { game, .. }
            | JobKind::Update { game }
            | JobKind::Verify { game }
            | JobKind::Move { game, .. }
            | JobKind::Uninstall { game, .. } => Some(game),
            JobKind::Runner { .. } => None,
        }
    }
}

/// Where a job has got to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JobState {
    /// Waiting for the jobs ahead of it.
    Queued,
    /// Working.
    Running(Progress),
    /// Stopped by the user; resumes where it left off.
    Paused(Progress),
    /// Stopped by an error; can be retried.
    Failed {
        /// What went wrong, for people.
        message: String,
    },
    /// Done.
    Finished,
}

impl JobState {
    /// Whether the job will do no more work without being retried.
    pub fn is_over(&self) -> bool {
        matches!(self, JobState::Failed { .. } | JobState::Finished)
    }
}
