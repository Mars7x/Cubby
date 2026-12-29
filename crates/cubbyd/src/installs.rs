//! Running the download queue: installing, updating, checking and removing
//! games, one job at a time, on a thread of its own (`cubby-install` does
//! the work; this fetches what it needs and keeps the library and queue in
//! step).
//!
//! A running job reports its progress several times a second, in memory
//! only; its state changes (running, paused, finished, failed) are saved.
//! Pausing or cancelling asks the running job to stop; it stops between
//! pieces, and a paused install carries on from its last finished file.

use crate::Service;
use crate::services::{Build, BuildFiles, Installs};
use cubby_core::{
    ByteCount, GameId, InstallState, Installation, Job, JobId, JobKind, JobState, Platform,
    Progress, ProgressPhase,
};
use cubby_install::{Control, Ended, Plan};
use cubby_proto::{Error, ErrorKind, Event, Response};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// How often a running job's progress is reported.
const REPORT_EVERY: Duration = Duration::from_millis(300);

/// The runner's state, shared with requests.
#[derive(Debug, Default)]
pub(crate) struct Runner {
    /// The job running, and how to stop it.
    current: Option<(JobId, Arc<Control>)>,
    /// Wakes the runner when a job is queued.
    wake: Option<mpsc::Sender<()>>,
}

/// Starts the thread that runs the queue.
pub fn start_installs(service: Arc<Service>) {
    set_speed_limit(service.preferences().get().speed_limit);
    let (wake, woken) = mpsc::channel();
    service.runner().wake = Some(wake);
    // Held weakly, so it ends with the service.
    let weak = Arc::downgrade(&service);
    let started = std::thread::Builder::new()
        .name("installs".into())
        .spawn(move || {
            loop {
                let Some(service) = weak.upgrade() else {
                    return;
                };
                // A job that changes a game's files waits while it's played,
                // and runs once it exits (`Service::exited` wakes this).
                let next = service
                    .jobs()
                    .next_queued(|job| service.waits_for_play(&job.kind));
                if let Some(job) = next {
                    service.run(job);
                    continue;
                }
                drop(service);
                if let Err(mpsc::RecvTimeoutError::Disconnected) =
                    woken.recv_timeout(Duration::from_secs(60))
                {
                    return;
                }
            }
        });
    if let Err(err) = started {
        eprintln!("cubbyd: couldn’t start the install queue: {err}");
    }
}

/// The download speed limit every install and update keeps to, together:
/// the user's preference, applied at once to a download under way.
static SPEED_LIMIT: cubby_install::Limit = cubby_install::Limit::new();

/// Files a verify checks: the game's (or its DLC `dlc`'s), as installed at
/// `version` in `path`.
#[derive(Clone, Copy)]
struct Checked<'a> {
    dlc: Option<&'a str>,
    path: &'a Path,
    whole: &'a Plan,
    version: &'a str,
}

/// A download's control, kept to the speed limit the user set: what's
/// downloaded outside the queue (Steam's shared installers, anti-cheat
/// runtimes) as well as its jobs.
// Only Steam downloads outside the queue yet.
#[cfg_attr(not(feature = "steam"), allow(dead_code))]
pub(crate) fn limited_control() -> Control {
    Control::limited(&SPEED_LIMIT)
}

/// Applies the speed limit preference (`None`: no limit).
pub(crate) fn set_speed_limit(limit: Option<ByteCount>) {
    SPEED_LIMIT.set(limit.map(|limit| limit.0).filter(|bytes| *bytes > 0));
}

/// Space kept free on the drive beyond what an install needs, so it never
/// fills the drive to the last byte.
const HEADROOM: u64 = 500_000_000;

/// Refuses to start writing `plan` into `folder` unless its drive has room
/// for what's still to write, and [`HEADROOM`] besides.
pub(crate) fn check_space(plan: &Plan, folder: &Path) -> Result<(), Error> {
    let needed = cubby_install::space_needed(plan, folder);
    if needed == 0 {
        return Ok(());
    }
    // The folder may not exist yet: its nearest existing parent is on the
    // same drive.
    let existing = folder
        .ancestors()
        .find(|path| path.exists())
        .unwrap_or(Path::new("/"));
    let free = match rustix::fs::statvfs(existing) {
        Ok(stats) => stats.f_bavail.saturating_mul(stats.f_frsize),
        // Unknown: let it try, and fail on a full drive if it comes to that.
        Err(_) => return Ok(()),
    };
    if needed.saturating_add(HEADROOM) > free {
        return Err(Error::new(
            ErrorKind::Io,
            format!(
                "Not enough room on the drive: needs {}, {} free",
                ByteCount(needed.saturating_add(HEADROOM)),
                ByteCount(free),
            ),
        ));
    }
    Ok(())
}

/// How an add-on that's a DLC is named among a game's options: `dlc:` and
/// its app name.
pub(crate) const DLC_PREFIX: &str = "dlc:";

/// A game's options split into its build's optional parts and its DLC (by
/// app name).
fn split_options(options: &[String]) -> (Vec<String>, Vec<String>) {
    let mut parts = Vec::new();
    let mut dlc = Vec::new();
    for option in options {
        match option.strip_prefix(DLC_PREFIX) {
            Some(app) => dlc.push(app.to_owned()),
            None => parts.push(option.clone()),
        }
    }
    (parts, dlc)
}

fn failed(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Store, message)
}

/// Interrupted moves live in their own folder, never in the final path.
/// Only reuse or discard a folder marked for this job and this source.
struct MoveStage {
    root: PathBuf,
    source: PathBuf,
}

impl MoveStage {
    fn new(to: &Path, id: JobId, from: &Path) -> Self {
        Self {
            root: to.join(format!(".cubby-move-{}", id.0)),
            source: from.to_owned(),
        }
    }

    fn ours(&self) -> bool {
        std::fs::symlink_metadata(&self.root).is_ok_and(|meta| meta.is_dir())
            && std::fs::read(self.root.join("source"))
                .is_ok_and(|bytes| bytes == self.source.as_os_str().as_encoded_bytes())
    }

    fn prepare(&self) -> std::io::Result<PathBuf> {
        match std::fs::create_dir(&self.root) {
            Ok(()) => std::fs::write(
                self.root.join("source"),
                self.source.as_os_str().as_encoded_bytes(),
            )?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && self.ours() => {}
            Err(e) => return Err(e),
        }
        Ok(self.root.join("files"))
    }

