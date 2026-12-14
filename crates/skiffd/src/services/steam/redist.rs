//! What a Windows game needs installed in its prefix before it first
//! starts, as the Steam client runs it: install scripts (`installscript.vdf`)
//! naming installers (Visual C++, DirectX, .NET) and their arguments.
//!
//! - **The game's own:** files its depots mark as install scripts, with the
//!   installers beside them (`_CommonRedist`).
//! - **Shared ones:** depots it takes from Steamworks Common Redistributables
//!   (app 228980), downloaded once for every game into the cache folder,
//!   each with its own scripts.
//!
//! Each script's "Run Process" entries run once per prefix ([`ScriptRun`]),
//! before the game, by the launcher. Registry entries and uninstall steps
//! aren't Skiff's to do.

use super::installs::{SteamChunks, SteamRecord};
use super::{appid, steam_error};
use crate::Service;
use crate::services::ScriptRun;
use skiff_core::GameId;
use skiff_proto::{Error, ErrorKind};
use skiff_steam::content::Content;
use skiff_steam::depot::{self, Manifest};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Steamworks Common Redistributables, whose depots games share.
const REDIST_APP: u32 = 228_980;

impl Service {
    /// The installers `game`'s scripts run, in `folder` where it's
    /// installed and in the shared depots it takes (downloaded first if
    /// they're not here yet). None for a Linux build.
    ///
    /// The shared ones (Visual C++, DirectX) come first, as Steam runs
    /// them: a game's own installers may need them. Stellar Blade's
    /// PlayStation runtime, run into a prefix without Visual C++ yet,
    /// failed and rolled back, and the game couldn't start.
    pub(crate) fn steam_install_scripts(
        &self,
        game: &GameId,
        folder: &Path,
    ) -> Result<Vec<ScriptRun>, Error> {
        let Some(record) = self.steam_record(game) else {
            return Ok(Vec::new());
        };
        if !record.windows {
            return Ok(Vec::new());
        }
        let mut runs = Vec::new();
        for (manifest, shared_folder) in &self.steam_shared_depots(game)? {
            runs.extend(scripts_in(std::slice::from_ref(manifest), shared_folder));
        }
        runs.extend(scripts_in(&record.manifests, folder));
        Ok(runs)
    }

    /// The shared redistributable depots `game` takes, each downloaded into
    /// its own folder (kept between games), with its manifest.
    fn steam_shared_depots(&self, game: &GameId) -> Result<Vec<(Manifest, PathBuf)>, Error> {
        let cache = self
            .cache()
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no cache folder"))?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let appid = appid(game)?;
        let infos =
            skiff_steam::pics::app_info(&session, &[appid, REDIST_APP]).map_err(steam_error)?;
        let (Some(game_info), Some(redist_info)) = (
            infos.iter().find(|info| info.appid == appid),
            infos.iter().find(|info| info.appid == REDIST_APP),
        ) else {
            return Ok(Vec::new());
        };
        let wanted: Vec<u32> = Content::of(game_info)
            .depots
            .iter()
            .filter(|depot| depot.from_app == Some(REDIST_APP))
            .filter(|depot| {
                depot.systems.is_empty() || depot.systems.iter().any(|os| os == "windows")
            })
            .map(|depot| depot.id)
            .collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let redist = Content::of(redist_info);
        let mut found = Vec::new();
        for id in wanted {
            let Some(gid) = redist
                .depots
                .iter()
                .find(|depot| depot.id == id)
                .and_then(|depot| depot.manifest)
            else {
                continue;
            };
            let folder = cache.join("steam-shared").join(id.to_string());
            let kept = folder.join(".skiff-manifest.json");
            let current = std::fs::read(&kept)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
                .filter(|manifest| manifest.gid == gid);
            let manifest = match current {
                Some(manifest) => manifest,
                None => {
                    let manifest = download_depot(&session, REDIST_APP, id, gid, &folder)?;
                    let bytes = serde_json::to_vec(&manifest)
                        .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
                    crate::disk::write_atomically(&kept, &bytes).map_err(|err| {
                        Error::new(
                            ErrorKind::Io,
                            format!("couldn't keep {}: {err}", kept.display()),
                        )
                    })?;
                    manifest
                }
            };
            found.push((manifest, folder));
        }
        Ok(found)
    }
}

