use crate::{ByteCount, GameSettings, Platform, Runner, Source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The user's choices that apply to all of Cubby, set on the Settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    /// Where new games install. `None` is `~/Games`.
    pub install_folder: Option<PathBuf>,
    /// Queue updates as soon as the store has them: for a store whose own
    /// choice isn't set ([`ServiceParts::updates`]); the one switch there
    /// was before each store had its own.
    pub update_automatically: bool,
    /// The most downloads may use, per second. `None` is no limit.
    pub speed_limit: Option<ByteCount>,
    /// What a game's settings start as, until the user changes them.
    pub new_games: NewGameDefaults,
    /// Which parts of each signed-in service the user wants (option BJ);
    /// a service not here has all of them.
    #[serde(default)]
    pub services: BTreeMap<Source, ServiceParts>,
    /// The Steam client's folder, where the user chose it (option FA): in
    /// Cubby's Flatpak, which can't see it otherwise (decision 0022).
    #[serde(default)]
    pub steam_client_folder: Option<ChosenFolder>,
    /// Blur: the game page's art blurred behind it, and the frosted glass
    /// of what opens over it. Off (the default), both are solid colour.
    #[serde(default)]
    pub blur: bool,
}

/// A folder the user chose through the file chooser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenFolder {
    /// Where Cubby reaches it: in the Flatpak, the document portal's
    /// `/run/user/UID/doc/…` for a folder it wasn't granted otherwise.
    pub path: PathBuf,
    /// Where the host has it, which other programs' files name.
    pub host: PathBuf,
}

impl Preferences {
    /// The parts of `source`'s service the user wants.
    pub fn parts(&self, source: Source) -> ServiceParts {
        self.services.get(&source).copied().unwrap_or_default()
    }

    /// Whether `source`'s games update on their own: its own choice, else
    /// [`Preferences::update_automatically`].
    pub fn updates_automatically(&self, source: Source) -> bool {
        self.parts(source)
            .updates
            .unwrap_or(self.update_automatically)
    }

    /// Whether a game of `source` with `settings` updates on its own: the
    /// game's own choice ([`crate::GameSettings::updates`]), else its
    /// store's.
    pub fn updates_game(&self, source: Source, settings: &crate::GameSettings) -> bool {
        settings
            .updates
            .unwrap_or_else(|| self.updates_automatically(source))
    }
}

/// The parts of a service a user may leave out, each shown only while
/// signed in to it (decision 0018).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceParts {
    /// Its games in the library.
    pub games: bool,
    /// Its shop in the sidebar.
    pub shop: bool,
    /// Friends and status, through it.
    pub friends: bool,
    /// Whether its games update on their own; `None` until chosen, following
    /// [`Preferences::update_automatically`].
    #[serde(default)]
    pub updates: Option<bool>,
}

impl Default for ServiceParts {
    fn default() -> Self {
        ServiceParts {
            games: true,
            shop: true,
            friends: true,
            updates: None,
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            install_folder: None,
            update_automatically: true,
            speed_limit: None,
            new_games: NewGameDefaults::default(),
            services: BTreeMap::new(),
            steam_client_folder: None,
            blur: false,
        }
    }
}

/// The settings a game starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGameDefaults {
    /// The Proton build Windows games use. `None` follows Cubby's default.
    pub proton: Option<String>,
    /// Show MangoHud's overlay.
    pub mangohud: bool,
    /// MangoHud starts hidden.
    #[serde(default = "crate::settings::starts_hidden")]
    pub mangohud_hidden: bool,
    /// Ask GameMode for performance.
    pub gamemode: bool,
    /// Sync cloud saves before and after each session.
    pub sync_saves: bool,
}

impl Default for NewGameDefaults {
    fn default() -> Self {
        let base = GameSettings::default_for(Platform::Windows);
        NewGameDefaults {
            proton: None,
            mangohud: base.mangohud,
            mangohud_hidden: base.mangohud_hidden,
            gamemode: base.gamemode,
            sync_saves: base.sync_saves,
        }
    }
}

impl NewGameDefaults {
    /// The settings a game of `platform` starts with under these defaults.
    pub fn settings_for(&self, platform: Platform) -> GameSettings {
        let mut settings = GameSettings::default_for(platform);
        if let Runner::Proton { build } = &mut settings.runner {
            build.clone_from(&self.proton);
        }
        settings.mangohud = self.mangohud;
        settings.mangohud_hidden = self.mangohud_hidden;
        settings.gamemode = self.gamemode;
        settings.sync_saves = self.sync_saves;
        settings
    }
}

/// A program that runs alongside games, and where the service found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    /// The tool's name, as people know it: "Gamescope".
    pub name: String,
    /// The program, if it's one the service runs (GameMode is asked
    /// through its portal instead).
    pub path: Option<PathBuf>,
    /// Whether it's there to use.
    pub installed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_shape_new_games() {
        let defaults = NewGameDefaults {
            proton: Some("GE-Proton10-26".into()),
            mangohud: true,
            mangohud_hidden: false,
            gamemode: false,
            sync_saves: false,
        };
        let windows = defaults.settings_for(Platform::Windows);
        assert_eq!(
            windows.runner,
            Runner::Proton {
                build: Some("GE-Proton10-26".into())
            }
        );
        assert!(windows.mangohud && !windows.mangohud_hidden);
        assert!(!windows.gamemode && !windows.sync_saves);
        // A Linux game runs natively whatever the Proton default is.
        assert_eq!(
            defaults.settings_for(Platform::Linux).runner,
            Runner::Native
        );
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    use crate::GameSettings;

    #[test]
    fn a_games_choice_wins_over_its_stores_which_wins_over_the_old_switch() {
        let mut preferences = Preferences {
            update_automatically: false,
            ..Preferences::default()
        };
        let mut game = GameSettings::default_for(crate::Platform::Windows);
        // Nothing chosen: the one switch there was.
        assert!(!preferences.updates_game(Source::Steam, &game));
        preferences.services.insert(
            Source::Steam,
            ServiceParts {
                updates: Some(true),
                ..ServiceParts::default()
            },
        );
        assert!(preferences.updates_game(Source::Steam, &game));
        assert!(!preferences.updates_game(Source::Epic, &game));
        game.updates = Some(false);
        assert!(!preferences.updates_game(Source::Steam, &game));
        game.updates = Some(true);
        assert!(preferences.updates_game(Source::Epic, &game));
    }
}