    fn discard(&self) {
        if self.ours() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

impl Service {
    pub(crate) fn runner(&self) -> MutexGuard<'_, Runner> {
        crate::util::lock(&self.runner)
    }

    /// Queues an update for each installed game its store has a newer build
    /// of, where the game updates on its own: its own choice, else its
    /// store's ("Update Steam games on their own"). One already queued or
    /// running is left as it is. Run whenever that could change: a store's
    /// check finding updates, or a choice changing. Every store's games go
    /// through here, so each follows its own switch, whichever store's
    /// check ran.
    pub(crate) fn queue_updates(&self) {
        let preferences = self.preferences().get().clone();
        let due: Vec<GameId> = self
            .library()
            .entries()
            .filter(|entry| {
                entry
                    .game
                    .install
                    .installation()
                    .is_some_and(|installation| installation.update.is_some())
            })
            .filter(|entry| {
                let settings = entry.settings(&preferences.new_games);
                preferences.updates_game(entry.game.id.source(), &settings)
            })
            .map(|entry| entry.game.id.clone())
            .collect();
        for game in due {
            let _ = self.queue(JobKind::Update { game });
        }
    }

    /// Queues a job for `kind`'s game, if it has none unfinished, and wakes
    /// the runner.
    pub(crate) fn queue(&self, kind: JobKind) -> Result<Response, Error> {
        if let Some(game) = kind.game() {
            // Only a service whose games Cubby installs.
            crate::services::installs(game.source())?;
            let busy = self
                .jobs()
                .list()
                .iter()
                .any(|job| job.kind.game() == Some(game) && !job.state.is_over());
            if busy {
                return Err(Error::new(
                    ErrorKind::WrongState,
                    "this game already has a download waiting or running",
                ));
            }
            let installed = self
                .library()
                .get(game)
                .map(|entry| entry.game.install.installation().is_some());
            match (&kind, installed) {
                (_, None) => {
                    return Err(Error::new(
                        ErrorKind::UnknownGame,
                        format!("no game {game} in the library"),
                    ));
                }
                (JobKind::Install { .. }, Some(true)) => {
                    return Err(Error::new(ErrorKind::WrongState, "it’s already installed"));
                }
                (
                    JobKind::Update { .. }
                    | JobKind::Verify { .. }
                    | JobKind::Move { .. }
                    | JobKind::Uninstall { .. }
                    | JobKind::ChangeAddOns { .. },
                    Some(false),
                ) => {
                    return Err(Error::new(ErrorKind::WrongState, "it isn’t installed"));
                }
                _ => {}
            }
        }
        if let JobKind::Install { game, path, .. } = &kind {
            self.check_install_folder(game, path)?;
        }
        let job = self.jobs().add(kind)?;
        let id = job.id;
        self.publish(Event::JobChanged(job));
        self.wake_runner();
        Ok(Response::Queued(id))
    }

    /// Tells the desktop how a job of `kind` ended, if it's worth telling.
    fn notify(&self, kind: &JobKind, outcome: &crate::notify::Outcome<'_>) {
        let Some(game) = kind.game() else { return };
        let Some(title) = self
            .library()
            .get(game)
            .map(|entry| entry.game.title.clone())
        else {
            return;
        };
        // A failure is shown where it says why, with Retry: Downloads.
        let what = match outcome {
            crate::notify::Outcome::Finished => cubby_proto::Shown::Game(game.clone()),
            crate::notify::Outcome::Failed(_) => cubby_proto::Shown::Downloads,
        };
        if let Some((title, body)) = crate::notify::message(kind, &title, outcome) {
            crate::notify::send(self, game, what, title, body);
        }
    }

    /// Whether a job of `kind` must wait for its game to be quit: it
    /// changes the files of a game being played or started.
    pub(crate) fn waits_for_play(&self, kind: &JobKind) -> bool {
        match kind {
            JobKind::Update { game }
            | JobKind::ChangeAddOns { game, .. }
            | JobKind::Verify { game }
            | JobKind::Move { game, .. }
            | JobKind::Uninstall { game, .. } => self.playing(game),
            JobKind::Install { .. } | JobKind::Runner { .. } => false,
        }
    }

    /// Whether a job changing `game`'s files is running now, so it can't
    /// be started meanwhile. A queued or paused one changes nothing yet:
    /// files are staged and moved into place together at the end.
    pub(crate) fn changing_files(&self, game: &GameId) -> bool {
        self.jobs().list().iter().any(|job| {
            job.kind.game() == Some(game)
                && matches!(job.state, JobState::Running(_))
                && !matches!(job.kind, JobKind::Install { .. })
        })
    }

    /// Wakes the runner to look at the queue again.
    pub(crate) fn wake_runner(&self) {
        if let Some(wake) = &self.runner().wake {
            let _ = wake.send(());
        }
    }

    /// Asks job `id` to stop, if it's the one running.
    /// Changes an installed game's add-ons to `options`: its optional parts
    /// as an update to the new choice would, then each DLC added installed
    /// and each dropped removed.
    fn change_add_ons(
        &self,
        id: JobId,
        game: &GameId,
        options: &[String],
        control: &Control,
    ) -> Result<Ended, Error> {
        let (installed, _) = self.installed_choice(game);
        let (old_parts, old_dlc) = split_options(&installed);
        let (new_parts, new_dlc) = split_options(options);
        let same = |a: &[String], b: &[String]| {
            a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
        };
        if !same(&old_parts, &new_parts) {
            let mut choice = new_parts.clone();
            choice.extend(old_dlc.iter().map(|app| format!("{DLC_PREFIX}{app}")));
            if self.update(id, game, Some(choice), control)? == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        }
        let path = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()))
            .ok_or_else(|| failed("it isn’t installed"))?;
        for app in new_dlc.iter().filter(|app| !old_dlc.contains(app)) {
            if self.install_dlc(id, game, &path, app, control)? == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        }
        for app in old_dlc.iter().filter(|app| !new_dlc.contains(app)) {
            self.remove_dlc(game, &path, app)?;
            self.record_dlc(game, app, false)?;
        }
        Ok(Ended::Finished)
    }

    /// Where the kept record of an installed `game`, or of its add-on
    /// `add_on`, is.
    fn record_file(&self, game: &GameId, add_on: Option<&str>) -> Option<PathBuf> {
        crate::services::installs(game.source())
            .ok()?
            .record_file(self, game, add_on)
    }

    /// The kept record of an installed `game` (or its add-on), read back.
    fn kept(&self, game: &GameId, add_on: Option<&str>) -> Option<BuildFiles> {
        let bytes = std::fs::read(self.record_file(game, add_on)?).ok()?;
        crate::services::installs(game.source())
            .ok()?
            .read_record(&bytes)
            .ok()
    }

    /// Keeps `build`'s record as `game`'s (or its add-on's).
    fn keep_record(&self, game: &GameId, add_on: Option<&str>, build: &Build) -> Result<(), Error> {
        let Some(file) = self.record_file(game, add_on) else {
            return Ok(());
        };
        crate::disk::write_atomically(&file, &build.record).map_err(|err| {
            Error::new(
                ErrorKind::Io,
                format!("couldn’t keep the build’s record: {err}"),
            )
        })
    }

    /// Installs `game`'s DLC `app` into the game's folder `path`, and
    /// notes it in the game's record.
    fn install_dlc(
        &self,
        id: JobId,
        game: &GameId,
        path: &Path,
        app: &str,
        control: &Control,
    ) -> Result<Ended, Error> {
        let build =
            installs_for(game)?.build(self, game, Some(app), self.installed_platform(game))?;
        let plan = build.files.plan.clone();
        check_space(&plan, path)?;
        let ended = self
            .watch(id, ProgressPhase::Downloading, plan.size(), control, || {
                cubby_install::install(&plan, path, build.chunks.as_ref(), control)
            })
            .map_err(|err| failed(err.0))?;
        if ended == Ended::Stopped {
            return Ok(ended);
        }
        self.keep_record(game, Some(app), &build)?;
        self.record_dlc(game, app, true)?;
        Ok(Ended::Finished)
    }

    /// Brings `game`'s installed DLC `app` up to its latest build.
    fn update_dlc(
        &self,
        id: JobId,
        game: &GameId,
        path: &Path,
        app: &str,
        control: &Control,
    ) -> Result<Ended, Error> {
        let old = self.kept(game, Some(app));
        let build =
            installs_for(game)?.build(self, game, Some(app), self.installed_platform(game))?;
        let Some(old) = old else {
            return self.install_dlc(id, game, path, app, control);
        };
        if old.version == build.files.version {
            return Ok(Ended::Finished);
        }
        let new = &build.files.plan;
        let mut changed = new.only(|file| sha1_of(&old.plan, &file.path) != Some(file.sha1));
        // What's unchanged inside a changed file is read from the build
        // there, not downloaded again.
        changed.reuse(&old.plan);
        check_space(&changed, path)?;
        let ended = self
            .watch(
                id,
                ProgressPhase::Downloading,
                changed.size(),
                control,
                || cubby_install::install(&changed, path, build.chunks.as_ref(), control),
            )
            .map_err(|err| failed(err.0))?;
        if ended == Ended::Stopped {
            return Ok(ended);
        }
        // What the new build doesn't have goes; its links and folders stay.
        cubby_install::remove_gone(&old.plan, new, path).map_err(|err| failed(err.0))?;
        let _ = self.keep_record(game, Some(app), &build);
        Ok(Ended::Finished)
    }

    /// Removes `game`'s DLC `app`'s files from the game's folder `path`,
    /// with its kept record.
    fn remove_dlc(&self, game: &GameId, path: &Path, app: &str) -> Result<(), Error> {
        if let Some(old) = self.kept(game, Some(app)) {
            cubby_install::remove(&old.plan, path).map_err(|err| failed(err.0))?;
        }
        if let Some(file) = self.record_file(game, Some(app)) {
            let _ = std::fs::remove_file(file);
        }
        Ok(())
    }

    /// Notes in `game`'s record that its DLC `app` is installed, or isn't.
    fn record_dlc(&self, game: &GameId, app: &str, installed: bool) -> Result<(), Error> {
        let id = format!("{DLC_PREFIX}{app}");
        let changed = self.edit_library(|entries| {
            let entry = entries.get_mut(game)?;
            let InstallState::Installed(installation) = &mut entry.game.install else {
                return None;
            };
            installation.options.retain(|option| *option != id);
            if installed {
                installation.options.push(id.clone());
            }
            Some(entry.game.clone())
        })?;
        if let Some(changed) = changed {
            self.publish(Event::GameChanged(Box::new(changed)));
        }
        Ok(())
    }

    /// The optional parts an installed game was installed with, and the
    /// install tags that made (`None`: the whole build).
    fn installed_choice(&self, game: &GameId) -> (Vec<String>, Option<BTreeSet<String>>) {
        self.library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().cloned())
            .map_or((Vec::new(), None), |installation| {
                (
                    installation.options,
                    installation.tags.map(|tags| tags.into_iter().collect()),
                )
            })
    }

    /// Once a Linux game's files have changed (installed, updated, checked,
    /// moved), the programs in them that should run can: Steam's depots
    /// don't mark them. Once then, not at every start: a big game's folder
    /// is a long walk.
    fn programs_runnable(&self, kind: &JobKind) {
        if matches!(kind, JobKind::Uninstall { .. } | JobKind::Runner { .. }) {
            return;
        }
        let Some(game) = kind.game() else { return };
        let installation = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().cloned());
        if let Some(installation) = installation
            && installation.platform == cubby_core::Platform::Linux
        {
            crate::launch::make_native_programs_runnable(&installation.path);
        }
    }

    /// Where an unfinished install's manifest is kept, beside installed
    /// games' manifests.
    fn pending_manifest(&self, game: &GameId) -> Option<PathBuf> {
        self.record_file(game, None)
            .map(|file| file.with_extension("pending"))
    }

    fn forget_pending(&self, game: &GameId) {
        if let Some(pending) = self.pending_manifest(game) {
            let _ = std::fs::remove_file(pending);
        }
    }

    /// Cancels job `id` (`Request::Cancel`): a running one stops and its
    /// run removes what it wrote; an install not running (waiting, paused,
    /// failed) has its files removed here, from the manifest it kept: the
    /// game's files, its progress record and the folders they leave empty.
    /// Files of the player's own in its folder stay.
    pub(crate) fn cancel_job(&self, id: JobId) -> Result<(), Error> {
        let job = self.jobs().get(id).cloned();
        let running = self
            .runner()
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == id);
        self.jobs().cancel(id)?;
        self.stop_job(id);
        self.publish(Event::JobRemoved(id));
        if running {
            return Ok(());
        }
        // A finished job is the game itself: clearing it from the list
        // leaves it be.
        let Some(job) = job.filter(|job| job.state != JobState::Finished) else {
            return Ok(());
        };
        match &job.kind {
            JobKind::Install { game, path, .. } => self.discard_install(game, path),
            JobKind::Move { game, to } => {
                if let Some(from) = self.installed_path(game) {
                    MoveStage::new(to, id, &from).discard();
                }
            }
            // An update, repair or change of add-ons given up: what it
            // staged goes, and the game stays the build it was.
            JobKind::Update { game }
            | JobKind::Verify { game }
            | JobKind::ChangeAddOns { game, .. } => {
                if let Some(path) = self.installed_path(game) {
                    cubby_install::discard(&path);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Refuses a folder to install `game` into that isn't free: one with
    /// files in it, or another game's. A cancelled install removes what it
    /// wrote by name, so a folder shared with other files could lose them.
    fn check_install_folder(&self, game: &GameId, path: &Path) -> Result<(), Error> {
        let taken = |why: &str| {
            Err(Error::new(
                ErrorKind::WrongState,
                format!("{} {why}: choose another folder", path.display()),
            ))
        };
        let other = self.library().games().find_map(|other| {
            let installed = other.install.installation()?;
            (other.id != *game
                && (installed.path.starts_with(path) || path.starts_with(&installed.path)))
            .then(|| other.title.clone())
        });
        if let Some(title) = other {
            return taken(&format!("holds {title}"));
        }
        // Empty, or holding only what an earlier attempt left (`.cubby`).
        let busy = std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| entry.file_name() != ".cubby");
        if busy {
            return taken("already has files in it");
        }
        Ok(())
    }

    /// Where `game` is installed, if it is.
    fn installed_path(&self, game: &GameId) -> Option<PathBuf> {
        self.library()
            .get(game)
            .and_then(|entry| entry.game.install.installation())
            .map(|installation| installation.path.clone())
    }

    /// Removes an unfinished install of `game` from `path`.
    fn discard_install(&self, game: &GameId, path: &Path) {
        let files = self
            .pending_manifest(game)
            .and_then(|pending| std::fs::read(pending).ok())
            .and_then(|bytes| {
                crate::services::installs(game.source())
                    .ok()?
                    .read_record(&bytes)
                    .ok()
            });
        match files {
            Some(files) => {
                let _ = cubby_install::remove(&files.plan, path);
            }
            // It never started writing: at most an empty folder.
            None => {
                let _ = std::fs::remove_dir(path.join(".cubby"));
                let _ = std::fs::remove_dir(path);
            }
        }
        self.forget_pending(game);
    }

    pub(crate) fn stop_job(&self, id: JobId) {
        if let Some((running, control)) = &self.runner().current
            && *running == id
        {
            control.stop();
        }
    }

    /// Runs one job to its end: finished, stopped, or failed.
    fn run(&self, job: Job) {
        let control = Arc::new(Control::limited(&SPEED_LIMIT));
        self.runner().current = Some((job.id, control.clone()));
        let started = self.set_job(
            job.id,
            JobState::Running(Progress::starting(
                ProgressPhase::Preparing,
                ByteCount::ZERO,
            )),
        );
        let result = if started {
            // The queue held it back while its game was played; this
            // catches a start in the moment between.
            if self.waits_for_play(&job.kind) {
                Err(Error::new(
                    ErrorKind::WrongState,
                    "it’s running: quit it, then try again",
                ))
            } else {
                match &job.kind {
                    JobKind::Install {
                        game,
                        platform,
                        path,
                        options,
                    } => self.install(job.id, game, *platform, path, options, &control),
                    JobKind::Update { game } => self.update(job.id, game, None, &control),
                    JobKind::ChangeAddOns { game, options } => {
                        self.change_add_ons(job.id, game, options, &control)
                    }
                    JobKind::Verify { game } => self.verify(job.id, game, &control),
                    JobKind::Move { game, to } => self.move_game(job.id, game, to, &control),
                    JobKind::Uninstall { game, with_data } => self.uninstall(game, *with_data),
                    JobKind::Runner { .. } => Err(Error::new(
                        ErrorKind::Unsupported,
                        "this version of cubbyd can’t install runners yet",
                    )),
                }
            }
        } else {
            Ok(Ended::Stopped)
        };
        self.runner().current = None;
        let now = self.jobs().get(job.id).cloned();
        match (result, now) {
            // Cancelled while it ran: it's gone from the list already.
            (_, None) => {
                if let JobKind::Move { game, to } = &job.kind
                    && let Some(from) = self.installed_path(game)
                {
                    MoveStage::new(to, job.id, &from).discard();
                }
            }
            (Ok(Ended::Finished), Some(_)) => {
                self.programs_runnable(&job.kind);
                self.set_job(job.id, JobState::Finished);
                self.notify(&job.kind, &crate::notify::Outcome::Finished);
            }
            (Ok(Ended::Stopped), Some(now)) => {
                // Paused by the user; otherwise (stopped by something else)
                // it waits, paused, where it was.
                if let JobState::Running(progress) = now.state {
                    self.set_job(job.id, JobState::Paused(progress));
                }
            }
            (Err(err), Some(_)) => {
                self.notify(&job.kind, &crate::notify::Outcome::Failed(&err.message));
                self.set_job(
                    job.id,
                    JobState::Failed {
                        message: err.message,
                    },
                );
            }
        }
    }

    /// Sets a job's state and tells subscribers; false if it's gone.
    fn set_job(&self, id: JobId, state: JobState) -> bool {
        match self.jobs().set_state(id, state) {
            Ok(job) => {
                self.publish(Event::JobChanged(job));
                true
            }
            Err(_) => false,
        }
    }

    /// Runs `work` while reporting `control`'s progress through `phase`,
    /// out of `total` bytes, several times a second.
    fn watch<T: Send>(
        &self,
        id: JobId,
        phase: ProgressPhase,
        total: u64,
        control: &Control,
        work: impl FnOnce() -> T + Send,
    ) -> T {
        std::thread::scope(|scope| {
            let running = scope.spawn(work);
            let mut last = (Instant::now(), control.done(), control.downloaded());
            let mut network = 0f64;
            while !running.is_finished() {
                std::thread::sleep(REPORT_EVERY);
                let now = (Instant::now(), control.done(), control.downloaded());
                let seconds = now.0.duration_since(last.0).as_secs_f64().max(0.001);
                // Smoothed, so the speed shown doesn't jump about.
                network = network * 0.7 + now.2.saturating_sub(last.2) as f64 / seconds * 0.3;
                last = now;
                let progress = Progress {
                    phase,
                    done: ByteCount(now.1.min(total)),
                    total: ByteCount(total),
                    network_per_second: ByteCount(network as u64),
                };
                let job = self.jobs().set_progress(id, progress);
                if let Some(job) = job {
                    self.publish(Event::JobChanged(job));
                }
            }
            running
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }

    fn install(
        &self,
        id: JobId,
        game: &GameId,
        platform: Platform,
        path: &Path,
        options: &[String],
        control: &Control,
    ) -> Result<Ended, Error> {
        let installs = installs_for(game)?;
        let build = installs.build(self, game, None, platform)?;
        let tags = installs.chosen_tags(&build, options)?;
        let plan = build.files.chosen(tags.as_ref());
        check_space(&plan, path)?;
        // Kept while the install is unfinished, so cancelling it at any
        // point (paused, failed, waiting) can remove what it wrote.
        if let Some(pending) = self.pending_manifest(game) {
            let _ = crate::disk::write_atomically(&pending, &build.record);
        }
        let ended = self
            .watch(id, ProgressPhase::Downloading, plan.size(), control, || {
                cubby_install::install(&plan, path, build.chunks.as_ref(), control)
            })
            .map_err(|err| failed(err.0))?;
        if ended == Ended::Stopped {
            // Cancelled, not paused: its files go.
            if self.jobs().get(id).is_none() {
                let _ = cubby_install::remove(&plan, path);
                self.forget_pending(game);
            }
            return Ok(ended);
        }
        let (parts, dlc) = split_options(options);
        self.installed(game, path, &build, &parts, tags, platform)?;
        self.forget_pending(game);
        // Then the DLC ticked, each into the game's folder.
        for app in dlc {
            if self.install_dlc(id, game, path, &app, control)? == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        }
        Ok(Ended::Finished)
    }

    /// Brings `game` up to the store's latest build, with its optional
    /// parts as installed or, with `choice`, as chosen; then its DLC up to
    /// theirs.
    fn update(
        &self,
        id: JobId,
        game: &GameId,
        choice: Option<Vec<String>>,
        control: &Control,
    ) -> Result<Ended, Error> {
        let (path, old) = self.installed_record(game)?;
        let (installed_options, old_tags) = self.installed_choice(game);
        let options = choice.unwrap_or_else(|| installed_options.clone());
        let installs = installs_for(game)?;
        let platform = self.installed_platform(game);
        let build = installs.build(self, game, None, platform)?;
        // The same parts as before, as the new build names their tags.
        let tags = installs.chosen_tags(&build, &options)?;
        let new = build.files.chosen(tags.as_ref());
        let mut changed = new.only(|file| sha1_of(&old.plan, &file.path) != Some(file.sha1));
        // What's unchanged inside a changed file is read from the build
        // there, not downloaded again.
        changed.reuse(&old.plan);
        check_space(&changed, &path)?;
        let ended = self
            .watch(
                id,
                ProgressPhase::Downloading,
                changed.size(),
                control,
                || cubby_install::install(&changed, &path, build.chunks.as_ref(), control),
            )
            .map_err(|err| failed(err.0))?;
        if ended == Ended::Stopped {
            // Cancelled, not paused: what it staged goes; the game stays
            // the build it was.
            if self.jobs().get(id).is_none() {
                cubby_install::discard(&path);
            }
            return Ok(ended);
        }
        // Files the new build (as chosen) doesn't have go. Its links and
        // folders stay: the old build's list names most of them too.
        cubby_install::remove_gone(&old.chosen(old_tags.as_ref()), &new, &path)
            .map_err(|err| failed(err.0))?;
        // The DLC installed stays in the record as it is.
        let (_, dlc) = split_options(&installed_options);
        let (parts, _) = split_options(&options);
        let mut record = parts;
        record.extend(dlc.iter().map(|app| format!("{DLC_PREFIX}{app}")));
        self.installed(game, &path, &build, &record, tags, platform)?;
        for app in dlc {
            if self.update_dlc(id, game, &path, &app, control)? == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        }
        Ok(Ended::Finished)
    }

    /// Moves an installed game into `to`: renamed where `to` is on the same
    /// drive, at once; else copied (with progress), the library pointed at
    /// the copy, and only then the original removed, so the game is never
    /// lost track of. Stopped part-way, the staged copy stays for a retry.
    fn move_game(
        &self,
        id: JobId,
        game: &GameId,
        to: &Path,
        control: &Control,
    ) -> Result<Ended, Error> {
        let from = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()))
            .ok_or_else(|| Error::new(ErrorKind::WrongState, "it isn’t installed"))?;
        let name = from
            .file_name()
            .ok_or_else(|| Error::new(ErrorKind::Invalid, "its folder has no name"))?;
        let target = to.join(name);
        if target == from {
            return Ok(Ended::Finished);
        }
        if target.exists() {
            return Err(Error::new(
                ErrorKind::WrongState,
                format!("{} is there already", target.display()),
            ));
        }
        std::fs::create_dir_all(to).map_err(|err| {
            Error::new(
                ErrorKind::Io,
                format!("couldn’t create {}: {err}", to.display()),
            )
        })?;
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        match renameat_with(CWD, &from, CWD, &target, RenameFlags::NOREPLACE) {
            Ok(()) => {}
            Err(rustix::io::Errno::XDEV) => {
                let stage = MoveStage::new(to, id, &from);
                let partial = stage
                    .prepare()
                    .map_err(|err| Error::new(ErrorKind::Io, err.to_string()))?;
                let total = cubby_install::tree_size(&from);
                let needed = total.saturating_sub(cubby_install::tree_size(&partial));
                let room = to
                    .ancestors()
                    .find(|path| path.exists())
                    .and_then(|path| rustix::fs::statvfs(path).ok())
                    .map_or(u64::MAX, |stats| {
                        stats.f_bavail.saturating_mul(stats.f_frsize)
                    });
                if room < needed.saturating_add(HEADROOM) {
                    return Err(Error::new(
                        ErrorKind::Io,
                        format!(
                            "{} needs {}, and that drive has {} free",
                            game,
                            cubby_core::ByteCount(needed),
                            cubby_core::ByteCount(room)
                        ),
                    ));
                }
                let ended = self
                    .watch(id, ProgressPhase::Moving, total, control, || {
                        cubby_install::resume_tree(&from, &partial, control)
                    })
                    .map_err(|err| failed(err.0))?;
                if ended == Ended::Stopped || control.stopping() || self.jobs().get(id).is_none() {
                    return Ok(Ended::Stopped);
                }
                renameat_with(CWD, &partial, CWD, &target, RenameFlags::NOREPLACE).map_err(
                    |err| Error::new(ErrorKind::Io, format!("couldn’t finish moving: {err}")),
                )?;
                // The new name must reach disk before we remove the original.
                std::fs::File::open(to)
                    .and_then(|dir| dir.sync_all())
                    .map_err(|err| Error::new(ErrorKind::Io, format!("couldn’t sync move: {err}")))?;
                stage.discard();
                // The copy is whole: the library follows it first, so a
                // failure removing the original can't lose the game.
                self.moved(game, &from, &target)?;
                if let Err(err) = std::fs::remove_dir_all(&from) {
                    return Err(Error::new(
                        ErrorKind::Io,
                        format!(
                            "it’s moved, but its old folder {} couldn’t all be removed: {err}",
                            from.display()
                        ),
                    ));
                }
                return Ok(Ended::Finished);
            }
            Err(err) => {
                return Err(Error::new(
                    ErrorKind::Io,
                    format!("couldn’t move it: {err}"),
                ));
            }
        }
        self.moved(game, &from, &target)?;
        Ok(Ended::Finished)
    }

    /// Points the library at `game`'s folder moved from `from` to `target`.
    fn moved(&self, game: &GameId, from: &Path, target: &Path) -> Result<(), Error> {
        let changed = self.edit_library(|entries| {
            entries.get_mut(game).map(|entry| {
                if let InstallState::Installed(installation) = &mut entry.game.install {
                    installation.path = target.to_owned();
                }
                if let Some(program) = &entry.executable
                    && let Ok(inside) = program.strip_prefix(from)
                {
                    entry.executable = Some(target.join(inside));
                }
                entry.game.clone()
            })
        })?;
        if let Some(game) = changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        Ok(())
    }

    /// Checks `game`'s files and its DLC's against their records, and
    /// repairs those damaged from the same build.
    fn verify(&self, id: JobId, game: &GameId, control: &Control) -> Result<Ended, Error> {
        let (path, kept) = self.installed_record(game)?;
        // Only what was installed: parts left out aren't missing.
        let (options, tags) = self.installed_choice(game);
        let whole = kept.chosen(tags.as_ref());
        let game_files = Checked {
            dlc: None,
            path: &path,
            whole: &whole,
            version: &kept.version,
        };
        if self.check_and_repair(id, game, &game_files, control)? == Ended::Stopped {
            return Ok(Ended::Stopped);
        }
        for app in split_options(&options).1 {
            let Some(dlc) = self.kept(game, Some(&app)) else {
                continue;
            };
            let dlc_files = Checked {
                dlc: Some(&app),
                path: &path,
                whole: &dlc.plan,
                version: &dlc.version,
            };
            let ended = self.check_and_repair(id, game, &dlc_files, control)?;
            if ended == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        }
        Ok(Ended::Finished)
    }

    /// Checks `files` of `game`; downloads again those damaged or missing,
    /// from the same build, then checks those once more.
    fn check_and_repair(
        &self,
        id: JobId,
        game: &GameId,
        files: &Checked<'_>,
        control: &Control,
    ) -> Result<Ended, Error> {
        let Checked {
            dlc,
            path,
            whole,
            version,
        } = *files;
        let bad = self.watch(id, ProgressPhase::Verifying, whole.size(), control, || {
            cubby_install::verify(whole, path, control)
        });
        let Some(bad) = bad.map_err(|err| failed(err.0))? else {
            return Ok(Ended::Stopped);
        };
        if bad.is_empty() {
            // Every file is right; its links are put back if any went
            // missing (an update used to remove them).
            cubby_install::make_links_and_folders(whole, path).map_err(|err| failed(err.0))?;
            return Ok(Ended::Finished);
        }
        let build = installs_for(game)?.build(self, game, dlc, self.installed_platform(game))?;
        if build.files.version != version {
            return Err(failed(
                "some files are damaged, and there’s a newer build: update the game to repair it",
            ));
        }
        let repair = Plan {
            files: bad
                .iter()
                .map(|&index| whole.files[index].clone())
                .collect(),
            ..whole.clone()
        };
        check_space(&repair, path)?;
        let ended = self
            .watch(
                id,
                ProgressPhase::Downloading,
                repair.size(),
                control,
                || cubby_install::install(&repair, path, build.chunks.as_ref(), control),
            )
            .map_err(|err| failed(err.0))?;
        if ended == Ended::Stopped {
            return Ok(ended);
        }
        // Repaired: checked again, so a repair that didn't take says so.
        let still = cubby_install::verify(&repair, path, control).map_err(|err| failed(err.0))?;
        match still {
            None => Ok(Ended::Stopped),
            Some(still) if still.is_empty() => Ok(Ended::Finished),
            Some(still) => Err(failed(format!(
                "{} files still don’t match after repairing them: the drive may be failing",
                still.len()
            ))),
        }
    }

    /// Removes `game`'s files, by its record, and with `with_data` its data
    /// ([`Service::game_data`]). With no record of its files, nothing is
    /// removed by guesswork: the game is taken as uninstalled, and the
    /// error says where its files are left.
    fn uninstall(&self, game: &GameId, with_data: bool) -> Result<Ended, Error> {
        let left = match self.installed_record(game) {
            Ok((path, kept)) => {
                let (options, tags) = self.installed_choice(game);
                for app in split_options(&options).1 {
                    self.remove_dlc(game, &path, &app)?;
                }
                cubby_install::remove(&kept.chosen(tags.as_ref()), &path)
                    .map_err(|err| failed(err.0))?;
                if let Some(file) = self.record_file(game, None) {
                    let _ = std::fs::remove_file(file);
                }
                None
            }
            Err(_) => self.installed_path(game),
        };
        if with_data {
            for folder in self.game_data(game) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        let changed = self.edit_library(|entries| {
            entries.get_mut(game).map(|entry| {
                entry.game.install = InstallState::NotInstalled;
                entry.executable = None;
                entry.game.clone()
            })
        })?;
        if let Some(changed) = changed {
            self.publish(Event::GameChanged(Box::new(changed)));
        }
        if let Some(left) = left {
            return Err(failed(format!(
                "Cubby had no record of its files, so they’re left in {}: remove them yourself",
                left.display()
            )));
        }
        Ok(Ended::Finished)
    }

    /// What `game` keeps besides its files, that an uninstall can remove:
    /// its Windows prefix, if Cubby's own (not one the user chose, nor the
    /// Steam client's), and its shader cache.
    pub(crate) fn game_data(&self, game: &GameId) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        if let Some(data) = self.data() {
            let own = crate::saves::default_prefix(data, game);
            if self.prefix_for(game).is_some_and(|prefix| prefix == own) {
                folders.push(own);
            }
        }
        if game.source() == cubby_core::Source::Steam
            && let Some(cache) = self.cache()
        {
            folders.push(cache.join("shaders").join(game.key()));
        }
        folders.retain(|folder| folder.exists());
        folders
    }

    /// The system an installed game's build is for (Windows if it isn't
    /// installed).
    fn installed_platform(&self, game: &GameId) -> Platform {
        self.library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.platform))
            .unwrap_or(Platform::Windows)
    }

    /// An installed game's folder and the build record it was installed
    /// from.
    fn installed_record(&self, game: &GameId) -> Result<(PathBuf, BuildFiles), Error> {
        let path = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()))
            .ok_or_else(|| Error::new(ErrorKind::WrongState, "it isn’t installed"))?;
        let file = self
            .record_file(game, None)
            .ok_or_else(|| failed("this service keeps no build records"))?;
        let bytes = std::fs::read(&file).map_err(|err| {
            Error::new(
                ErrorKind::Io,
                format!(
                    "couldn’t read the game’s build record {}: {err}",
                    file.display()
                ),
            )
        })?;
        let kept = installs_for(game)?
            .read_record(&bytes)
            .map_err(|err| failed(format!("the game’s build record: {err}")))?;
        Ok((path, kept))
    }

    /// Records `game` as installed at `path` from `build`, keeping its
    /// record for later.
    fn installed(
        &self,
        game: &GameId,
        path: &Path,
        build: &Build,
        options: &[String],
        tags: Option<BTreeSet<String>>,
        platform: Platform,
    ) -> Result<(), Error> {
        self.keep_record(game, None, build)?;
        let size = build.files.chosen(tags.as_ref()).size();
        let launch = build.files.launch.as_ref().map(|launch| path.join(launch));
        let changed = self.edit_library(|entries| {
            entries.get_mut(game).map(|entry| {
                entry.game.install = InstallState::Installed(Installation {
                    path: path.to_owned(),
                    platform,
                    version: build.files.version.clone(),
                    size: ByteCount(size),
                    options: options.to_vec(),
                    tags: tags.as_ref().map(|tags| tags.iter().cloned().collect()),
                    update: None,
                });
                entry.executable = launch.clone();
                entry.game.clone()
            })
        })?;
        if let Some(changed) = changed {
            self.publish(Event::GameChanged(Box::new(changed)));
        }
        Ok(())
    }
}

