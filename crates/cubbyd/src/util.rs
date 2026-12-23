//! Helpers every part of the service uses, whatever the game's service:
//! work in parallel, file names, picture types, and the time.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// How many downloads (pictures, descriptions) run at once.
const WORKERS: usize = 8;

/// Runs `work` over `items` on up to [`WORKERS`] threads, keeping their
/// order.
pub(crate) fn in_parallel<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let count = items.len();
    let queue = Mutex::new(items.into_iter().enumerate());
    let results = Mutex::new(Vec::with_capacity(count));
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(count) {
            scope.spawn(|| {
                loop {
                    let next = crate::util::lock(&queue).next();
                    let Some((index, item)) = next else {
                        return;
                    };
                    let result = work(item);
                    crate::util::lock(&results).push((index, result));
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// What kind of picture `bytes` hold, as a file extension, from their first
/// bytes: an image server can answer a `.png` with a JPEG (Epic's does), so
/// the URL's own extension isn't trusted.
pub(crate) fn kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        _ => None,
    }
}

/// A picture's file extension, from its URL; `jpg` if it has none.
pub(crate) fn extension(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, ext))
            if (1..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            ext.to_ascii_lowercase()
        }
        _ => "jpg".to_owned(),
    }
}

/// `name` as a single folder name: anything but letters, digits, `-`, `_`
/// and `.` becomes `_`, and it never starts with a dot.
pub(crate) fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    match safe.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None => safe,
    }
}

/// Seconds since 1970 at `time`; 0 before it.
pub(crate) fn unix(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Seconds since 1970, now.
pub(crate) fn unix_now() -> u64 {
    unix(SystemTime::now())
}

/// `program` in the folders of `path` (a `PATH` value), if it's there.
pub(crate) fn find_in_path(
    program: &str,
    path: Option<&std::ffi::OsStr>,
) -> Option<std::path::PathBuf> {
    std::env::split_paths(path?)
        .map(|folder| folder.join(program))
        .find(|candidate| candidate.is_file())
}

/// Locks `mutex`, carrying on past a thread that panicked while holding it:
/// what it guards stays usable, and one failed request shouldn't stop the
/// service.
pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Kills the process group `leader` leads (one started with
/// `process_group(0)`): an installer's Wine and helpers too, not only it.
pub(crate) fn kill_group(leader: &mut std::process::Child) {
    if let Some(group) = i32::try_from(leader.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = leader.kill();
    let _ = leader.wait();
}

/// The XDG base directories a native game sees: each `(variable, folder
/// under the home)`.
const GAME_FOLDERS: [(&str, &str); 4] = [
    ("XDG_CONFIG_HOME", ".config"),
    ("XDG_DATA_HOME", ".local/share"),
    ("XDG_CACHE_HOME", ".cache"),
    ("XDG_STATE_HOME", ".local/state"),
];

/// Where a native game keeps what it keeps under `variable` (an XDG base
/// directory; `default`, its usual folder under the home), as the game sees
/// it: games are given the usual folders under the home
/// ([`game_environment`]), as on any desktop, which Steam Cloud's and the
/// save list's paths assume.
pub(crate) fn game_folder(_variable: &str, default: &str) -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(default))
}

/// What a native game is started with so its folders are
/// [`game_folder`]'s: the usual folders under the home rather than the
/// app's own `config`, `data` and `cache`, which the game would otherwise
/// put its saves in, away from where its cloud saves are placed.
pub(crate) fn game_environment() -> Vec<(String, String)> {
    GAME_FOLDERS
        .iter()
        .filter_map(|(variable, default)| {
            let folder = game_folder(variable, default)?;
            Some((
                (*variable).to_owned(),
                folder.to_string_lossy().into_owned(),
            ))
        })
        .collect()
}

/// An untrusted picture (one read from a game's files or downloaded),
/// decoded in Skaera's sandboxed workers at `target`'s size: its first
/// frame, in RGBA. `from` is the file it came from: its folder's pictures
/// get a worker of their own. Run without the workers (tests, or no seccomp), it's
/// decoded here, as Skaera's sandbox says.
pub(crate) fn decode_untrusted(
    from: &std::path::Path,
    bytes: &[u8],
    target: skaera_decode::DecodeTarget,
) -> Option<image::DynamicImage> {
    let source = skaera_decode::sandbox::source_of(from);
    let decoded = skaera_decode::sandbox::decode_image_from(&source, bytes, target).ok()?;
    let frame = decoded.frames.into_iter().next()?;
    // Skaera's frames are BGRA, as the GPU takes them; image's are RGBA.
    let mut pixels = frame.into_buffer();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(image::DynamicImage::ImageRgba8(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_named_safely() {
        assert_eq!(extension("https://cdn1.epicgames.com/a/b.PNG?x=y"), "png");
        assert_eq!(extension("https://cdn1.epicgames.com/a/b"), "jpg");
        assert_eq!(extension("https://cdn1.epicgames.com/a.b/c"), "jpg");
        assert_eq!(kind(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]), Some("jpg"));
        assert_eq!(kind(b"\x89PNG\r\n"), Some("png"));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(kind(b"<html>"), None);
        assert_eq!(file_safe("Fortnite"), "Fortnite");
        assert_eq!(file_safe("../etc/x y"), "_._etc_x_y");
    }

    #[test]
    fn work_in_parallel_keeps_its_order() {
        let doubled = in_parallel((0..50).collect(), |n: u32| n * 2);
        assert_eq!(doubled, (0..50).map(|n| n * 2).collect::<Vec<_>>());
        assert!(in_parallel(Vec::<u32>::new(), |n| n).is_empty());
    }
}
