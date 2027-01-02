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
#[cfg(test)]
mod nothing_custom;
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

/// The launch window's size, in points.
pub(crate) fn launch_window_size() -> (f32, f32) {
    (launch_window::WIDTH, launch_window::HEIGHT)
}
#[cfg(all(test, feature = "ui-tests"))]
pub(crate) use navigation::Sort;
pub(crate) use navigation::{Place, Start};
pub(crate) use root::{Cubby, bind_keys};
pub(crate) use settings_page::SettingsPage;
