//! Small pieces used throughout. Each thing has one look (Skaera's
//! design guidelines, `docs/hig.md`), so views build them here, never by hand.
//! Sizes follow the design mockup (direction A).

use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{Button, ButtonSize, HeaderBar, StatusPage};
use skaera::{AnyElement, Hsla, SharedString};

/// An icon from `assets/icons` (or the widgets' own), `size` points square,
/// in `colour`: Skaera's [`skaera::widgets::icon`], drawn crisp.
pub(crate) fn icon(name: impl Into<SharedString>, size: f32, colour: Hsla) -> impl IntoElement {
    skaera::widgets::icon(name, size).text_color(colour)
}

/// Back at the start of a page header.
pub(crate) fn back(id: &'static str, phone: bool, theme: &Theme) -> skaera::Stateful<skaera::Div> {
    let back = Button::new(id);
    if phone { back.mobile_header() } else { back.flat() }
        .size(ButtonSize::Icon)
        .icon("back")
        .label("Back")
        .shortcut("alt-left")
        .build(theme)
        .debug_selector(move || id.into())
}

/// Actions at the end of a page header.
pub(crate) fn side_by_side(
    id: &'static str,
    phone: bool,
    buttons: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    if phone {
        return HeaderBar::actions(id, buttons).into_any_element();
    }
    skaera::div()
        .flex()
        .items_center()
        .gap(skaera::px(6.))
        .children(buttons)
        .into_any_element()
}

/// Text screen readers find, and read: plain text has no place of its own in
/// what they're given. `id` is its element's.
pub(crate) fn readable(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> skaera::Stateful<skaera::Div> {
    skaera::div()
        .id(skaera::ElementId::Name(id.into()))
        .role(skaera::Role::Label)
        .aria_label(text)
}

/// A page's title, or a part's (`level` 2), as a heading.
pub(crate) fn heading(
    id: impl Into<SharedString>,
    level: usize,
    text: impl Into<SharedString>,
) -> skaera::Stateful<skaera::Div> {
    readable(id, text)
        .role(skaera::Role::Heading)
        .aria_level(level)
}

/// What's going on, read out as it changes.
pub(crate) fn spoken(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> skaera::Stateful<skaera::Div> {
    readable(id, text)
        .role(skaera::Role::Status)
        .aria_live(skaera::Live::Polite)
}

/// What went wrong, read out at once.
pub(crate) fn spoken_error(id: &'static str, text: &SharedString) -> skaera::Stateful<skaera::Div> {
    readable(id, text.clone())
        .role(skaera::Role::Alert)
        .aria_live(skaera::Live::Assertive)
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
