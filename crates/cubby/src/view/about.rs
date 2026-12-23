//! About Cubby (option A, the shared `AboutDialog`): the whale, the name,
//! the version and what Cubby is, with what's new from the changelog, the
//! system's details to copy into a bug report, and what Cubby is built on.
//! Opened from Settings; Escape, the close button or a press outside
//! closes it.

use super::root::Cubby;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::AboutDialog;
use skaera::widgets::about::{CreditGroup, recent_changes, system_details};
use skaera::{AnyElement, Context, SharedString, Window};

/// Cubby's version, as Cargo has it.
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

impl Cubby {
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        self.about = Some(About {
            details: system_details(format!("Cubby {VERSION}"), window, cx),
        });
        cx.notify();
    }

    pub(super) fn close_about(&mut self, cx: &mut Context<'_, Cubby>) {
        if self.about.take().is_some() {
            cx.notify();
        }
    }
}

/// What Cubby is built on, by what each part does.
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
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let cubby = cx.entity().downgrade();
    AboutDialog::new("about")
        // Over a game's page, which blurs its art, glass; elsewhere the
        // page's own dark colour (Skaera's surface rule).
        .palette(&super::dialog_palette(theme, over_art))
        .icon("io.github.Mars7x.Cubby.svg")
        .name("Cubby")
        .version(VERSION)
        .tagline("A game launcher and installer for Linux")
        .developer("Mars7x (Andrew Slaiman)")
        .release_notes(recent_changes(CHANGELOG, 8, 1))
        .system_details(about.details.clone())
        .credits(credits())
        .report_problems_at("https://github.com/Mars7x/Cubby/issues")
        .legal("Cubby is free software under the MIT or Apache 2.0 licence, at your choice.")
        .phase(phase)
        .on_close(move |_, cx| {
            let _ = cubby.update(cx, |cubby, cx| cubby.close_about(cx));
        })
        .into_any_element()
}
