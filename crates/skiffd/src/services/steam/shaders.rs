//! Download and replay Steam's portable Vulkan pipeline collection before launch.

use super::{appid, redist::download_depot};
use crate::Service;
use skiff_core::GameId;
use std::fs::{self, File};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const PIPELINES: &str = "fozpipelinesv6/steam_pipeline_cache.foz";

fn cache_populated(folder: &Path) -> bool {
    let mut pending = vec![folder.to_owned()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() {
                return true;
            }
            if kind.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    false
}

/// Identifies the Vulkan device and driver used for replay. `--summary`
/// unnecessarily requires a working display on some vulkaninfo builds, so a
/// headless daemon falls back to JSON mode. Its generated filename contains
/// the selected device and driver version and is stable without retaining the
/// very large capability document.
fn gpu_fingerprint(
    vulkaninfo: &Path,
    environment: &[(String, String)],
    driver_cache: &Path,
    scratch: &Path,
) -> Option<String> {
    let prefix = format!("{}\n", driver_cache.display());
    if let Some(devices) = Command::new(vulkaninfo)
        .arg("--summary")
        .envs(environment.iter().cloned())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.split_once("Devices:").map(|(_, d)| d.to_owned()))
    {
        return Some(format!("{prefix}{devices}"));
    }

    let _ = fs::remove_dir_all(scratch);
    fs::create_dir_all(scratch).ok()?;
    let generated = (|| {
        let status = Command::new(vulkaninfo)
            .arg("--json=0")
            .current_dir(scratch)
            .envs(environment.iter().cloned())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        status.success().then_some(())?;
        fs::read_dir(scratch).ok()?.flatten().find_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            (name.starts_with("VP_VULKANINFO_") && name.ends_with(".json")).then_some(name)
        })
    })();
    let _ = fs::remove_dir_all(scratch);
    let generated = generated?;
    Some(format!("{prefix}headless:{generated}\n"))
}

/// Fossilize's replayer, as the Flatpak builds it in (on `PATH`).
fn replay_tool() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("fossilize-replay"))
        .find(|path| path.is_file())
}

/// The Steam Linux Runtime umu keeps for this kind of computer.
const UMU_RUNTIME: &str = if cfg!(target_arch = "aarch64") {
    "umu/steamrt4-arm64"
} else {
    "umu/steamrt4"
};

/// A current Steam Linux Runtime for an older Fossilize binary whose Vulkan
/// loader cannot understand the host driver's advertised API version.
/// `umu_folders`: where umu keeps its runtime (`runners.rs`).
fn replay_runtime(umu_folders: Option<&Path>) -> Option<PathBuf> {
    umu_folders
        .into_iter()
        .map(|folders| folders.join(UMU_RUNTIME).join("run"))
        .chain(skiff_steam::local::find().into_iter().flat_map(|steam| {
            [
                "SteamLinuxRuntime_4",
                "SteamLinuxRuntime_sniper",
                "SteamLinuxRuntime_soldier",
            ]
            .map(move |runtime| {
                steam
                    .root
                    .join("steamapps/common")
                    .join(runtime)
                    .join("run")
            })
        }))
        .find(|path| path.is_file())
}

fn vulkaninfo_tool(shared: Option<&Path>) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("vulkaninfo"))
        .chain(shared.into_iter().flat_map(|shared| {
            fs::read_dir(shared.join(UMU_RUNTIME).join("var"))
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("tmp-"))
                .map(|entry| entry.path().join("usr/bin/vulkaninfo"))
        }))
        .find(|path| path.is_file())
}

