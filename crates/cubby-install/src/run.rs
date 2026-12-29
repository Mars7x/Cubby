//! Installing, verifying and removing a build.

use crate::plan::{Plan, safe_path, schedule};
use sha1::{Digest, Sha1};
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How many chunks are fetched at once: enough to keep a far content
/// server's line full (a chunk is about a megabyte).
const FETCHERS: usize = 16;
/// How far ahead of the writer chunks are fetched, in fetches: room for
/// the rest to go on while one is slow.
const AHEAD: usize = 96;
/// How long the chunk the writer waits for may take before a fetcher with
/// nothing else to do asks for it again, from elsewhere if the source can:
/// one stalled request otherwise holds up every fetch behind it.
const HEDGE_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(3)
};
/// How much chunk data is kept for later pieces, at most.
const BUDGET: u64 = 256 * 1024 * 1024;
/// How many times a chunk is tried before the install fails.
const TRIES: u32 = 4;
/// The pause before trying a chunk again, doubling each time.
const RETRY_PAUSE: Duration = if cfg!(test) {
    Duration::from_millis(1)
} else {
    Duration::from_millis(500)
};
/// Where an install records its finished files, under its folder: the
/// build's fingerprint first, then each file staged.
const PROGRESS: &str = ".cubby/progress";
/// Where files are written until every one is: then they're moved into
/// place together, so a stopped or failed update leaves the build that was
/// there whole, never a mix.
const STAGING: &str = ".cubby/staging";
/// There while staged files are moved into place: a run that finds it
/// finishes moving them first.
const COMMITTING: &str = ".cubby/committing";
/// Room kept free on the drive as files are written: a run stops short of
/// filling it, for the rest of the system.
const KEEP_FREE: u64 = 256 * 1024 * 1024;

/// Where chunks come from: the store's CDN, for the service.
pub trait Source: Sync {
    /// Chunk `index`'s data, checked against its hash. Called from several
    /// threads at once.
    fn fetch(&self, index: usize) -> Result<Vec<u8>, String>;

    /// Chunk `index` again, while a first fetch of it is slow: from another
    /// server where the source has several.
    fn fetch_again(&self, index: usize) -> Result<Vec<u8>, String> {
        self.fetch(index)
    }
}

/// Watching and stopping a run from another thread.
#[derive(Debug, Default)]
pub struct Control {
    stop: AtomicBool,
    done: AtomicU64,
    downloaded: AtomicU64,
    limit: Option<&'static Limit>,
}

impl Control {
    /// A run not yet asked to stop.
    pub fn new() -> Control {
        Control::default()
    }

    /// A run whose downloads keep to `limit`.
    pub fn limited(limit: &'static Limit) -> Control {
        Control {
            limit: Some(limit),
            ..Control::default()
        }
    }

    /// Asks the run to stop; it does between pieces.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether a stop was requested before committing a finished move.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Bytes of the build in place so far: written, kept from before, or
    /// checked.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Bytes downloaded so far.
    pub fn downloaded(&self) -> u64 {
        self.downloaded.load(Ordering::Relaxed)
    }
}

/// A download speed limit, shared by every fetcher of every run that uses
/// it, and changeable while they run. Each fetch books its bytes' share of
/// time before it starts, and waits for its turn: so however many fetch at
/// once, together they keep to the limit.
#[derive(Debug)]
pub struct Limit {
    /// Bytes a second; 0 for no limit.
    per_second: AtomicU64,
    /// When the time booked so far runs out.
    booked: Mutex<Option<Instant>>,
}

impl Default for Limit {
    fn default() -> Self {
        Limit::new()
    }
}

impl Limit {
    /// No limit, until one is set.
    pub const fn new() -> Limit {
        Limit {
            per_second: AtomicU64::new(0),
            booked: Mutex::new(None),
        }
    }

    /// Limits downloads to `per_second` bytes a second, or lifts the limit.
    /// Fetches already waiting keep their turn; later ones follow the new
    /// limit.
    pub fn set(&self, per_second: Option<u64>) {
        self.per_second
            .store(per_second.unwrap_or(0), Ordering::Relaxed);
        *self
            .booked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// Books `bytes` and returns how long to wait before fetching them.
    fn book(&self, bytes: u64, now: Instant) -> Duration {
        let rate = self.per_second.load(Ordering::Relaxed);
        if rate == 0 {
            return Duration::ZERO;
        }
        let mut booked = self
            .booked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let start = booked.filter(|at| *at > now).unwrap_or(now);
        *booked = Some(start + Duration::from_secs_f64(bytes as f64 / rate as f64));
        start - now
    }
}

/// How a run ended without failing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Everything it was to do is done.
    Finished,
    /// [`Control::stop`] stopped it; running it again carries on.
    Stopped,
}

/// Why a run failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallError(pub String);

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InstallError {}

fn io_error(what: &str, path: &Path, err: io::Error) -> InstallError {
    if err.kind() == io::ErrorKind::StorageFull {
        return InstallError(format!(
            "the drive ran out of space (writing {}); free some up and resume",
            path.display()
        ));
    }
    InstallError(format!("couldn’t {what} {}: {err}", path.display()))
}

/// Chunks fetched and waiting for the writer, shared with the fetchers.
#[derive(Default)]
struct Shelf {
    ready: HashMap<usize, Arc<Vec<u8>>>,
    /// The fetch the writer is on; fetchers stay within [`AHEAD`] of it.
    writer_at: usize,
    failed: Option<String>,
    /// When each fetch under way started.
    started: HashMap<usize, Instant>,
    /// Fetches asked for a second time ([`HEDGE_AFTER`]).
    hedged: std::collections::HashSet<usize>,
    /// The writer is done: fetchers standing by can go.
    finished: bool,
}

