//! Adding a game's launcher to the desktop's app grid through the Dynamic
//! Launcher portal (decision 0025). The window asks, not the service:
//! GNOME confirms each launcher in a dialog of its own, which belongs with
//! the window. The service makes what the launcher holds, and removes
//! launchers, which needs no confirming.

use ashpd::desktop::Icon;
use ashpd::desktop::dynamic_launcher::{DynamicLauncherProxy, PrepareInstallOptions};
use skiff_proto::AppGridLauncher;

/// Asks the desktop to add `launcher`: `Ok(false)` if the user said no.
pub(crate) async fn add(launcher: AppGridLauncher) -> Result<bool, String> {
    let proxy = DynamicLauncherProxy::new()
        .await
        .map_err(|err| err.to_string())?;
    let asked = proxy
        .prepare_install(
            None,
            &launcher.name,
            Icon::Bytes(launcher.icon),
            // The game's own name and icon, not the user's to change.
            PrepareInstallOptions::default()
                .editable_name(false)
                .editable_icon(false),
        )
        .await
        .map_err(|err| err.to_string())?;
    let response = match asked.response() {
        Ok(response) => response,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => return Ok(false),
        Err(err) => return Err(err.to_string()),
    };
    proxy
        .install(response.token(), &launcher.desktop_id, &launcher.entry)
        .await
        .map_err(|err| err.to_string())?;
    Ok(true)
}
