//! Asks the Background portal to let Cubby run without a window (decision
//! 0022). The service lives on after the window closes, keeping downloads
//! and running games going; without this, GNOME counts the app as running
//! in the background unasked and may say so.

use skaera::{App, AppContext as _};

/// What the desktop shows the user when asking.
const REASON: &str = "Downloads and running games keep going after Cubby's window closes";

/// Asks once at startup; a refusal only means the desktop may warn about
/// the service, which keeps running either way.
pub(crate) fn ask_to_run_in_background(cx: &mut App) {
    cx.background_spawn(async {
        let asked = ashpd::desktop::background::Background::request()
            .reason(REASON)
            .auto_start(false)
            .send()
            .await
            .and_then(|request| request.response());
        if let Err(err) = asked {
            eprintln!("cubby: the desktop didn't let Cubby run in the background: {err}");
        }
    })
    .detach();
}
