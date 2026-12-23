//! Games' own launchers in the desktop's app grid (decision 0025), so a
//! running game shows in the dock and the window switcher with its own name
//! and icon, not as Cubby.
//!
//! GNOME matches a window to a launcher by its Wayland app id, against the
//! launcher's `StartupWMClass`, and for a window from a Flatpak only to a
//! launcher whose id starts with the Flatpak's. The Dynamic Launcher portal
//! adds such launchers: the window asks it (GNOME confirms each with the
//! user), with what this module makes. Wine names a game's window after
//! the program that opens it, in lower case, which isn't always the one
//! Cubby starts (Fortnite starts its anti-cheat's): while a game plays,
//! the program using the most processor time is noted as its window's.

use crate::Service;
use crate::library::Entry;
use cubby_core::{AppGrid, GameId, Runner};
use cubby_proto::{AppGridLauncher, Error, ErrorKind, Event, Response};
use std::path::{Path, PathBuf};

/// Every launcher's desktop file id starts with this, after Cubby's own.
const PREFIX: &str = "game";
/// How deep under a game's folder its window's program is looked for.
const FIND_DEPTH: usize = 6;
/// An icon's size when made from a cover.
const COVER_ICON: u32 = 256;

impl Service {
    /// What `game`'s launcher holds (`Request::AppGridLauncher`).
    pub(crate) fn app_grid_launcher(&self, game: &GameId) -> Result<Response, Error> {
        self.foresee_window_app_id(game);
        let entry = self
            .library()
            .get(game)
            .cloned()
            .ok_or_else(|| Error::new(ErrorKind::UnknownGame, format!("no game {game}")))?;
        if entry.flatpak.is_some() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "it's a Flatpak, which has its own place in the app grid",
            ));
        }
        let class = window_class(&entry).ok_or_else(|| {
            Error::new(
                ErrorKind::WrongState,
                "install it first, so Cubby knows which program it runs",
            )
        })?;
        let icon = icon(&entry)
            .ok_or_else(|| Error::new(ErrorKind::Io, "couldn't make an icon for it"))?;
        Ok(Response::AppGridLauncher(AppGridLauncher {
            desktop_id: desktop_id(game),
            name: entry.game.title.clone(),
            icon,
            entry: desktop_entry(game, &class),
            class,
        }))
    }

    /// `game`'s launcher was added carrying `launcher`, or (`None`) is to be
    /// removed (`Request::AppGridChanged`).
    pub(crate) fn app_grid_changed(
        &self,
        game: &GameId,
        launcher: Option<String>,
    ) -> Result<Response, Error> {
        match launcher {
            Some(launcher) => {
                self.change_app_grid(game, |entry| entry.launcher = Some(launcher))?;
            }
            // Asked from the window: the service removes it.
            None => self.drop_launcher(game, false),
        }
        Ok(Response::Done)
    }

    /// Before a Steam game has started here, the name its window will go
    /// by where its Proton build names windows by Steam app id: so its
    /// launcher is right the first time, without a second confirm.
    fn foresee_window_app_id(&self, game: &GameId) {
        if game.source() != cubby_core::Source::Steam
            || !game.key().bytes().all(|b| b.is_ascii_digit())
        {
            return;
        }
        let Some(entry) = self.library().get(game).cloned() else {
            return;
        };
        if entry.window_app_id.is_some() || !windows_game(&entry) {
            return;
        }
        let chosen = match entry.settings.as_ref().map(|settings| &settings.runner) {
            Some(Runner::Proton { build: Some(name) }) => self
                .proton_builds()
                .into_iter()
                .find(|build| &build.name == name)
                .map(|build| build.path),
            _ => None,
        };
        let names_by_id = chosen
            .or_else(|| self.default_proton())
            .is_some_and(|build| cubby_runner::proton::names_windows_by_steam_app(&build));
        if names_by_id {
            self.started_window_app_id(game, Some(format!("steam_app_{}", game.key())));
        }
    }

    /// `game` started with a Proton build that names its window
    /// `steam_app_<id>` (`Some`), or after its program (`None`).
    pub(crate) fn started_window_app_id(&self, game: &GameId, app_id: Option<String>) {
        let _ = self.change_app_grid(game, |entry| entry.window_app_id = app_id);
    }

    /// While `game` played, `program` opened its window (learned at its
    /// exit).
    pub(crate) fn learned_window_program(&self, game: &GameId, program: String) {
        let _ = self.change_app_grid(game, |entry| entry.window_program = Some(program));
    }

    /// Changes `game`'s entry with `change`, and with it whether its
    /// launcher still knows its window; tells subscribers only if that or
    /// anything they see changed.
    fn change_app_grid(&self, game: &GameId, change: impl FnOnce(&mut Entry)) -> Result<(), Error> {
        let changed = self.edit_library(|entries| {
            let entry = entries.get_mut(game)?;
            let before = entry.game.clone();
            change(entry);
            entry.game.app_grid = state(entry);
            (entry.game != before).then(|| entry.game.clone())
        })?;
        if let Some(changed) = changed {
            self.publish(Event::GameChanged(Box::new(changed)));
        }
        Ok(())
    }

    /// A game uninstalled, or gone from the library, loses its launcher:
    /// it would start nothing. Removing one needs no confirming.
    pub(crate) fn drop_launcher(&self, game: &GameId, gone: bool) {
        if !gone {
            let had = self
                .library()
                .get(game)
                .is_some_and(|entry| entry.launcher.is_some());
            if !had {
                return;
            }
            let _ = self.change_app_grid(game, |entry| entry.launcher = None);
        }
        // Tests run no desktop.
        if cfg!(test) {
            return;
        }
        let id = desktop_id(game);
        let removed = std::thread::Builder::new()
            .name("app-grid".into())
            .spawn(move || {
                let removed = futures_lite::future::block_on(async {
                    let proxy =
                        ashpd::desktop::dynamic_launcher::DynamicLauncherProxy::new().await?;
                    // A game that never had one has nothing to remove.
                    if proxy.desktop_entry(&id).await.is_err() {
                        return Ok(());
                    }
                    proxy.uninstall(&id).await
                });
                if let Err(err) = removed {
                    eprintln!("cubbyd: couldn't remove {id} from the app grid: {err}");
                }
            });
        if let Err(err) = removed {
            eprintln!("cubbyd: couldn't remove a launcher: {err}");
        }
    }
}

