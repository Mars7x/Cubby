//! Finding Proton builds.

use std::path::{Path, PathBuf};

/// A Proton build found on this system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonBuild {
    /// Its name: its folder's.
    pub name: String,
    /// Its folder, which holds the `proton` script.
    pub path: PathBuf,
}

/// Every Proton build in `folders` (each a folder of builds: Steam's
/// `compatibilitytools.d`, `steamapps/common`, Skiff's own), newest-looking
/// name first. A build is a folder holding a `proton` file, made for this
/// computer's processor.
pub fn proton_builds(folders: &[PathBuf]) -> Vec<ProtonBuild> {
    let mut builds: Vec<ProtonBuild> = folders
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("proton").is_file())
        .filter(|path| made_for(path, cfg!(target_arch = "aarch64")))
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(ProtonBuild { name, path })
        })
        .collect();
    builds.sort_by_key(|build| std::cmp::Reverse(natural(&build.name)));
    builds.dedup_by(|a, b| a.name == b.name);
    builds
}

/// Whether the build in `folder` runs on an ARM computer (`arm`), or an x86
/// one: Wine's own half is made for one of them. A build that shows neither
/// is taken to.
fn made_for(folder: &Path, arm: bool) -> bool {
    let has = |unix: &str| folder.join("files/lib/wine").join(unix).is_dir();
    let (ours, theirs) = if arm {
        ("aarch64-unix", "x86_64-unix")
    } else {
        ("x86_64-unix", "aarch64-unix")
    };
    has(ours) || !has(theirs)
}

/// The Proton build Windows games run with when none is chosen, as
/// umu-launcher names it: `PROTONPATH=GE-Proton` has umu fetch the newest
/// GE-Proton and keep it up to date. Its Wine has the Wayland driver, so
/// games draw on Wayland themselves; UMU-Proton 11's doesn't (decision
/// 0025).
pub const DEFAULT: &str = "GE-Proton";

/// Whether `name` is a build of [`DEFAULT`] (`GE-Proton11-1`).
pub fn is_default(name: &str) -> bool {
    name.strip_prefix(DEFAULT)
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether the Proton build in `folder` has Wine's Wayland driver, which
/// it runs a game with when `PROTON_ENABLE_WAYLAND=1` (GE-Proton and others
/// have it; UMU-Proton 11 doesn't).
pub fn has_wayland_driver(folder: &Path) -> bool {
    folder
        .join("files/lib/wine/x86_64-windows/winewayland.drv")
        .is_file()
}

/// Whether the Wayland driver in the Proton build in `folder` names a game's
/// window `steam_app_<id>` when Wine knows its Steam app id, as Proton's X11
/// driver always has (GE-Proton from 11-13), rather than after its program
/// (Valve's and upstream Wine's). Told by the format string in the driver.
pub fn names_windows_by_steam_app(folder: &Path) -> bool {
    // Wine's own half is built for the computer, ARM or x86.
    ["x86_64-unix", "aarch64-unix"].iter().any(|unix| {
        std::fs::read(
            folder
                .join("files/lib/wine")
                .join(unix)
                .join("winewayland.so"),
        )
        .is_ok_and(|driver| driver.windows(12).any(|bytes| bytes == b"steam_app_%s"))
    })
}

/// Workaround: whether the game fixes in the Proton build in `folder` crash
/// when Proton is started as Steam starts it, with a plain app id
/// (`SteamAppId=620`): those of builds made before umu-protonfixes fixed it
/// on 2026-11-20 do (`fix.py` reads a second part of the id that isn't
/// there), older GE-Proton among them. Remove once no build in use has the
/// old `fix.py`.
pub fn fixes_break_under_steam(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("protonfixes/fix.py"))
        .is_ok_and(|fix| fix.contains("split_id[1] if len(split_id) > 0"))
}

/// Whether the Proton build in `folder` has fixes of its own for the game
/// with store key `key` (a Steam app id, an umu id, a store's codename):
/// a `protonfixes/gamefixes-*/KEY.py`.
pub fn has_fixes_for(folder: &Path, key: &str) -> bool {
    let Ok(stores) = std::fs::read_dir(folder.join("protonfixes")) else {
        return false;
    };
    stores.flatten().any(|store| {
        store
            .file_name()
            .to_string_lossy()
            .starts_with("gamefixes-")
            && store.path().join(format!("{key}.py")).is_file()
    })
}