/// How `game`'s service installs its games.
fn installs_for(game: &GameId) -> Result<&'static dyn Installs, Error> {
    crate::services::installs(game.source())
}

/// The hash `plan` has for the file at `path`, if it has that file.
fn sha1_of(plan: &Plan, path: &str) -> Option<[u8; 20]> {
    plan.files
        .iter()
        .find(|file| file.path == path)
        .map(|file| file.sha1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cubby_core::Source;
    use cubby_install::{Part, PlanChunk, PlanFile};

    #[test]
    fn only_the_same_move_can_resume_or_discard_its_copy() {
        let dir = tempfile::tempdir().unwrap();
        let stage = MoveStage::new(dir.path(), JobId(1), Path::new("game"));
        let other = MoveStage::new(dir.path(), JobId(1), Path::new("other"));
        let partial = stage.prepare().unwrap();
        std::fs::create_dir(&partial).unwrap();
        assert!(other.prepare().is_err());
        other.discard();
        assert!(stage.prepare().unwrap().exists());
        stage.discard();
        assert!(!partial.exists());
    }

    /// What changes a game's files waits while it's played or started, and
    /// it can't be started while they're being changed; an install of
    /// another game doesn't wait.
    #[test]
    fn a_game_being_played_holds_its_updates_back() {
        let service = service_with(&[("Game", Source::Epic)]);
        let game = GameId::new(Source::Epic, "Game").unwrap();
        let update = JobKind::Update { game: game.clone() };
        assert!(!service.waits_for_play(&update));
        crate::util::lock(&service.starting).insert(game.clone());
        assert!(service.waits_for_play(&update));
        assert!(service.waits_for_play(&JobKind::Verify { game: game.clone() }));
        crate::util::lock(&service.starting).remove(&game);
        assert!(!service.waits_for_play(&update));

        let id = service.jobs().add(update).unwrap().id;
        assert!(!service.changing_files(&game), "queued changes nothing yet");
        service.set_job(
            id,
            JobState::Running(Progress::starting(ProgressPhase::Downloading, ByteCount(1))),
        );
        assert!(service.changing_files(&game));
        assert_eq!(
            service.launch(&game).unwrap_err().kind,
            ErrorKind::WrongState
        );
    }

    /// Each store's games follow its own switch, a game's own choice wins
    /// over it, and the check covers every store whichever ran it.
    #[test]
    #[cfg(all(feature = "epic", feature = "steam"))]
    fn updates_queue_by_the_store_and_the_games_own_choice() {
        let service = service_with(&[
            ("620", Source::Steam),
            ("440", Source::Steam),
            ("Game", Source::Epic),
        ]);
        service
            .edit_library(|entries| {
                for entry in entries.values_mut() {
                    entry.game.install = InstallState::Installed(Installation {
                        path: "/games/x".into(),
                        platform: Platform::Windows,
                        version: "1".into(),
                        size: ByteCount(1),
                        options: Vec::new(),
                        tags: None,
                        update: Some("2".into()),
                    });
                }
                // 440 updates on its own though Steam's games don't.
                let always = entries
                    .get_mut(&GameId::new(Source::Steam, "440").unwrap())
                    .unwrap();
                let mut settings = cubby_core::GameSettings::default_for(Platform::Windows);
                settings.updates = Some(true);
                always.settings = Some(settings);
            })
            .unwrap();
        let mut preferences = service.preferences().get().clone();
        preferences.services.insert(
            Source::Steam,
            cubby_core::ServiceParts {
                updates: Some(false),
                ..Default::default()
            },
        );
        service.preferences().set(preferences).unwrap();
        service.queue_updates();
        let mut queued: Vec<String> = service
            .jobs()
            .list()
            .iter()
            .filter_map(|job| match &job.kind {
                JobKind::Update { game } => Some(game.to_string()),
                _ => None,
            })
            .collect();
        queued.sort();
        assert_eq!(queued, ["epic:Game", "steam:440"]);
    }

    #[test]
    fn options_split_into_parts_and_dlc() {
        let options = ["HQ".to_owned(), "dlc:Save".to_owned(), "VO".to_owned()];
        let (parts, dlc) = split_options(&options);
        assert_eq!(parts, ["HQ", "VO"]);
        assert_eq!(dlc, ["Save"]);
    }

    #[test]
    fn an_uninstall_can_remove_cubbys_own_prefix_and_shader_cache() {
        let data = tempfile::tempdir().unwrap();
        let folders = crate::Folders::under(data.path());
        let service = service_with(&[("620", Source::Steam)]).with_folders(folders.clone());
        let game = GameId::new(Source::Steam, "620").unwrap();
        assert!(service.game_data(&game).is_empty());
        let prefix = crate::saves::default_prefix(&folders.data, &game);
        let shaders = folders.cache.join("shaders/620");
        std::fs::create_dir_all(&prefix).unwrap();
        std::fs::create_dir_all(&shaders).unwrap();
        assert_eq!(service.game_data(&game), [prefix, shaders]);
    }

    #[test]
    fn an_install_folder_with_files_or_another_game_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let service = service_with(&[("Game", Source::Epic)])
            .with_folders(crate::Folders::under(data.path()));
        let game = GameId::new(Source::Epic, "Game").unwrap();
        let folder = data.path().join("games/Game");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("someone-else.txt"), b"").unwrap();
        assert!(service.check_install_folder(&game, &folder).is_err());
        // Empty, or with only what an earlier attempt left: fine.
        std::fs::remove_file(folder.join("someone-else.txt")).unwrap();
        std::fs::create_dir_all(folder.join(".cubby")).unwrap();
        assert!(service.check_install_folder(&game, &folder).is_ok());
    }

    #[test]
    #[cfg(feature = "epic")]
    fn cancelling_an_unfinished_install_removes_what_it_wrote() {
        let data = tempfile::tempdir().unwrap();
        let service = service_with(&[("Game", Source::Epic), ("Done", Source::Epic)])
            .with_services(crate::services::States {
                epic: crate::services::epic::State::in_folder(data.path()),
                ..Default::default()
            })
            .with_folders(crate::Folders::under(data.path()));
        let files = [
            cubby_core::SaveFile {
                name: "Bin/Game.exe".into(),
                data: b"MZ".to_vec(),
            },
            cubby_core::SaveFile {
                name: "Data/a.pak".into(),
                data: b"pak".to_vec(),
            },
        ];
        // A manifest in Epic's format, as the install kept it.
        let uploads = cubby_epic::pack("Game", "a", "", 0, &files);
        let manifest = &uploads.last().unwrap().1;
        let place = |key: &str| {
            let game = GameId::new(Source::Epic, key).unwrap();
            let folder = data.path().join("games").join(key);
            let Ok(Response::Queued(id)) = service.queue(JobKind::Install {
                game: game.clone(),
                platform: Platform::Windows,
                path: folder.clone(),
                options: Vec::new(),
            }) else {
                panic!("queued");
            };
            // What it wrote before it stopped, and the player's own.
            for file in &files {
                let path = folder.join(&file.name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, &file.data).unwrap();
            }
            std::fs::create_dir_all(folder.join(".cubby")).unwrap();
            std::fs::write(folder.join(".cubby/progress"), "Bin/Game.exe\n").unwrap();
            std::fs::write(folder.join("mine.txt"), "the player’s").unwrap();
            crate::disk::write_atomically(&service.pending_manifest(&game).unwrap(), manifest)
                .unwrap();
            (id, folder)
        };

        // Waiting (or paused, or failed): its files go, the player's stay.
        let (id, folder) = place("Game");
        service.cancel_job(id).unwrap();
        assert!(!folder.join("Bin").exists());
        assert!(!folder.join("Data").exists());
        assert!(!folder.join(".cubby").exists());
        assert!(folder.join("mine.txt").exists());

        // Cleared from the list once finished, the game stays.
        let (id, folder) = place("Done");
        service.set_job(id, JobState::Finished);
        service.cancel_job(id).unwrap();
        assert!(folder.join("Bin/Game.exe").exists());
        assert!(folder.join("Data/a.pak").exists());
    }

    fn plan_of(bytes: u64) -> Plan {
        // Pieces of at most 4 GB each make up `bytes`.
        let mut parts = Vec::new();
        let mut left = bytes;
        while left > 0 {
            let size = left.min(u64::from(u32::MAX));
            parts.push(Part {
                chunk: 0,
                offset: 0,
                size: size as u32,
            });
            left -= size;
        }
        Plan {
            files: vec![PlanFile {
                executable: false,
                path: "big.pak".into(),
                sha1: [0; 20],
                parts,
            }],
            chunks: vec![PlanChunk {
                size: u32::MAX,
                download_size: 1,
                ..PlanChunk::default()
            }],
            ..Plan::default()
        }
    }

    #[test]
    fn an_install_too_big_for_the_drive_is_refused_up_front() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Not yet made");
        assert!(check_space(&plan_of(1_000), &game).is_ok());
        // A petabyte fits no test machine's drive.
        let err = check_space(&plan_of(1_000_000_000_000_000), &game).unwrap_err();
        assert!(
            err.message.starts_with("Not enough room on the drive"),
            "{}",
            err.message
        );
        assert!(err.message.contains("needs 1.0 PB"), "{}", err.message);
    }
    use crate::library::Entry;
    use cubby_core::{Artwork, Game, Playtime};

    pub(crate) fn service_with(games: &[(&str, Source)]) -> Service {
        let service = Service::new(
            crate::Library::in_memory(),
            crate::Jobs::in_memory(),
            crate::StoredPreferences::in_memory(),
        );
        service
            .edit_library(|entries| {
                for (key, source) in games {
                    let id = GameId::new(*source, *key).unwrap();
                    entries.insert(
                        id.clone(),
                        Entry {
                            game: Game {
                                id,
                                title: (*key).into(),
                                platforms: vec![Platform::Windows],
                                art: Artwork::default(),
                                install: InstallState::NotInstalled,
                                playtime: Playtime::default(),
                                favourite: false,
                                description: None,
                                store_page: None,
                                extras: Default::default(),
                                app_grid: Default::default(),
                            },
                            executable: None,
                            settings: None,
                            services: Default::default(),
                            saves_folder: None,
                            flatpak: None,
                            window_program: None,
                            window_app_id: None,
                            launcher: None,
                        },
                    );
                }
            })
            .unwrap();
        service
    }

    #[test]
    #[cfg(feature = "epic")]
    fn a_game_gets_one_job_at_a_time_and_only_what_fits_its_state() {
        let service = service_with(&[("Alpha", Source::Epic), ("mine", Source::Imported)]);
        let alpha = GameId::new(Source::Epic, "Alpha").unwrap();
        let install = |game: &GameId| JobKind::Install {
            game: game.clone(),
            platform: Platform::Windows,
            path: "/games/alpha".into(),
            options: Vec::new(),
        };
        assert!(matches!(
            service.queue(install(&alpha)),
            Ok(Response::Queued(_))
        ));
        // Another for the same game waits for the first to finish.
        let again = service.queue(install(&alpha)).unwrap_err();
        assert_eq!(again.kind, ErrorKind::WrongState);
        // Nothing to update, check or remove on a game that isn't there.
        let beta_service = service_with(&[("Beta", Source::Epic)]);
        let beta = GameId::new(Source::Epic, "Beta").unwrap();
        let update = beta_service
            .queue(JobKind::Update { game: beta })
            .unwrap_err();
        assert_eq!(update.kind, ErrorKind::WrongState);
        // Imported games aren't Cubby's to install.
        let mine = GameId::new(Source::Imported, "mine").unwrap();
        assert_eq!(
            service.queue(install(&mine)).unwrap_err().kind,
            ErrorKind::Unsupported
        );
        assert_eq!(service.jobs().list().len(), 1);
    }
}