/// Downloads shared depot `depot` (manifest `gid`) into `folder`.
pub(super) fn download_depot(
    session: &skiff_steam::Session,
    app: u32,
    depot: u32,
    gid: u64,
    folder: &Path,
) -> Result<Manifest, Error> {
    let key = depot::depot_key(session, app, depot).map_err(steam_error)?;
    let code = depot::request_code(session, app, depot, gid, "public").map_err(steam_error)?;
    let servers = depot::servers(session, app).map_err(steam_error)?;
    let mut fetched = Err(Error::new(
        ErrorKind::Store,
        "Steam listed no content servers",
    ));
    for server in servers.iter().take(3) {
        match depot::manifest(server, depot, gid, code, &key) {
            Ok(manifest) if manifest.gid == gid && manifest.depot == depot => {
                fetched = Ok(manifest);
                break;
            }
            Ok(_) => {
                fetched = Err(Error::new(
                    ErrorKind::Store,
                    "Steam returned a different manifest",
                ))
            }
            Err(err) => fetched = Err(steam_error(err)),
        }
    }
    let manifest = fetched?;
    let record = SteamRecord {
        version: String::new(),
        windows: true,
        launch: None,
        arguments: String::new(),
        manifests: vec![manifest.clone()],
    };
    let (files, chunks) = record
        .files()
        .map_err(|err| Error::new(ErrorKind::Store, err))?;
    let source = SteamChunks {
        session: session.clone(),
        app,
        servers,
        keys: HashMap::from([(depot, key)]),
        chunks,
        tokens: Mutex::new(HashMap::new()),
    };
    crate::installs::check_space(&files.plan, folder)?;
    skiff_install::install(
        &files.plan,
        folder,
        &source,
        &crate::installs::limited_control(),
    )
    .map_err(|err| Error::new(ErrorKind::Store, err.0))?;
    Ok(manifest)
}

/// The installers the install scripts among `manifests`' files run, read
/// from `folder` where those files are.
fn scripts_in(manifests: &[Manifest], folder: &Path) -> Vec<ScriptRun> {
    manifests
        .iter()
        .flat_map(|manifest| &manifest.files)
        .filter(|file| file.is_install_script())
        .filter_map(|file| {
            let path = resolve(folder, &file.path)?;
            let bytes = std::fs::read(path).ok()?;
            Some(read_script(&String::from_utf8_lossy(&bytes), folder))
        })
        .flatten()
        .collect()
}

/// A script's "Run Process" entries: each `process N` with its
/// `command N`, `%INSTALLDIR%` being `folder`. Entries only for 32-bit
/// Windows are left out: Proton's prefixes are 64-bit.
fn read_script(text: &str, folder: &Path) -> Vec<ScriptRun> {
    let Some(root) = skiff_steam::kv::parse(text.trim_end_matches('\0')) else {
        return Vec::new();
    };
    // The file's one block ("InstallScript"), whatever it's called.
    let script = match root.entries().next() {
        Some((_, script)) => script.clone(),
        None => return Vec::new(),
    };
    let Some(runs) = script.block("Run Process") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (name, entry) in runs.entries() {
        if let Some(requirement) = entry.block("Requirement_OS")
            && requirement.text("Is64BitWindows") == Some("0")
        {
            continue;
        }
        let key = entry
            .text("HasRunKey")
            .map(str::to_owned)
            .unwrap_or_else(|| name.to_owned());
        for n in 1..=9 {
            let Some(process) = entry.text(&format!("process {n}")) else {
                break;
            };
            let Some(program) = resolve_windows(folder, process) else {
                continue;
            };
            let arguments = entry
                .text(&format!("command {n}"))
                .map(super::service::words)
                .unwrap_or_default();
            found.push(ScriptRun {
                key: format!("{key}#{name}#{n}"),
                program,
                arguments,
            });
        }
    }
    found
}

