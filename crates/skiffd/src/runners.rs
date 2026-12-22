//! What runs Windows games: telling what's installed, setting it up before
//! the first start, a game's fixes and Windows files, and stopping a game.
//!
//! umu-launcher keeps the Steam Linux Runtime and GE-Proton under the
//! data folder (`$XDG_DATA_HOME/umu`, and Steam's `compatibilitytools.d`),
//! fetching them when a game starts if they're missing or old. Setting up
//! ahead asks umu to make a throwaway prefix (`umu-run createprefix`),
//! which fetches both, then removes the prefix.

use crate::Service;
use skiff_core::GameId;
use skiff_proto::{
    Error, ErrorKind, Event, Keeper, Response, RunnerPart, RunnerSetup, Runners, SetupStep,
    StartStep,
};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// How long a game has to close once asked, before it's ended.
const STOP_GRACE: Duration = Duration::from_secs(10);

impl Service {
    /// What runs Windows games, as installed now.
    pub(crate) fn runners(&self) -> Runners {
        // Built into Skiff's Flatpak.
        let umu =
            skiff_runner::umu::find(std::env::var_os("PATH").as_deref()).map(|_| RunnerPart {
                name: "umu-launcher".into(),
                version: None,
                keeper: Keeper::Skiff,
            });
        let runtime = self
            .umu_folder()
            .and_then(|folder| runtime_version(&folder))
            .map(|version| RunnerPart {
                name: "Steam Linux Runtime".into(),
                version: Some(version),
                keeper: Keeper::Umu,
            });
        let proton: Vec<RunnerPart> = self.proton_builds().iter().map(proton_part).collect();
        let default = self.preferences().get().new_games.proton.clone();
        let builds = self.proton_builds();
        let has_proton = match &default {
            Some(name) => builds.iter().any(|build| &build.name == name),
            None => builds
                .iter()
                .any(|build| skiff_runner::proton::is_default(&build.name)),
        };
        Runners {
            ready: umu.is_some() && runtime.is_some() && has_proton,
            umu,
            runtime,
            proton,
            setting_up: *self.setup_step(),
        }
    }

    /// umu's own folder, beside Skiff's (both under `$XDG_DATA_HOME`).
    fn umu_folder(&self) -> Option<PathBuf> {
        Some(self.umu_folders_path()?.join("umu"))
    }

    /// Where umu keeps its runtime and GE-Proton (`UMU_FOLDERS_PATH`): the
    /// shared data folder, `umu` and `Steam/compatibilitytools.d` in it, as
    /// on any desktop. Told to umu each time it runs, as in a Flatpak it
    /// would otherwise use the hidden `~/.local/share` inside the sandbox,
    /// beside the app's real data folder (decision 0024).
    pub(crate) fn umu_folders_path(&self) -> Option<PathBuf> {
        Some(self.folders()?.shared_data()?.to_owned())
    }

