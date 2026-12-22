//! Valve's anti-cheat runtimes for Proton (decision 0023): Easy Anti-Cheat's
//! and BattlEye's, which a Windows game whose anti-cheat allows Linux needs
//! to play online. The Steam client installs them for the games it starts;
//! for those Skiff starts beside it, Skiff installs them itself, from Steam,
//! into its own folder, and points Proton at them (`PROTON_EAC_RUNTIME`,
//! `PROTON_BATTLEYE_RUNTIME`, which Wine reads).

use crate::Service;
use skiff_proto::{Error, Response};

/// One of the runtimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// Whether `runtime` isn't installed yet.
    fn anti_cheat_runtime_missing(&self, runtime: Runtime) -> bool {
        self.steam_tool_missing(runtime.appid())
    }

    /// `runtime`, installed and up to date: the variable and folder Proton
    /// is told it by.
    pub(crate) fn anti_cheat_runtime(&self, runtime: Runtime) -> Result<(String, String), Error> {
        let folder = self.steam_tool(runtime.appid())?;
        Ok((runtime.variable().to_owned(), folder.display().to_string()))
    }
}
