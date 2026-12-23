//! Valve's Steam client for ARM, fetched for its first start.
//!
//! Valve packages no launcher for it, as it does for x86
//! (`steam_1.0.0.87.tar.gz`): only the packages the client updates itself
//! from. Cubby unpacks the two it needs to start, the client and the
//! runtime it runs in; the client then fetches the rest, and keeps itself
//! up to date. The two are left where it looks for them, so they aren't
//! fetched twice.

use crate::{Error, Result, http, kv};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Where the client updates itself from.
const SERVER: &str = "https://client-update.steamstatic.com";
/// The list of its packages, on Steam's stable channel.
const LIST: &str = "steam_client_linuxarm64";
/// What it needs to start, in order: with the client last, a fetch broken
/// off is done again.
const PACKAGES: [&str; 2] = [
    "runtime_steamrtarm64_linuxarm64",
    "bins_linuxarm64_linuxarm64",
];
/// The client's program, in its folder.
pub const PROGRAM: &str = "steamrtarm64/steam";
/// What starts a program in the client's runtime, in its folder.
pub const RUNTIME: &str = "steamrtarm64/pv-runtime/steam-runtime-steamrt/_v2-entry-point";
/// How long one package may take.
const WITHIN: Duration = Duration::from_secs(20 * 60);
/// More than any package holds.
const LIMIT: u64 = 512 * 1024 * 1024;

/// Whether the client in `root` is there to start.
pub fn installed(root: &Path) -> bool {
    root.join(PROGRAM).is_file() && root.join(RUNTIME).is_file()
}

/// Fetches what the client needs to start into `root`, each package
/// checked against Valve's list.
pub fn install(root: &Path) -> Result<()> {
    let list = String::from_utf8_lossy(&fetch(LIST, Duration::from_secs(30))?).into_owned();
    for name in PACKAGES {
        let package = package(&list, name)?;
        let bytes = fetch(&package.file, WITHIN)?;
        let sum: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if sum != package.sha256 {
            return Err(Error::Protocol(format!(
                "Steam's {name} didn't arrive as Valve lists it"
            )));
        }
        let kept = root.join("package");
        std::fs::create_dir_all(&kept).map_err(io)?;
        std::fs::write(kept.join(&package.file), &bytes).map_err(io)?;
        unpack(&crate::depot::decompress_package(bytes)?, root)?;
    }
    Ok(())
}

/// A package, as the list names it.
#[derive(Debug, PartialEq, Eq)]
struct Package {
    file: String,
    sha256: String,
}

/// `name`'s smallest file in the list, and its checksum.
fn package(list: &str, name: &str) -> Result<Package> {
    let odd = || Error::Protocol(format!("Steam's list of its client has no {name}"));
    let list = kv::parse(list).ok_or_else(odd)?;
    let block = list
        .block("linuxarm64")
        .and_then(|list| list.block(name))
        .ok_or_else(odd)?;
    let of = |file: &str, sum: &str| {
        Some(Package {
            file: block.text(file)?.to_owned(),
            sha256: block.text(sum)?.to_lowercase(),
        })
    };
    of("zipvz", "sha2vz")
        .or_else(|| of("file", "sha2"))
        .filter(|package| !package.file.contains('/') && !package.file.starts_with('.'))
        .ok_or_else(odd)
}

fn fetch(file: &str, within: Duration) -> Result<Vec<u8>> {
    http::agent()
        .get(format!("{SERVER}/{file}"))
        .config()
        .timeout_global(Some(within))
        .build()
        .call()
        .map_err(http::error)?
        .into_body()
        .into_with_config()
        .limit(LIMIT)
        .read_to_vec()
        .map_err(http::error)
}

fn io(err: std::io::Error) -> Error {
    Error::Protocol(format!("couldn't unpack Steam's client: {err}"))
}

/// Unpacks a ZIP into `root`. Programs are made runnable by what they are:
/// Valve's packages mark some of them as plain files.
fn unpack(zip: &[u8], root: &Path) -> Result<()> {
    let odd = |why: &str| Error::Protocol(format!("Steam's package {why}"));
    let number = |at: usize, length: usize| -> Result<usize> {
        let bytes = zip.get(at..at + length).ok_or_else(|| odd("ends early"))?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |sum, byte| (sum << 8) | usize::from(*byte)))
    };
    // The end record, within the last 64 KB (its comment can be that long).
    let end = (zip.len().saturating_sub(22 + 65_535)..=zip.len().saturating_sub(22))
        .rev()
        .find(|&at| zip[at..].starts_with(b"PK\x05\x06"))
        .ok_or_else(|| odd("has no directory"))?;
    let mut entry = number(end + 16, 4)?;
    for _ in 0..number(end + 10, 2)? {
        if number(entry, 4)? != 0x0201_4b50 {
            return Err(odd("has a damaged directory"));
        }
        let (method, compressed, size) = (
            number(entry + 10, 2)?,
            number(entry + 20, 4)?,
            number(entry + 24, 4)?,
        );
        let name_length = number(entry + 28, 2)?;
        let kind = number(entry + 40, 2)? & 0o170_000;
        let local = number(entry + 42, 4)?;
        let name = zip
            .get(entry + 46..entry + 46 + name_length)
            .ok_or_else(|| odd("ends early"))?;
        // Some are named as on Windows.
        let name = String::from_utf8_lossy(name).replace('\\', "/");
        entry += 46 + name_length + number(entry + 30, 2)? + number(entry + 32, 2)?;

        let path = inside(root, &name).ok_or_else(|| odd("names a file outside it"))?;
        if name.ends_with('/') {
            std::fs::create_dir_all(&path).map_err(io)?;
            continue;
        }
        let from = local + 30 + number(local + 26, 2)? + number(local + 28, 2)?;
        let data = zip
            .get(from..from + compressed)
            .ok_or_else(|| odd("ends early"))?;
        let contents = match method {
            0 => data.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(size);
                flate2::read::DeflateDecoder::new(data)
                    .read_to_end(&mut out)
                    .map_err(io)?;
                out
            }
            _ => return Err(odd("uses an unknown compression")),
        };
        write(&path, &contents, kind == 0o120_000).map_err(io)?;
    }
    Ok(())
}

