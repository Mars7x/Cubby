//! `skiff`, Skiff's window.
//!
//! The window is a client of `skiffd`: it shows what the service reports and
//! sends it requests, and holds no state of its own beyond what is on screen
//! (`docs/engineering.md#processes`). It links neither tokio nor TLS.
//!
//! | Module | Owns |
//! | --- | --- |
//! | `client` | The socket connection to `skiffd`, on a thread of its own |
//! | `store` | The window's copy of the library, kept current by events |
//! | `theme` | Colours, type and sizes: the shared `skaera::widgets::Style`, as `Theme` |
//! | `assets` | Icons compiled into the binary (the typeface is the widgets') |
//! | `view` | Everything drawn: the window frame, sidebar and library |

mod app_grid;
mod assets;
mod background;
mod client;
mod restart;
mod store;
mod theme;
mod view;
mod web;

#[cfg(all(test, feature = "ui-tests"))]
mod ui_tests;

use skaera::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, px, size,
};

/// The smallest the window may be, in points, as seen: a phone's, as
/// GNOME's guidelines for adaptive apps ask (360 by 294). Each view adapts
/// to it through Skaera's breakpoints (`skaera::widgets::navigation::breakpoints`).
const MIN_WIDTH: f32 = 360.;
const MIN_HEIGHT: f32 = 294.;

/// Set by Skiff when it restarted itself with settings that use less
/// memory ([`lighter`]): the names of the variables it set, so the daemon
/// (and so games) is started without them (`client.rs`).
pub(crate) const SET_FOR_SKIFF: &str = "SKIFF_SET_FOR_ITSELF";

/// Restarts Skiff once with settings that use less memory and change
/// nothing else, each only if the user hasn't set it themselves:
///
/// - The Vulkan loader loads every installed driver to ask which GPUs
///   there are: on a machine with an AMD card, Intel's, Nouveau's, Asahi's
///   and the rest too, each resident. `VK_LOADER_DRIVERS_SELECT` keeps to
///   the drivers for the GPUs this computer has, and the software one
///   (lavapipe) in case those fail, so nothing that worked stops working.
///   Left alone if the user chose drivers, or the GPUs can't be told.
/// - glibc keeps an allocation arena per thread, and Skaera runs a couple of
///   dozen; memory freed on one stays parked in its arena.
///   `MALLOC_ARENA_MAX=2` shares two (11 MB less, measured, the window as
///   quick).
///
/// The store's helper (Chromium) inherits them; the daemon and games don't.
///
/// Workaround: setting them in this process would take `unsafe`, which
/// Skiff forbids, so it restarts. Can go once Skaera's renderer picks the
/// GPU itself and glibc's arenas can be limited without `unsafe`.
fn lighter() {
    use std::os::unix::process::CommandExt;
    if std::env::var_os(SET_FOR_SKIFF).is_some() {
        return;
    }
    let unset = |name: &str| std::env::var_os(name).is_none();
    let mut settings: Vec<(&str, String)> = Vec::new();
    let drivers_chosen = [
        "VK_LOADER_DRIVERS_SELECT",
        "VK_LOADER_DRIVERS_DISABLE",
        "VK_ICD_FILENAMES",
        "VK_DRIVER_FILES",
        "VK_ADD_DRIVER_FILES",
    ]
    .iter()
    .any(|name| !unset(name));
    if !drivers_chosen && let Some(drivers) = drivers_for(&gpu_vendors()) {
        settings.push(("VK_LOADER_DRIVERS_SELECT", drivers));
    }
    if unset("MALLOC_ARENA_MAX") {
        settings.push(("MALLOC_ARENA_MAX", "2".to_owned()));
    }
    if settings.is_empty() {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let names: Vec<&str> = settings.iter().map(|(name, _)| *name).collect();
    // Only returns if it couldn't restart; then this process carries on as
    // it was.
    let err = std::process::Command::new(program)
        .args(std::env::args_os().skip(1))
        .envs(settings.iter().map(|(name, value)| (*name, value.as_str())))
        .env(SET_FOR_SKIFF, names.join(","))
        .exec();
    eprintln!("skiff: couldn't restart with lighter settings: {err}");
}

/// The PCI vendors of this computer's GPUs, from their DRM devices.
fn gpu_vendors() -> Vec<String> {
    let mut vendors: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("device/vendor")).ok())
        .map(|vendor| vendor.trim().to_lowercase())
        .collect();
    vendors.sort();
    vendors.dedup();
    vendors
}

/// The Vulkan loader's driver list for GPUs from `vendors`: each one's
/// drivers (open and proprietary), and lavapipe. `None` if there are none,
/// or one isn't known: then every driver loads, as before.
fn drivers_for(vendors: &[String]) -> Option<String> {
    if vendors.is_empty() {
        return None;
    }
    let mut patterns = Vec::new();
    for vendor in vendors {
        patterns.extend(match vendor.as_str() {
            // AMD: RADV, and AMDVLK if installed.
            "0x1002" => ["*radeon*", "*amd*"].as_slice(),
            "0x8086" => ["*intel*"].as_slice(),
            "0x10de" => ["*nvidia*", "*nouveau*"].as_slice(),
            // A virtual machine's GPU.
            "0x1af4" => ["*virtio*"].as_slice(),
            _ => return None,
        });
    }
    patterns.push("*lvp*");
    Some(patterns.join(","))
}