/// What tells a build's plan from another's: its files' paths and hashes.
fn fingerprint(plan: &Plan) -> String {
    let mut hasher = Sha1::new();
    for file in &plan.files {
        hasher.update(file.path.as_bytes());
        hasher.update([0]);
        hasher.update(file.sha1);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The files of `plan` still to write into `folder` (not staged and
/// recorded at the right size by a run of this same plan), and the bytes
/// of those already staged.
fn to_do(plan: &Plan, folder: &Path) -> (Vec<usize>, u64) {
    let finished = read_record(&folder.join(PROGRESS), &fingerprint(plan));
    let staging = folder.join(STAGING);
    let mut kept = 0;
    let todo = (0..plan.files.len())
        .filter(|&index| {
            let file = &plan.files[index];
            let there = finished.contains(&file.path)
                && fs::metadata(staging.join(&file.path))
                    .is_ok_and(|meta| meta.len() == file.size());
            if there {
                kept += file.size();
            }
            !there
        })
        .collect();
    (todo, kept)
}

/// How many more bytes installing `plan` into `folder` takes on its drive:
/// each file still to write, whole, as it's staged beside the copy it
/// replaces until all are written.
pub fn space_needed(plan: &Plan, folder: &Path) -> u64 {
    let (todo, _) = to_do(plan, folder);
    todo.into_iter().map(|index| plan.files[index].size()).sum()
}

/// Installs `plan` into `folder`, carrying on from a run of the same plan
/// that stopped. Every file is written into a staging folder and checked;
/// once all are, they're moved into place together. Until then what was
/// there (an earlier build) stays as it was.
pub fn install(
    plan: &Plan,
    folder: &Path,
    source: &dyn Source,
    control: &Control,
) -> Result<Ended, InstallError> {
    plan.check().map_err(InstallError)?;
    fs::create_dir_all(folder).map_err(|err| io_error("create", folder, err))?;
    // A run stopped while moving its files into place finishes that first.
    if folder.join(COMMITTING).exists() {
        commit(folder)?;
    }
    let record = folder.join(PROGRESS);
    // Staged files of another build (one since replaced at the store) are
    // no use: they go.
    if read_header(&record).is_some_and(|header| header != fingerprint(plan)) {
        discard(folder);
    }
    if !record.exists() {
        if let Some(parent) = record.parent() {
            fs::create_dir_all(parent).map_err(|err| io_error("create", parent, err))?;
        }
        fs::write(&record, format!("build {}\n", fingerprint(plan)))
            .map_err(|err| io_error("record progress in", &record, err))?;
    }
    let (todo, kept) = to_do(plan, folder);
    control.done.store(kept, Ordering::Relaxed);
    let schedule = schedule(plan, &todo, BUDGET);

    let shelf = Mutex::new(Shelf::default());
    let changed = Condvar::new();
    let next = AtomicUsize::new(0);
    let lock = || {
        shelf
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    };

    // The fetch the writer waits for, if it's been under way too long and
    // isn't asked for again yet: taken to ask again.
    let overdue = |held: &mut Shelf| {
        let wanted = held.writer_at;
        let slow = !held.ready.contains_key(&wanted)
            && !held.hedged.contains(&wanted)
            && held
                .started
                .get(&wanted)
                .is_some_and(|at| at.elapsed() >= HEDGE_AFTER);
        let chunk = schedule.fetches.get(wanted).copied().filter(|_| slow)?;
        held.hedged.insert(wanted);
        Some((wanted, chunk))
    };
    // Asks for a slow fetch again; whichever comes first is kept.
    let again = |index: usize, chunk: usize| {
        if let Ok(data) = source.fetch_again(chunk) {
            let mut held = lock();
            if !held.ready.contains_key(&index) && index >= held.writer_at {
                control
                    .downloaded
                    .fetch_add(plan.chunks[chunk].download_size, Ordering::Relaxed);
                held.ready.insert(index, Arc::new(data));
                changed.notify_all();
            }
        }
    };

    let written = std::thread::scope(|scope| {
        for _ in 0..FETCHERS.min(schedule.fetches.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&chunk) = schedule.fetches.get(index) else {
                        // Nothing left to start: stand by for a slow one
                        // the writer still waits on, until it's done.
                        loop {
                            let mut held = lock();
                            if held.failed.is_some() || held.finished || control.stopping() {
                                return;
                            }
                            if let Some((index, chunk)) = overdue(&mut held) {
                                drop(held);
                                again(index, chunk);
                                continue;
                            }
                            drop(
                                changed
                                    .wait_timeout(held, Duration::from_millis(100))
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .0,
                            );
                        }
                    };
                    {
                        let mut held = lock();
                        while index >= held.writer_at + AHEAD
                            && held.failed.is_none()
                            && !control.stopping()
                        {
                            // Held up by a slow one: ask for it again.
                            if let Some((slow, chunk)) = overdue(&mut held) {
                                drop(held);
                                again(slow, chunk);
                                held = lock();
                                continue;
                            }
                            held = changed
                                .wait_timeout(held, Duration::from_millis(100))
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .0;
                        }
                        if held.failed.is_some() || control.stopping() {
                            return;
                        }
                        held.started.insert(index, Instant::now());
                    }
                    // Read from the build already there where it has the
                    // chunk unchanged; else downloaded.
                    let local = read_local(plan, folder, chunk);
                    let downloaded = local.is_none();
                    let mut result = local.ok_or_else(String::new);
                    if downloaded {
                        // Wait for its turn under the speed limit, a little
                        // at a time so a stop isn't kept waiting.
                        if let Some(limit) = control.limit {
                            let wait = limit.book(plan.chunks[chunk].download_size, Instant::now());
                            let until = Instant::now() + wait;
                            while Instant::now() < until {
                                if control.stopping() {
                                    return;
                                }
                                std::thread::sleep(
                                    (until - Instant::now()).min(Duration::from_millis(100)),
                                );
                            }
                        }
                        for attempt in 0..TRIES {
                            if control.stopping() {
                                return;
                            }
                            result = source.fetch(chunk);
                            if result.is_ok() {
                                break;
                            }
                            std::thread::sleep(RETRY_PAUSE * (1 << attempt));
                        }
                    }
                    let mut held = lock();
                    held.started.remove(&index);
                    // Asked for again and come already, or written: this
                    // one isn't needed (and its failure doesn't matter).
                    let had = held.ready.contains_key(&index) || index < held.writer_at;
                    match result {
                        Ok(_) if had => {}
                        Ok(data) => {
                            if downloaded {
                                control
                                    .downloaded
                                    .fetch_add(plan.chunks[chunk].download_size, Ordering::Relaxed);
                            }
                            held.ready.insert(index, Arc::new(data));
                        }
                        Err(_) if had => {}
                        Err(err) => {
                            held.failed = Some(format!("couldn’t download the game: {err}"));
                        }
                    }
                    changed.notify_all();
                }
            });
        }
        let result = write_files(
            plan,
            folder,
            &todo,
            &schedule,
            control,
            &record,
            &|fetch, last| {
                let mut held = lock();
                held.writer_at = held.writer_at.max(fetch);
                changed.notify_all();
                loop {
                    if let Some(failed) = &held.failed {
                        return Err(InstallError(failed.clone()));
                    }
                    if control.stopping() {
                        return Ok(None);
                    }
                    let data = if last {
                        held.ready.remove(&fetch)
                    } else {
                        held.ready.get(&fetch).cloned()
                    };
                    if let Some(data) = data {
                        return Ok(Some(data));
                    }
                    held = changed
                        .wait_timeout(held, Duration::from_millis(100))
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0;
                }
            },
        );
        {
            // Let the fetchers go: those standing by, and any still fetching
            // if it stopped short.
            let mut held = lock();
            held.finished = true;
            if !matches!(result, Ok(Ended::Finished)) && held.failed.is_none() {
                held.failed = Some(String::new());
            }
            changed.notify_all();
        }
        result
    })?;
    if written == Ended::Finished {
        fs::write(folder.join(COMMITTING), b"")
            .map_err(|err| io_error("create", &folder.join(COMMITTING), err))?;
        commit(folder)?;
        make_links_and_folders(plan, folder)?;
    }
    Ok(written)
}

