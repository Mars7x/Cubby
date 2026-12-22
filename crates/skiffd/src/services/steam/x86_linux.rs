//! x86 Linux games on an ARM computer (decision 0026). FEX runs them:
//! Valve's own build, the one its Steam client uses on ARM. It's given an
//! x86 system to find libraries in, Valve's Steam Linux Runtime 4.0, and
//! hands the game's Vulkan, OpenGL and Wayland calls to this computer's own
//! drivers, so only the game's own code is translated.
//!
//! Both come from Steam into Skiff's own folder, the first time a game needs
//! them, as the anti-cheat runtimes do (`tools.rs`).

use crate::Service;
use skiff_proto::{Error, ErrorKind};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Whether this is an ARM computer, which needs all this.
const ARM: bool = cfg!(target_arch = "aarch64");

/// FEX, as an app on Steam.
const FEX: u32 = 3_127_680;

/// Steam Linux Runtime 4.0 for x86. FEX's libraries that stand in for the
/// drivers need a newer C library than the older runtimes have.
const RUNTIME: u32 = 4_183_110;

/// An ELF file's processor (`e_machine`), if `path` is one.
fn processor(path: &Path) -> Option<u16> {
    let mut header = [0; 20];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    (header.starts_with(b"\x7fELF") && header[5] == 1)
        .then(|| u16::from_le_bytes([header[18], header[19]]))
}

/// x86's 32- and 64-bit processors, and ARM's 64-bit ones, as ELF has them.
const X86: [u16; 2] = [3, 62];
const ARM64: u16 = 183;

/// Whether `program`, of the game in `folder`, is made for x86. A script is
/// as the programs it can start are: it runs as it is where the game has any
/// for ARM, which it then picks by the processor it finds.
fn is_x86(program: &Path, folder: &Path) -> bool {
    if let Some(processor) = processor(program) {
        return X86.contains(&processor);
    }
    let mut x86 = false;
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(kind) if kind.is_file() && crate::launch::is_native_program(&path) => {
                    match processor(&path) {
                        Some(ARM64) => return false,
                        Some(processor) if X86.contains(&processor) => x86 = true,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    x86
}

/// What FEX is told: where the x86 system is, and which of its libraries are
/// answered by this computer's own.
fn configuration(fex: &Path, system: &Path) -> serde_json::Value {
    serde_json::json!({
        "Config": {
            "RootFS": system,
            "ThunkHostLibs": fex.join("usr/lib/aarch64-linux-gnu/fex-emu/HostThunks"),
            "ThunkGuestLibs": fex.join("usr/share/fex-emu/GuestThunks"),
            // As Valve's own configuration has them.
            "DiskCache": "1",
            "X87ReducedPrecision": "1",
        },
        "ThunksDB": {
            "Vulkan": 1, "GL": 1, "EGL": 1, "WaylandClient": 1, "drm": 1, "asound": 1,
        },
    })
}

impl Service {
    /// Whether the Linux game `program`, in `folder`, must be translated to
    /// run here.
    pub(crate) fn needs_translating(&self, program: &Path, folder: &Path) -> bool {
        ARM && is_x86(program, folder)
    }

    /// Whether something must be downloaded before one can.
    pub(crate) fn translator_due(&self) -> bool {
        [FEX, RUNTIME]
            .into_iter()
            .any(|app| self.steam_tool_missing(app))
    }

    /// FEX, installed and up to date, and set up to run x86 Linux games.
    pub(crate) fn translator(&self) -> Result<skiff_runner::Translator, Error> {
        let fex = self.steam_tool(FEX)?;
        let runtime = self.steam_tool(RUNTIME)?;
        let io = |err: std::io::Error| Error::new(ErrorKind::Io, format!("x86 system: {err}"));
        let system = self.x86_system(&runtime)?;
        let state = self
            .cache()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no cache folder"))?
            .join("fex");
        std::fs::create_dir_all(&state).map_err(io)?;
        let config = state.join("Config.json");
        std::fs::write(&config, configuration(&fex, &system).to_string()).map_err(io)?;
        // Its folders are read as prefixes, so they end in `/`.
        let folder = format!("{}/", state.display());
        Ok(skiff_runner::Translator {
            program: fex.join("usr/bin/FEX"),
            environment: [
                ("FEX_PORTABLE", "1".to_owned()),
                ("FEX_APP_CONFIG", config.display().to_string()),
                ("FEX_APP_CONFIG_LOCATION", folder.clone()),
                ("FEX_APP_DATA_LOCATION", folder.clone()),
                ("FEX_APP_CACHE_LOCATION", folder),
            ]
            .map(|(name, value)| (name.to_owned(), value))
            .into(),
        })
    }

    /// The runtime laid out as a system (`skiff_steam::runtime`), made once
    /// for each of its versions. Older ones go once no game may be in them.
    fn x86_system(&self, runtime: &Path) -> Result<PathBuf, Error> {
        let failed = |err: String| Error::new(ErrorKind::Io, format!("x86 system: {err}"));
        let version = super::tools::kept_version(runtime)
            .ok_or_else(|| failed("the runtime has no version".into()))?;
        let systems = runtime.with_file_name("x86-systems");
        let system = systems.join(crate::util::file_safe(&version));
        // Two games starting at once make it once.
        static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _making = MAKING.lock().unwrap_or_else(|p| p.into_inner());
        if system.is_dir() {
            return Ok(system);
        }
        if self.running().is_empty() {
            let _ = std::fs::remove_dir_all(&systems);
        }
        // Whole or not at all: made beside its place, then moved there.
        let making = systems.join("making");
        let _ = std::fs::remove_dir_all(&making);
        skiff_steam::runtime::lay_out(runtime, &making).map_err(|err| failed(err.to_string()))?;
        std::fs::rename(&making, &system).map_err(|err| failed(err.to_string()))?;
        Ok(system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of an ELF program for `machine`: one program header, naming
    /// its interpreter.
    fn program(machine: u16) -> Vec<u8> {
        let mut bytes = vec![0; 64 + 56];
        bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        bytes[18..20].copy_from_slice(&machine.to_le_bytes());
        bytes[32] = 64;
        bytes[54] = 56;
        bytes[56] = 1;
        bytes[64] = 3;
        bytes
    }

    #[test]
    fn a_game_is_told_x86_or_arm_by_its_programs() {
        let game = tempfile::tempdir().unwrap();
        let at = |name: &str| game.path().join(name);
        std::fs::create_dir(at("bin")).unwrap();
        std::fs::write(at("bin/game.x86_64"), program(62)).unwrap();
        std::fs::write(at("run.sh"), "#!/bin/sh\nexec bin/game.x86_64\n").unwrap();
        assert!(is_x86(&at("bin/game.x86_64"), game.path()));
        assert!(is_x86(&at("run.sh"), game.path()));
        // A build for each: the script picks, and each program is what it is.
        std::fs::write(at("bin/game.arm64"), program(ARM64)).unwrap();
        assert!(!is_x86(&at("run.sh"), game.path()));
        assert!(!is_x86(&at("bin/game.arm64"), game.path()));
        assert!(is_x86(&at("bin/game.x86_64"), game.path()));
    }

    #[test]
    fn a_script_with_no_programs_runs_as_it_is() {
        let game = tempfile::tempdir().unwrap();
        let script = game.path().join("run.sh");
        std::fs::write(&script, "#!/bin/sh\npython3 game.py\n").unwrap();
        assert!(!is_x86(&script, game.path()));
    }
}
