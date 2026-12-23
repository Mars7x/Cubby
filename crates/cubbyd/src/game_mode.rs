//! GameMode ("Full speed while playing"), through its portal: the service
//! registers a game's own process once it's running, and GameMode does the
//! rest (the CPU governor, the game's priority) until it exits.
//!
//! Not `gamemoderun`: it preloads GameMode's library into every process,
//! and inside the Steam runtime's container that library can't load the
//! rest of GameMode, so a game never reached it. The portal's calls by
//! process number fail too where the portal can't read the sandbox's
//! process namespace, so these go by pidfd (portal version 4).

use ashpd::desktop::game_mode::{GameMode, Status};
use rustix::fd::OwnedFd;
use rustix::process::{Pid, PidfdFlags, getpid, pidfd_open};
use std::os::fd::AsFd;

/// A pidfd for process `pid`, and one for this service, which asks.
fn pidfds(pid: u32) -> Option<(OwnedFd, OwnedFd)> {
    let target = pidfd_open(
        Pid::from_raw(i32::try_from(pid).ok()?)?,
        PidfdFlags::empty(),
    )
    .ok()?;
    let me = pidfd_open(getpid(), PidfdFlags::empty()).ok()?;
    Some((target, me))
}

/// Whether GameMode can be asked: the portal answers for this service's
/// own process, which needs GameMode installed outside the sandbox.
pub(crate) fn available() -> bool {
    // Tests have no desktop to ask.
    if cfg!(test) {
        return false;
    }
    let Some((target, me)) = pidfds(std::process::id()) else {
        return false;
    };
    futures_lite::future::block_on(async {
        let game_mode = GameMode::new().await.ok()?;
        game_mode
            .query_status_by_pidfd(&target.as_fd(), &me.as_fd())
            .await
            .ok()
    })
    .is_some_and(|status| status != Status::Rejected)
}

/// Registers the game running as `pid` with GameMode, which unregisters it
/// by itself when it exits. What went wrong is returned, for the game's
/// log.
pub(crate) fn register(pid: u32) -> Result<(), String> {
    let (target, me) = pidfds(pid).ok_or("its process is already gone")?;
    futures_lite::future::block_on(async {
        GameMode::new()
            .await?
            .register_by_pidfd(&target.as_fd(), &me.as_fd())
            .await
    })
    .map_err(|err| err.to_string())
}
