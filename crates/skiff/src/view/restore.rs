//! Restoring a backup of a game's saves (option AE, from mockups): an
//! alert, frosted over a game's page as the install dialog is, that says
//! what happens before it does, with Cancel and Restore. Cancel, Escape, or
//! a click outside closes it.

use super::format::clock;
use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{AlertDialog, ResponseAppearance};
use skaera::{AnyElement, Context, Window};
use skiff_core::{GameId, UnixTime};
use skiff_proto::SaveBackup;

/// The dialog's state while it's open (cloned to draw it
/// while it fades out after closing).
#[derive(Clone)]
pub(crate) struct Restoring {
    pub(crate) game: GameId,
    pub(crate) backup: SaveBackup,
}

/// "today at 09:12" for "Today at 09:12": the time as it reads mid-sentence.
pub(super) fn mid_sentence(text: String) -> String {
    for day in ["Today", "Yesterday"] {
        if let Some(rest) = text.strip_prefix(day) {
            return format!("{}{rest}", day.to_lowercase());
        }
    }
    text
}

impl Skiff {
    pub(super) fn open_restore(
        &mut self,
        game: GameId,
        backup: SaveBackup,
        cx: &mut Context<'_, Skiff>,
    ) {
        self.restoring = Some(Restoring { game, backup });
        cx.notify();
    }

    pub(super) fn close_restore(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        self.restoring = None;
        self.refocus(window);
        cx.notify();
    }

    pub(super) fn confirm_restore(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        if let Some(restoring) = self.restoring.take() {
            self.store.update(cx, |store, cx| {
                store.restore_backup(restoring.game, restoring.backup.id, cx)
            });
        }
        self.refocus(window);
        cx.notify();
    }

    /// Whether the restore dialog is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn restore_open(&self) -> bool {
        self.restoring.is_some()
    }
}

pub(super) fn dialog(
    restoring: &Restoring,
    phase: super::motion::Phase,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let when = mid_sentence(clock(restoring.backup.made, UnixTime::now()));
    let (answer, close) = (cx.entity().downgrade(), cx.entity().downgrade());
    AlertDialog::new("restore", format!("Restore the save from {when}?"))
        .body(
            "It replaces the saves on this computer. They're backed up first, \
             so you can come back to them, and the restored save goes up to \
             the cloud after you next play.",
        )
        // Over a game's page, which blurs its art, glass (Skaera's surface
        // rule).
        .palette(&super::dialog_palette(theme, over_art))
        .phase(phase)
        .response("cancel-restore", "Cancel", ResponseAppearance::Default)
        .response("confirm-restore", "Restore", ResponseAppearance::Suggested)
        .default_response("confirm-restore")
        .on_response(move |id, window, cx| {
            let _ = answer.update(cx, |skiff, cx| {
                if id == "confirm-restore" {
                    skiff.confirm_restore(window, cx)
                } else {
                    skiff.close_restore(window, cx)
                }
            });
        })
        .on_close(move |window, cx| {
            let _ = close.update(cx, |skiff, cx| skiff.close_restore(window, cx));
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::mid_sentence;

    #[test]
    fn days_read_lower_case_mid_sentence() {
        assert_eq!(mid_sentence("Today at 09:12".into()), "today at 09:12");
        assert_eq!(mid_sentence("Tuesday at 21:40".into()), "Tuesday at 21:40");
    }
}