/// `name` below `root`; `None` if it leads out of it.
fn inside(root: &Path, name: &str) -> Option<PathBuf> {
    let name = Path::new(name);
    name.components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        .then(|| root.join(name))
}

/// Writes a file or a link, in place of what was there.
fn write(path: &Path, contents: &[u8], link: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    if link {
        return std::os::unix::fs::symlink(&*String::from_utf8_lossy(contents), path);
    }
    std::fs::write(path, contents)?;
    let runs = contents.starts_with(b"\x7fELF") || contents.starts_with(b"#!");
    let mode = if runs { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A ZIP of plain files and links, stored uncompressed.
    fn zip(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, data, mode) in files {
            let local = out.len() as u32;
            let sizes = [(data.len() as u32).to_le_bytes(); 2].concat();
            let name_length = (name.len() as u16).to_le_bytes();
            out.extend(b"PK\x03\x04");
            out.extend([0; 14]);
            out.extend(&sizes);
            out.extend(name_length);
            out.extend([0; 2]);
            out.extend(name.as_bytes());
            out.extend(*data);
            directory.extend(b"PK\x01\x02");
            directory.extend([0; 16]);
            directory.extend(&sizes);
            directory.extend(name_length);
            directory.extend([0; 8]);
            directory.extend((mode << 16).to_le_bytes());
            directory.extend(local.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&directory);
        out.extend(b"PK\x05\x06");
        out.extend([0; 4]);
        out.extend([(files.len() as u16).to_le_bytes(); 2].concat());
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    #[test]
    fn a_package_unpacks_with_its_programs_runnable_and_its_links() {
        let root = tempfile::tempdir().unwrap();
        let package = zip(&[
            ("steamrtarm64\\libs/", b"", 0o040_000),
            ("steamrtarm64\\steam", b"\x7fELF...", 0o100_666),
            ("steamrtarm64/run.sh", b"#!/bin/sh\n", 0o100_666),
            ("steamrtarm64/notes.txt", b"words", 0o100_666),
            ("steamrtarm64/libs/link.so", b"../steam", 0o120_755),
        ]);
        // Twice: a fetch done again replaces what's there.
        unpack(&package, root.path()).unwrap();
        unpack(&package, root.path()).unwrap();
        let folder = root.path().join("steamrtarm64");
        let runs = |name: &str| {
            let mode = folder.join(name).metadata().unwrap().permissions().mode();
            mode & 0o111 != 0
        };
        assert!(runs("steam") && runs("run.sh") && !runs("notes.txt"));
        assert_eq!(
            std::fs::read_link(folder.join("libs/link.so")).unwrap(),
            Path::new("../steam")
        );
    }

    #[test]
    fn a_package_cant_write_outside_its_folder() {
        let root = tempfile::tempdir().unwrap();
        for name in ["../out", "/out", "a\\..\\..\\out"] {
            assert!(unpack(&zip(&[(name, b"", 0)]), root.path()).is_err());
        }
        assert!(unpack(b"PK", root.path()).is_err(), "not a whole ZIP");
    }

    #[test]
    fn the_list_names_the_smaller_file_where_there_is_one() {
        let list = r#""linuxarm64" { "version" "1"
            "both" { "file" "a.zip.1" "sha2" "AA" "zipvz" "a.zip.vz.1" "sha2vz" "BB" }
            "one" { "file" "b.zip.1" "sha2" "CC" }
            "away" { "file" "../b" "sha2" "CC" } }
            "kvsign2" { "linuxarm64" "00" }"#;
        let named = |name| package(list, name).map(|found| (found.file, found.sha256));
        assert_eq!(named("both"), Ok(("a.zip.vz.1".into(), "bb".into())));
        assert_eq!(named("one"), Ok(("b.zip.1".into(), "cc".into())));
        assert!(named("away").is_err() && named("none").is_err());
    }

    #[test]
    #[ignore = "downloads 120 MB from Steam"]
    fn valves_client_is_fetched_ready_to_start() {
        let root = tempfile::tempdir().unwrap();
        assert!(!installed(root.path()));
        install(root.path()).unwrap();
        assert!(installed(root.path()));
        for program in [PROGRAM, RUNTIME] {
            let mode = root.path().join(program).metadata().unwrap().permissions();
            assert_ne!(mode.mode() & 0o111, 0, "{program} runs");
        }
    }
}
