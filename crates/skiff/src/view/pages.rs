//! Where the keyboard goes as pages open and close: to a page's main
//! control as it opens, and back to what it was opened from as it's left,
//! scrolled as it was. Dialogs and menus give the keyboard back by
//! themselves (Skaera's).

use super::navigation::Place;
use super::root::Skiff;
use skaera::{App, Context, FocusHandle, Focusable as _, ScrollHandle, SharedString, Window};
use skiff_core::GameId;
use skiff_proto::Person;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Controls the keyboard is sent to, by name. An element's own focus goes
/// when it isn't drawn; one kept here is still there once it's back.
#[derive(Clone, Default)]
pub(super) struct Stops(Rc<RefCell<HashMap<SharedString, FocusHandle>>>);

impl Stops {
    /// The focus of the control called `name`, for its `track_focus`.
    pub(super) fn get(&self, name: impl Into<SharedString>, cx: &App) -> FocusHandle {
        self.0
            .borrow_mut()
            .entry(name.into())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// What the control with `focus` is called.
    pub(super) fn name(&self, focus: &FocusHandle) -> Option<SharedString> {
        let stops = self.0.borrow();
        let (name, _) = stops.iter().find(|(_, stop)| *stop == focus)?;
        Some(name.clone())
    }
}

/// A game's page's main control, whichever it is now: Play, Install, Stop,
/// Update or its download.
pub(super) const MAIN_ACTION: &str = "main-action";
/// The first control of a profile, and of a game opened from one.
pub(super) const PROFILE_FIRST: &str = "profile-first";
/// Back, in a place's header.
pub(super) const PAGE_BACK: &str = "page-back";

/// A cover's stop in the library.
pub(super) fn tile(game: &GameId) -> SharedString {
    format!("tile-{game}").into()
}

/// A place's row in the sidebar.
pub(super) fn place_row(place: Place) -> SharedString {
    format!("place-{place:?}").into()
}

/// One of the pages over one another, the sidebar under them all.
#[derive(Debug, Clone, PartialEq)]
enum Page {
    Sidebar,
    Place(Place),
    Game(GameId),
    Profile(Person),
    ProfileGame(super::profile::ProfileGame),
}

/// A page as last drawn: its scroll, and what had the keyboard as another
/// opened over it.
pub(super) struct ShownPage {
    page: Page,
    scroll: ScrollHandle,
    focus: Option<FocusHandle>,
}

impl Skiff {
    /// The pages shown now, the one on top last.
    fn pages(&self, cx: &App) -> Vec<Page> {
        let mut pages = vec![Page::Sidebar];
        if self.collapsed() && self.sidebar_shown {
            return pages;
        }
        pages.push(Page::Place(self.place));
        // A game that left the library closes its page.
        pages.extend(
            self.game
                .clone()
                .filter(|game| self.store.read(cx).game(game).is_some())
                .map(Page::Game),
        );
        if let Some(person) = self.profile.clone() {
            pages.push(Page::Profile(person));
            pages.extend(self.profile_game.clone().map(Page::ProfileGame));
        }
        pages
    }

    /// The scroll of the page under the one on top, for a swipe to uncover
    /// it where it was left.
    pub(super) fn scroll_under(&self) -> Option<ScrollHandle> {
        let under = self.shown.len().checked_sub(2)?;
        Some(self.shown[under].scroll.clone())
    }