    /// The newest Steam Linux Runtime umu keeps (`steamrt4`…), to start
    /// Proton in: its folder, which holds `_v2-entry-point`.
    pub(crate) fn steam_runtime(&self) -> Option<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(self.umu_folder()?)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("steamrt"))
                    && path.join("_v2-entry-point").is_file()
            })
            .collect();
        found.sort();
        found.pop()
    }

    fn setup_step(&self) -> std::sync::MutexGuard<'_, Option<SetupStep>> {
        crate::util::lock(&self.setting_up)
    }

    fn setup_moved(&self, step: SetupStep) {
        *self.setup_step() = Some(step);
        self.publish(Event::RunnerSetup(RunnerSetup::Step(step)));
    }

    /// Sets up umu-launcher, the runtime and GE-Proton in a thread of its
    /// own; [`Event::RunnerSetup`] says how it goes.
    pub(crate) fn set_up_runners(&self) -> Result<Response, Error> {
        self.set_up_runners_with(false)
    }

    /// Asks umu to bring the runtime and GE-Proton up to date, as it does
    /// each time it starts a game. Steam games start beside the hidden
    /// Steam client without umu (decision 0023), so with only those played
    /// nothing else would. Not while a game runs or gets ready, which use
    /// them; not before they were ever set up (the first start does that).
    fn refresh_runners(&self) {
        let idle = self.running().is_empty() && crate::util::lock(&self.starting).is_empty();
        if idle && self.steam_runtime().is_some() {
            let _ = self.set_up_runners_with(true);
        }
    }

    /// [`Service::set_up_runners`]; with `latest`, the newest GE-Proton
    /// whatever build new games are set to.
    fn set_up_runners_with(&self, latest: bool) -> Result<Response, Error> {
        let data = self.data_folder()?;
        {
            let mut step = self.setup_step();
            if step.is_some() {
                return Ok(Response::Done);
            }
            *step = Some(SetupStep::Proton);
        }
        let service = self.this();
        std::thread::Builder::new()
            .name("runner-setup".into())
            .spawn(move || {
                let Some(service) = service.upgrade() else {
                    return;
                };
                let outcome = service.run_setup(&data, latest);
                *service.setup_step() = None;
                service.publish(Event::RunnerSetup(match outcome {
                    Ok(()) => RunnerSetup::Done,
                    Err(problem) => RunnerSetup::Failed(problem),
                }));
            })
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        Ok(Response::Done)
    }

    pub(crate) fn run_setup(&self, data: &Path, latest: bool) -> Result<(), String> {
        let umu = skiff_runner::umu::find(std::env::var_os("PATH").as_deref())
            .ok_or("umu-launcher is missing from Skiff's Flatpak; reinstall Skiff")?;
        // umu fetches GE-Proton first, then the runtime.
        self.setup_moved(SetupStep::Proton);
        // A throwaway prefix, for umu to try them in.
        let prefix = data.join("setup-prefix");
        let log_path = self
            .state()
            .ok_or("this service has no state folder")?
            .join("logs")
            .join("setup.log");
        if let Some(folder) = log_path.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|err| format!("couldn't create {}: {err}", folder.display()))?;
        }
        let mut log = std::fs::File::create(&log_path)
            .map_err(|err| format!("couldn't create {}: {err}", log_path.display()))?;
        let mut command = std::process::Command::new(&umu);
        command
            .arg("createprefix")
            .env("WINEPREFIX", &prefix)
            .env("GAMEID", "umu-default")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(folders) = self.umu_folders_path() {
            command.env("UMU_FOLDERS_PATH", folders);
        }
        // The build Windows games use, when one is chosen and installed;
        // otherwise (and always with `latest`) umu brings the newest
        // GE-Proton.
        let default = self.preferences().get().new_games.proton.clone();
        let chosen = default.filter(|_| !latest).and_then(|name| {
            self.proton_builds()
                .into_iter()
                .find(|build| build.name == name)
        });
        match chosen {
            Some(build) => command.env("PROTONPATH", &build.path),
            None => command.env("PROTONPATH", skiff_runner::proton::DEFAULT),
        };
        let mut child = command
            .spawn()
            .map_err(|err| format!("couldn't start umu-launcher: {err}"))?;
        let outputs: Vec<Box<dyn std::io::Read + Send>> = [
            child
                .stdout
                .take()
                .map(|out| Box::new(out) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|out| Box::new(out) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        .collect();
        let (lines, received) = std::sync::mpsc::channel::<String>();
        for output in outputs {
            let lines = lines.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(output).lines() {
                    let Ok(line) = line else { return };
                    if lines.send(line).is_err() {
                        return;
                    }
                }
            });
        }
        drop(lines);
        for line in received {
            use std::io::Write;
            let _ = writeln!(log, "{line}");
            match crate::launch::step_in(&line) {
                Some(StartStep::Runtime) => self.setup_moved(SetupStep::Runtime),
                Some(StartStep::Proton) => self.setup_moved(SetupStep::Proton),
                Some(StartStep::Prefix) => self.setup_moved(SetupStep::Checking),
                _ => {}
            }
        }
        let status = child
            .wait()
            .map_err(|err| format!("umu-launcher didn't finish: {err}"))?;
        let _ = std::fs::remove_dir_all(&prefix);
        // What the set-up is for is the runtime and GE-Proton, which umu
        // fetches first. Making the throwaway prefix after can fail (Proton
        // finding no program to run in it) with both in place: that's no
        // failure of the set-up.
        let ready = self.steam_runtime().is_some() && self.default_proton().is_some();
        if status.success() || ready {
            Ok(())
        } else {
            Err(format!(
                "umu-launcher stopped ({status}); {} says why",
                log_path.display()
            ))
        }
    }

    /// Stops `game`: asks it to close (its process group, and any Wine
    /// process using its Windows files), and ends them all if it's still
    /// running after [`STOP_GRACE`].
    pub(crate) fn stop(&self, game: &GameId) -> Result<Response, Error> {
        // Still getting ready: its start ends at its next step.
        if !self.running().contains_key(game) && crate::util::lock(&self.starting).contains(game) {
            crate::util::lock(&self.cancelled).insert(game.clone());
            return Ok(Response::Done);
        }
        let running = self
            .running()
            .get(game)
            .cloned()
            .ok_or_else(|| Error::new(ErrorKind::WrongState, "it isn't running"))?;
        // Capture the processes belonging to this launch once. A later launch
        // can reuse the same Wine prefix while this stop's grace timer is still
        // running; discovering prefix processes again at escalation time would
        // make the old stop kill the new game. Those carrying this launch's
        // mark are looked for again throughout: some start late (umu's
        // container, seconds in), in sessions of their own.
        let mut processes = launch_processes(&running);
        signal(&running, &processes, rustix::process::Signal::TERM);
        let service = self.this();
        let game = game.clone();
        std::thread::Builder::new()
            .name("stop".into())
            .spawn(move || {
                let asked = Instant::now();
                let mut ended = false;
                while asked.elapsed() < STOP_GRACE {
                    std::thread::sleep(Duration::from_millis(250));
                    let late = new_marked(&running, &processes);
                    if !late.is_empty() {
                        signal_each(&late, rustix::process::Signal::TERM);
                        processes.extend(late);
                    }
                    // Without the service, it's gone once its processes are.
                    let gone = service
                        .upgrade()
                        .is_none_or(|service| !service.running().contains_key(&game));
                    if gone
                        && !process_group_exists(running.group)
                        && !processes_exist(&processes)
                        && marked(&running).is_empty()
                    {
                        ended = true;
                        break;
                    }
                }
                if !ended {
                    signal(&running, &processes, rustix::process::Signal::KILL);
                }
                // Anything of the launch still starting up is ended as it
                // shows: for as long again.
                let after = Instant::now();
                while after.elapsed() < STOP_GRACE {
                    let late = marked(&running);
                    signal_each(&late, rustix::process::Signal::KILL);
                    if late.is_empty() && after.elapsed() > Duration::from_secs(2) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            })
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        Ok(Response::Done)
    }
}

