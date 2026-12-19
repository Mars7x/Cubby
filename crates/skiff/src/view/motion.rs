//! Skiff's own motion, built on the shared widgets' (`skaera::widgets::motion`,
//! re-exported here so a view reaches all of it as `motion::`).
//!
//! The widgets' motion is the springs (a switch's knob, a button's fill)
//! and the eases: one curve, `ease_out`, and its durations, `QUICK` for a
//! colour or opacity changing in place and `MOVE` for something changing
//! size or place. Skiff adds what only it draws:
//!
//! - a picture fading in once it's read ([`picture`]; a page or tab coming
//!   in, [`appear`] and [`arrive`], are the widgets');
//! - rows joining and leaving a list ([`Joins`], [`gap`]);
//! - the window's palette changing ([`ThemeFade`]).
//!
//! With the desktop's animations off (`animate`), all of it happens at
//! once. Every motion reads time from `now` and asks for frames through
//! `next_frame`, only while it's moving.

pub(crate) use skaera::widgets::motion::*;

use skaera::prelude::*;
use skaera::{AnyElement, ElementId, px};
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
        if self.to == *to {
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

/// How long a row takes to join: its gap opening, then it fading in.
const JOIN: f32 = MOVE + QUICK;
/// Where in joining the gap is open and the fade begins.
const OPEN: f32 = MOVE / JOIN;

/// A list's rows as drawn, frame to frame: a row that joins opens a gap
/// for itself, then fades in; one that leaves fades, then closes its gap,
/// drawn from what it last was where it last was. Kept by the view.
pub(crate) struct Joins<K, T> {
    rows: Vec<JoinRow<K, T>>,
    /// Whether it has been synced: the rows there at first are simply there.
    primed: bool,
}

struct JoinRow<K, T> {
    key: K,
    value: T,
    track: Track,
    /// Its height as laid out, for its gap.
    natural: std::rc::Rc<std::cell::Cell<Option<f32>>>,
}

/// One row as drawn ([`Joins::rows`]), to draw with [`gap`].
pub(crate) struct Joining<'a, K, T> {
    pub(crate) key: &'a K,
    pub(crate) value: &'a T,
    /// Linear, 0 gone to 1 here.
    t: f32,
    leaving: bool,
    natural: std::rc::Rc<std::cell::Cell<Option<f32>>>,
}

/// One thing shown or not, joining and leaving as a list's rows do: a bar
/// or a notice.
pub(crate) type Reveal<T> = Joins<(), T>;

impl<K: PartialEq + Clone, T: Clone> Joins<K, T> {
    pub(crate) fn new() -> Self {
        Joins {
            rows: Vec::new(),
            primed: false,
        }
    }

    /// Takes the list as it is now, once a frame before drawing. Whether a
    /// row is joining or leaving, so another frame is wanted.
    pub(crate) fn sync(&mut self, now: impl IntoIterator<Item = (K, T)>, animate: bool) -> bool {
        let now: Vec<(K, T)> = now.into_iter().collect();
        let keys: Vec<K> = now.iter().map(|(key, _)| key.clone()).collect();
        // New rows join from nothing, once the list has been drawn.
        let from = if self.primed && animate { 0. } else { 1. };
        let mut old = std::mem::take(&mut self.rows);
        let mut rows: Vec<JoinRow<K, T>> = Vec::with_capacity(now.len());
        for (key, value) in now {
            let row = if let Some(found) = old.iter().position(|row| row.key == key) {
                // Those before it that aren't here now stay where they were,
                // leaving (or, found further down the list, move there).
                rows.extend(old.drain(..found));
                Some(old.remove(0))
            } else {
                rows.iter()
                    .position(|row| row.key == key)
                    .map(|moved| rows.remove(moved))
            };
            let mut row = row.unwrap_or_else(|| JoinRow {
                key,
                value: value.clone(),
                track: Track::new(JOIN, JOIN, from),
                natural: Default::default(),
            });
            row.value = value;
            rows.push(row);
        }
        rows.extend(old);
        for row in &mut rows {
            row.track.set(keys.contains(&row.key), animate);
        }
        // Those that have left go.
        rows.retain(|row| !row.track.leaving() || row.track.sample().0 > 0.);
        self.primed = true;
        let moving = rows.iter().any(|row| row.track.sample().1);
        self.rows = rows;
        moving
    }

    /// Starts again with whatever comes next simply there: another
    /// conversation, another game.
    pub(crate) fn reset(&mut self) {
        self.rows.clear();
        self.primed = false;
    }

    /// The rows to draw, in order: those here, joining and leaving.
    pub(crate) fn rows(&self) -> impl Iterator<Item = Joining<'_, K, T>> {
        self.rows.iter().map(|row| Joining {
            key: &row.key,
            value: &row.value,
            t: row.track.sample().0,
            leaving: row.track.leaving(),
            natural: row.natural.clone(),
        })
    }
}

/// A row joining or leaving ([`Joins`]): its gap opening then it fading in,
/// or it fading then its gap closing; at rest, just `child`. The gap is the
/// height `child` was laid out at, measured as it's drawn.
pub(crate) fn gap<K, T>(row: &Joining<'_, K, T>, child: impl IntoElement) -> AnyElement {
    let open = stage(row.t, 0., OPEN);
    let shown = stage(row.t, OPEN, 1.);
    let natural = row.natural.clone();
    let child = layer(child).opacity(shown).inert(row.leaving);
    let measured = skaera::div().on_children_prepainted(move |bounds, _, _| {
        if let Some(bounds) = bounds.first() {
            natural.set(Some(f32::from(bounds.size.height)));
        }
    });
    if open >= 1. {
        return measured.child(child).into_any_element();
    }
    // Until it has been measured, it opens from nothing.
    let height = row.natural.get().map_or(0., |natural| natural * open);
    measured
        .h(px(height))
        .overflow_hidden()
        .child(skaera::div().flex_none().child(child))
        .into_any_element()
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

    #[test]
    fn rows_join_and_leave_in_their_places() {
        let shown = |joins: &Joins<u32, &str>| -> Vec<(u32, bool, f32)> {
            joins
                .rows()
                .map(|row| (*row.key, row.leaving, row.t))
                .collect()
        };
        let mut joins: Joins<u32, &str> = Joins::new();
        // The rows there at first are simply there.
        assert!(!joins.sync([(1, "a"), (2, "b")], true));
        assert_eq!(shown(&joins), [(1, false, 1.), (2, false, 1.)]);

        // A new row joins from nothing, between the others.
        assert!(joins.sync([(1, "a"), (3, "c"), (2, "b")], true));
        let (key, leaving, t) = shown(&joins)[1];
        assert!(key == 3 && !leaving && t < 0.01, "{t}");
        advance(Duration::from_secs(1));
        assert!(!joins.sync([(1, "a"), (3, "c"), (2, "b")], true));

        // One that goes stays where it was while it leaves, then is gone.
        assert!(joins.sync([(1, "a"), (2, "b")], true));
        let rows = shown(&joins);
        assert_eq!(rows.iter().map(|row| row.0).collect::<Vec<_>>(), [1, 3, 2]);
        assert!(rows[1].1, "leaving");
        advance(Duration::from_secs(1));
        assert!(!joins.sync([(1, "a"), (2, "b")], true));
        assert_eq!(shown(&joins).len(), 2);

        // With animations off, at once.
        joins.sync([(1, "a"), (2, "b"), (4, "d")], false);
        assert_eq!(shown(&joins)[2], (4, false, 1.));
        joins.sync([(1, "a")], false);
        assert_eq!(shown(&joins), [(1, false, 1.)]);
    }
}