    /// Follows what changed since the last frame: before drawing.
    pub(super) fn follow_pages(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        // Keys reach the window only from something focused in it.
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let now = self.pages(cx);
        let kept = self
            .shown
            .iter()
            .zip(&now)
            .take_while(|(shown, page)| shown.page == **page)
            .count();
        let starting = self.shown.is_empty();
        if kept == now.len() && kept == self.shown.len() {
            if let Some(top) = self.shown.last_mut() {
                top.scroll = self.page_scroll.clone();
            }
        } else if kept == now.len() {
            // Back to a page: scrolled as it was, and to what opened the one
            // just left.
            let left = self.shown[kept].page.clone();
            self.shown.truncate(kept);
            let top = &mut self.shown[kept - 1];
            self.page_scroll = top.scroll.clone();
            let from = top.focus.take();
            if !self.keeps_keyboard(window, cx) {
                let back_to = match (&top_page(&now), &left) {
                    (_, Page::Place(place)) => Some(self.stops.get(place_row(*place), cx)),
                    (Page::Place(_), Page::Game(game)) if from.is_none() => {
                        Some(self.stops.get(tile(game), cx))
                    }
                    _ => from,
                };
                match back_to {
                    Some(stop) => self.focus_and_reveal(&stop, window),
                    None => self.focus_page(window, cx),
                }
            }
        } else {
            let opened = kept == self.shown.len();
            if opened && let Some(top) = self.shown.last_mut() {
                top.focus = window.focused(cx).filter(|focus| *focus != self.focus);
            }
            self.shown.truncate(kept);
            for page in &now[kept..] {
                self.shown.push(ShownPage {
                    page: page.clone(),
                    scroll: self.page_scroll.clone(),
                    focus: None,
                });
            }
            // Once more, now its scrollbar knows how long it is.
            let skiff = cx.entity();
            cx.defer(move |cx| skiff.update(cx, |_, cx| cx.notify()));
            // Another place chosen beside it leaves the keyboard in the
            // sidebar; the library's first cover takes it once it's there.
            let place_beside = matches!(top_page(&now), Page::Place(_)) && !self.collapsed();
            self.landing |= starting;
            if !starting && !place_beside && !self.keeps_keyboard(window, cx) {
                self.focus_page(window, cx);
            }
        }
        // As the window opens, once there's something to go to.
        if self.landing && self.focus.is_focused(window) {
            let waiting = matches!(top_page(&now), Page::Place(place) if !place.is_page())
                && super::library::games_shown(self, cx).is_empty();
            if !waiting && !self.something_open() {
                self.focus_page(window, cx);
            }
        }
        self.landing &= self.focus.is_focused(window);
    }

    /// Whether the keyboard is somewhere a page changing mustn't take it
    /// from: something open over the page, the search, or the sidebar
    /// beside it.
    fn keeps_keyboard(&self, window: &Window, cx: &App) -> bool {
        let in_sidebar = || {
            window
                .focused(cx)
                .and_then(|focus| self.stops.name(&focus))
                .is_some_and(|name| name.starts_with("place-"))
        };
        self.something_open()
            || (self.searching() && self.search.read(cx).focus_handle(cx).is_focused(window))
            || (!self.collapsed() && in_sidebar())
    }

    /// Gives the keyboard to the page's main control: a game's Play or
    /// Install, a profile's first, the library's first cover.
    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let stop = match top_page(&self.pages(cx)) {
            Page::Sidebar => Some(place_row(self.place)),
            Page::Place(place) if !place.is_page() => super::library::games_shown(self, cx)
                .first()
                .map(|game| tile(&game.id)),
            Page::Place(_) => None,
            Page::Game(_) => Some(MAIN_ACTION.into()),
            Page::Profile(_) | Page::ProfileGame(_) => Some(PROFILE_FIRST.into()),
        };
        let stop = stop.or_else(|| self.page_has_back().then(|| PAGE_BACK.into()));
        if let Some(stop) = stop {
            let stop = self.stops.get(stop, cx);
            self.focus_and_reveal(&stop, window);
        }
    }

    /// Gives `stop` the keyboard, a cover scrolled into view: the grid
    /// draws only those near the screen.
    pub(super) fn focus_and_reveal(&self, stop: &FocusHandle, window: &mut Window) {
        window.focus(stop);
        self.reveal.replace(self.stops.name(stop));
    }
}

/// The page on top of `pages`.
fn top_page(pages: &[Page]) -> Page {
    pages.last().cloned().unwrap_or(Page::Sidebar)
}