impl Service {
    /// The processor time `game`'s processes have used, all together.
    pub(crate) fn processor_time(&self, game: &GameId) -> Duration {
        let Some(running) = self.running().get(game).cloned() else {
            return Duration::ZERO;
        };
        let processes = launch_processes(&running);
        let ticks: u64 = process_stats()
            .iter()
            .filter(|stat| processes.contains(&stat.pid))
            .map(|stat| stat.ticks)
            .sum();
        Duration::from_millis(ticks * 10)
    }
}

impl Service {
    /// The Windows programs `game`'s processes run now (each a file name
    /// in lower case, Wine's own left out), with the processor time each
    /// has used (`app_grid.rs`).
    pub(crate) fn windows_programs(&self, game: &GameId) -> Vec<(String, u64)> {
        self.game_programs(game)
            .into_iter()
            .map(|(_, program, ticks)| (program, ticks))
            .collect()
    }

    /// The process of `game`'s launch running its Windows program
    /// `program` (file name in lower case), if one runs yet: only this
    /// launch's processes count, so another game's program of that name
    /// doesn't.
    pub(crate) fn running_game_program(&self, game: &GameId, program: &str) -> Option<i32> {
        self.game_programs(game)
            .into_iter()
            .find(|(_, running, _)| running == program)
            .map(|(pid, _, _)| pid)
    }