/// Whether `entry`'s launcher knows its window as it's now named.
fn state(entry: &Entry) -> AppGrid {
    match &entry.launcher {
        None => AppGrid::Absent,
        Some(launcher) if Some(launcher) == window_class(entry).as_ref() => AppGrid::Added,
        Some(_) => AppGrid::Outdated,
    }
}

/// The name `entry`'s window goes by. For a Windows game: `steam_app_<id>`
/// when its last start gave Wine a Steam app id its Proton build names
/// windows by ([`Entry::window_app_id`]), else its program's file name in
/// lower case, as Wine names it then. For a Linux game, its program's file
/// name, as SDL and most toolkits name it. `None` until it's installed.
pub(crate) fn window_class(entry: &Entry) -> Option<String> {
    if windows_game(entry)
        && let Some(id) = &entry.window_app_id
    {
        return Some(id.clone());
    }
    program_name(entry)
}

/// Whether `entry` runs through Proton.
fn windows_game(entry: &Entry) -> bool {
    entry.settings.as_ref().map_or_else(
        || {
            entry
                .game
                .install
                .installation()
                .is_some_and(|installation| installation.platform == cubby_core::Platform::Windows)
        },
        |settings| matches!(settings.runner, Runner::Proton { .. }),
    )
}

/// The file name of the program that opens `entry`'s window: for a Windows
/// game, in lower case, the one learned while it played, else the one
/// Cubby starts.
fn program_name(entry: &Entry) -> Option<String> {
    let program = entry.executable.as_deref()?;
    let file = program.file_name()?.to_string_lossy().into_owned();
    Some(if windows_game(entry) {
        entry
            .window_program
            .clone()
            .or_else(|| anti_cheat_program(program))
            .unwrap_or_else(|| file.to_lowercase())
    } else {
        file
    })
}

/// The program an Easy Anti-Cheat bootstrapper at `started` starts, which
/// opens the game's window: its settings, beside it, name it
/// (`EasyAntiCheat/Settings.json`, `executable`). Known before the game
/// is first played.
fn anti_cheat_program(started: &Path) -> Option<String> {
    let settings = started
        .parent()?
        .join("EasyAntiCheat")
        .join("Settings.json");
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(settings).ok()?).ok()?;
    let program = settings.get("executable")?.as_str()?;
    let file = program.rsplit(['/', '\\']).next()?.to_lowercase();
    file.ends_with(".exe").then_some(file)
}

