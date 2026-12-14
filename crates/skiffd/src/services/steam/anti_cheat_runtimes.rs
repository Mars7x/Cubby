//! Valve's anti-cheat runtimes for Proton (decision 0023): Easy Anti-Cheat's
//! and BattlEye's, which a Windows game whose anti-cheat allows Linux needs
//! to play online. The Steam client installs them for the games it starts;
//! for those Skiff starts beside it, Skiff installs them itself, from Steam,
//! into its own folder, and points Proton at them (`PROTON_EAC_RUNTIME`,
//! `PROTON_BATTLEYE_RUNTIME`, which Wine reads).

use crate::Service;
use skiff_core::Platform;
use skiff_proto::{Error, ErrorKind, Response};
use std::collections::HashSet;

use std::sync::Mutex;

/// One of the runtimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Runtime {
    EasyAntiCheat,
    BattlEye,
}

impl Runtime {
    /// Its app on Steam.
    fn appid(self) -> u32 {
        match self {
            Runtime::EasyAntiCheat => 1826330,
            Runtime::BattlEye => 1161040,
        }
    }

    /// The variable that tells Proton where it is.
    fn variable(self) -> &'static str {
        match self {
            Runtime::EasyAntiCheat => "PROTON_EAC_RUNTIME",
            Runtime::BattlEye => "PROTON_BATTLEYE_RUNTIME",
        }
    }

    /// The anti-cheat it's for, as reports name it.
    fn system(self) -> &'static str {
        match self {
            Runtime::EasyAntiCheat => "Easy Anti-Cheat",
            Runtime::BattlEye => "BattlEye",
        }
    }
}

/// The runtimes checked against Steam's current build this run.
#[derive(Debug, Default)]
pub(crate) struct Checked(Mutex<HashSet<Runtime>>);

impl Service {
    /// The runtimes `game` needs: those of its anti-cheat, whatever the list
    /// says of Linux. The list lags: Fortnite's Easy Anti-Cheat let Linux in
    /// on 2026-12-02 while it still said "Denied", and without the runtime
    /// the game can't start its anti-cheat at all. Where Linux really is kept
    /// out, the runtime costs a download and changes nothing.
    pub(crate) fn anti_cheat_runtimes(&self, game: &skiff_core::GameId) -> Vec<Runtime> {
        let Ok(Response::AntiCheat(Some(found))) = self.anti_cheat(game) else {
            return Vec::new();
        };
        [Runtime::EasyAntiCheat, Runtime::BattlEye]
            .into_iter()
            .filter(|runtime| {
                found
                    .systems
                    .iter()
                    .any(|system| system == runtime.system())
            })
            .collect()
    }

    /// Whether a runtime `game` needs must be installed or updated before
    /// it starts without Steam's client (an Epic game).
    pub(crate) fn proton_anti_cheat_due(&self, game: &skiff_core::GameId) -> bool {
        self.anti_cheat_runtimes(game)
            .into_iter()
            .any(|runtime| self.anti_cheat_runtime_missing(runtime))
    }

    /// For a game Skiff starts without Steam's client beside it (an Epic
    /// game): its anti-cheat's runtimes, set up from Steam as for Steam's
    /// own games, as the variables Proton reads; notes on any that couldn't
    /// be (online play needs them, the game still starts).
    pub(crate) fn proton_anti_cheat(
        &self,
        game: &skiff_core::GameId,
        notes: &mut Vec<String>,
    ) -> Vec<(String, String)> {
        let mut environment = Vec::new();
        for runtime in self.anti_cheat_runtimes(game) {
            match self.anti_cheat_runtime(runtime) {
                Ok(variable) => environment.push(variable),
                Err(err) => notes.push(format!("anti-cheat runtime: {err}")),
            }
        }
        environment
    }

    /// The runtimes `game` needs beside the hidden client, each with
    /// whether it must be installed first: a start shows that as a step.
    /// One already installed is still checked for an update, without one.
    pub(crate) fn client_runtimes(&self, game: &skiff_core::GameId) -> Vec<(Runtime, bool)> {
        self.anti_cheat_runtimes(game)
            .into_iter()
            .map(|runtime| (runtime, self.anti_cheat_runtime_missing(runtime)))
            .collect()
    }

    /// Whether `runtime` isn't installed yet: the folder Skiff keeps it in
    /// has no note of its version.
    fn anti_cheat_runtime_missing(&self, runtime: Runtime) -> bool {
        self.anti_cheat_runtime_folder(runtime)
            .is_none_or(|folder| !folder.join(".skiff-version").is_file())
    }

    /// Where Skiff keeps `runtime`.
    fn anti_cheat_runtime_folder(&self, runtime: Runtime) -> Option<std::path::PathBuf> {
        Some(
            self.data()?
                .join("tools")
                .join("steam")
                .join(runtime.appid().to_string()),
        )
    }

    /// Whether `runtime` must be installed or brought up to date before a
    /// game uses it this run.
    fn anti_cheat_runtime_due(&self, runtime: Runtime) -> bool {
        !self
            .services
            .steam
            .runtimes_checked
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(&runtime)
    }

    /// `runtime`, installed and up to date (checked once a run): the
    /// variable and folder Proton is told it by.
    pub(crate) fn anti_cheat_runtime(&self, runtime: Runtime) -> Result<(String, String), Error> {
        let folder = self
            .anti_cheat_runtime_folder(runtime)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no data folder"))?;
        if self.anti_cheat_runtime_due(runtime) {
            self.install_anti_cheat_runtime(runtime, &folder)?;
            self.services
                .steam
                .runtimes_checked
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(runtime);
        }
        Ok((runtime.variable().to_owned(), folder.display().to_string()))
    }

    /// Installs `runtime` into `folder`, or updates it there, from Steam:
    /// asking for its free license first, as the Steam client does.
    fn install_anti_cheat_runtime(
        &self,
        runtime: Runtime,
        folder: &std::path::Path,
    ) -> Result<(), Error> {
        let version_file = folder.join(".skiff-version");
        let session = self.steam_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "Sign in to Steam for its anti-cheat",
            )
        })?;
        // Already the account's, it's simply OK.
        skiff_steam::licenses::request_free(&session, runtime.appid())
            .map_err(super::steam_error)?;
        let (build, _) = self
            .steam_tool_build(runtime.appid(), Platform::Linux)
            .or_else(|_| self.steam_tool_build(runtime.appid(), Platform::Windows))?;
        if std::fs::read_to_string(&version_file)
            .is_ok_and(|kept| kept.trim() == build.files.version)
        {
            return Ok(());
        }
        crate::installs::check_space(&build.files.plan, folder)?;
        let ended = skiff_install::install(
            &build.files.plan,
            folder,
            build.chunks.as_ref(),
            &crate::installs::limited_control(),
        )
        .map_err(|err| Error::new(ErrorKind::Store, err.0))?;
        if ended != skiff_install::Ended::Finished {
            return Err(Error::new(ErrorKind::Store, "its download stopped"));
        }
        std::fs::write(&version_file, &build.files.version)
            .map_err(|err| Error::new(ErrorKind::Io, err.to_string()))
    }
}