    /// Each of `game`'s launch's processes running one of its own Windows
    /// programs: its id, the program, and its processor time.
    fn game_programs(&self, game: &GameId) -> Vec<(i32, String, u64)> {
        let Some(running) = self.running().get(game).cloned() else {
            return Vec::new();
        };
        let processes = launch_processes(&running);
        process_stats()
            .iter()
            .filter(|stat| processes.contains(&stat.pid))
            .filter_map(|stat| {
                let cmdline = std::fs::read(format!("/proc/{}/cmdline", stat.pid)).ok()?;
                let first = cmdline.split(|byte| *byte == 0).next()?;
                crate::app_grid::windows_program(&String::from_utf8_lossy(first))
                    .map(|program| (stat.pid, program, stat.ticks))
            })
            .collect()
    }
}

/// Processes outside a launch's process group which still belong to it.
fn launch_processes(running: &crate::launch::Running) -> Vec<i32> {
    let mut found = wine_processes(running.prefix.as_deref());
    for pid in marked(running) {
        if !found.contains(&pid) {
            found.push(pid);
        }
    }
    found
}

/// The processes carrying a launch's mark, and those they started.
fn marked(running: &crate::launch::Running) -> Vec<i32> {
    let Some(mark) = running.mark.as_deref() else {
        return Vec::new();
    };
    let wanted = format!("{}={mark}", crate::launch::LAUNCH_MARK);
    let found = with_environment(|environment| {
        environment
            .split(|byte| *byte == 0)
            .any(|pair| pair == wanted.as_bytes())
    });
    with_relatives(found, &process_stats())
}

/// A process, as `/proc/PID/stat` gives it to anyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stat {
    pid: i32,
    parent: i32,
    session: i32,
    /// The processor time it has used, in hundredths of a second (Linux's
    /// `USER_HZ`, 100 wherever Skiff runs).
    ticks: u64,
}

impl Stat {
    fn parse(pid: i32, stat: &str) -> Option<Stat> {
        // After the name, which can contain spaces and parentheses.
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks = |at: usize| fields.get(at)?.parse::<u64>().ok();
        Some(Stat {
            pid,
            parent: fields.get(1)?.parse().ok()?,
            session: fields.get(3)?.parse().ok()?,
            ticks: ticks(11)? + ticks(12)?,
        })
    }
}

fn process_stats() -> Vec<Stat> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|process| {
            let pid = process.file_name().to_str()?.parse().ok()?;
            Stat::parse(
                pid,
                &std::fs::read_to_string(process.path().join("stat")).ok()?,
            )
        })
        .collect()
}

