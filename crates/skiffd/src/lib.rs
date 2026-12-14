//! `skiffd`, Skiff's background service.
//!
//! The service owns the library and everything that changes it, and serves it
//! to clients over a Unix socket using `skiff-proto`. The binary
//! (`src/main.rs`) only finds its folders, binds the socket and runs
//! [`serve`]; everything else is here so the integration tests can run a real
//! service on a temporary socket.
//!
//! It keeps the library (imported games, favourites, per-game settings)
//! and the download queue (`installs.rs`, with `skiff-install`), starts and
//! watches games (`launch.rs`, with `skiff-runner`), and syncs cloud saves
//! (`saves.rs`). What's particular to a game service (Epic) lives in
//! `services/`, behind its traits (decision 0018); each service is a Cargo
//! feature, and the daemon builds and passes its tests with none.

// Built with no game service, the helpers only their installs and saves use
// go unused; that's expected, not dead code.
#![cfg_attr(not(any(feature = "epic", feature = "steam")), allow(dead_code))]

mod anticheat;
mod app_grid;
mod closing;
mod disk;
mod drives;
mod exe_icon;
mod flatpaks;
mod game_mode;
mod installs;
mod jobs;
mod kept;
#[cfg(feature = "keyring")]
mod keyring;
mod launch;
mod library;
mod local_art;
mod notify;
mod paths;
mod preferences;
mod runners;
mod save_finder;
mod saves;
mod server;
mod service;
mod services;
mod util;

pub use anticheat::start as start_anti_cheat;
pub use installs::start_installs;
pub use jobs::Jobs;
pub use library::Library;
pub use local_art::start as start_local_art;
pub use paths::{Folders, Paths};
pub use preferences::Stored as StoredPreferences;
pub use runners::start_refresh as start_runner_refresh;
pub use save_finder::start as start_save_finder;
pub use saves::start_retries as start_save_retries;
pub use server::{bind, serve};
pub use service::Service;
pub use services::{States as ServiceStates, start as start_services};