/// `game`'s launcher's desktop file id: Cubby's, then [`PREFIX`], then the
/// game's id with what an id can't hold made plain (and told apart by a
/// short hash, so two such games don't share one).
pub(crate) fn desktop_id(game: &GameId) -> String {
    let key = game.key();
    let plain: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let key = if plain == key {
        plain
    } else {
        format!("{plain}_{:08x}", fnv(key.as_bytes()) as u32)
    };
    format!(
        "{}.{PREFIX}.{}_{key}.desktop",
        cubby_core::sandbox::APP_ID,
        game.source().key()
    )
}

/// FNV-1a: a short, stable hash, the same in every build.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The desktop entry for `game`'s launcher: it plays the game through
/// Cubby (`cubby play`), and claims windows named `class`. The portal sets
/// its name and icon, and wraps `Exec` in `flatpak run`.
fn desktop_entry(game: &GameId, class: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nExec=cubby play {}\nStartupWMClass={}\nCategories=Game;\nX-Cubby-Game={game}\n",
        shell_quoted(&game.to_string()),
        value(class),
    )
}

/// `word` as the portal's parsing (GLib's, shell rules) reads it whole.
fn shell_quoted(word: &str) -> String {
    let plain = word
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.:/@+=,".contains(c));
    if plain {
        word.to_owned()
    } else {
        value(&format!("'{}'", word.replace('\'', "'\\''")))
    }
}

/// `text` as a desktop entry's value: one line, its backslashes doubled.
fn value(text: &str) -> String {
    text.replace('\\', "\\\\").replace(['\n', '\r'], " ")
}

/// `entry`'s icon, a PNG: its window's program's own, else the program
/// Cubby starts, else the middle of its cover.
fn icon(entry: &Entry) -> Option<Vec<u8>> {
    let started = entry.executable.as_deref();
    let folder = entry
        .game
        .install
        .installation()
        .map(|installation| installation.path.clone());
    let learned = program_name(entry)
        .zip(folder.as_deref())
        .and_then(|(program, folder)| find(folder, &program, FIND_DEPTH));
    learned
        .as_deref()
        .into_iter()
        .chain(started)
        .find_map(|program| {
            crate::exe_icon::icon_png(program)
                .filter(|(_, size)| *size >= crate::exe_icon::SMALLEST)
                .map(|(png, _)| png)
        })
        .or_else(|| cover_icon(entry))
}

/// The file called `name` (in any case) under `folder`, at most `depth`
/// folders down.
fn find(folder: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    let mut deeper = Vec::new();
    for item in std::fs::read_dir(folder).ok()?.flatten() {
        let path = item.path();
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_file()
            && item
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
        {
            return Some(path);
        }
        if kind.is_dir() {
            deeper.push(path);
        }
    }
    if depth == 0 {
        return None;
    }
    deeper
        .into_iter()
        .find_map(|folder| find(&folder, name, depth - 1))
}