/// `found` with every process they started, or that's in a session one of
/// them leads. An anti-cheat hides its game's environment, and with it the
/// launch's mark, though not whose child the game is.
fn with_relatives(mut found: Vec<i32>, all: &[Stat]) -> Vec<i32> {
    loop {
        let more: Vec<i32> = all
            .iter()
            .filter(|stat| found.contains(&stat.parent) || found.contains(&stat.session))
            .map(|stat| stat.pid)
            .filter(|pid| !found.contains(pid))
            .collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// Marked processes not among `known`.
fn new_marked(running: &crate::launch::Running, known: &[i32]) -> Vec<i32> {
    marked(running)
        .into_iter()
        .filter(|pid| !known.contains(pid))
        .collect()
}

fn signal_each(processes: &[i32], signal: rustix::process::Signal) {
    for &pid in processes {
        if let Some(pid) = rustix::process::Pid::from_raw(pid) {
            let _ = rustix::process::kill_process(pid, signal);
        }
    }
}

/// Sends `signal` to a game's process group and the processes captured when
/// stopping began. The captured list deliberately cannot include a relaunch.
fn signal(running: &crate::launch::Running, processes: &[i32], signal: rustix::process::Signal) {
    if let Some(group) = i32::try_from(running.group)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, signal);
    }
    for &pid in processes {
        if let Some(pid) = rustix::process::Pid::from_raw(pid) {
            let _ = rustix::process::kill_process(pid, signal);
        }
    }
}

/// Whether one of the processes captured for a stop still exists.
fn processes_exist(processes: &[i32]) -> bool {
    processes.iter().any(|&pid| {
        rustix::process::Pid::from_raw(pid)
            .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
    })
}

/// Whether any process remains in a launch's process group. A wrapper may
/// exit on SIGTERM while the native game it started keeps running.
fn process_group_exists(group: u32) -> bool {
    group != 0
        && std::fs::read_dir("/proc").is_ok_and(|processes| {
            processes.flatten().any(|process| {
                std::fs::read_to_string(process.path().join("stat"))
                    .ok()
                    .and_then(|stat| process_group_of(&stat))
                    == Some(group)
            })
        })
}

/// A process's group from `/proc/PID/stat` (after the name, which can contain
/// spaces and parentheses: pgrp is the third field after the final `)`).
fn process_group_of(stat: &str) -> Option<u32> {
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(2)?
        .parse()
        .ok()
}

/// The processes whose `WINEPREFIX` is in `prefix` (Proton gives Wine
/// `prefix/pfx`): Wine's, which may have left the game's process group.
fn wine_processes(prefix: Option<&Path>) -> Vec<i32> {
    let Some(prefix) = prefix else {
        return Vec::new();
    };
    with_environment(|environment| uses_prefix(environment, prefix))
}

/// The processes (other than the daemon) whose environment `wanted` says
/// is the one.
fn with_environment(wanted: impl Fn(&[u8]) -> bool) -> Vec<i32> {
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let me = std::process::id();
    processes
        .flatten()
        .filter_map(|process| {
            let pid: u32 = process.file_name().to_str()?.parse().ok()?;
            if pid == me {
                return None;
            }
            let environment = std::fs::read(process.path().join("environ")).ok()?;
            wanted(&environment).then(|| i32::try_from(pid).ok())?
        })
        .collect()
}

/// Whether a process environment (`NAME=value`, each ended by a zero
/// byte) uses a Wine or Steam compatibility prefix inside `prefix`.
fn uses_prefix(environment: &[u8], prefix: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    environment
        .split(|byte| *byte == 0)
        .filter_map(|pair| {
            pair.strip_prefix(b"WINEPREFIX=")
                .or_else(|| pair.strip_prefix(b"STEAM_COMPAT_DATA_PATH="))
        })
        .any(|value| Path::new(std::ffi::OsStr::from_bytes(value)).starts_with(prefix))
}

/// Readies a new prefix's folder before anything is put in it, as umu
/// does: its Wine files (`drive_c`) at the folder itself, with `pfx`
/// linking back to it. Proton started by umu uses the folder; Proton
/// started directly, as beside Steam's client, uses `pfx` below it: with
/// the link, both are one, so cloud saves brought down before a first
/// start are where the game looks. A prefix already made, or one that
/// isn't Skiff's (Steam's `compatdata`, whose `pfx` is a folder), is left
/// as it is.
pub(crate) fn ready_prefix_folder(prefix: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(prefix)?;
    let pfx = prefix.join("pfx");
    if pfx.symlink_metadata().is_ok() {
        return Ok(());
    }
    std::os::unix::fs::symlink(".", pfx)
}