impl Service {
    /// The game and replay process inherit the same Vulkan and driver-cache settings.
    pub(crate) fn prepare_steam_shaders(
        &self,
        game: &GameId,
        command: &mut skiff_runner::Command,
        // Called once, as work begins (a download or a replay); never when
        // the cache is ready or there's none to prepare.
        working: &mut dyn FnMut(),
        // How far the replay has got, in percent, as Fossilize reports it.
        replayed: &mut dyn FnMut(u8),
    ) -> Result<String, String> {
        let app = appid(game).map_err(|e| e.message)?;
        let folder = self
            .cache()
            .ok_or("this service has no cache folder")?
            .join("shaders")
            .join(app.to_string());
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join("lock"))
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let index = folder.join("manifest");
        let fresh = fs::metadata(&index)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(86400));
        let cached = fs::read_to_string(&index)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());
        let usable =
            cached.filter(|id| *id != 0 && folder.join(id.to_string()).join(PIPELINES).is_file());
        let gid = if fresh && (usable.is_some() || cached == Some(0)) {
            cached.unwrap_or_default()
        } else {
            let mut lookup = || {
                let session = self
                    .steam_session()
                    .map_err(|e| e.message)?
                    .ok_or("Steam account unavailable")?;
                let id = skiff_steam::shaders::pipeline_manifest(&session, app)
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default();
                if id != 0 && usable != Some(id) {
                    working();
                    let depot = folder.join(id.to_string());
                    download_depot(&session, app, app, id, &depot).map_err(|e| e.message)?;
                    if !depot.join(PIPELINES).is_file() {
                        return Err("Steam collection has no Vulkan pipeline database".to_owned());
                    }
                }
                crate::disk::write_atomically(&index, id.to_string().as_bytes())
                    .map_err(|e| e.to_string())?;
                Ok(id)
            };
            match (lookup(), usable) {
                (Ok(id), _) => id,
                (Err(_), Some(id)) => id,
                (Err(err), None) => return Err(err),
            }
        };
        if gid == 0 {
            return Ok("Steam has no portable pipeline collection".into());
        }
        let replay =
            replay_tool().ok_or("pipeline cache downloaded; fossilize-replay unavailable")?;
        let dir = folder.join(gid.to_string());
        // Respect a game-specific or inherited cache override. Otherwise keep the
        // driver cache alongside this game's pipelines so Proton can use the replay
        // output. Mesa and NVIDIA ignore one another's variables, so setting both is
        // harmless and makes the prepared cache portable across supported drivers.
        let driver_cache = command
            .environment
            .iter()
            .rev()
            .find(|(k, _)| k == "MESA_SHADER_CACHE_DIR" || k == "__GL_SHADER_DISK_CACHE_PATH")
            .map(|(_, v)| PathBuf::from(v))
            .or_else(|| std::env::var_os("MESA_SHADER_CACHE_DIR").map(PathBuf::from))
            .or_else(|| std::env::var_os("__GL_SHADER_DISK_CACHE_PATH").map(PathBuf::from))
            .unwrap_or_else(|| folder.join("driver"));
        fs::create_dir_all(&driver_cache).map_err(|e| e.to_string())?;
        for variable in ["MESA_SHADER_CACHE_DIR", "__GL_SHADER_DISK_CACHE_PATH"] {
            if !command.environment.iter().any(|(k, _)| k == variable) {
                command
                    .environment
                    .push((variable.into(), driver_cache.display().to_string()));
            }
        }
        if !command
            .environment
            .iter()
            .any(|(k, _)| k == "__GL_SHADER_DISK_CACHE")
        {
            command
                .environment
                .push(("__GL_SHADER_DISK_CACHE".into(), "1".into()));
        }
        let receipt = dir.join("replay-device");
        let umu_folders = self.umu_folders_path();
        let fingerprint = vulkaninfo_tool(umu_folders.as_deref()).and_then(|vulkaninfo| {
            gpu_fingerprint(
                &vulkaninfo,
                &command.environment,
                &driver_cache,
                &folder.join(".vulkaninfo"),
            )
        });
        if cache_populated(&driver_cache)
            && fingerprint
                .as_ref()
                .is_some_and(|f| fs::read_to_string(&receipt).as_ref().ok() == Some(f))
        {
            return Ok(format!("using prepared pipeline manifest {gid}"));
        }
        working();
        let log_path = folder.join("replay.log");
        let log = File::create(&log_path).map_err(|e| e.to_string())?;
        // Keep the same GPU selection and driver cache across both attempts.
        // As Steam replays them: pipelines in child processes, so one the
        // driver crashes or hangs on is noted and skipped rather than ending
        // the replay; shaders that aren't valid SPIR-V skipped outright.
        // Its progress reports, read on the way to the log, say how far it
        // has got.
        let mut run = |mut process: Command, mut log: File| {
            let mut child = process
                .envs(command.environment.iter().cloned())
                .args([
                    "--master-process",
                    "--quiet-slave",
                    "--spirv-val",
                    "--progress",
                ])
                .args(["--timeout-seconds", "10"])
                .args(["--num-threads", "3", "--replayer-cache"])
                .arg(dir.join("replayed"))
                .arg(dir.join(PIPELINES))
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            if let Some(output) = child.stderr.take() {
                let mut report = Report::default();
                for line in std::io::BufReader::new(output)
                    .lines()
                    .map_while(Result::ok)
                {
                    let _ = writeln!(log, "{line}");
                    if let Some(percent) = report.read(&line) {
                        replayed(percent);
                    }
                }
            }
            child.wait().map_err(|e| e.to_string())
        };
        let mut status = run(Command::new(&replay), log)?;
        if !status.success()
            && fs::read_to_string(&log_path).is_ok_and(|text| {
                text.contains("API version which is unsupported by this Vulkan loader")
            })
            && let Some(runtime) = replay_runtime(umu_folders.as_deref())
        {
            let mut process = Command::new(runtime);
            process.arg("--").arg(&replay);
            let log = File::options()
                .append(true)
                .open(&log_path)
                .map_err(|e| e.to_string())?;
            status = run(process, log)?;
        }
        if !status.success() {
            return Err(format!(
                "pipeline replay {status}; see {}",
                folder.join("replay.log").display()
            ));
        }
        if let Some(fingerprint) = fingerprint {
            crate::disk::write_atomically(&receipt, fingerprint.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        Ok(format!("prepared Steam pipeline manifest {gid}"))
    }
}