/// A square from the middle of `entry`'s cover, as a PNG.
fn cover_icon(entry: &Entry) -> Option<Vec<u8>> {
    let cover = entry.game.art.cover.as_deref()?;
    // Downloaded, so decoded in Skaera's sandboxed workers; already about
    // the size wanted, covering the square.
    let image = crate::util::decode_untrusted(
        cover,
        &std::fs::read(cover).ok()?,
        skaera_decode::DecodeTarget::Fit {
            width: COVER_ICON,
            height: COVER_ICON,
            cover: true,
        },
    )?;
    let side = image.width().min(image.height());
    let square = image.crop_imm(
        (image.width() - side) / 2,
        (image.height() - side) / 2,
        side,
        side,
    );
    let square = square.resize(
        COVER_ICON,
        COVER_ICON,
        image::imageops::FilterType::Lanczos3,
    );
    let mut png = Vec::new();
    square
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// The program, by file name in lower case, that used the most processor
/// time among `seen` (each Windows program a game ran, with its time),
/// leaving out Wine's and Proton's own and anti-cheat and crash helpers.
pub(crate) fn window_program(seen: &std::collections::HashMap<String, u64>) -> Option<String> {
    seen.iter()
        .filter(|(program, _)| !helper(program))
        .max_by_key(|(program, ticks)| (**ticks, std::cmp::Reverse((*program).clone())))
        .map(|(program, _)| program.clone())
}

/// Programs that run beside a game but never draw it.
fn helper(program: &str) -> bool {
    const WINE: [&str; 14] = [
        "services.exe",
        "winedevice.exe",
        "plugplay.exe",
        "svchost.exe",
        "explorer.exe",
        "rpcss.exe",
        "tabtip.exe",
        "conhost.exe",
        "start.exe",
        "wineboot.exe",
        "winemenubuilder.exe",
        "rundll32.exe",
        "steam.exe",
        "umu.exe",
    ];
    WINE.contains(&program)
        || program.starts_with("easyanticheat")
        || program.starts_with("start_protected_game")
        || program.contains("crashreport")
        || program.contains("crashhandler")
}

/// A Windows program's file name in lower case, from its process's first
/// argument (Wine's, a Windows path), if it is one; programs under Wine's
/// `windows` folder are Wine's own.
pub(crate) fn windows_program(first_argument: &str) -> Option<String> {
    if !first_argument.contains('\\') {
        return None;
    }
    let lower = first_argument.to_lowercase();
    if lower.contains(":\\windows\\") {
        return None;
    }
    let file = lower.rsplit(['\\', '/']).next()?;
    file.ends_with(".exe").then(|| file.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::Source;
    use std::collections::HashMap;

    #[test]
    fn an_anti_cheat_s_settings_name_the_game_s_program() {
        let folder = std::env::temp_dir().join(format!("cubby-eac-{}", std::process::id()));
        let eac = folder.join("EasyAntiCheat");
        std::fs::create_dir_all(&eac).unwrap();
        std::fs::write(
            eac.join("Settings.json"),
            r#"{"title": "Fortnite", "executable": "FortniteClient-Win64-Shipping.exe"}"#,
        )
        .unwrap();
        assert_eq!(
            anti_cheat_program(&folder.join("FortniteBootstrapper.exe")).as_deref(),
            Some("fortniteclient-win64-shipping.exe")
        );
        assert_eq!(
            anti_cheat_program(&folder.join("missing").join("Game.exe")),
            None
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_launcher_is_named_under_cubby_s_id() {
        let steam = GameId::new(Source::Steam, "620").unwrap();
        assert_eq!(
            desktop_id(&steam),
            "io.github.Mars7x.Cubby.game.steam_620.desktop"
        );
        let epic = GameId::new(Source::Epic, "Fortnite").unwrap();
        assert_eq!(
            desktop_id(&epic),
            "io.github.Mars7x.Cubby.game.epic_Fortnite.desktop"
        );
        // What an id can't hold is made plain, and the game told apart.
        let odd = GameId::new(Source::Epic, "a-b").unwrap();
        let other = GameId::new(Source::Epic, "a.b").unwrap();
        assert!(desktop_id(&odd).starts_with("io.github.Mars7x.Cubby.game.epic_a_b_"));
        assert_ne!(desktop_id(&odd), desktop_id(&other));
    }

    #[test]
    fn a_launcher_plays_its_game_and_claims_its_window() {
        let epic = GameId::new(Source::Epic, "Fortnite").unwrap();
        let entry = desktop_entry(&epic, "fortniteclient-win64-shipping.exe");
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("\nExec=cubby play epic:Fortnite\n"));
        assert!(entry.contains("\nStartupWMClass=fortniteclient-win64-shipping.exe\n"));
        assert!(entry.contains("\nCategories=Game;\n"));
        // An id with a space is quoted, as the portal's parsing reads it.
        let spaced = GameId::new(Source::Imported, "my game").unwrap();
        assert!(desktop_entry(&spaced, "x").contains("\nExec=cubby play 'imported:my game'\n"));
    }

    #[test]
    fn the_window_s_program_is_the_busiest_of_the_game_s_own() {
        let seen = HashMap::from([
            ("fortnitebootstrapper.exe".to_owned(), 40),
            ("fortniteclient-win64-shipping.exe".to_owned(), 90_000),
            ("easyanticheat_eos.exe".to_owned(), 120_000),
            ("steam.exe".to_owned(), 200_000),
        ]);
        assert_eq!(
            window_program(&seen).as_deref(),
            Some("fortniteclient-win64-shipping.exe")
        );
        assert_eq!(window_program(&HashMap::new()), None);
    }

    #[test]
    fn only_a_game_s_own_windows_programs_count() {
        assert_eq!(
            windows_program("S:\\Cubby\\Epic Games\\Fortnite\\FortniteGame\\Binaries\\Win64\\FortniteClient-Win64-Shipping.exe")
                .as_deref(),
            Some("fortniteclient-win64-shipping.exe")
        );
        assert_eq!(windows_program("C:\\windows\\system32\\services.exe"), None);
        assert_eq!(windows_program("/usr/bin/python3"), None);
        assert_eq!(windows_program("Z:\\games\\readme.txt"), None);
    }
}
