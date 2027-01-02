//! Cubby's own motion, built on the shared widgets' (`skaera::widgets::motion`,
//! re-exported here so a view reaches all of it as `motion::`).
//!
//! The widgets' motion is the springs (a switch's knob, a button's fill)
//! and the eases: one curve, `ease_out`, and its durations, `QUICK` for a
//! colour or opacity changing in place and `MOVE` for something changing
//! size or place. Cubby adds what only it draws:
//!
//! - a picture fading in once it's read ([`picture`]; a page or tab coming
//!   in, [`appear`] and [`arrive`], are the widgets');
//! - the window's palette changing ([`ThemeFade`]).
//!
//! With the desktop's animations off (`animate`), all of it happens at
//! once. Every motion reads time from `now` and asks for frames through
//! `next_frame`, only while it's moving.

pub(crate) use skaera::widgets::motion::*;

use skaera::ElementId;
use skaera::prelude::*;
use std::time::{Duration, Instant};

/// The picture at `path`, drawn `points` across: from a copy shrunk to the
/// pixels it fills (`key_art::sharp`), fading in over [`LOAD`] once it's
/// ready, if it had to wait (one already read is simply there). `id` keeps
/// track of it between frames, so it's its own among its neighbours.
pub(crate) fn picture(
    id: impl Into<ElementId>,
    path: impl AsRef<std::path::Path>,
    points: f32,
) -> skaera::Stateful<skaera::Img> {
    skaera::img(super::key_art::sharp(path.as_ref().to_path_buf(), points))
        .id(id)
        .fade_in(skaera::Animation::new(Duration::from_secs_f32(LOAD)).with_easing(ease_out))
}

/// The window's palette on its way to another: a shop's colours coming and
/// going, the desktop's palette changing, a game's art tinting the sidebar.
#[derive(Clone, Debug)]
pub(crate) struct ThemeFade {
    from: crate::theme::Theme,
    to: crate::theme::Theme,
    start: Instant,
}

impl ThemeFade {
    /// At rest at `theme`.
    pub(crate) fn new(theme: crate::theme::Theme) -> ThemeFade {
        ThemeFade {
            from: theme.clone(),
            to: theme,
            start: now(),
        }
    }

    /// Heads for `to` from wherever it is, over [`MOVE`] when `animate`.
    pub(crate) fn head_for(&mut self, to: &crate::theme::Theme, animate: bool) {
        if self.to == *to && (animate || self.from == self.to) {
            return;
        }
        self.from = if animate { self.sample().0 } else { to.clone() };
        self.to = to.clone();
        self.start = now();
    }

    /// The palette now, and whether it's still changing.
    pub(crate) fn sample(&self) -> (crate::theme::Theme, bool) {
        if self.from == self.to {
            return (self.to.clone(), false);
        }
        let (p, moving) = progress(self.start, MOVE);
        if !moving {
            return (self.to.clone(), false);
        }
        (self.from.mix(&self.to, p), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_palette_blends_into_a_shops_and_settles() {
        let dark = crate::theme::Theme::new(
            "Inter".into(),
            skaera::WindowAppearance::Dark,
            crate::theme::DEFAULT_ACCENT,
        );
        let shop = dark.shop(0x1b2838, None);
        let mut palette = ThemeFade::new(dark.clone());
        palette.head_for(&shop, true);
        let (start, moving) = palette.sample();
        assert!(moving);
        assert!(
            (start.main.l - dark.main.l).abs() < 0.001,
            "{:?}",
            start.main
        );
        advance(Duration::from_secs_f32(MOVE / 2.));
        let (between, _) = palette.sample();
        let (a, b, m) = (
            dark.main.to_rgb(),
            shop.main.to_rgb(),
            between.main.to_rgb(),
        );
        assert!(m.b > a.b.min(b.b) && m.b < a.b.max(b.b), "{m:?}");
        advance(Duration::from_secs_f32(MOVE));
        assert_eq!(palette.sample(), (shop.clone(), false));
        // With animations off, it changes at once.
        palette.head_for(&dark, false);
        assert_eq!(palette.sample(), (dark, false));
        palette.head_for(&shop, true);
        advance(Duration::from_secs_f32(MOVE / 2.));
        assert!(palette.sample().1);
        palette.head_for(&shop, false);
        assert_eq!(palette.sample(), (shop, false));
    }

    #[test]
    fn hover_comes_quicker_than_it_goes() {
        let (rest, lit) = (skaera::white().opacity(0.), skaera::white());
        let mut fill = ColourFade::new(rest);
        fill.retarget_over(lit, HOVER_IN);
        advance(Duration::from_secs_f32(HOVER_IN + 0.01));
        assert_eq!(fill.sample(), (lit, false), "lit in 100 ms");
        fill.retarget_over(rest, HOVER_OUT);
        advance(Duration::from_secs_f32(HOVER_IN + 0.01));
        assert!(fill.sample().1, "still fading at 100 ms");
        advance(Duration::from_secs_f32(HOVER_OUT));
        assert!(!fill.sample().1);
    }
}
