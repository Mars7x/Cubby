//! Colours, type and sizes. The palette is the shared widgets' [`skaera::widgets::Style`]
//! (Aera's values, `docs/design.md`), called `Theme` here; a view takes
//! its colours and sizes from here and never writes one of its own.

use skaera::Pixels;

/// The interface's palette and type, as a Skaera global
/// (`cx.global::<Theme>()`): the widgets' [`skaera::widgets::Style`], by the name
/// Skiff's views know it by.
pub(crate) use skaera::widgets::Style as Theme;
#[cfg(test)]
pub(crate) use skaera::widgets::style::DEFAULT_ACCENT;

/// The page's colour in the dark and light palettes ([`Theme::main`]).
pub(crate) const PAGE_DARK: u32 = skaera::widgets::style::Colours::DARK.main;
pub(crate) const PAGE_LIGHT: u32 = skaera::widgets::style::Colours::LIGHT.main;

/// Sizes shared across views, in points: the widgets' window and header
/// sizes, and Skiff's own layout.
pub(crate) mod size {
    use super::*;
    use skaera::px;

    /// Around a floating window, where its shadow fades out (as Aera).
    pub(crate) const RESIZE_INSET: f32 = skaera::widgets::style::size::RESIZE_INSET;
    /// The sidebar's width.
    pub(crate) const SIDEBAR: Pixels = px(248.);
    /// Every page's space under its header, above its last content, and
    /// between its sections.
    pub(crate) const PAGE_TOP: f32 = 12.;
    pub(crate) const PAGE_BOTTOM: f32 = 40.;
    pub(crate) const SECTION_GAP: f32 = 32.;
    /// A cover's width, at every window size: the grid fits as many across
    /// as it can, never resizing them. Large, a gallery (option 1, chosen
    /// from mockups): four across in a usual window, two in a narrow one.
    pub(crate) const COVER: f32 = 200.;
    /// The least space between covers across (the rest of a row's width is
    /// shared between its gaps), and the space between rows: room to
    /// breathe around the art.
    pub(crate) const GRID_GAP_X: f32 = 32.;
    pub(crate) const GRID_GAP_Y: f32 = 32.;
    /// A cover's corners, and a card's.
    pub(crate) const COVER_RADIUS: Pixels = px(12.);
}

/// Text fields (Skaera's [`skaera::widgets::TextInput`]) in Skiff's colours, now and as
/// the palette changes: the placeholder muted; the caret and the selection
/// Skaera's own, from the accent.
pub(crate) fn colour_text_fields(cx: &mut skaera::App) {
    fn colour(cx: &mut skaera::App) {
        let theme = cx.global::<Theme>();
        let style = skaera::widgets::TextInputStyle {
            placeholder: Some(theme.muted),
            caret: None,
            selection: None,
        };
        cx.set_global(style);
    }
    colour(cx);
    cx.observe_global::<Theme>(colour).detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::px;

    #[test]
    fn skiffs_sizes_are_the_widgets() {
        assert_eq!(
            skaera::widgets::style::size::WINDOW_RADIUS,
            px(skaera::widgets::style::radius::SURFACE)
        );
        assert_eq!((PAGE_DARK, PAGE_LIGHT), (0x000000, 0xfafafa));
    }
}
