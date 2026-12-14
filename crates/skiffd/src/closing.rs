//! Games that hang while closing. A Windows game now and then shuts itself
//! down but never lets go of its process (seen with Fortnite, about one
//! exit in six): it holds its memory, and Skiff would think it's playing.
//!
//! Nothing outside the game tells this from a game sitting idle: it draws
//! through Wine's Wayland driver, so its windows can't be listed, and its
//! anti-cheat hides its threads. What does tell it is the game's own log.
//! Unreal Engine writes [`EXITING`] once it's past turning back, so a game
//! counts as hung only when
//!
//! - its newest log says it's exiting, and has been silent for [`GRACE`];
//! - and its processes have since used next to no processor time, in case
//!   the log was another program's (a launcher that closed as the game
//!   began).
//!
//! Other engines' games are left alone: Stop ends them. This can go if Wine
//! stops hanging here, or Wayland lets Skiff see whether a game has windows.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// What Unreal Engine logs once it's shutting down.
const EXITING: &[u8] = b"LogExit: Preparing to exit";
/// How much of a log's end is searched for it: a shutdown logs about 30 KB.
const TAIL: u64 = 512 * 1024;
/// How often the log is looked at, and how long it must be silent first:
/// a game being played writes to it all the time, so it's seldom read.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long a game may take to close.
const GRACE: Duration = Duration::from_secs(60);
/// The most processor time a hung game's processes use, of one core.
const IDLE: f32 = 0.2;

/// Watches one launch for hanging as it closes.
pub(crate) struct Closing {
    prefix: Option<PathBuf>,
    launched: SystemTime,
    looked: Instant,
    /// When its log was first seen to say it's exiting, and the processor
    /// time its processes had used by then.
    since: Option<(Instant, Duration)>,
}

impl Closing {
    /// For a game started now, with its Windows files in `prefix`.
    pub(crate) fn new(prefix: Option<PathBuf>) -> Closing {
        Closing {
            prefix,
            launched: SystemTime::now(),
            looked: Instant::now(),
            since: None,
        }
    }

    /// When the game began to close, if its log says it did.
    pub(crate) fn began(&self) -> Option<Instant> {
        self.since.map(|(began, _)| began)
    }

    /// Whether the game has hung while closing. `used` is the processor
    /// time its processes have used so far.
    pub(crate) fn hung(&mut self, used: impl Fn() -> Duration) -> bool {
        if self.looked.elapsed() < LOOK_EVERY {
            return false;
        }
        self.looked = Instant::now();
        let exiting = self
            .prefix
            .as_deref()
            .is_some_and(|prefix| exiting(prefix, self.launched));
        if !exiting {
            self.since = None;
            return false;
        }
        let (began, before) = *self.since.get_or_insert_with(|| (Instant::now(), used()));
        is_hung(began.elapsed(), used().saturating_sub(before))
    }
}

/// Whether a game that began closing `ago`, and has used `used` of the
/// processor since, has hung.
fn is_hung(ago: Duration, used: Duration) -> bool {
    ago >= GRACE && used.as_secs_f32() < ago.as_secs_f32() * IDLE
}

/// Whether the newest Unreal log in `prefix` written since `launched` has
/// gone silent after saying its game is exiting.
fn exiting(prefix: &Path, launched: SystemTime) -> bool {
    let Some((written, log)) = newest_log(prefix).filter(|(written, _)| *written >= launched)
    else {
        return false;
    };
    written.elapsed().is_ok_and(|silent| silent >= LOOK_EVERY)
        && tail(&log).is_ok_and(|tail| tail.windows(EXITING.len()).any(|part| part == EXITING))
}

/// The Unreal log last written to in `prefix`, and when. Not the crash
/// reporter's: it runs beside the game, and closes on its own.
fn newest_log(prefix: &Path) -> Option<(SystemTime, PathBuf)> {
    let folders = |path: PathBuf| std::fs::read_dir(path).into_iter().flatten().flatten();
    // Proton started by umu keeps Windows' files in the prefix itself, and
    // beside Steam's client in `pfx`, often a link back to it.
    [prefix.join("drive_c"), prefix.join("pfx/drive_c")]
        .into_iter()
        .find(|drive| drive.is_dir())
        .into_iter()
        .flat_map(|drive| folders(drive.join("users")))
        .flat_map(|user| folders(user.path().join("AppData/Local")))
        .filter(|app| app.file_name() != "CrashReportClient")
        .flat_map(|app| folders(app.path().join("Saved/Logs")))
        .filter(|log| log.path().extension().is_some_and(|kind| kind == "log"))
        .filter_map(|log| Some((log.metadata().ok()?.modified().ok()?, log.path())))
        .max()
}

fn tail(log: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(log)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.take(TAIL).read_to_end(&mut tail)?;
    Ok(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn only_an_idle_game_past_its_grace_has_hung() {
        assert!(is_hung(MINUTE, Duration::from_secs(3)));
        assert!(!is_hung(MINUTE / 2, Duration::ZERO), "still closing");
        assert!(!is_hung(MINUTE, Duration::from_secs(40)), "still playing");
    }

    #[test]
    fn a_log_says_its_game_is_exiting() {
        let prefix = tempfile::tempdir().unwrap();
        let local = prefix.path().join("drive_c/users/steamuser/AppData/Local");
        let write = |app: &str, name: &str, text: &str, ago: u64| {
            let logs = local.join(app).join("Saved/Logs");
            std::fs::create_dir_all(&logs).unwrap();
            let path = logs.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(ago))
                .unwrap();
        };
        let launched = SystemTime::now() - MINUTE * 10;
        let closing = "LogExit: Preparing to exit.\nLogExit: Game engine shut down\n";
        assert!(!exiting(prefix.path(), launched), "no log");

        // The last session's log, and the crash reporter's, aren't its.
        write("Game", "Game-backup.log", closing, 3600);
        write("CrashReportClient", "CrashReportClient.log", closing, 20);
        assert!(!exiting(prefix.path(), launched));
        write("Game", "Game.log", "LogNet: playing\n", 30);
        assert!(!exiting(prefix.path(), launched));

        write("Game", "Game.log", closing, 1);
        assert!(!exiting(prefix.path(), launched), "still writing");
        write("Game", "Game.log", closing, 30);
        assert!(exiting(prefix.path(), launched));
        // Started again by itself, as after an update: a new log.
        write("Game", "Game_2.log", "LogInit: hello\n", 10);
        assert!(!exiting(prefix.path(), launched));
    }
}
