//! Starting Skiff afresh, so it sees what's been installed since its
//! sandbox started: Flatpak mounts an app's extensions (Gamescope, MangoHud)
//! only when a sandbox starts, and the service keeps its sandbox after the
//! window closes. Once the service has stopped ([`skiff_proto::Event::Restarting`]),
//! the window starts Skiff again through the Flatpak portal, which gives
//! the new copy a sandbox of its own (and so its service, which it starts),
//! then closes.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;

/// The page the new window opens on: where the restart was asked for.
const OPENS_ON: &str = "compatibility";

/// Waits for the service to stop listening on `socket`, then starts a new
/// Skiff in a sandbox of its own. On an error this window stays, and
/// reconnects.
pub(crate) async fn relaunch(socket: PathBuf) -> Result<(), String> {
    // A new window must find no service, or it would join this old one.
    crate::client::wait_for_service_to_go(&socket)?;
    let portal = ashpd::flatpak::Flatpak::new()
        .await
        .map_err(|err| err.to_string())?;
    portal
        .spawn(
            "/",
            &["/app/bin/skiff", OPENS_ON],
            HashMap::<u32, OwnedFd>::new(),
            HashMap::new(),
            // The app as now installed, with its extensions as now installed.
            ashpd::flatpak::SpawnFlags::LatestVersion.into(),
            ashpd::flatpak::SpawnOptions::default(),
        )
        .await
        .map_err(|err| err.to_string())?;
    Ok(())
}
