//! Small pieces used throughout. Each thing has one look (Skaera's
//! design guidelines, `docs/hig.md`), so views build them here, never by hand.
//! Sizes follow the design mockup (direction A).

use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{HeaderBar, StatusPage};
use skaera::{AnyElement, Hsla, SharedString};

/// An icon from `assets/icons` (or the widgets' own), `size` points square,
/// in `colour`: Skaera's [`skaera::widgets::icon`], drawn crisp.
pub(crate) fn icon(name: impl Into<SharedString>, size: f32, colour: Hsla) -> impl IntoElement {
    skaera::widgets::icon(name, size).text_color(colour)
}

/// Back at the start of a page header.
pub(crate) fn back(
    id: &'static str,
    phone: bool,
    theme: &Theme,
    cx: &skaera::App,
) -> skaera::Stateful<skaera::Div> {
    skaera::widgets::navigation::back_button(id, None, "back", phone, theme, cx)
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
        .gap(skaera::px(HeaderBar::SIDE_GAP))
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

/// Pages whose header and scroll indicator live in the library shell.
pub(super) fn page(
    id: &'static str,
    scroll: &skaera::ScrollHandle,
    column: skaera::Div,
) -> skaera::Stateful<skaera::Div> {
    skaera::div()
        .id(id)
        .debug_selector(move || id.into())
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .items_center()
        .child(column)
}
pub(super) fn column(width: f32) -> skaera::Div {
    use crate::theme::size;
    use skaera::px;
    skaera::div()
        .w(px(skaera::widgets::preferences::column_width(width)))
        .pt(px(size::PAGE_TOP))
        .pb(px(size::PAGE_BOTTOM))
        .flex()
        .flex_col()
        .gap(px(size::SECTION_GAP))
}
pub(super) fn loading(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    detail: String,
    theme: &Theme,
) -> impl IntoElement {
    status_card(
        icon,
        title,
        detail,
        Some(skaera::widgets::Spinner::new(id, 18., theme.muted).into_any_element()),
        theme,
    )
}

/// Artwork crops follow the shorter side, independently of the control around them.
pub(super) fn artwork_radius(side: f32) -> skaera::Pixels {
    skaera::px((side * 0.2).round().min(14.))
}

/// Only the raised hero cover casts a shadow.
pub(super) fn cover_shadow(theme: &Theme) -> skaera::BoxShadow {
    use skaera::px;
    skaera::BoxShadow {
        color: skaera::black().opacity(if theme.light { 0.18 } else { 0.4 }),
        offset: skaera::point(px(0.), px(16.)),
        blur_radius: px(20.),
        spread_radius: px(-6.),
    }
}

/// Award labels share one ink. Use the palette foreground if gold would
/// be harder to read on this page or its grouped rows.
pub(super) fn award_ink(theme: &Theme) -> Hsla {
    if theme.high_contrast {
        return theme.text;
    }
    let gold: Hsla = skaera::rgb(if theme.text.l > 0.5 {
        0xe8c07a
    } else {
        0x9a6a1a
    })
    .into();
    let rgb = |colour: Hsla| {
        let colour = colour.to_rgb();
        [colour.r, colour.g, colour.b]
    };
    let main = rgb(theme.main);
    let card = super::art_colours::over(rgb(theme.card), theme.card.a, main);
    if [main, card]
        .into_iter()
        .all(|bg| super::art_colours::contrast(bg, rgb(gold)) >= 4.5)
    {
        gold
    } else {
        theme.text
    }
}

#[test]
fn awards_honour_high_contrast_and_background() {
    for appearance in [
        skaera::WindowAppearance::Light,
        skaera::WindowAppearance::Dark,
    ] {
        let mut theme = Theme::new("Inter".into(), appearance, crate::theme::DEFAULT_ACCENT);
        let high = theme.with_high_contrast(true);
        assert_eq!(award_ink(&high), high.text);
        theme.main = award_ink(&theme);
        assert_eq!(award_ink(&theme), theme.text);
    }
}