/// Fossilize's progress reports (`--progress`), read a line at a time.
///
/// The count is its `Overall` one. Those of each kind of pipeline are of
/// what it has found so far, which grows as it reads the collection, so a
/// percent of them goes down over and over.
#[derive(Default)]
struct Report {
    /// The furthest it has said it got, in percent.
    reached: u8,
}

impl Report {
    /// Reads `line`; the percent done, if it says so. Never less than
    /// before: the total still shifts a little.
    fn read(&mut self, line: &str) -> Option<u8> {
        let line = line.trim_start_matches("Fossilize INFO:").trim();
        let (done, total) = line.strip_prefix("Overall")?.split_once('/')?;
        let done = done.trim().parse::<u64>().ok()?;
        let total = total.trim().parse::<u64>().ok()?;
        let percent = (done.min(total) * 100).checked_div(total)?;
        self.reached = self.reached.max(u8::try_from(percent).unwrap_or(100));
        Some(self.reached)
    }
}

#[cfg(test)]
mod tests {
    /// Portal 2's counts, as Fossilize gave them: the pipelines found grow
    /// from one report to the next, and the percent never goes down.
    #[test]
    fn replay_progress_never_goes_back() {
        let mut report = super::Report::default();
        let mut read = |overall: &str, graphics: &str| {
            [
                " Progress report:".to_owned(),
                format!("   Overall {overall}"),
                format!("   Compile graphics {graphics}, skipped 341, cached 0"),
                "   Compile compute 0 / 0, skipped 0, cached 0".to_owned(),
                "   Compile raytracing 0 / 0, skipped 0, cached 0".to_owned(),
            ]
            .iter()
            .filter_map(|line| report.read(&format!("Fossilize INFO: {line}")))
            .collect::<Vec<_>>()
        };
        assert!(read("0 / 0", "0 / 0").is_empty());
        assert_eq!(read("4 / 45462", "0 / 6144"), [0]);
        assert_eq!(read("14759 / 43354", "12201 / 32768"), [34]);
        assert_eq!(read("15595 / 43170", "12971 / 34816"), [36]);
        // Even if its total were to grow.
        assert_eq!(read("15600 / 50000", "12971 / 34816"), [36]);
        assert_eq!(read("23801 / 40967", "20096 / 43635"), [58]);
    }

    #[test]
    fn driver_cache_is_ready_when_any_driver_wrote_a_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!super::cache_populated(dir.path()));
        let nested = dir.path().join("mesa_shader_cache/ab");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(!super::cache_populated(dir.path()));
        std::fs::write(nested.join("entry"), b"cache").unwrap();
        assert!(super::cache_populated(dir.path()));
    }
}