/// Makes `plan`'s folders and symbolic links in `folder`; a link already
/// pointing where it should is left be, anything else at its path replaced.
/// An install does this itself; a check calls it to put back links that
/// went missing.
pub fn make_links_and_folders(plan: &Plan, folder: &Path) -> Result<(), InstallError> {
    // A link on the way (one made there since, or by an earlier build)
    // would put the folder or link somewhere else: refused, as for files.
    let inside = |relative: &Path| match link_on_the_way(folder, relative) {
        Some(link) => Err(InstallError(format!(
            "{} is a link, so {} would land outside the game’s folder",
            link.display(),
            relative.display()
        ))),
        None => Ok(()),
    };
    for path in &plan.folders {
        let relative = safe_path(path).map_err(InstallError)?;
        // The folder itself mustn't be a link either: `x` stands in for a
        // file in it.
        inside(&relative.join("x"))?;
        let path = folder.join(relative);
        fs::create_dir_all(&path).map_err(|err| io_error("create", &path, err))?;
    }
    for (path, target) in &plan.links {
        let relative = safe_path(path).map_err(InstallError)?;
        inside(&relative)?;
        let path = folder.join(relative);
        if fs::read_link(&path).is_ok_and(|now| now == Path::new(target)) {
            continue;
        }
        if path.symlink_metadata().is_ok() {
            fs::remove_file(&path).map_err(|err| io_error("replace", &path, err))?;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| io_error("create", parent, err))?;
        }
        std::os::unix::fs::symlink(target, &path).map_err(|err| io_error("link", &path, err))?;
    }
    Ok(())
}

/// Moves every staged file into place over what was there, then clears the
/// staging folder and the progress record.
fn commit(folder: &Path) -> Result<(), InstallError> {
    let staging = folder.join(STAGING);
    let mut stack = vec![staging.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                stack.push(path);
                continue;
            }
            let Ok(relative) = path.strip_prefix(&staging) else {
                continue;
            };
            let target = folder.join(relative);
            // A link inside the game's folder (one made there since) would
            // carry the file somewhere else: refused.
            if let Some(link) = link_on_the_way(folder, relative) {
                return Err(InstallError(format!(
                    "{} is a link, so {} would land outside the game’s folder",
                    link.display(),
                    relative.display()
                )));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|err| io_error("create", parent, err))?;
            }
            fs::rename(&path, &target).map_err(|err| io_error("move into place", &target, err))?;
        }
    }
    discard(folder);
    Ok(())
}

/// The first folder on the way to `relative` inside `folder` that's a
/// symbolic link, if any.
fn link_on_the_way(folder: &Path, relative: &Path) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in relative.parent()?.components() {
        at.push(part);
        if at
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return Some(at);
        }
    }
    None
}

/// Drops whatever an unfinished run left in `folder`: its staged files and
/// its records. The files in place stay as they are: an earlier build, or
/// nothing.
pub fn discard(folder: &Path) {
    let _ = fs::remove_dir_all(folder.join(STAGING));
    let _ = fs::remove_file(folder.join(PROGRESS));
    let _ = fs::remove_file(folder.join(COMMITTING));
    let _ = fs::remove_dir(folder.join(".cubby"));
}

/// The free space on `folder`'s drive, if it can be told.
fn free_space(folder: &Path) -> Option<u64> {
    let stats = rustix::fs::statvfs(folder).ok()?;
    Some(stats.f_bavail.saturating_mul(stats.f_frsize))
}

/// Chunk `chunk`'s data from its local copy in `folder`, if it has one
/// that's still the chunk's (its hash checked): an update reads unchanged
/// parts of a file from the build already there instead of downloading
/// them. That build stays in place until the update finishes (it's
/// staged), so it can be read throughout.
fn read_local(plan: &Plan, folder: &Path, chunk: usize) -> Option<Vec<u8>> {
    let info = plan.chunks.get(chunk)?;
    let (copy, sha1) = (info.local?, info.sha1?);
    let path = folder.join(safe_path(plan.local_files.get(copy.file)?).ok()?);
    let mut file = fs::File::open(path).ok()?;
    use std::io::Seek;
    file.seek(io::SeekFrom::Start(copy.offset)).ok()?;
    let mut data = vec![0; info.size as usize];
    file.read_exact(&mut data).ok()?;
    (<[u8; 20]>::from(Sha1::digest(&data)) == sha1).then_some(data)
}

/// A piece's chunk data from the fetchers: `None` once stopping.
type Take<'a> = dyn Fn(usize, bool) -> Result<Option<Arc<Vec<u8>>>, InstallError> + 'a;

