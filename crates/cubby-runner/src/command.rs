//! The command that starts a game.

use cubby_core::{GameSettings, Runner};
use std::path::{Path, PathBuf};

/// MangoHud's own settings for an overlay that starts hidden, and the keys
/// that show it: its own are Shift+F12, and nothing here needs an F key.
const HIDDEN_OVERLAY: &str = "no_display,toggle_hud=Shift_R+BackSpace";

/// What's known about the game to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// The program to run.
    pub executable: PathBuf,
    /// The folder to run it in: the install folder.
    pub folder: PathBuf,
    /// Arguments the store passes before the player's (Epic's sign-in, the
    /// manifest's own).
    pub store_arguments: Vec<String>,
    /// The game's launch settings.
    pub settings: GameSettings,
    /// The prefix to use when the settings name none.
    pub default_prefix: PathBuf,
    /// The store, as umu names it (`egs`), for its fixes.
    pub store: Option<String>,
    /// The game's umu identifier, if umu's database has one.
    pub umu_id: Option<String>,
    /// The player's store-configured shell template. `%command%` is replaced
    /// with the safely quoted complete command.
    pub launch_template: Option<String>,
}

/// The tools found on this system, each `None` if missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tools {
    /// umu-launcher's `umu-run`.
    pub umu: Option<PathBuf>,
    /// Where umu keeps its runtime and GE-Proton (`UMU_FOLDERS_PATH`), if
    /// not where it would by itself.
    pub umu_folders: Option<PathBuf>,
    /// The Proton build to use: its folder.
    pub proton: Option<PathBuf>,
    /// The Steam client a Windows game is run beside, with Proton started
    /// as Steam starts it rather than through umu: a game the Steam client
    /// installed (its existing prefix), or one Cubby runs with the hidden
    /// Steam client (decision 0023).
    pub steam_client: Option<SteamClient>,
    /// What runs an x86 Linux game on an ARM computer; `None` where the
    /// game runs as it is.
    pub translator: Option<Translator>,
    /// Gamescope, the nested compositor.
    pub gamescope: Option<PathBuf>,
    /// MangoHud's wrapper, the frame rate overlay.
    pub mangohud: Option<PathBuf>,
}

/// A program that runs programs made for another processor: FEX, which runs
/// x86 Linux games on ARM.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Translator {
    /// The program, given the game's as its first argument.
    pub program: PathBuf,
    /// What it's told through the environment.
    pub environment: Vec<(String, String)>,
}

/// A Steam client a game is run beside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamClient {
    /// Its folder, which Proton is pointed at
    /// (`STEAM_COMPAT_CLIENT_INSTALL_PATH`).
    pub root: PathBuf,
    /// The Steam Linux Runtime to start Proton in, as Steam does (its
    /// folder, holding `_v2-entry-point`); `None` starts Proton directly.
    pub runtime: Option<PathBuf>,
    /// Workaround: the Proton build's game fixes crash when started as
    /// Steam starts it (builds from before umu-protonfixes fixed it on
    /// 2026-11-20), so they're turned off. Goes once no build in use has
    /// the old fixes (`proton::fixes_break_under_steam`).
    pub without_fixes: bool,
    /// What else the game needs to be told: where Valve's anti-cheat
    /// runtimes are (`PROTON_EAC_RUNTIME`, `PROTON_BATTLEYE_RUNTIME`).
    pub environment: Vec<(String, String)>,
}

/// A program to run, with its arguments, environment and folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The program to start.
    pub program: PathBuf,
    /// Its arguments.
    pub arguments: Vec<String>,
    /// Added to the service's own environment.
    pub environment: Vec<(String, String)>,
    /// The folder to start it in.
    pub folder: PathBuf,
    /// Taken out of the service's own environment.
    pub unset: Vec<String>,
    /// Notes for the log: settings asked for that couldn't be honoured.
    pub skipped: Vec<String>,
}

