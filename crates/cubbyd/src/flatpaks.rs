//! Flatpak games: the apps Flatpak has installed that file themselves under
//! Game. Read from the `.desktop` files Flatpak exports (the user's
//! installation, then the system's), so nothing has to run to list them.
//! A Flatpak game starts with `flatpak run <app>`.
//!
//! In Cubby's own Flatpak (decision 0022) other apps' desktop files can't
//! be seen, and `flatpak` can't be run, without the user's
//! `org.freedesktop.Flatpak` grant; with it, both go through
//! `flatpak-spawn --host`. Their icons can be seen without it, where Flatpak
//! shows every app the host's (`/run/host/user-share`, `/run/host/share`).

use cubby_core::sandbox::{self, Sandbox};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A Flatpak that says it's a game.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    /// Its application id ("net.supertuxkart.SuperTuxKart").
    pub(crate) app: String,
    /// Its name, as its menu entry has it.
    pub(crate) name: String,
    /// Its largest exported icon (a PNG, else an SVG), if it has one.
    pub(crate) icon: Option<PathBuf>,
    /// Where Flatpak keeps it: the installation's `app/<id>` folder.
    pub(crate) folder: PathBuf,
}

/// A Flatpak installation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Installation {
    /// Where it is on the host.
    pub(crate) root: PathBuf,
    /// Where its exported files (`exports/share`) can be read from here.
    pub(crate) exports: PathBuf,
}

/// Why Flatpak games can't be listed or started from here.
pub(crate) const NEEDS_HOST: &str = "To add and play Flatpak games, let Cubby start other \
     Flatpaks: turn on \"org.freedesktop.Flatpak\" under Session Bus in Flatseal, or run \
     flatpak override --user --talk-name=org.freedesktop.Flatpak io.github.Mars7x.Cubby";

/// Whether Flatpak games can be listed and started: only with the user's
/// grant to start programs outside Cubby's Flatpak.
pub(crate) fn reachable() -> bool {
    sandbox::sandbox().is_some_and(Sandbox::runs_on_host)
}

/// Flatpak's installations: the user's and the system's.
pub(crate) fn installations() -> Vec<Installation> {
    // HOME is the host's; XDG_DATA_HOME is the app's own, so the user's
    // installation is at its default place.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut found = Vec::new();
    if let Some(home) = home {
        found.push(Installation {
            root: home.join(".local/share/flatpak"),
            exports: PathBuf::from("/run/host/user-share"),
        });
    }
    found.push(Installation {
        root: PathBuf::from("/var/lib/flatpak"),
        exports: PathBuf::from("/run/host/share"),
    });
    found
}

/// The game Flatpaks in `installations`, by name; an app installed in more
/// than one is listed once, from the first.
pub(crate) fn games(installations: &[Installation]) -> Vec<Found> {
    games_from(installations, desktop_files)
}

/// The games among the `.desktop` files `read` gives for each installation.
fn games_from(
    installations: &[Installation],
    read: impl Fn(&Installation) -> Vec<String>,
) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for installation in installations {
        for text in read(installation) {
            let Some(game) = game(&text, installation) else {
                continue;
            };
            if !found.iter().any(|other| other.app == game.app) {
                found.push(game);
            }
        }
    }
    found.sort_by_key(|game| game.name.to_lowercase());
    found
}

/// The Flatpak `app` installed, if it's there.
pub(crate) fn find(installations: &[Installation], app: &str) -> Option<Found> {
    games(installations)
        .into_iter()
        .find(|game| game.app == app)
}

/// The exported `.desktop` files of `installation`, read through
/// `flatpak-spawn --host` (with the user's grant).
fn desktop_files(installation: &Installation) -> Vec<String> {
    let applications = installation.root.join("exports/share/applications");
    if !reachable() {
        return Vec::new();
    }
    // One call for the whole folder, each file ended by a zero byte.
    let output = host_command("sh")
        .args([
            "-c",
            r#"for file in "$1"/*.desktop; do [ -f "$file" ] && cat "$file" && printf '\0'; done"#,
            "sh",
        ])
        .arg(&applications)
        .stderr(Stdio::null())
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// `program`, to be run on the host, through `flatpak-spawn --host`.
fn host_command(program: &str) -> Command {
    let mut command = Command::new("flatpak-spawn");
    command.arg("--host").arg(program);
    command
}

/// A game from one exported `.desktop` file, if it is a shown Flatpak app
/// filed under Game.
fn game(text: &str, installation: &Installation) -> Option<Found> {
    let mut in_entry = false;
    let (mut name, mut icon, mut app) = (None, None, None);
    let (mut is_game, mut hidden) = (false, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = Some(value.to_owned()),
            "Icon" => icon = Some(value.to_owned()),
            "X-Flatpak" => app = Some(value.to_owned()),
            "Categories" => is_game = value.split(';').any(|category| category == "Game"),
            "NoDisplay" | "Hidden" => hidden |= value == "true",
            _ => {}
        }
    }
    let app = app.filter(|app| !app.is_empty())?;
    if !is_game || hidden {
        return None;
    }
    Some(Found {
        name: name.unwrap_or_else(|| app.clone()),
        icon: icon.and_then(|icon| largest_icon(&installation.exports, &icon)),
        folder: installation.root.join("app").join(&app),
        app,
    })
}

