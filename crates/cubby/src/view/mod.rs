//! Everything drawn. `Cubby` is the window's root view; the other modules are
//! the parts it is built from.
//!
//! | Module | Draws |
//! | --- | --- |
//! | `root` | The window: frame (`skaera::widgets::window`), sidebar and page, and what is chosen |
//! | `add_game` | Add a game: the file chooser, then a dialog for its title |
//! | `password_sign_in` | Signing in with a password or QR code (Steam) |
//! | `compat` | The Compatibility page: Proton and the extras while playing |
//! | `settings_page` | The Settings page: account, games, defaults for new games |
//! | `sidebar` | The sidebar's places, with counts |
//! | `library` | The library page: header, filter pills, cover grid, empty states |
//! | `downloads` | The downloads page: the current job, the queue, what finished |
//! | `game` | A game's page: key art, Play, facts and launch settings |
//! | `format` | Words for numbers and times ("41 hours", "Yesterday") |
//! | `menu` | What menus hold and what their rows do, drawn by Skaera's `PopoverMenu` |
//! | `parts` | Small pieces used throughout: an icon, a compact status page |

mod about;
mod account;
mod accounts;
mod add_game;
mod art_colours;
mod beta_code;
mod chat;
mod compat;
mod confirm;
mod downloads;
mod format;
mod friends;
mod game;
mod install;
mod key_art;
mod launch_window;
mod library;
mod menu;
pub(crate) mod motion;
mod navigation;
mod pages;
mod parts;
mod password_sign_in;
mod profile;
mod remembered;
mod restore;
mod root;
mod settings_page;
mod shop_page;
mod shortcuts;
mod sidebar;
mod status;
mod wishlist;

pub(crate) use launch_window::LaunchWindow;

/// A dialog's palette: over a game's page, which blurs its art, the page's
/// palette marked as blurred, so the dialog is frosted glass (Skaera's one
/// surface rule, `Style::over_blur`); the page's own everywhere else.
pub(crate) fn dialog_palette(theme: &crate::theme::Theme, over_art: bool) -> crate::theme::Theme {
    if over_art {
        theme.over_blur()
    } else {
        theme.clone()
    }
}

/// The launch window's size, in points.
pub(crate) fn launch_window_size() -> (f32, f32) {
    (launch_window::WIDTH, launch_window::HEIGHT)
}
#[cfg(all(test, feature = "ui-tests"))]
pub(crate) use navigation::Sort;
pub(crate) use navigation::{Place, Start};
pub(crate) use root::{Cubby, bind_keys};
pub(crate) use settings_page::SettingsPage;

#[cfg(test)]
mod tests {
    /// Cubby's views never ask for a hand themselves: buttons, rows and
    /// covers keep the arrow, as in GNOME's apps, and only links show the
    /// hand, through Skaera's link button (`docs/design.md`). A shop's page
    /// shows the cursor its site asks for (`shop_page.rs`).
    #[test]
    fn nothing_turns_the_pointer_into_a_hand() {
        let views = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view");
        let mut found = Vec::new();
        let mut folders = vec![views];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs")
                    && !path.ends_with("shop_page.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    // Split, so this file doesn't name them whole.
                    let words = [
                        concat!(".cursor_", "pointer()"),
                        concat!(".cursor_", "grab()"),
                        concat!("Pointing", "Hand"),
                    ];
                    for word in words {
                        if text.contains(word) {
                            found.push(format!("{} uses {word}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "{found:#?}");
    }

    /// The views compose Skaera's widgets and draw no controls of their
    /// own: `scripts/check-nothing-custom.sh` passes (it says what it
    /// looks for, and the few kinds of drawing that are Cubby's own).
    #[test]
    fn views_draw_no_controls_of_their_own() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/check-nothing-custom.sh");
        let output = std::process::Command::new("sh")
            .arg(&script)
            .output()
            .expect("the check runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