/// The command that starts `game` with `tools`, or why it can't start.
///
/// Windows games normally use `umu-run`. An externally installed Steam game
/// uses its selected `proton waitforexitandrun` with Steam's compatibility
/// data variables, preserving its existing prefix. Linux games run directly.
/// Around either, innermost first: MangoHud, GameMode,
/// Gamescope (`gamescope OPTIONS --`), each only if the settings ask and
/// the tool is installed. The store's arguments come before the player's,
/// and the player's environment last, so it wins.
pub fn command(game: &Game, tools: &Tools) -> Result<Command, String> {
    let settings = &game.settings;
    let mut environment = Vec::new();
    let mut skipped = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut arguments: Vec<String> = game.store_arguments.clone();
    arguments.extend(settings.arguments.iter().cloned());
    match &settings.runner {
        Runner::Proton { .. } => {
            // Windows games draw on Wayland, through Wine's Wayland driver;
            // every build Cubby runs has it (decision 0025).
            environment.push(("PROTON_ENABLE_WAYLAND".into(), "1".into()));
            let prefix = settings
                .prefix
                .clone()
                .unwrap_or_else(|| game.default_prefix.clone());
            if let Some(client) = &tools.steam_client {
                let proton = tools.proton.as_ref().ok_or(
                    "Steam's selected Proton build isn't installed for this existing prefix",
                )?;
                let appid = game
                    .umu_id
                    .as_deref()
                    .and_then(|id| id.strip_prefix("umu-"))
                    .ok_or("Steam's existing prefix has no app id")?;
                environment.extend([
                    ("STEAM_COMPAT_DATA_PATH".into(), text(&prefix)),
                    (
                        "STEAM_COMPAT_CLIENT_INSTALL_PATH".into(),
                        text(&client.root),
                    ),
                    ("STEAM_COMPAT_APP_ID".into(), appid.to_owned()),
                    ("STEAM_COMPAT_INSTALL_PATH".into(), text(&game.folder)),
                    ("SteamAppId".into(), appid.to_owned()),
                    ("SteamGameId".into(), appid.to_owned()),
                    ("SteamOverlayGameId".into(), appid.to_owned()),
                ]);
                if let Some(steamapps) = game.folder.ancestors().find(|path| {
                    path.file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
                }) {
                    environment.push(("STEAM_COMPAT_LIBRARY_PATHS".into(), text(steamapps)));
                }
                environment.extend(client.environment.iter().cloned());
                if client.without_fixes {
                    environment.push(("PROTONFIXES_DISABLE".into(), "1".into()));
                }
                // Inside the Steam Linux Runtime, as Steam starts Proton.
                if let Some(runtime) = &client.runtime {
                    let tools = format!("{}:{}", text(proton), text(runtime));
                    environment.push(("STEAM_COMPAT_TOOL_PATHS".into(), tools.clone()));
                    environment.push(("STEAM_COMPAT_MOUNTS".into(), tools));
                    words.push(text(&runtime.join("_v2-entry-point")));
                    words.push("--verb=waitforexitandrun".into());
                    words.push("--".into());
                }
                words.push(text(&proton.join("proton")));
                words.push("waitforexitandrun".into());
                words.push(text(&game.executable));
            } else {
                let umu = tools.umu.as_ref().ok_or(
                    "umu-launcher isn't installed yet: Cubby sets it up from Compatibility",
                )?;
                environment.push(("WINEPREFIX".into(), text(&prefix)));
                environment.push((
                    "GAMEID".into(),
                    game.umu_id.clone().unwrap_or_else(|| "umu-default".into()),
                ));
                if let Some(store) = &game.store {
                    environment.push(("STORE".into(), store.clone()));
                }
                // The build chosen, else the default, which umu fetches and
                // keeps up to date.
                environment.push((
                    "PROTONPATH".into(),
                    tools
                        .proton
                        .as_ref()
                        .map_or_else(|| crate::proton::DEFAULT.to_owned(), |proton| text(proton)),
                ));
                if let Some(folders) = &tools.umu_folders {
                    environment.push(("UMU_FOLDERS_PATH".into(), text(folders)));
                }
                // Wine's new WoW64: a 32-bit game runs inside a 64-bit
                // process, so it uses the system's 64-bit drivers. Not
                // beside Steam's client, where a game runs as Steam would
                // start it.
                environment.push(("PROTON_USE_WOW64".into(), "1".into()));
                words.push(text(umu));
                words.push(text(&game.executable));
            }
        }
        Runner::Native => {
            // Beside a Steam client, a native game finds it by its app id.
            if tools.steam_client.is_some()
                && let Some(appid) = game
                    .umu_id
                    .as_deref()
                    .and_then(|id| id.strip_prefix("umu-"))
            {
                environment.push(("SteamAppId".into(), appid.to_owned()));
                environment.push(("SteamGameId".into(), appid.to_owned()));
            }
            if let Some(translator) = &tools.translator {
                environment.extend(translator.environment.iter().cloned());
                words.push(text(&translator.program));
            }
            words.push(text(&game.executable));
        }
    }
    words.extend(arguments);

    if settings.mangohud {
        match &tools.mangohud {
            Some(mangohud) => {
                words.insert(0, text(mangohud));
                // Read after its config file, so this adds to it; a
                // MANGOHUD_CONFIG of the game's own, set after, wins.
                if settings.mangohud_hidden {
                    environment.push(("MANGOHUD_CONFIG".into(), HIDDEN_OVERLAY.into()));
                }
            }
            None => skipped.push("MangoHud isn't installed, so it's left out".into()),
        }
    }
    // GameMode isn't a wrapper: `gamemoderun` preloads its library into
    // every process, which inside the Steam runtime's container can't load
    // the rest of GameMode. The service registers the game's own process
    // through the GameMode portal instead, once it's running.
    if let Some(gamescope) = &settings.gamescope {
        match &tools.gamescope {
            Some(program) => {
                let mut options = vec![text(program)];
                if let Some((width, height)) = gamescope.size {
                    options.extend([
                        "-W".into(),
                        width.to_string(),
                        "-H".into(),
                        height.to_string(),
                    ]);
                }
                if let Some(rate) = gamescope.refresh_rate {
                    options.extend(["-r".into(), rate.to_string()]);
                }
                if gamescope.fullscreen {
                    options.push("-f".into());
                }
                // A Windows game draws on Wayland: inside Gamescope, on
                // Gamescope's own.
                if matches!(settings.runner, Runner::Proton { .. }) {
                    options.push("--expose-wayland".into());
                }
                options.push("--".into());
                words.splice(0..0, options);
            }
            None => skipped.push("Gamescope isn't installed, so it's left out".into()),
        }
    }
    if let Some(template) = &game.launch_template {
        let base = words
            .iter()
            .map(|word| shell_quote(word))
            .collect::<Vec<_>>()
            .join(" ");
        let script = if template.contains("%command%") {
            template.replace("%command%", &base)
        } else {
            format!("{base} {template}")
        };
        words = vec!["/bin/sh".into(), "-c".into(), script];
    }
    environment.extend(settings.environment.iter().cloned());
    // Wayland only: no X11 display for Wine to fall back to. Cubby's
    // Flatpak keeps X11 for Valve's Steam client alone (decision 0025).
    // Gamescope draws on Wayland itself and gives the game a display of
    // its own.
    let unset =
        if matches!(settings.runner, Runner::Proton { .. }) && !uses_gamescope(settings, tools) {
            vec!["DISPLAY".to_owned()]
        } else {
            Vec::new()
        };
    let program = PathBuf::from(words.remove(0));
    Ok(Command {
        program,
        arguments: words,
        environment,
        folder: game.folder.clone(),
        unset,
        skipped,
    })
}