/// How often umu is asked to bring the runtime and GE-Proton up to date.
const REFRESH_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long after the service starts it's first asked: time for a game
/// started at once to get going first.
const REFRESH_AFTER: Duration = Duration::from_secs(5 * 60);

/// Starts the thread that keeps the runtime and GE-Proton up to date
/// ([`Service::refresh_runners`]): a while after starting, then daily.
pub fn start_refresh(service: std::sync::Arc<Service>) {
    // Held weakly, so it ends with the service.
    let weak = std::sync::Arc::downgrade(&service);
    let started = std::thread::Builder::new()
        .name("runner-refresh".into())
        .spawn(move || {
            std::thread::sleep(REFRESH_AFTER);
            loop {
                let Some(service) = weak.upgrade() else {
                    return;
                };
                service.refresh_runners();
                drop(service);
                std::thread::sleep(REFRESH_EVERY);
            }
        });
    if let Err(err) = started {
        eprintln!("skiffd: couldn't start keeping the runtime up to date: {err}");
    }
}

/// Whether Proton has made a game's Windows files yet.
pub(crate) fn prefix_made(prefix: &Path) -> bool {
    prefix.join("pfx").join("drive_c").is_dir() || prefix.join("drive_c").is_dir()
}

/// The Steam Linux Runtime's version in umu's folder: the `depot` line of
/// the newest `steamrt*/VERSIONS.txt`.
fn runtime_version(umu: &Path) -> Option<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(umu)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("steamrt"))
        })
        .collect();
    found.sort();
    found.into_iter().rev().find_map(|folder| {
        let text = std::fs::read_to_string(folder.join("VERSIONS.txt")).ok()?;
        depot_version(&text)
    })
}

fn depot_version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("depot")).then(|| words.next().map(str::to_owned))?
    })
}