fn write_files(
    plan: &Plan,
    folder: &Path,
    todo: &[usize],
    schedule: &crate::plan::Schedule,
    control: &Control,
    record: &Path,
    take: &Take<'_>,
) -> Result<Ended, InstallError> {
    let mut reads = schedule.reads.iter();
    let staging = folder.join(STAGING);
    for &index in todo {
        let file = &plan.files[index];
        // Something else may have filled the drive since the run began.
        if let Some(free) = free_space(folder)
            && free < file.size().saturating_add(KEEP_FREE)
        {
            return Err(InstallError(
                "the drive is nearly full: free some space up, then resume".into(),
            ));
        }
        let path = staging.join(safe_path(&file.path).map_err(InstallError)?);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| io_error("create", parent, err))?;
        }
        let mut out = BufWriter::with_capacity(
            1 << 20,
            fs::File::create(&path).map_err(|err| io_error("create", &path, err))?,
        );
        let mut hasher = Sha1::new();
        for part in &file.parts {
            let &(fetch, last) = reads
                .next()
                .ok_or_else(|| InstallError("the plan ran out of pieces".into()))?;
            let Some(data) = take(fetch, last)? else {
                return Ok(Ended::Stopped);
            };
            let start = part.offset as usize;
            let piece = data
                .get(start..start + part.size as usize)
                .ok_or_else(|| InstallError(format!("{} reads past a chunk", file.path)))?;
            out.write_all(piece)
                .map_err(|err| io_error("write", &path, err))?;
            hasher.update(piece);
            control
                .done
                .fetch_add(u64::from(part.size), Ordering::Relaxed);
        }
        let out = out
            .into_inner()
            .map_err(|err| io_error("write", &path, err.into_error()))?;
        out.sync_data()
            .map_err(|err| io_error("write", &path, err))?;
        if file.executable {
            use std::os::unix::fs::PermissionsExt;
            // A drive that keeps no permissions (exFAT, NTFS) refuses this,
            // and runs everything on it anyway: not a failure.
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
        }
        if <[u8; 20]>::from(hasher.finalize()) != file.sha1 {
            return Err(InstallError(format!(
                "{} came out different from the build’s",
                file.path
            )));
        }
        append_record(record, &file.path)?;
    }
    Ok(Ended::Finished)
}

/// The files a run of the plan `fingerprint` recorded as staged; none if
/// the record is another plan's.
fn read_record(record: &Path, fingerprint: &str) -> BTreeSet<String> {
    let Ok(text) = fs::read_to_string(record) else {
        return BTreeSet::new();
    };
    let mut lines = text.lines();
    if lines.next() != Some(&format!("build {fingerprint}")) {
        return BTreeSet::new();
    }
    lines.map(str::to_owned).collect()
}

/// The fingerprint of the plan a record is for, if there's a record.
fn read_header(record: &Path) -> Option<String> {
    let text = fs::read_to_string(record).ok()?;
    Some(
        text.lines()
            .next()
            .and_then(|line| line.strip_prefix("build "))
            .unwrap_or_default()
            .to_owned(),
    )
}

fn append_record(record: &Path, path: &str) -> Result<(), InstallError> {
    if let Some(parent) = record.parent() {
        fs::create_dir_all(parent).map_err(|err| io_error("create", parent, err))?;
    }
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(record)
        .map_err(|err| io_error("record progress in", record, err))?;
    writeln!(out, "{path}").map_err(|err| io_error("record progress in", record, err))
}

/// Checks every file of `plan` in `folder` against its hash: the indices of
/// those missing or different, or `None` if stopped.
pub fn verify(
    plan: &Plan,
    folder: &Path,
    control: &Control,
) -> Result<Option<Vec<usize>>, InstallError> {
    plan.check().map_err(InstallError)?;
    control.done.store(0, Ordering::Relaxed);
    let mut bad = Vec::new();
    let mut buffer = vec![0; 1 << 20];
    for (index, file) in plan.files.iter().enumerate() {
        if control.stopping() {
            return Ok(None);
        }
        let path = folder.join(safe_path(&file.path).map_err(InstallError)?);
        let matches = match fs::File::open(&path) {
            Ok(mut input) => {
                let mut hasher = Sha1::new();
                let mut length = 0u64;
                loop {
                    let read = input
                        .read(&mut buffer)
                        .map_err(|err| io_error("read", &path, err))?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                    length += read as u64;
                    control.done.fetch_add(read as u64, Ordering::Relaxed);
                }
                length == file.size() && <[u8; 20]>::from(hasher.finalize()) == file.sha1
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => false,
            Err(err) => return Err(io_error("read", &path, err)),
        };
        if !matches {
            bad.push(index);
        }
    }
    Ok(Some(bad))
}

/// Removes the files of `plan` from `folder`, then the folders they leave
/// empty, `folder` itself included. Anything else in it stays.
pub fn remove(plan: &Plan, folder: &Path) -> Result<(), InstallError> {
    let mut folders: BTreeSet<PathBuf> = BTreeSet::new();
    for path in &plan.folders {
        folders.insert(folder.join(safe_path(path).map_err(InstallError)?));
    }
    let paths = plan
        .files
        .iter()
        .map(|file| &file.path)
        .chain(plan.links.iter().map(|(path, _)| path));
    for path in paths {
        let relative = safe_path(path).map_err(InstallError)?;
        // Past a link is somewhere else, with files that aren't the
        // game's: left alone.
        if link_on_the_way(folder, &relative).is_some() {
            continue;
        }
        let path = folder.join(&relative);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(io_error("remove", &path, err)),
        }
        let mut parent = relative.parent();
        while let Some(dir) = parent.filter(|dir| !dir.as_os_str().is_empty()) {
            folders.insert(folder.join(dir));
            parent = dir.parent();
        }
    }
    discard(folder);
    folders.insert(folder.join(".cubby"));
    // Deepest first; one that isn't empty (the player's own files) stays.
    let mut folders: Vec<PathBuf> = folders.into_iter().collect();
    folders.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
    for dir in folders {
        let _ = fs::remove_dir(dir);
    }
    let _ = fs::remove_dir(folder);
    Ok(())
}

/// After an update from `old` to `new`, removes from `folder` what only
/// `old` had. Whatever `new` has stays, its links and folders too: they're
/// made again last, in case one stood where something was removed.
pub fn remove_gone(old: &Plan, new: &Plan, folder: &Path) -> Result<(), InstallError> {
    remove(&old.without(new), folder)?;
    if new.links.is_empty() && new.folders.is_empty() {
        return Ok(());
    }
    make_links_and_folders(new, folder)
}

