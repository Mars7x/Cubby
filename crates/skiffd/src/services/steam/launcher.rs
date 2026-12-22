//! What starts Steam's client (decision 0023), on each kind of computer.
//!
//! - **x86:** Valve's launcher, built into the Flatpak. It downloads the
//!   client, readies `~/.steam` and starts the client in its own runtime.
//! - **ARM:** Valve has a client but no launcher for it, so Skiff does
//!   those three itself.

use skiff_proto::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Valve's launcher, as the Flatpak builds it in on x86.
const LAUNCHER: &str = "/app/lib/steam/bin_steam.sh";
/// ARM: Skiff starts the client itself.
const ARM: bool = cfg!(target_arch = "aarch64");
/// The client's exit code once it has updated itself, to be started again.
const START_AGAIN: i32 = 42;

/// Whether Steam's client can run here: only in Skiff's Flatpak (tests run
/// outside it).
pub(super) fn available() -> bool {
    if ARM {
        Path::new("/.flatpak-info").is_file()
    } else {
        Path::new(LAUNCHER).is_file()
    }
}

/// Readies the client in `root` to be started: on ARM, downloads it the
/// first time and links it from `~/.steam`, where it and its games look.
pub(super) fn ready(root: &Path) -> Result<(), Error> {
    if !ARM {
        return Ok(());
    }
    if !skiff_steam::arm_client::installed(root) {
        skiff_steam::arm_client::install(root).map_err(|err| {
            Error::new(
                ErrorKind::Store,
                format!("couldn't download Steam's client: {err}"),
            )
        })?;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new(ErrorKind::Internal, "HOME isn't set"))?;
    link(root, &home.join(".steam"))
        .map_err(|err| Error::new(ErrorKind::Io, format!("couldn't start Steam: {err}")))
}

/// The links to the client in `root` that Steam keeps in `~/.steam`
/// (`folder`), as Valve's launcher makes them.
fn link(root: &Path, folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (name, target) in [
        ("steam", ""),
        ("root", ""),
        ("sdk32", "linux32"),
        ("sdk64", "linux64"),
        ("sdkarm64", "linuxarm64"),
    ] {
        let (link, target) = (folder.join(name), root.join(target));
        if std::fs::read_link(&link).is_ok_and(|now| now == target) {
            continue;
        }
        match std::fs::remove_file(&link) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        std::os::unix::fs::symlink(target, link)?;
    }
    Ok(())
}

/// Runs the client in `root`; its arguments are the caller's to add.
pub(super) fn command(root: &Path) -> Command {
    if !ARM {
        return Command::new(LAUNCHER);
    }
    // In the runtime Valve ships with it, as its x86 client runs: it needs
    // libraries the Flatpak's runtime doesn't have (GTK 2).
    let mut command = Command::new(root.join(skiff_steam::arm_client::RUNTIME));
    command
        .args(["--verb=run", "--"])
        .arg(root.join(skiff_steam::arm_client::PROGRAM))
        .current_dir(root);
    command
}

/// Whether the client exited only to be started again, updated. Valve's
/// launcher sees to that itself.
pub(super) fn start_again(code: Option<i32>) -> bool {
    ARM && code == Some(START_AGAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clients_links_follow_its_folder() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".steam");
        for root in ["/old/Steam", "/new/Steam", "/new/Steam"] {
            link(Path::new(root), &folder).unwrap();
        }
        let of = |name: &str| std::fs::read_link(folder.join(name)).unwrap();
        assert_eq!(of("root"), Path::new("/new/Steam"));
        assert_eq!(of("sdk64"), Path::new("/new/Steam/linux64"));
    }
}