/// A Proton build as a runner part: GE-Proton, which umu fetches, named
/// apart from its version (`GE-Proton11-16-x86_64`: 11-16), and who keeps
/// it.
fn proton_part(build: &skiff_runner::ProtonBuild) -> RunnerPart {
    if skiff_runner::proton::is_default(&build.name) {
        return RunnerPart {
            name: skiff_runner::proton::DEFAULT.into(),
            version: build
                .name
                .strip_prefix(skiff_runner::proton::DEFAULT)
                .map(|version| {
                    version
                        .trim_end_matches("-x86_64")
                        .trim_end_matches("-aarch64")
                        .to_owned()
                }),
            keeper: Keeper::Umu,
        };
    }
    RunnerPart {
        name: build.name.clone(),
        version: None,
        keeper: Keeper::Steam,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_version_is_its_depots() {
        let text = "#Name\tVersion\t\tRuntime\tRuntime_Version\tComment\ndepot\t4.0.20261110.268882\t\t\t# Overall version number\npressure-vessel\t0.20261110.0\n";
        assert_eq!(depot_version(text).as_deref(), Some("4.0.20261110.268882"));
        assert_eq!(depot_version("nothing"), None);
    }

    #[test]
    fn ge_proton_is_named_apart_from_its_version() {
        let build = skiff_runner::ProtonBuild {
            name: "GE-Proton11-16-x86_64".into(),
            path: "/steam/compatibilitytools.d/GE-Proton11-16-x86_64".into(),
        };
        assert_eq!(proton_part(&build).version.as_deref(), Some("11-16"));
        let arm = skiff_runner::ProtonBuild {
            name: "GE-Proton11-19-aarch64".into(),
            path: "/steam/compatibilitytools.d/GE-Proton11-19-aarch64".into(),
        };
        assert_eq!(proton_part(&arm).version.as_deref(), Some("11-19"));
        let default = skiff_runner::ProtonBuild {
            name: "GE-Proton10-25".into(),
            path: "/data/Steam/compatibilitytools.d/GE-Proton10-25".into(),
        };
        let part = proton_part(&default);
        assert_eq!(part.name, "GE-Proton");
        assert_eq!(part.version.as_deref(), Some("10-25"));
        assert_eq!(part.keeper, Keeper::Umu);
        let other = skiff_runner::ProtonBuild {
            name: "Proton-CachyOS Latest".into(),
            path: "/data/Steam/compatibilitytools.d/Proton-CachyOS Latest".into(),
        };
        assert_eq!(proton_part(&other).keeper, Keeper::Steam);
    }

    /// As Fortnite runs: its anti-cheat's program carries the mark, the game
    /// it starts shows none, and the service stays out of it.
    #[test]
    fn a_game_its_anti_cheat_hides_is_found_by_its_parent() {
        let stat = |pid, parent, session| Stat {
            pid,
            parent,
            session,
            ticks: 0,
        };
        let all = [
            stat(27, 2, 5),         // skiffd
            stat(1622, 27, 5),      // umu-run, marked
            stat(1884, 1673, 1884), // the anti-cheat, marked
            stat(1892, 1884, 1884), // the game
            stat(1900, 1, 1884),    // what it started, its parent gone
            stat(40, 1, 40),        // someone else's
        ];
        let mut found = with_relatives(vec![1622, 1884], &all);
        found.sort_unstable();
        assert_eq!(found, [1622, 1884, 1892, 1900]);
        assert_eq!(
            Stat::parse(7, "7 (Game (x) 1) S 3 4 5 0 -1 0 0 0 0 0 120 30 0 0"),
            Some(Stat {
                pid: 7,
                parent: 3,
                session: 5,
                ticks: 150
            })
        );
    }

    #[test]
    fn wine_processes_are_told_by_their_prefix() {
        let environment = b"HOME=/home/a\0WINEPREFIX=/data/prefixes/epic-Sugar/pfx/\0X=1\0";
        assert!(uses_prefix(
            environment,
            Path::new("/data/prefixes/epic-Sugar")
        ));
        assert!(!uses_prefix(
            environment,
            Path::new("/data/prefixes/epic-Other")
        ));
        assert!(!uses_prefix(b"HOME=/home/a\0", Path::new("/data")));
        let steam = b"STEAM_COMPAT_DATA_PATH=/steam/steamapps/compatdata/413150\0";
        assert!(uses_prefix(
            steam,
            Path::new("/steam/steamapps/compatdata/413150")
        ));
        assert!(!uses_prefix(
            steam,
            Path::new("/steam/steamapps/compatdata/620")
        ));
    }

    #[test]
    fn a_proc_stat_identifies_its_process_group() {
        assert_eq!(
            process_group_of("126281 (desk job) S 126210 126199 124698 0"),
            Some(126199)
        );
        assert_eq!(process_group_of("incomplete"), None);
    }

    #[test]
    fn a_new_prefix_is_one_folder_for_umu_and_proton() {
        let folder = tempfile::tempdir().unwrap();
        let prefix = folder.path().join("steam-1030300");
        ready_prefix_folder(&prefix).unwrap();
        // What's put in before Proton runs is where Proton looks.
        std::fs::create_dir_all(prefix.join("drive_c/users/steamuser")).unwrap();
        assert!(prefix.join("pfx/drive_c/users/steamuser").is_dir());
        ready_prefix_folder(&prefix).unwrap();
        // Steam's own `compatdata`, with `pfx` a folder: left as it is.
        let compatdata = folder.path().join("compatdata/620");
        std::fs::create_dir_all(compatdata.join("pfx/drive_c")).unwrap();
        ready_prefix_folder(&compatdata).unwrap();
        assert!(!compatdata.join("pfx").is_symlink());
    }

    #[test]
    fn a_prefix_is_made_once_it_has_a_c_drive() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!prefix_made(folder.path()));
        std::fs::create_dir_all(folder.path().join("pfx/drive_c")).unwrap();
        assert!(prefix_made(folder.path()));
    }
}