/// Copies a fresh tree. Use [`resume_tree`] only for a private, unfinished move.
pub fn copy_tree(from: &Path, to: &Path, control: &Control) -> Result<Ended, InstallError> {
    fs::create_dir(to).map_err(|err| io_error("create", to, err))?;
    resume_tree(from, to, control)
}

/// Copies into a move's own staging folder, reusing only byte-identical files.
/// An interrupted copy or a file changed between attempts must be recopied.
pub fn resume_tree(from: &Path, to: &Path, control: &Control) -> Result<Ended, InstallError> {
    let mut copied = Vec::new();
    if copy_directory(from, to, control, &mut copied)? == Ended::Stopped {
        return Ok(Ended::Stopped);
    }
    // A save could have changed while the rest of a large game copied.
    // Check directories too, to catch additions and removals.
    for entry in copied {
        if control.stopping() {
            return Ok(Ended::Stopped);
        }
        entry.verify()?;
    }
    Ok(Ended::Finished)
}

#[derive(PartialEq, Eq)]
struct SourceEntry {
    path: PathBuf,
    identity: (u64, u64),
    changed: (i64, i64),
    size: u64,
}

impl SourceEntry {
    fn read(path: &Path) -> Result<Self, InstallError> {
        let m = fs::symlink_metadata(path).map_err(|e| io_error("read", path, e))?;
        Ok(Self {
            path: path.to_owned(),
            identity: (m.dev(), m.ino()),
            changed: (m.ctime(), m.ctime_nsec()),
            size: m.len(),
        })
    }

    fn verify(self) -> Result<(), InstallError> {
        if self != Self::read(&self.path)? {
            return Err(InstallError(format!(
                "{} changed during the move. Try again",
                self.path.display()
            )));
        }
        Ok(())
    }
}

fn copy_directory(
    from: &Path,
    to: &Path,
    control: &Control,
    copied: &mut Vec<SourceEntry>,
) -> Result<Ended, InstallError> {
    copied.push(SourceEntry::read(from)?);
    match fs::create_dir(to) {
        Ok(()) => {}
        Err(err)
            if err.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(to).is_ok_and(|m| m.is_dir()) =>
        {
            // Do not publish leftovers if the source changed while paused.
            for entry in fs::read_dir(to).map_err(|e| io_error("read", to, e))? {
                let entry = entry.map_err(|e| io_error("read", to, e))?;
                let path = from.join(entry.file_name());
                if fs::symlink_metadata(&path).is_err() {
                    return Err(InstallError(format!(
                        "{} changed. Cancel the move and try again",
                        path.display()
                    )));
                }
            }
        }
        Err(err) => return Err(io_error("create", to, err)),
    }
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(from).map_err(|e| io_error("read", from, e))? {
        if control.stopping() {
            return Ok(Ended::Stopped);
        }
        let entry = entry.map_err(|e| io_error("read", from, e))?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        names.insert(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|e| io_error("read", &source, e))?;
        if !kind.is_dir() {
            copied.push(SourceEntry::read(&source)?);
        }
        if kind.is_symlink() {
            let link = fs::read_link(&source).map_err(|e| io_error("read", &source, e))?;
            if !fs::read_link(&target).is_ok_and(|p| p == link) {
                std::os::unix::fs::symlink(link, &target)
                    .map_err(|e| io_error("link", &target, e))?;
            }
        } else if kind.is_dir() {
            if copy_directory(&source, &target, control, copied)? == Ended::Stopped {
                return Ok(Ended::Stopped);
            }
        } else if kind.is_file() {
            let copied = resume_file(&source, &target).map_err(|e| io_error("copy", &source, e))?;
            control.done.fetch_add(copied, Ordering::Relaxed);
        } else {
            return Err(InstallError(format!("Can’t move {}", source.display())));
        }
    }
    // Case-insensitive drives may silently merge two different names.
    for entry in fs::read_dir(to).map_err(|e| io_error("read", to, e))? {
        let entry = entry.map_err(|e| io_error("read", to, e))?;
        if !names.remove(&entry.file_name()) {
            return Err(InstallError(format!("Unexpected file in {}", to.display())));
        }
    }
    if !names.is_empty() {
        return Err(InstallError(format!(
            "This drive couldn’t keep every file in {}",
            from.display()
        )));
    }
    // Persist the directory entries as well as the file contents.
    fs::File::open(to)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| io_error("sync", to, e))?;
    Ok(Ended::Finished)
}

fn resume_file(source: &Path, target: &Path) -> io::Result<u64> {
    let mut input = fs::File::open(source)?;
    let meta = input.metadata()?;
    if let Ok(old) = fs::symlink_metadata(target) {
        if !old.is_file() || old.nlink() != 1 {
            return Err(io::Error::other("the unfinished copy isn’t a regular file"));
        }
        if old.len() == meta.len() && old.permissions() == meta.permissions() {
            let mut previous = fs::File::open(target)?;
            let mut a = vec![0; 128 * 1024];
            let mut b = vec![0; a.len()];
            loop {
                let n = input.read(&mut a)?;
                if n == 0 {
                    if old.modified()? != meta.modified()? {
                        previous.set_modified(meta.modified()?)?;
                    }
                    previous.sync_all()?;
                    return Ok(meta.len());
                }
                previous.read_exact(&mut b[..n])?;
                if a[..n] != b[..n] {
                    break;
                }
            }
            io::Seek::rewind(&mut input)?;
        }
        // Recreate instead of truncating a possibly hard-linked copy.
        fs::remove_file(target)?;
    }
    let mut output = fs::File::create_new(target)?;
    let copied = io::copy(&mut input, &mut output)?;
    if copied != meta.len() {
        return Err(io::Error::other("the file changed during the move"));
    }
    output.set_permissions(meta.permissions())?;
    output.set_modified(meta.modified()?)?;
    output.sync_all()?;
    Ok(copied)
}

