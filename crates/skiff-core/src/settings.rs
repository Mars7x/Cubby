use crate::Platform;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How to launch one game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSettings {
    /// What runs the game.
    pub runner: Runner,
    /// The Wine prefix for Proton games. `None` uses Skiff's default location
    /// for this game.
    pub prefix: Option<PathBuf>,
    /// Extra arguments passed to the game.
    pub arguments: Vec<String>,
    /// Extra environment variables, in order; later entries win.
    pub environment: Vec<(String, String)>,
    /// Run inside Gamescope, with these options.
    pub gamescope: Option<Gamescope>,
    /// Show MangoHud's overlay.
    pub mangohud: bool,
    /// MangoHud's overlay starts hidden, until its key (right Shift+Backspace)
    /// shows it.
    #[serde(default = "starts_hidden")]
    pub mangohud_hidden: bool,
    /// Ask Feral GameMode for performance while the game runs.
    pub gamemode: bool,
    /// Sync cloud saves before launch and after exit, where the store has them.
    pub sync_saves: bool,
    /// Whether it updates on its own: `Some(true)` always, `Some(false)`
    /// only when asked, `None` as its store's games do
    /// ([`crate::Preferences::updates_game`]).
    #[serde(default)]
    pub updates: Option<bool>,
}

impl GameSettings {
    /// The settings a newly installed game of this `platform` starts with:
    /// Linux builds run directly, Windows builds through the default Proton.
    pub fn default_for(platform: Platform) -> GameSettings {
        GameSettings {
            runner: match platform {
                Platform::Linux => Runner::Native,
                Platform::Windows => Runner::Proton { build: None },
            },
            prefix: None,
            arguments: Vec::new(),
            environment: Vec::new(),
            gamescope: None,
            mangohud: false,
            mangohud_hidden: true,
            gamemode: true,
            sync_saves: true,
            updates: None,
        }
    }
}

/// Whether MangoHud starts hidden in settings saved before it could:
/// as a new game's do.
pub(crate) fn starts_hidden() -> bool {
    true
}

/// What runs a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Runner {
    /// Run a Linux build directly.
    Native,
    /// Run a Windows build with Proton, through umu-launcher
    /// (see `docs/decisions/0005-umu-launcher.md`).
    Proton {
        /// The Proton build's name. `None` follows Skiff's default build.
        build: Option<String>,
    },
}

/// Options for running a game inside Gamescope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gamescope {
    /// The game's resolution, if not the display's.
    pub size: Option<(u32, u32)>,
    /// A frame rate cap.
    pub refresh_rate: Option<u32>,
    /// Start full screen.
    pub fullscreen: bool,
}
