//! Starting games (docs/decisions/0005-umu-launcher.md): Windows games
//! through umu-launcher with a Proton build, in a prefix of their own;
//! Linux games directly; either wrapped in GameMode, MangoHud and Gamescope
//! when a game's settings ask and the tool is installed.
//!
//! [`command()`] is pure: it turns what's known about a game into the program,
//! arguments and environment to run, and is tested as such. [`umu`] finds the
//! umu-launcher built into Skiff's Flatpak and looks a game up in umu's fix
//! database; [`proton`] finds Proton builds. Starting
//! and watching the process is the service's.

pub mod command;
pub mod proton;
pub mod umu;

pub use command::{Command, Game, SteamClient, Tools, Translator, command};
pub use proton::{ProtonBuild, proton_builds};