/// The largest PNG of `icon` in the exported hicolor theme, else its SVG.
fn largest_icon(exports: &Path, icon: &str) -> Option<PathBuf> {
    let theme = exports.join("icons/hicolor");
    [
        "512x512", "256x256", "192x192", "128x128", "96x96", "64x64", "48x48",
    ]
    .iter()
    .map(|size| theme.join(size).join("apps").join(format!("{icon}.png")))
    .chain([theme.join("scalable/apps").join(format!("{icon}.svg"))])
    .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_flatpaks_cant_be_listed_ends_in_the_command_that_lets_them() {
        assert!(NEEDS_HOST.ends_with(cubby_core::sandbox::LET_START_FLATPAKS));
    }
    use std::fs;

    /// The `.desktop` files of `installation`, read straight from its folder,
    /// as the host's own would be.
    fn read_folder(installation: &Installation) -> Vec<String> {
        let applications = installation.root.join("exports/share/applications");
        let mut files: Vec<_> = fs::read_dir(applications)
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        files.sort();
        files
            .iter()
            .filter_map(|file| fs::read_to_string(file).ok())
            .collect()
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn only_shown_games_are_found_with_their_icons() {
        let root = tempfile::tempdir().unwrap();
        let user = root.path().join("user");
        let system = root.path().join("system");
        let apps = |installation: &Path| installation.join("exports/share/applications");
        write(
            &apps(&user).join("net.kart.Kart.desktop"),
            "[Desktop Entry]\nName=Kart\nIcon=net.kart.Kart\nCategories=Game;ArcadeGame;\n\
             X-Flatpak=net.kart.Kart\n[Desktop Action new]\nName=Other\n",
        );
        write(
            &user.join("exports/share/icons/hicolor/128x128/apps/net.kart.Kart.png"),
            "png",
        );
        write(
            &apps(&user).join("org.editor.Editor.desktop"),
            "[Desktop Entry]\nName=Editor\nCategories=Utility;\nX-Flatpak=org.editor.Editor\n",
        );
        write(
            &apps(&system).join("org.hidden.Game.desktop"),
            "[Desktop Entry]\nName=Hidden\nCategories=Game;\nNoDisplay=true\n\
             X-Flatpak=org.hidden.Game\n",
        );
        write(
            &apps(&system).join("net.kart.Kart.desktop"),
            "[Desktop Entry]\nName=Kart (system)\nCategories=Game;\nX-Flatpak=net.kart.Kart\n",
        );
        write(
            &apps(&system).join("com.zero.Ad.desktop"),
            "[Desktop Entry]\nName=0 A.D.\nIcon=com.zero.Ad\nCategories=Game;StrategyGame;\nX-Flatpak=com.zero.Ad\n",
        );

        let at = |root: &Path| Installation {
            root: root.to_owned(),
            exports: root.join("exports/share"),
        };
        let found = games_from(&[at(&user), at(&system)], read_folder);
        let names: Vec<_> = found.iter().map(|game| game.name.as_str()).collect();
        assert_eq!(names, ["0 A.D.", "Kart"]);
        let kart = &found[1];
        assert_eq!(kart.app, "net.kart.Kart");
        assert_eq!(kart.folder, user.join("app/net.kart.Kart"));
        assert!(
            kart.icon
                .as_ref()
                .unwrap()
                .ends_with("128x128/apps/net.kart.Kart.png")
        );
        assert_eq!(found[0].icon, None);
        write(
            &system.join("exports/share/icons/hicolor/scalable/apps/com.zero.Ad.svg"),
            "<svg/>",
        );
        assert!(
            games_from(&[at(&system)], read_folder)[0]
                .icon
                .as_ref()
                .unwrap()
                .ends_with("com.zero.Ad.svg")
        );
    }
}
