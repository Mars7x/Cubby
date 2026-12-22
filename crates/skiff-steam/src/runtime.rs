//! A Steam Linux Runtime laid out as a system. Steam delivers one with its
//! files packed: a listing (`usr-mtree.txt.gz`) of what `/usr` holds, and
//! the files, each kept once whatever its name.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Error, ErrorKind, Result};
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};

/// Lays the runtime in `runtime` out in `system`, a new folder, its files
/// hard links to the runtime's, so they take no room of their own.
pub fn lay_out(runtime: &Path, system: &Path) -> Result<()> {
    let bad = |what: String| Error::new(ErrorKind::InvalidData, what);
    let platform = std::fs::read_dir(runtime)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("usr-mtree.txt.gz").is_file())
        .ok_or_else(|| bad("the runtime has no listing of its files".into()))?;
    let files = platform.join("files");
    let usr = system.join("usr");
    std::fs::create_dir_all(&usr)?;
    let listing = std::fs::File::open(platform.join("usr-mtree.txt.gz"))?;
    for line in BufReader::new(flate2::read::GzDecoder::new(listing)).lines() {
        let line = line?;
        let mut words = line.split_whitespace();
        let Some(name) = words.next().filter(|name| !name.starts_with(['#', '/'])) else {
            continue;
        };
        let known: HashMap<&str, &str> = words.filter_map(|word| word.split_once('=')).collect();
        let name = inside(&unescaped(name)).ok_or_else(|| bad(format!("a file at {name}")))?;
        let place = usr.join(&name);
        if known.get("type") == Some(&"dir") {
            std::fs::create_dir_all(&place)?;
            continue;
        }
        if let Some(folder) = place.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if known.get("type") == Some(&"link") {
            let to = known
                .get("link")
                .ok_or_else(|| bad(format!("a link to nowhere: {}", name.display())))?;
            symlink(unescaped(to), &place)?;
        } else if known.get("size") == Some(&"0") {
            std::fs::write(&place, "")?;
        } else {
            let kept = match known.get("contents").or(known.get("content")) {
                Some(kept) => {
                    inside(&unescaped(kept)).ok_or_else(|| bad(format!("a file kept at {kept}")))?
                }
                None => name,
            };
            std::fs::hard_link(files.join(kept), &place)?;
        }
    }
    for name in ["bin", "sbin", "lib", "lib32", "lib64", "etc"] {
        if usr.join(name).exists() {
            symlink(Path::new("usr").join(name), system.join(name))?;
        }
    }
    Ok(())
}

/// `name` as a path that stays inside its folder; `None` if it wouldn't.
fn inside(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    path.components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        .then(|| {
            path.components()
                .filter(|p| *p != Component::CurDir)
                .collect()
        })
}

/// A name with its `\040` escapes (octal bytes) read.
fn unescaped(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut read = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escape = bytes
            .get(at + 1..at + 4)
            .filter(|_| bytes[at] == b'\\')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        read.push(escape.unwrap_or(bytes[at]));
        at += if escape.is_some() { 4 } else { 1 };
    }
    String::from_utf8_lossy(&read).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn runtime(listing: &str) -> tempfile::TempDir {
        let runtime = tempfile::tempdir().unwrap();
        let platform = runtime.path().join("steamrt4_platform_1");
        std::fs::create_dir_all(platform.join("files/ab")).unwrap();
        std::fs::write(platform.join("files/ab/abcd"), "a library").unwrap();
        let file = std::fs::File::create(platform.join("usr-mtree.txt.gz")).unwrap();
        let mut packed = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        packed.write_all(listing.as_bytes()).unwrap();
        packed.finish().unwrap();
        runtime
    }

    #[test]
    fn a_runtime_is_laid_out_as_its_listing_says() {
        let runtime = runtime(
            "#mtree\n. type=dir\n./lib type=dir\n\
             ./lib/a\\040b.so type=file size=9 contents=./ab/abcd\n\
             ./lib/c.so type=link link=a\\040b.so\n\
             ./etc/empty type=file size=0\n",
        );
        let system = runtime.path().join("system");
        lay_out(runtime.path(), &system).unwrap();
        let read = |name: &str| std::fs::read_to_string(system.join(name)).unwrap();
        assert_eq!(read("usr/lib/a b.so"), "a library");
        // Through the system's own `/lib`, and the link.
        assert_eq!(read("lib/c.so"), "a library");
        assert_eq!(read("etc/empty"), "");
    }

    #[test]
    fn a_listing_cant_place_files_outside() {
        let runtime = runtime("#mtree\n./../../out type=file size=9 contents=./ab/abcd\n");
        assert!(lay_out(runtime.path(), &runtime.path().join("system")).is_err());
    }
}