/// A script's Windows path (`%INSTALLDIR%\_CommonRedist\…`) on this
/// computer, under `folder`.
fn resolve_windows(folder: &Path, windows: &str) -> Option<PathBuf> {
    let relative = windows.trim();
    let relative = if relative.len() >= 12 && relative[..12].eq_ignore_ascii_case("%INSTALLDIR%") {
        &relative[12..]
    } else {
        relative
    };
    resolve(folder, &relative.replace('\\', "/"))
}

/// `relative` under `folder`, each part matched without regard to case, as
/// Windows names files: the file there, if there is one.
fn resolve(folder: &Path, relative: &str) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in relative.split('/').filter(|part| !part.is_empty()) {
        let exact = at.join(part);
        if exact.exists() {
            at = exact;
            continue;
        }
        let found = std::fs::read_dir(&at).ok()?.flatten().find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(part)
        })?;
        at = found.path();
    }
    at.is_file().then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripts_installers_are_read_with_their_arguments() {
        let folder = std::env::temp_dir().join(format!("skiff-redist-{}", std::process::id()));
        let redist = folder.join("_CommonRedist/vcredist/2022");
        std::fs::create_dir_all(&redist).unwrap();
        std::fs::write(redist.join("VC_redist.x64.exe"), b"").unwrap();
        std::fs::write(redist.join("VC_redist.x86.exe"), b"").unwrap();
        let script = r#""InstallScript"
        {
            "Run Process"
            {
                "VC 2022 Redist x64"
                {
                    "HasRunKey" "HKEY_LOCAL_MACHINE\\Software\\Valve\\Steam\\Apps\\CommonRedist\\vcredist\\2022"
                    "process 1" "%INSTALLDIR%\\_CommonRedist\\vcredist\\2022\\vc_redist.x64.exe"
                    "command 1" "/install /quiet /norestart"
                    "Requirement_OS" { "Is64BitWindows" "1" }
                }
                "VC 2022 Redist x86 only"
                {
                    "process 1" "%INSTALLDIR%\\_CommonRedist\\vcredist\\2022\\VC_redist.x86.exe"
                    "Requirement_OS" { "Is64BitWindows" "0" }
                }
                "Missing"
                {
                    "process 1" "%INSTALLDIR%\\_CommonRedist\\nothing.exe"
                }
            }
        }"#;
        let runs = read_script(script, &folder);
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].program, redist.join("VC_redist.x64.exe"));
        assert_eq!(runs[0].arguments, ["/install", "/quiet", "/norestart"]);
        assert!(
            runs[0]
                .key
                .to_lowercase()
                .ends_with(r"vcredist\2022#vc 2022 redist x64#1"),
            "{}",
            runs[0].key
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Stellar Blade's script: Unreal's prerequisites, then the PlayStation
    /// runtime, run in that order, not by name.
    #[test]
    fn a_scripts_steps_keep_its_order() {
        let folder = std::env::temp_dir().join(format!("skiff-order-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Win64")).unwrap();
        std::fs::write(folder.join("Win64/prereq.exe"), b"").unwrap();
        std::fs::write(folder.join("Win64/install_pspc.bat"), b"").unwrap();
        let script = r#""InstallScript"
        {
            "Run Process"
            {
                "UE4PrereqSetup_x64"
                {
                    "process 1" "%INSTALLDIR%\\Win64\\prereq.exe"
                    "command 1" "/q"
                }
                "PlayStationPcSdk_3.5"
                {
                    "process 1" "%INSTALLDIR%\\Win64\\install_pspc.bat"
                    "command 1" "quiet"
                }
            }
        }"#;
        let runs = read_script(script, &folder);
        let programs: Vec<_> = runs.iter().map(|run| run.program.clone()).collect();
        assert_eq!(
            programs,
            [
                folder.join("Win64/prereq.exe"),
                folder.join("Win64/install_pspc.bat")
            ]
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