fn main() {
    // First, before anything starts a thread: when Skiff runs as one of its
    // own sandboxed image decoders, this decodes and never returns.
    skaera::sandbox::dispatch();
    lighter();
    // `skiff epic:Fortnite` opens that game's page, for desktop shortcuts to
    // a game. Anything else is refused rather than ignored.
    let mut play: Option<skiff_core::GameId> = None;
    let start = match std::env::args().nth(1).as_deref() {
        None => view::Start::Library,
        // What a game's launcher in the app grid runs (decision 0025): the
        // game starts, with a small window of its own saying how it goes.
        Some("play") => match std::env::args()
            .nth(2)
            .map(|arg| arg.parse::<skiff_core::GameId>())
        {
            Some(Ok(game)) => {
                play = Some(game.clone());
                view::Start::Game(game)
            }
            _ => {
                eprintln!("skiff: Usage: skiff play GAME-ID, for example skiff play epic:Fortnite");
                std::process::exit(2);
            }
        },
        Some("downloads") => view::Start::Place(view::Place::Downloads),
        Some("compatibility") => view::Start::Settings(view::SettingsPage::Compatibility),
        Some("settings") => view::Start::Settings(view::SettingsPage::General),
        Some("friends") => view::Start::Friends,
        Some("shop" | "store") => view::Start::Shop,
        Some(arg) => match arg.parse::<skiff_core::GameId>() {
            Ok(game) => view::Start::Game(game),
            Err(err) => {
                eprintln!(
                    "skiff: {err}\nUsage: skiff [GAME-ID | downloads | compatibility | settings | friends | shop], for example skiff epic:Fortnite"
                );
                std::process::exit(2);
            }
        },
    };
    // Read before the first frame, so the window never repaints in a new
    // colour, or starts moving, as it appears.
    let desktop = skaera::widgets::Desktop::read();
    // A slow frame (a page being built as it opens) holds motion back
    // rather than skipping it on.
    skaera::widgets::motion::hold_slow_frames(true);
    // Nothing frosted until the preferences say otherwise: Skiff's default
    // is off, Skaera's on.
    skaera::widgets::style::allow_blur(skiff_core::Preferences::default().blur);
    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            skaera::widgets::init(cx, desktop);
            theme::colour_text_fields(cx);
            let store = cx.new(store::Store::new);
            if let Some(game) = play.clone() {
                open_launch_window(store, game, cx);
                return;
            }
            background::ask_to_run_in_background(cx);
            view::bind_keys(cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                // The desktop file's name, so the desktop shows Skiff's own
                // name and icon for the window (decision 0022).
                app_id: Some(skiff_core::sandbox::APP_ID.into()),
                // Skiff draws its own header and frame, as Aera does.
                window_decorations: Some(WindowDecorations::Client),
                window_background: WindowBackgroundAppearance::Transparent,
                // Down to a phone's. Skaera's size includes the floating
                // frame's shadow inset.
                window_min_size: Some(size(
                    px(MIN_WIDTH + 2. * theme::size::RESIZE_INSET),
                    px(MIN_HEIGHT + 2. * theme::size::RESIZE_INSET),
                )),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.), px(820.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Skiff".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            if let Err(err) = cx.open_window(options, |window, cx| {
                cx.new(|cx| view::Skiff::new(store.clone(), start.clone(), window, cx))
            }) {
                eprintln!("skiff: couldn't open a window: {err}");
                cx.quit();
            }
        });
}

/// The small window a game's launcher opens (`skiff play`): the game getting
/// ready, closing once it runs.
fn open_launch_window(store: skaera::Entity<store::Store>, game: skiff_core::GameId, cx: &mut App) {
    let size = size(
        px(view::launch_window_size().0),
        px(view::launch_window_size().1),
    );
    let options = WindowOptions {
        app_id: Some(skiff_core::sandbox::APP_ID.into()),
        window_decorations: Some(WindowDecorations::Client),
        // See-through, so the card's glass blurs the desktop behind it
        // where the desktop can (GNOME from 51).
        window_background: WindowBackgroundAppearance::Transparent,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        is_resizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some("Skiff".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    if let Err(err) = cx.open_window(options, |window, cx| {
        cx.new(|cx| view::LaunchWindow::new(store, game, window, cx))
    }) {
        eprintln!("skiff: couldn't open a window: {err}");
        cx.quit();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_gpus_drivers_load_and_lavapipe_as_a_fallback() {
        let of = |vendors: &[&str]| {
            super::drivers_for(&vendors.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>())
        };
        assert_eq!(of(&["0x1002"]).as_deref(), Some("*radeon*,*amd*,*lvp*"));
        assert_eq!(
            of(&["0x10de", "0x8086"]).as_deref(),
            Some("*nvidia*,*nouveau*,*intel*,*lvp*")
        );
        // Nothing to go on, or a GPU Skiff doesn't know: every driver.
        assert_eq!(of(&[]), None);
        assert_eq!(of(&["0x1002", "0x5143"]), None);
    }
}