/// `name` split into text and numbers, so `GE-Proton10-2` sorts before
/// `GE-Proton10-10`.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut number = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            number.push(c);
        } else {
            if !number.is_empty() {
                parts.push((std::mem::take(&mut text), number.parse().unwrap_or(0)));
                number.clear();
            }
            text.push(c.to_ascii_lowercase());
        }
    }
    parts.push((text, number.parse().unwrap_or(0)));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_umu_fixes_are_told_from_fixed_ones() {
        let build = tempfile::tempdir().unwrap();
        let fixes = build.path().join("protonfixes");
        std::fs::create_dir_all(&fixes).unwrap();
        assert!(!fixes_break_under_steam(build.path()), "no fixes at all");
        std::fs::write(
            fixes.join("fix.py"),
            "    maybe_steam_id = split_id[1] if len(split_id) > 0 else None\n",
        )
        .unwrap();
        assert!(fixes_break_under_steam(build.path()));
        std::fs::write(
            fixes.join("fix.py"),
            "    maybe_steam_id = split_id[1] if len(split_id) > 1 else None\n",
        )
        .unwrap();
        assert!(!fixes_break_under_steam(build.path()));
    }

    #[test]
    fn builds_for_the_other_processor_are_left_out() {
        let build = tempfile::tempdir().unwrap();
        assert!(made_for(build.path(), true) && made_for(build.path(), false));
        let wine = build.path().join("files/lib/wine");
        // Every build has the Windows half for x86.
        std::fs::create_dir_all(wine.join("x86_64-windows")).unwrap();
        std::fs::create_dir_all(wine.join("aarch64-unix")).unwrap();
        assert!(made_for(build.path(), true) && !made_for(build.path(), false));
        std::fs::rename(wine.join("aarch64-unix"), wine.join("x86_64-unix")).unwrap();
        assert!(!made_for(build.path(), true) && made_for(build.path(), false));
    }

    #[test]
    fn a_driver_naming_windows_by_steam_app_is_told_by_its_format() {
        let build = tempfile::tempdir().unwrap();
        let unix = build.path().join("files/lib/wine/x86_64-unix");
        std::fs::create_dir_all(&unix).unwrap();
        assert!(!names_windows_by_steam_app(build.path()), "no driver");
        std::fs::write(unix.join("winewayland.so"), b"\0set_app_id\0").unwrap();
        assert!(!names_windows_by_steam_app(build.path()));
        std::fs::write(unix.join("winewayland.so"), b"\0steam_app_%s\0set_app_id").unwrap();
        assert!(names_windows_by_steam_app(build.path()));
        // A build for ARM.
        let arm = build.path().join("files/lib/wine/aarch64-unix");
        std::fs::rename(&unix, arm).unwrap();
        assert!(names_windows_by_steam_app(build.path()));
    }

    #[test]
    fn a_build_has_the_wayland_driver_when_wine_ships_it() {
        let build = tempfile::tempdir().unwrap();
        let drivers = build.path().join("files/lib/wine/x86_64-windows");
        std::fs::create_dir_all(&drivers).unwrap();
        std::fs::write(drivers.join("winex11.drv"), b"").unwrap();
        assert!(!has_wayland_driver(build.path()));
        std::fs::write(drivers.join("winewayland.drv"), b"").unwrap();
        assert!(has_wayland_driver(build.path()));
    }

    #[test]
    fn finds_builds_newest_first() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["GE-Proton10-2", "GE-Proton10-10", "Not a build"] {
            let build = folder.path().join(name);
            std::fs::create_dir(&build).unwrap();
            if name != "Not a build" {
                std::fs::write(build.join("proton"), b"").unwrap();
            }
        }
        let builds = proton_builds(&[folder.path().to_owned(), "/nowhere".into()]);
        let names: Vec<&str> = builds.iter().map(|build| build.name.as_str()).collect();
        assert_eq!(names, ["GE-Proton10-10", "GE-Proton10-2"]);
    }
}
