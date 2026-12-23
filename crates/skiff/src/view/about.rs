//! About Skiff (option A, the shared `AboutDialog`): the whale, the name,
//! the version and what Skiff is, with what's new from the changelog, the
//! system's details to copy into a bug report, and what Skiff is built on.
//! Opened from Settings; Escape, the close button or a press outside
//! closes it.

use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::AboutDialog;
use skaera::widgets::about::{CreditGroup, recent_changes, system_details};
use skaera::{AnyElement, Context, SharedString, Window};

/// Skiff's version, as Cargo has it.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The changelog, newest first: What's new shows the first change of each
/// of its newest parts.
const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// The open dialog's details, read once as it opens (cloned to draw it
/// while it fades out after closing).
#[derive(Clone)]
pub(crate) struct About {
    pub(crate) details: Vec<(SharedString, SharedString)>,
}

impl Skiff {
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        // Out of any field: the dialog takes the keyboard as it opens.
        self.refocus(window);
        self.about = Some(About {
            details: system_details(format!("Skiff {VERSION}"), window, cx),
        });
        cx.notify();
    }

    pub(super) fn close_about(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        if self.about.take().is_some() {
            self.refocus(window);
            cx.notify();
        }
    }
}

/// What Skiff is built on, by what each part does.
fn credits() -> Vec<CreditGroup> {
    vec![
        CreditGroup::new(
            "Running Windows games",
            ["umu-launcher", "Proton and GE-Proton"],
        ),
        CreditGroup::new("The stores in the window", ["Chromium Embedded Framework"]),
        CreditGroup::new("Shader caches", ["Fossilize"]),
        CreditGroup::new(
            "Interface and graphics",
            ["Skaera, started from Zed's GPUI"],
        ),
    ]
}

pub(super) fn dialog(
    about: &About,
    phase: super::motion::Phase,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let skiff = cx.entity().downgrade();
    AboutDialog::new("about")
        // Over a game's page, which blurs its art, glass; elsewhere the
        // page's own dark colour (Skaera's surface rule).
        .palette(&super::dialog_palette(theme, over_art))
        .icon("io.github.Mars7x.Skiff.svg")
        .name("Skiff")
        .version(VERSION)
        .tagline("A game launcher and installer for Linux")
        .developer("Mars7x (Andrew Slaiman)")
        .release_notes(recent_changes(CHANGELOG, 8, 1))
        .system_details(about.details.clone())
        .credits(credits())
        .report_problems_at("https://github.com/Mars7x/Skiff/issues")
        .legal("Skiff is free software under the MIT or Apache 2.0 licence, at your choice.")
        .phase(phase)
        .on_close(move |window, cx| {
            let _ = skiff.update(cx, |skiff, cx| skiff.close_about(window, cx));
        })
        .into_any_element()
}
