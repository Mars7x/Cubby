//! Cubby's domain model.
//!
//! These are the nouns every other crate shares: a [`Game`] and where it came
//! from, whether and how it is installed, the [`Job`]s that change that, and
//! the per-game [`GameSettings`] used to launch it.
//!
//! The crate does no I/O, starts no threads and knows nothing about async
//! runtimes, stores' web APIs or the interface toolkit. That keeps it usable
//! from the daemon, the Skaera app, the CLI and tests alike. Behaviour that needs
//! the outside world lives in the crates around it; see
//! `docs/engineering.md`.

mod bytes;
mod game;
mod id;
mod install;
mod job;
mod preferences;
pub mod sandbox;
mod saves;
mod settings;
mod time;

pub use bytes::ByteCount;
pub use game::{AppGrid, Artwork, Extras, Game, Platform, Playtime};
pub use id::{GameId, InvalidGameId, Source};
pub use install::{InstallState, Installation, Progress, ProgressPhase, install_path};
pub use job::{Job, JobId, JobKind, JobState};
pub use preferences::{ChosenFolder, NewGameDefaults, Preferences, ServiceParts, Tool};
pub use saves::{SaveFile, SaveRules, stamp, stamp_time};
pub use settings::{GameSettings, Gamescope, Runner};
pub use time::UnixTime;
