use cubby_core::{Job, JobId, JobState, Progress, ProgressPhase};
use cubby_proto::{Error, ErrorKind};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// The format version of `jobs.json`; see [`crate::Library`]'s for the rule.
const FORMAT: u32 = 1;
const FILE_NAME: &str = "jobs.json";

/// The download queue: every job the service knows, in queue order, kept on
/// disk so it survives restarts.
///
/// The runner (`installs.rs`) takes queued jobs one at a time. A job that
/// was running when the service stopped comes back paused, and resuming one
/// puts it back in the queue, carrying on where it stopped.
#[derive(Debug)]
pub struct Jobs {
    jobs: Vec<Job>,
    next_id: u64,
    file: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    next_id: u64,
    jobs: Vec<Job>,
}

impl Jobs {
    /// The queue kept in `folder`, or an empty one if there is none yet.
    pub fn open(folder: &Path) -> io::Result<Jobs> {
        let file = folder.join(FILE_NAME);
        let (jobs, next_id) = match std::fs::read(&file) {
            Ok(bytes) => {
                let saved: Saved = serde_json::from_slice(&bytes).map_err(|err| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{} is damaged: {err}", file.display()),
                    )
                })?;
                if saved.format != FORMAT {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "{} is format {}, and this cubbyd reads format {FORMAT}",
                            file.display(),
                            saved.format
                        ),
                    ));
                }
                (saved.jobs, saved.next_id)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => (Vec::new(), 1),
            Err(err) => return Err(err),
        };
        let jobs = jobs
            .into_iter()
            .map(|mut job| {
                // Interrupted by the restart (the service closed, the
                // computer off), not paused by the user: it carries on, in
                // its place in the queue, from the files it finished. One
                // the user paused stays paused.
                if let JobState::Running(_) = job.state {
                    job.state = JobState::Queued;
                }
                job
            })
            .collect();
        Ok(Jobs {
            jobs,
            next_id,
            file: Some(file),
        })
    }

    /// An empty queue that is never saved, for tests.
    pub fn in_memory() -> Jobs {
        Jobs {
            jobs: Vec::new(),
            next_id: 1,
            file: None,
        }
    }

    /// Every job, in queue order.
    pub(crate) fn list(&self) -> &[Job] {
        &self.jobs
    }

    /// Adds a job after the others that haven't finished, and saves.
    pub(crate) fn add(&mut self, kind: cubby_core::JobKind) -> Result<Job, Error> {
        let id = JobId(self.next_id);
        let job = Job {
            id,
            kind,
            state: JobState::Queued,
            ended: None,
        };
        let next_id = self.next_id;
        self.next_id += 1;
        self.change(|jobs| {
            let at = jobs
                .iter()
                .position(|job| job.state.is_over())
                .unwrap_or(jobs.len());
            jobs.insert(at, job.clone());
            Ok(job)
        })
        .inspect_err(|_| self.next_id = next_id)
    }

    /// Adds a job at the end of the queue, unsaved, for tests.
    #[cfg(test)]
    pub(crate) fn push(&mut self, kind: cubby_core::JobKind, state: JobState) -> JobId {
        let id = JobId(self.next_id);
        self.next_id += 1;
        self.jobs.push(Job {
            id,
            kind,
            state,
            ended: None,
        });
        id
    }

    /// The job `id`, as it now is.
    pub(crate) fn get(&self, id: JobId) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    /// The first job waiting its turn that may run now: `waits` holds
    /// back one that can't yet (an update to a game being played), and the
    /// queue goes on past it.
    pub(crate) fn next_queued(&self, waits: impl Fn(&Job) -> bool) -> Option<Job> {
        self.jobs
            .iter()
            .find(|job| job.state == JobState::Queued && !waits(job))
            .cloned()
    }

    /// Sets a job's state and saves. Returns it as it now is.
    pub(crate) fn set_state(&mut self, id: JobId, state: JobState) -> Result<Job, Error> {
        self.change_one(id, |job| {
            // When it ended, for "Installed today"; a retry clears it.
            job.ended = state.is_over().then(cubby_core::UnixTime::now);
            job.state = state;
            Ok(())
        })
    }

    /// Updates a running job's progress in memory only: it changes several
    /// times a second, and a restart carries the job on from the files it
    /// finished anyway.
    pub(crate) fn set_progress(&mut self, id: JobId, progress: Progress) -> Option<Job> {
        let job = self.jobs.iter_mut().find(|job| job.id == id)?;
        if !matches!(job.state, JobState::Running(_)) {
            return None;
        }
        job.state = JobState::Running(progress);
        Some(job.clone())
    }

    /// Pauses a running or queued job. Returns it as it now is.
    pub(crate) fn pause(&mut self, id: JobId) -> Result<Job, Error> {
        self.change_one(id, |job| match job.state {
            JobState::Running(progress) => {
                job.state = JobState::Paused(progress);
                Ok(())
            }
            JobState::Queued => {
                job.state = JobState::Paused(Progress::starting(
                    ProgressPhase::Preparing,
                    cubby_core::ByteCount::ZERO,
                ));
                Ok(())
            }
            _ => Err(Error::new(
                ErrorKind::WrongState,
                "only a running or waiting job can be paused",
            )),
        })
    }

    /// Puts a paused or failed job back in the queue. Returns it as it now is.
    pub(crate) fn resume(&mut self, id: JobId) -> Result<Job, Error> {
        self.change_one(id, |job| match job.state {
            JobState::Paused(_) | JobState::Failed { .. } => {
                job.state = JobState::Queued;
                Ok(())
            }
            _ => Err(Error::new(
                ErrorKind::WrongState,
                "only a paused or failed job can be resumed",
            )),
        })
    }

    /// Takes a job off the list: cancels it, or clears it once finished.
    pub(crate) fn cancel(&mut self, id: JobId) -> Result<(), Error> {
        self.change(|jobs| {
            let index = position(jobs, id)?;
            jobs.remove(index);
            Ok(())
        })
    }

    /// Moves a job that hasn't finished to just before `before`, or to the end
    /// of those that haven't. Returns the new order.
    pub(crate) fn reorder(
        &mut self,
        id: JobId,
        before: Option<JobId>,
    ) -> Result<Vec<JobId>, Error> {
        self.change(|jobs| {
            let from = position(jobs, id)?;
            if jobs[from].state.is_over() {
                return Err(Error::new(
                    ErrorKind::WrongState,
                    "a finished job can't be moved",
                ));
            }
            let job = jobs.remove(from);
            let to = match before {
                Some(before) => position(jobs, before)?,
                None => jobs
                    .iter()
                    .position(|job| job.state.is_over())
                    .unwrap_or(jobs.len()),
            };
            jobs.insert(to, job);
            Ok(jobs.iter().map(|job| job.id).collect())
        })
    }

    fn change_one(
        &mut self,
        id: JobId,
        change: impl FnOnce(&mut Job) -> Result<(), Error>,
    ) -> Result<Job, Error> {
        self.change(|jobs| {
            let index = position(jobs, id)?;
            change(&mut jobs[index])?;
            Ok(jobs[index].clone())
        })
    }

    /// Applies `change` and saves; on any failure the queue is as it was.
    fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Vec<Job>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let before = self.jobs.clone();
        let result = change(&mut self.jobs).and_then(|value| {
            self.save()
                .map(|()| value)
                .map_err(|err| Error::new(ErrorKind::Io, format!("couldn't save the queue: {err}")))
        });
        if result.is_err() {
            self.jobs = before;
        }
        result
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let saved = Saved {
            format: FORMAT,
            next_id: self.next_id,
            jobs: self.jobs.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&saved).map_err(io::Error::other)?;
        crate::disk::write_atomically(file, &bytes)
    }
}

