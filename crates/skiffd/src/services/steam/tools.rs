//! Tools Valve delivers as apps on Steam, which its client installs for the
//! games it starts: the anti-cheat runtimes (`anti_cheat_runtimes.rs`), and
//! what runs x86 Linux games on ARM (`x86_linux.rs`). Skiff installs them
//! itself, into its own folder (`tools/steam/APPID`).

use crate::Service;
use skiff_core::Platform;
use skiff_proto::{Error, ErrorKind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The tools checked against Steam's current build this run, by app.
#[derive(Debug, Default)]
pub(crate) struct Checked(Mutex<HashSet<u32>>);

/// The version of the tool in `folder`, if it's installed whole.
pub(super) fn kept_version(folder: &Path) -> Option<String> {
    let version = std::fs::read_to_string(folder.join(".skiff-version")).ok()?;
    Some(version.trim().to_owned()).filter(|version| !version.is_empty())
}

impl Service {
    /// Where Skiff keeps the tool that is `appid`.
    pub(super) fn steam_tool_folder(&self, appid: u32) -> Option<PathBuf> {
        Some(
            self.data()?
                .join("tools")
                .join("steam")
                .join(appid.to_string()),
        )
    }

    /// Whether the tool that is `appid` isn't installed yet.
    pub(super) fn steam_tool_missing(&self, appid: u32) -> bool {
        self.steam_tool_folder(appid)
            .is_none_or(|folder| kept_version(&folder).is_none())
    }

    /// The tool that is `appid`, installed and up to date (checked once a
    /// run): its folder. One that's installed is used as it is when Steam
    /// can't be asked.
    pub(super) fn steam_tool(&self, appid: u32) -> Result<PathBuf, Error> {
        let folder = self
            .steam_tool_folder(appid)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "no data folder"))?;
        // Held while it installs: two games starting at once install it once.
        let mut checked = self
            .services
            .steam
            .tools_checked
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !checked.contains(&appid) {
            match self.install_steam_tool(appid, &folder) {
                Ok(()) => {
                    checked.insert(appid);
                }
                Err(err) if kept_version(&folder).is_some() => {
                    eprintln!("skiffd: Steam tool {appid} not checked for an update: {err}");
                }
                Err(err) => return Err(err),
            }
        }
        Ok(folder)
    }

    /// Installs the tool that is `appid` into `folder`, or updates it there,
    /// from Steam: asking for its free license first, as the Steam client
    /// does.
    fn install_steam_tool(&self, appid: u32, folder: &Path) -> Result<(), Error> {
        let version_file = folder.join(".skiff-version");
        let session = self.steam_session()?.ok_or_else(|| {
            Error::new(
                ErrorKind::NotSignedIn,
                "Sign in to Steam: this game needs a tool that comes from there",
            )
        })?;
        // Already the account's, it's simply OK.
        skiff_steam::licenses::request_free(&session, appid).map_err(super::steam_error)?;
        let (build, _) = self
            .steam_tool_build(appid, Platform::Linux)
            .or_else(|_| self.steam_tool_build(appid, Platform::Windows))?;
        if kept_version(folder).as_deref() == Some(build.files.version.trim()) {
            return Ok(());
        }
        crate::installs::check_space(&build.files.plan, folder)?;
        // Half replaced, it's neither version.
        let _ = std::fs::remove_file(&version_file);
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
        crate::launch::make_native_programs_runnable(folder);
        std::fs::write(&version_file, &build.files.version)
            .map_err(|err| Error::new(ErrorKind::Io, err.to_string()))
    }
}