/// How many bytes the files under `folder` hold.
pub fn tree_size(folder: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => tree_size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |meta| meta.len()),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Part, PlanChunk, PlanFile};
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn moves_reuse_complete_files_and_repair_partial_or_changed_ones() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("game");
        let dest = temp.path().join("partial");
        fs::create_dir_all(source.join("bin")).unwrap();
        fs::write(source.join("bin/game"), b"abcd").unwrap();
        fs::write(source.join("save"), b"new").unwrap();
        fs::write(source.join("asset"), b"asset").unwrap();
        std::os::unix::fs::symlink("bin/game", source.join("link")).unwrap();
        let stopped = Control::new();
        stopped.stop();
        assert_eq!(copy_tree(&source, &dest, &stopped).unwrap(), Ended::Stopped);
        fs::create_dir(dest.join("bin")).unwrap();
        fs::write(dest.join("bin/game"), b"ab").unwrap();
        fs::write(dest.join("save"), b"old").unwrap();
        fs::write(dest.join("asset"), b"asset").unwrap();
        let epoch = std::time::UNIX_EPOCH;
        let reused = fs::File::open(dest.join("asset")).unwrap();
        fs::File::open(source.join("asset"))
            .unwrap()
            .set_modified(epoch)
            .unwrap();
        let control = Control::new();
        assert_eq!(
            resume_tree(&source, &dest, &control).unwrap(),
            Ended::Finished
        );
        assert_eq!(control.done(), 12);
        assert_eq!(
            reused.metadata().unwrap().ino(),
            fs::metadata(dest.join("asset")).unwrap().ino()
        );
        assert_eq!(
            fs::metadata(source.join("save"))
                .unwrap()
                .modified()
                .unwrap(),
            fs::metadata(dest.join("save")).unwrap().modified().unwrap()
        );
        assert_eq!(fs::read(dest.join("link")).unwrap(), b"abcd");
        assert_eq!(fs::read(dest.join("save")).unwrap(), b"new");
        assert_eq!(
            fs::metadata(dest.join("asset"))
                .unwrap()
                .modified()
                .unwrap(),
            epoch
        );
        fs::remove_file(source.join("save")).unwrap();
        assert!(resume_tree(&source, &dest, &Control::new()).is_err());
    }

    #[test]
    fn a_save_changed_mid_move_invalidates_the_copy() {
        let temp = tempfile::tempdir().unwrap();
        let save = temp.path().join("save");
        fs::write(&save, b"old").unwrap();
        let copied = SourceEntry::read(&save).unwrap();
        fs::write(&save, b"new save").unwrap();
        assert!(copied.verify().is_err());
    }

    /// A build of three files over four chunks of 16 bytes, one shared.
    fn build() -> (Plan, Vec<Vec<u8>>) {
        let chunks: Vec<Vec<u8>> = (0..4u8).map(|i| vec![b'a' + i; 16]).collect();
        let file = |path: &str, parts: &[(usize, u32, u32)]| {
            let mut contents = Vec::new();
            for &(chunk, offset, size) in parts {
                contents
                    .extend_from_slice(&chunks[chunk][offset as usize..(offset + size) as usize]);
            }
            PlanFile {
                executable: false,
                path: path.to_owned(),
                sha1: Sha1::digest(&contents).into(),
                parts: parts
                    .iter()
                    .map(|&(chunk, offset, size)| Part {
                        chunk,
                        offset,
                        size,
                    })
                    .collect(),
            }
        };
        let plan = Plan {
            files: vec![
                file("Bin/Game.exe", &[(0, 0, 16), (1, 4, 8)]),
                file("Data/one.pak", &[(2, 0, 16), (0, 2, 4)]),
                file("Data/Deep/two.pak", &[(3, 0, 10)]),
            ],
            chunks: vec![
                PlanChunk {
                    size: 16,
                    download_size: 9,
                    ..PlanChunk::default()
                };
                4
            ],
            ..Plan::default()
        };
        (plan, chunks)
    }

    struct Fake {
        chunks: Vec<Vec<u8>>,
        fetched: AtomicUsize,
        /// Stop the run after this many fetches.
        stop_after: Option<(usize, Arc<Control>)>,
        /// Fail every fetch of this chunk.
        broken: Option<usize>,
    }

    impl Source for Fake {
        fn fetch(&self, index: usize) -> Result<Vec<u8>, String> {
            if self.broken == Some(index) {
                return Err("the CDN is down".into());
            }
            let count = self.fetched.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some((after, control)) = &self.stop_after
                && count >= *after
            {
                control.stop();
            }
            Ok(self.chunks[index].clone())
        }
    }

    fn fake(chunks: Vec<Vec<u8>>) -> Fake {
        Fake {
            chunks,
            fetched: AtomicUsize::new(0),
            stop_after: None,
            broken: None,
        }
    }

    #[test]
    fn the_space_needed_counts_only_whats_still_to_write() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Sample");
        assert_eq!(space_needed(&plan, &game), plan.size());
        // Stopped part-way: what's staged already needs no more room.
        let control = Arc::new(Control::new());
        let mut source = fake(chunks.clone());
        source.stop_after = Some((3, control.clone()));
        install(&plan, &game, &source, &control).unwrap();
        let (_, staged) = to_do(&plan, &game);
        assert_eq!(space_needed(&plan, &game), plan.size() - staged);
        // Installed: the same files again (an update) are staged whole,
        // beside the ones they replace.
        install(&plan, &game, &fake(chunks), &Control::new()).unwrap();
        assert_eq!(space_needed(&plan, &game), plan.size());
    }

    #[test]
    fn the_speed_limit_spaces_fetches_out() {
        let limit = Limit::new();
        let now = Instant::now();
        assert_eq!(limit.book(1_000_000, now), Duration::ZERO, "no limit yet");
        limit.set(Some(1_000));
        assert_eq!(limit.book(500, now), Duration::ZERO);
        assert_eq!(limit.book(500, now), Duration::from_millis(500));
        assert_eq!(limit.book(1_000, now), Duration::from_secs(1));
        // Time passing uses up what was booked.
        assert_eq!(
            limit.book(1_000, now + Duration::from_secs(5)),
            Duration::ZERO
        );
        limit.set(None);
        assert_eq!(limit.book(1_000_000, now), Duration::ZERO);
    }

    /// A source whose first fetch of chunk 0 stalls, as a server can;
    /// asked again, it answers at once.
    struct Stalling {
        chunks: Vec<Vec<u8>>,
    }

    impl Source for Stalling {
        fn fetch(&self, index: usize) -> Result<Vec<u8>, String> {
            if index == 0 {
                std::thread::sleep(Duration::from_secs(3));
            }
            Ok(self.chunks[index].clone())
        }

        fn fetch_again(&self, index: usize) -> Result<Vec<u8>, String> {
            Ok(self.chunks[index].clone())
        }
    }

    #[test]
    fn a_stalled_chunk_is_asked_for_again_and_the_install_goes_on() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Sample");
        let control = Control::new();
        let started = Instant::now();
        let written = std::thread::scope(|scope| {
            let running = scope.spawn(|| install(&plan, &game, &Stalling { chunks }, &control));
            // Everything written long before the stall ends: the rest went
            // on, and the stalled chunk came from asking again.
            while control.done() < plan.size() {
                assert!(
                    started.elapsed() < Duration::from_secs(2),
                    "held up by the stall: {:?}",
                    started.elapsed()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            running.join().unwrap().unwrap()
        });
        assert_eq!(written, Ended::Finished);
        assert_eq!(fs::read(game.join("Bin/Game.exe")).unwrap().len(), 24);
        assert_eq!(verify(&plan, &game, &Control::new()).unwrap(), Some(vec![]));
        // Counted once, though fetched twice.
        assert_eq!(control.downloaded(), plan.download_size());
    }

    #[test]
    fn a_limited_install_still_finishes() {
        static LIMIT: Limit = Limit::new();
        LIMIT.set(Some(50 * 1024 * 1024));
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let control = Control::limited(&LIMIT);
        assert_eq!(
            install(&plan, folder.path(), &fake(chunks), &control).unwrap(),
            Ended::Finished
        );
    }

    #[test]
    fn installs_checks_and_removes_a_build() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Sample");
        let source = fake(chunks);
        let control = Control::new();
        assert_eq!(
            install(&plan, &game, &source, &control).unwrap(),
            Ended::Finished
        );
        assert_eq!(fs::read(game.join("Bin/Game.exe")).unwrap().len(), 24);
        assert_eq!(control.done(), plan.size());
        assert_eq!(control.downloaded(), plan.download_size());
        // Each chunk fetched once, though chunk 0 is used twice.
        assert_eq!(source.fetched.load(Ordering::Relaxed), 4);
        assert!(!game.join(PROGRESS).exists());

        assert_eq!(verify(&plan, &game, &Control::new()).unwrap(), Some(vec![]));
        fs::write(game.join("Data/one.pak"), b"tampered").unwrap();
        fs::remove_file(game.join("Data/Deep/two.pak")).unwrap();
        assert_eq!(
            verify(&plan, &game, &Control::new()).unwrap(),
            Some(vec![1, 2])
        );

        // A repair rewrites only the bad files.
        let repair = plan.only(|file| file.path != "Bin/Game.exe");
        let again = fake(build().1);
        install(&repair, &game, &again, &Control::new()).unwrap();
        assert_eq!(verify(&plan, &game, &Control::new()).unwrap(), Some(vec![]));

        // Removing leaves the player's own files.
        fs::write(game.join("Data/save.dat"), b"mine").unwrap();
        remove(&plan, &game).unwrap();
        assert!(!game.join("Bin").exists());
        assert!(game.join("Data/save.dat").exists());
        assert!(!game.join("Data/Deep").exists());
    }

    #[test]
    fn a_stopped_update_leaves_the_build_that_was_there() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        install(&plan, folder.path(), &fake(chunks.clone()), &Control::new()).unwrap();
        let before: Vec<Vec<u8>> = plan
            .files
            .iter()
            .map(|file| fs::read(folder.path().join(&file.path)).unwrap())
            .collect();
        // The same files again, stopped part-way: nothing in place changes.
        let control = Arc::new(Control::new());
        let mut source = fake(chunks);
        source.stop_after = Some((2, control.clone()));
        assert_eq!(
            install(&plan, folder.path(), &source, &control).unwrap(),
            Ended::Stopped
        );
        for (file, was) in plan.files.iter().zip(&before) {
            assert_eq!(&fs::read(folder.path().join(&file.path)).unwrap(), was);
        }
        // Given up: what it staged goes, and the game is as it was.
        discard(folder.path());
        assert!(!folder.path().join(".cubby").exists());
        assert_eq!(
            verify(&plan, folder.path(), &Control::new()).unwrap(),
            Some(vec![])
        );
    }

    #[test]
    fn links_and_empty_folders_are_made_and_removed() {
        let (mut plan, chunks) = build();
        plan.links = vec![("Bin/libgame.so".into(), "../Data/one.pak".into())];
        plan.folders = vec!["Saves".into()];
        let folder = tempfile::tempdir().unwrap();
        install(&plan, folder.path(), &fake(chunks), &Control::new()).unwrap();
        assert_eq!(
            fs::read_link(folder.path().join("Bin/libgame.so")).unwrap(),
            Path::new("../Data/one.pak")
        );
        assert!(folder.path().join("Saves").is_dir());
        remove(&plan, folder.path()).unwrap();
        assert!(!folder.path().exists());
    }

    /// An update keeps the links and folders the new build still has, and
    /// what it put where the old build had something else; only what the
    /// new build lacks goes.
    #[test]
    fn an_update_keeps_the_links_the_new_build_still_has() {
        let (mut old, chunks) = build();
        old.links = vec![
            ("Bin/libgame.so".into(), "libgame.so.1".into()),
            ("Bin/libold.so".into(), "libold.so.1".into()),
            // A file in the new build.
            ("Data/Deep/two.pak".into(), "../one.pak".into()),
        ];
        old.folders = vec!["Saves".into(), "Logs".into()];
        // The old build has no `two.pak` file: a link is there instead.
        old.files.pop();
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Sample");
        install(&old, &game, &fake(chunks.clone()), &Control::new()).unwrap();
        fs::write(game.join("Saves/mine.sav"), b"progress").unwrap();

        let (mut new, _) = build();
        new.links = vec![
            ("Bin/libgame.so".into(), "libgame.so.1".into()),
            // A file in the old build.
            ("Bin/Game.exe".into(), "Game.bin".into()),
        ];
        new.folders = vec!["Saves".into(), "Mods".into()];
        new.files.remove(0);
        // As the service updates: the changed files, then what's gone.
        let old_files: HashMap<&str, [u8; 20]> = old
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.sha1))
            .collect();
        let changed = new.only(|file| old_files.get(file.path.as_str()) != Some(&file.sha1));
        install(&changed, &game, &fake(chunks), &Control::new()).unwrap();
        remove_gone(&old, &new, &game).unwrap();

        assert_eq!(
            fs::read_link(game.join("Bin/libgame.so")).unwrap(),
            Path::new("libgame.so.1"),
            "a link both builds have stays"
        );
        assert_eq!(
            fs::read_link(game.join("Bin/Game.exe")).unwrap(),
            Path::new("Game.bin"),
            "a link where the old build had a file stays"
        );
        assert!(
            game.join("Bin/libold.so").symlink_metadata().is_err(),
            "a link only the old build had goes"
        );
        let two = game.join("Data/Deep/two.pak");
        assert!(two.symlink_metadata().unwrap().is_file());
        assert_eq!(fs::read(two).unwrap(), vec![b'd'; 10]);
        assert_eq!(fs::read(game.join("Saves/mine.sav")).unwrap(), b"progress");
        assert!(game.join("Mods").is_dir());
        assert!(!game.join("Logs").exists());
        assert_eq!(verify(&new, &game, &Control::new()).unwrap(), Some(vec![]));
    }

    /// The empty folders a new build lists are there after an update that
    /// emptied them.
    #[test]
    fn an_update_keeps_a_folder_the_new_build_lists_empty() {
        let (old, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        install(&old, folder.path(), &fake(chunks), &Control::new()).unwrap();
        let (mut new, _) = build();
        new.files.pop();
        new.folders = vec!["Data/Deep".into()];
        remove_gone(&old, &new, folder.path()).unwrap();
        assert!(!folder.path().join("Data/Deep/two.pak").exists());
        assert!(folder.path().join("Data/Deep").is_dir());
        assert!(folder.path().join("Data/one.pak").is_file());
    }

    /// A build's links and folders aren't made past a link already in the
    /// game's folder, and removing a build deletes nothing past one.
    #[test]
    fn links_and_folders_stay_inside_the_game_folder() {
        let folder = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("mine.txt"), b"kept").unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), folder.path().join("out")).unwrap();
        let through = |links: &[(&str, &str)], folders: &[&str]| Plan {
            links: links
                .iter()
                .map(|&(path, target)| (path.to_owned(), target.to_owned()))
                .collect(),
            folders: folders.iter().map(|&path| path.to_owned()).collect(),
            ..Plan::default()
        };
        assert!(
            make_links_and_folders(&through(&[("out/link", "x")], &[]), folder.path()).is_err()
        );
        assert!(make_links_and_folders(&through(&[], &["out/sub"]), folder.path()).is_err());
        assert!(make_links_and_folders(&through(&[], &["out"]), folder.path()).is_err());
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 1);

        let mut plan = through(&[("out/mine.txt", "x")], &[]);
        plan.files.push(PlanFile {
            executable: false,
            path: "out/mine.txt".into(),
            sha1: [0; 20],
            parts: Vec::new(),
        });
        remove(&plan, folder.path()).unwrap();
        assert_eq!(
            fs::read(elsewhere.path().join("mine.txt")).unwrap(),
            b"kept"
        );
    }

    #[test]
    fn an_update_reads_unchanged_chunks_from_the_build_there() {
        let (mut plan, chunks) = build();
        for (chunk, data) in plan.chunks.iter_mut().zip(&chunks) {
            chunk.sha1 = Some(Sha1::digest(data).into());
        }
        let folder = tempfile::tempdir().unwrap();
        install(&plan, folder.path(), &fake(chunks.clone()), &Control::new()).unwrap();
        // The same build again, as an update would write it: every chunk is
        // in a file there, so nothing is downloaded.
        let mut update = plan.clone();
        update.reuse(&plan);
        let source = fake(chunks);
        install(&update, folder.path(), &source, &Control::new()).unwrap();
        assert_eq!(
            verify(&plan, folder.path(), &Control::new()).unwrap(),
            Some(vec![])
        );
        let whole = plan
            .files
            .iter()
            .flat_map(|file| &file.parts)
            .filter(|part| part.offset == 0 && part.size == plan.chunks[part.chunk].size)
            .count();
        assert!(whole > 0);
        assert!(source.fetched.load(Ordering::Relaxed) < plan.chunks.len());
    }

    #[test]
    fn nothing_is_written_through_a_link_in_the_game_folder() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let game = folder.path().join("Sample");
        fs::create_dir_all(&game).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), game.join("Data")).unwrap();
        assert!(install(&plan, &game, &fake(chunks), &Control::new()).is_err());
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_record_of_another_build_is_not_trusted() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let record = folder.path().join(PROGRESS);
        fs::create_dir_all(record.parent().unwrap()).unwrap();
        // Staged by another build, at the right sizes, but not its files.
        let staging = folder.path().join(STAGING);
        let mut text = String::from("build another\n");
        for file in &plan.files {
            let path = staging.join(&file.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![0; file.size() as usize]).unwrap();
            text.push_str(&format!("{}\n", file.path));
        }
        fs::write(&record, text).unwrap();
        install(&plan, folder.path(), &fake(chunks), &Control::new()).unwrap();
        assert_eq!(
            verify(&plan, folder.path(), &Control::new()).unwrap(),
            Some(vec![])
        );
    }

    #[test]
    fn a_stopped_install_resumes_where_it_left_off() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let control = Arc::new(Control::new());
        let mut source = fake(chunks.clone());
        source.stop_after = Some((3, control.clone()));
        let ended = install(&plan, folder.path(), &source, &control).unwrap();
        assert_eq!(ended, Ended::Stopped);
        let finished = read_record(&folder.path().join(PROGRESS), &fingerprint(&plan));
        assert!(finished.len() < 3);
        // Nothing is in place until every file is written.
        assert!(!folder.path().join("Bin").exists());

        let resumed = fake(chunks);
        let control = Control::new();
        assert_eq!(
            install(&plan, folder.path(), &resumed, &control).unwrap(),
            Ended::Finished
        );
        assert_eq!(
            verify(&plan, folder.path(), &Control::new()).unwrap(),
            Some(vec![])
        );
        // Files finished before weren't fetched again.
        assert!(resumed.fetched.load(Ordering::Relaxed) <= 4);
    }

    #[test]
    fn a_chunk_that_never_arrives_fails_the_install() {
        let (plan, chunks) = build();
        let folder = tempfile::tempdir().unwrap();
        let mut source = fake(chunks);
        source.broken = Some(3);
        let err = install(&plan, folder.path(), &source, &Control::new()).unwrap_err();
        assert!(err.0.contains("the CDN is down"), "{err}");
    }
}