/// Whether the game runs inside Gamescope: asked for, and installed.
fn uses_gamescope(settings: &GameSettings, tools: &Tools) -> bool {
    settings.gamescope.is_some() && tools.gamescope.is_some()
}

fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\"'\"'"))
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::{Gamescope, Platform};

    fn game(platform: Platform) -> Game {
        let mut settings = GameSettings::default_for(platform);
        settings.arguments = vec!["-dx12".into()];
        Game {
            executable: "/games/Sample/Sample.exe".into(),
            folder: "/games/Sample".into(),
            store_arguments: vec!["-epicapp=Sample".into()],
            settings,
            default_prefix: "/data/prefixes/epic-Sample".into(),
            store: Some("egs".into()),
            umu_id: Some("umu-12345".into()),
            launch_template: None,
        }
    }

    fn tools() -> Tools {
        Tools {
            umu: Some("/data/umu/umu-run".into()),
            umu_folders: Some("/app/data".into()),
            proton: Some("/steam/compatibilitytools.d/GE-Proton".into()),
            steam_client: None,
            translator: None,
            gamescope: Some("/usr/bin/gamescope".into()),
            mangohud: Some("/usr/bin/mangohud".into()),
        }
    }

    #[test]
    fn an_x86_linux_game_runs_through_the_translator_on_arm() {
        let mut tools = tools();
        tools.translator = Some(Translator {
            program: "/tools/fex/usr/bin/FEX".into(),
            environment: vec![("FEX_PORTABLE".into(), "1".into())],
        });
        let command = command(&game(Platform::Linux), &tools).unwrap();
        assert_eq!(command.program, PathBuf::from("/tools/fex/usr/bin/FEX"));
        assert_eq!(
            command.arguments,
            ["/games/Sample/Sample.exe", "-epicapp=Sample", "-dx12"]
        );
        assert!(
            command
                .environment
                .contains(&("FEX_PORTABLE".into(), "1".into()))
        );
        // Proton translates by itself.
        let windows = super::command(&game(Platform::Windows), &tools).unwrap();
        assert_ne!(windows.program, PathBuf::from("/tools/fex/usr/bin/FEX"));
    }

    #[test]
    fn a_windows_game_runs_through_umu_in_its_prefix() {
        let command = command(&game(Platform::Windows), &tools()).unwrap();
        // MangoHud and Gamescope are off by default; GameMode, on, isn't a
        // wrapper.
        assert_eq!(command.program, PathBuf::from("/data/umu/umu-run"));
        assert_eq!(
            command.arguments,
            ["/games/Sample/Sample.exe", "-epicapp=Sample", "-dx12"]
        );
        let env = |name: &str| {
            command
                .environment
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(env("WINEPREFIX"), Some("/data/prefixes/epic-Sample"));
        assert_eq!(env("GAMEID"), Some("umu-12345"));
        assert_eq!(env("STORE"), Some("egs"));
        assert_eq!(env("PROTON_USE_WOW64"), Some("1"));
        assert_eq!(env("UMU_FOLDERS_PATH"), Some("/app/data"));
        assert_eq!(
            env("PROTONPATH"),
            Some("/steam/compatibilitytools.d/GE-Proton")
        );
        assert_eq!(command.folder, PathBuf::from("/games/Sample"));
        // Wayland only, with no X11 display to fall back to.
        assert_eq!(env("PROTON_ENABLE_WAYLAND"), Some("1"));
        assert_eq!(command.unset, ["DISPLAY"]);
    }

    #[test]
    fn inside_gamescope_a_windows_game_draws_on_gamescope_s_wayland() {
        let mut game = game(Platform::Windows);
        game.settings.gamescope = Some(Gamescope::default());
        let command = command(&game, &tools()).unwrap();
        assert!(command.arguments.contains(&"--expose-wayland".to_owned()));
        assert!(command.unset.is_empty());
        // A Linux game is left to choose for itself.
        let mut native = self::game(Platform::Linux);
        native.settings.gamescope = Some(Gamescope::default());
        let command = super::command(&native, &tools()).unwrap();
        assert!(!command.arguments.contains(&"--expose-wayland".to_owned()));
        assert!(command.unset.is_empty());
    }

    #[test]
    fn beside_the_hidden_steam_proton_runs_in_the_steam_runtime() {
        let mut tools = tools();
        tools.steam_client = Some(SteamClient {
            root: "/data/Steam".into(),
            runtime: Some("/data/umu/steamrt4".into()),
            without_fixes: true,
            environment: vec![("PROTON_EAC_RUNTIME".into(), "/data/eac".into())],
        });
        let command = command(&game(Platform::Windows), &tools).unwrap();
        assert_eq!(
            command.program,
            PathBuf::from("/data/umu/steamrt4/_v2-entry-point")
        );
        assert_eq!(
            command.arguments[..5],
            [
                "--verb=waitforexitandrun",
                "--",
                "/steam/compatibilitytools.d/GE-Proton/proton",
                "waitforexitandrun",
                "/games/Sample/Sample.exe",
            ]
        );
        let env = |name: &str| {
            command
                .environment
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        // Not umu: it would keep the game away from Steam.
        assert_eq!(env("GAMEID"), None);
        assert_eq!(env("SteamAppId"), Some("12345"));
        assert_eq!(env("STEAM_COMPAT_CLIENT_INSTALL_PATH"), Some("/data/Steam"));
        assert_eq!(
            env("STEAM_COMPAT_TOOL_PATHS"),
            Some("/steam/compatibilitytools.d/GE-Proton:/data/umu/steamrt4")
        );
        assert_eq!(env("PROTONFIXES_DISABLE"), Some("1"));
        assert_eq!(env("PROTON_EAC_RUNTIME"), Some("/data/eac"));
    }

    #[test]
    fn a_native_game_beside_steam_is_told_its_app_id() {
        let mut tools = tools();
        tools.steam_client = Some(SteamClient::default());
        let beside = command(&game(Platform::Linux), &tools).unwrap();
        assert!(
            beside
                .environment
                .contains(&("SteamAppId".into(), "12345".into()))
        );
        let alone = command(&game(Platform::Linux), &self::tools()).unwrap();
        assert!(!alone.environment.iter().any(|(key, _)| key == "SteamAppId"));
    }

    #[test]
    fn an_existing_steam_prefix_runs_with_steams_proton_semantics() {
        let mut game = game(Platform::Windows);
        game.folder = "/steam/steamapps/common/Sample".into();
        game.executable = game.folder.join("Sample.exe");
        game.settings.prefix = Some("/steam/steamapps/compatdata/12345".into());
        let mut tools = tools();
        tools.umu = None;
        tools.steam_client = Some(SteamClient {
            root: "/steam".into(),
            ..SteamClient::default()
        });
        let command = command(&game, &tools).unwrap();
        assert_eq!(
            command.program,
            PathBuf::from("/steam/compatibilitytools.d/GE-Proton/proton")
        );
        assert_eq!(
            command.arguments[..2],
            [
                "waitforexitandrun",
                "/steam/steamapps/common/Sample/Sample.exe"
            ]
        );
        let env = |name: &str| {
            command
                .environment
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(
            env("STEAM_COMPAT_DATA_PATH"),
            Some("/steam/steamapps/compatdata/12345")
        );
        assert_eq!(env("STEAM_COMPAT_CLIENT_INSTALL_PATH"), Some("/steam"));
        assert_eq!(env("STEAM_COMPAT_APP_ID"), Some("12345"));
        assert_eq!(
            env("STEAM_COMPAT_INSTALL_PATH"),
            Some("/steam/steamapps/common/Sample")
        );
        assert_eq!(env("STEAM_COMPAT_LIBRARY_PATHS"), Some("/steam/steamapps"));
        assert_eq!(env("SteamAppId"), Some("12345"));
        assert_eq!(env("WINEPREFIX"), None);
        assert_eq!(env("PROTONPATH"), None);
    }

    #[test]
    fn a_store_launch_template_wraps_the_complete_command_safely() {
        let mut game = game(Platform::Windows);
        game.settings.gamemode = false;
        game.launch_template =
            Some("MODE=modded echo \"%command%\" | sed -e 's/Sample.exe/Modded.exe/g' | sh".into());
        let command = command(&game, &tools()).unwrap();
        assert_eq!(command.program, PathBuf::from("/bin/sh"));
        assert_eq!(command.arguments[0], "-c");
        assert!(command.arguments[1].starts_with("MODE=modded echo \""));
        assert!(command.arguments[1].contains("'/games/Sample/Sample.exe'"));
        assert!(command.arguments[1].ends_with("| sh"));
    }

    #[test]
    fn wrappers_nest_and_missing_ones_are_skipped() {
        let mut game = game(Platform::Linux);
        game.settings.mangohud = true;
        game.settings.gamescope = Some(Gamescope {
            size: Some((1920, 1080)),
            refresh_rate: Some(144),
            fullscreen: true,
        });
        game.settings.environment = vec![("DXVK_HUD".into(), "fps".into())];
        let command = command(&game, &tools()).unwrap();
        assert_eq!(command.program, PathBuf::from("/usr/bin/gamescope"));
        assert_eq!(
            command.arguments[..9],
            [
                "-W",
                "1920",
                "-H",
                "1080",
                "-r",
                "144",
                "-f",
                "--",
                "/usr/bin/mangohud"
            ]
        );
        assert_eq!(command.arguments[9], "/games/Sample/Sample.exe");
        // MangoHud starts hidden, as it does by default.
        assert_eq!(
            command.environment,
            [
                ("MANGOHUD_CONFIG".into(), HIDDEN_OVERLAY.into()),
                ("DXVK_HUD".into(), "fps".into())
            ]
        );
        game.settings.mangohud_hidden = false;
        let shown = super::command(&game, &tools()).unwrap();
        assert_eq!(shown.environment, [("DXVK_HUD".into(), "fps".into())]);

        let bare = super::command(&game, &Tools::default()).unwrap();
        assert_eq!(bare.program, PathBuf::from("/games/Sample/Sample.exe"));
        assert_eq!(bare.skipped.len(), 2);
    }

    #[test]
    fn without_umu_a_windows_game_says_why() {
        let mut tools = tools();
        tools.umu = None;
        assert!(
            command(&game(Platform::Windows), &tools)
                .unwrap_err()
                .contains("umu")
        );
        // Without a Proton build of its own, umu brings the default.
        let mut tools = super::tests::tools();
        tools.proton = None;
        let command = command(&game(Platform::Windows), &tools).unwrap();
        assert!(
            command
                .environment
                .contains(&("PROTONPATH".into(), "GE-Proton".into()))
        );
    }
}
