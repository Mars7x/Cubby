//! Small pieces used throughout. Each thing has one look (`docs/design.md`,
//! "One way to show each thing"), so views build them here, never by hand.
//! Sizes follow the design mockup (direction A).

use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::StatusPage;
use skaera::{Hsla, SharedString};

/// An icon from `assets/icons` (or the widgets' own), `size` points square,
/// in `colour`: Skaera's [`skaera::widgets::icon`], drawn crisp.
pub(crate) fn icon(name: impl Into<SharedString>, size: f32, colour: Hsla) -> impl IntoElement {
    skaera::widgets::icon(name, size).text_color(colour)
}

/// A part of a page saying where things stand there, as a compact
/// [`StatusPage`] (its debug selector `status-card`): an icon, a heading, a
/// line of explanation, and the page's main action, if any.
pub(crate) fn status_card(
    icon_name: &'static str,
    heading: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: Option<skaera::AnyElement>,
    theme: &Theme,
) -> impl IntoElement {
    StatusPage::new("status-card", heading)
        .icon(icon_name)
        .description(detail)
        .compact(true)
        .children(action)
        .build(theme)
}