fn position(jobs: &[Job], id: JobId) -> Result<usize, Error> {
    jobs.iter()
        .position(|job| job.id == id)
        .ok_or_else(|| Error::new(ErrorKind::UnknownJob, format!("no job {}", id.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::{ByteCount, GameId, JobKind, Source};

    fn update(key: &str) -> JobKind {
        JobKind::Update {
            game: GameId::new(Source::Epic, key).unwrap(),
        }
    }

    fn running() -> JobState {
        JobState::Running(Progress::starting(
            ProgressPhase::Downloading,
            ByteCount(100),
        ))
    }

    #[test]
    fn running_jobs_carry_on_and_paused_ones_stay_paused() {
        let folder = tempfile::tempdir().unwrap();
        let mut jobs = Jobs::open(folder.path()).unwrap();
        jobs.file = Some(folder.path().join(FILE_NAME));
        let interrupted = jobs.push(update("a"), running());
        let paused = jobs.push(update("b"), running());
        jobs.pause(paused).unwrap();
        jobs.save().unwrap();
        let reopened = Jobs::open(folder.path()).unwrap();
        let state = |id| {
            reopened
                .list()
                .iter()
                .find(|job| job.id == id)
                .unwrap()
                .state
                .clone()
        };
        assert_eq!(state(interrupted), JobState::Queued);
        assert!(matches!(state(paused), JobState::Paused(_)));
        assert_eq!(
            reopened.next_queued(|_| false).map(|job| job.id),
            Some(interrupted)
        );
    }

    #[test]
    fn pause_and_resume() {
        let mut jobs = Jobs::in_memory();
        let id = jobs.push(update("a"), running());
        assert!(matches!(jobs.pause(id).unwrap().state, JobState::Paused(_)));
        assert_eq!(jobs.pause(id).unwrap_err().kind, ErrorKind::WrongState);
        assert_eq!(jobs.resume(id).unwrap().state, JobState::Queued);
        assert_eq!(jobs.resume(id).unwrap_err().kind, ErrorKind::WrongState);
    }

    #[test]
    fn reorder_keeps_finished_jobs_last() {
        let mut jobs = Jobs::in_memory();
        let a = jobs.push(update("a"), JobState::Queued);
        let b = jobs.push(update("b"), JobState::Queued);
        let done = jobs.push(update("c"), JobState::Finished);
        assert_eq!(jobs.reorder(b, Some(a)).unwrap(), [b, a, done]);
        assert_eq!(jobs.reorder(b, None).unwrap(), [a, b, done]);
        assert_eq!(
            jobs.reorder(done, None).unwrap_err().kind,
            ErrorKind::WrongState
        );
    }

    /// A job held back (its game being played) lets the queue go on past it.
    #[test]
    fn a_held_job_lets_the_next_run() {
        let mut jobs = Jobs::in_memory();
        let held = jobs.push(update("a"), JobState::Queued);
        let next = jobs.push(update("b"), JobState::Queued);
        let waits = |job: &Job| job.id == held;
        assert_eq!(jobs.next_queued(waits).map(|job| job.id), Some(next));
        assert_eq!(jobs.next_queued(|_| false).map(|job| job.id), Some(held));
    }

    #[test]
    fn cancel_removes() {
        let mut jobs = Jobs::in_memory();
        let a = jobs.push(update("a"), JobState::Queued);
        jobs.cancel(a).unwrap();
        assert!(jobs.list().is_empty());
        assert_eq!(jobs.cancel(a).unwrap_err().kind, ErrorKind::UnknownJob);
    }
}
