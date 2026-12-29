//! Where the window is: the sidebar's places, a game's tabs, the library's
//! filter and sort, and the history the mouse's back and forward buttons
//! move through (within one place: choosing another starts afresh).

use super::root::Cubby;
use crate::store::Store;
use cubby_core::{Game, GameId, Source};
use skaera::{Context, SharedString};

impl Cubby {
    /// Where the window is now.
    pub(super) fn here(&self) -> Location {
        Location {
            place: self.place,
            game: self.game.clone(),
            tab: self.tab,
        }
    }

    /// Goes somewhere new: `go` changes the place or game. Opening a game
    /// puts its place on the back list, and the forward list empties, as in
    /// a browser; a game's tab changing isn't a move. Going to another place
    /// (the sidebar) starts afresh: back and forward stay within the place
    /// the window is on.
    ///
    /// The back list holds places only, never a game's page: back from a
    /// game is its place, so going back never lands on a game.
    pub(super) fn navigate(
        &mut self,
        cx: &mut Context<'_, Cubby>,
        go: impl FnOnce(&mut Cubby, &mut Context<'_, Cubby>),
    ) {
        // Launch options typed but not yet saved go with the page they're on.
        self.save_arguments(cx);
        // Collapsed, wherever it goes is pushed over the sidebar.
        self.sidebar_shown = false;
        let before = self.here();
        go(self, cx);
        let after = self.here();
        if (before.place, &before.game) != (after.place, &after.game) {
            let place = Location {
                game: None,
                tab: GameTab::Overview,
                ..before
            };
            // Back and forward stay within a place: a new place starts its
            // own history. Within one, leaving a game for its place, or for
            // the place already at the top of the list, adds nothing.
            if before.place != after.place {
                self.back.clear();
            } else if after.game.is_some() && self.back.last() != Some(&place) {
                self.back.push(place);
            }
            // A new step forgets every way forward, a profile closed by Back
            // too: else Forward after this would reopen that profile.
            self.forward.clear();
            self.profile_forward.clear();
            self.page_scroll = skaera::ScrollHandle::new();
            // Search belongs to the place it was opened over.
            if before.place != after.place {
                self.leave_search(cx);
            }
            if after.game.is_none() && before.place != after.place {
                self.grid_scroll.set_offset(skaera::Point::default());
            }
        }
        cx.notify();
    }

    /// Whether the store's own page is showing, nothing over it.
    pub(super) fn on_shop_page(&self) -> bool {
        self.place.shop().is_some() && self.game.is_none() && self.profile.is_none()
    }

    /// Back within the place the window is on (the mouse's back button):
    /// from a game, the place it was opened from; on the store, the store's
    /// page before. Never to another place.
    pub(super) fn go_back(&mut self, cx: &mut Context<'_, Cubby>) {
        // A profile is shown over where the window is: back closes the game
        // opened from it, then it, each kept for Forward.
        if let Some(game) = self.profile_game.clone() {
            self.close_profile_game(cx);
            self.profile_forward
                .push(super::profile::ProfileStep::Game(game));
            return;
        }
        if let Some(person) = self.profile.clone() {
            self.close_profile(cx);
            self.profile_forward
                .push(super::profile::ProfileStep::Profile(person));
            return;
        }
        if self.on_shop_page() {
            self.to_shop(cubby_web::ToWeb::Back, cx);
            return;
        }
        if self
            .back
            .last()
            .is_some_and(|location| location.place == self.place)
            && let Some(location) = self.back.pop()
        {
            let here = self.here();
            self.forward.push(here);
            self.restore(location, cx);
        } else if self.game.is_none() {
            // Nothing behind it in the place: on a phone, up a level.
            self.page_back(cx);
        }
    }

    /// Whether the window is collapsed: one page at a time, the sidebar a
    /// page of its own (a phone, or a window too narrow for both).
    pub(super) fn collapsed(&self) -> bool {
        self.layout.get().collapsed()
    }

    /// Whether the window is a phone's width.
    pub(super) fn phone(&self) -> bool {
        self.layout.get() == skaera::widgets::navigation::breakpoints::Layout::Phone
    }

    /// Collapsed, up from a place's page: back through the store's pages,
    /// from a conversation to the friends list, else to the sidebar.
    /// Beside the sidebar, nothing.
    pub(super) fn page_back(&mut self, cx: &mut Context<'_, Cubby>) {
        let store_back = self.on_shop_page()
            && self
                .web
                .as_ref()
                .is_some_and(|web| web.read(cx).page.can_back);
        if store_back && self.collapsed() {
            self.to_shop(cubby_web::ToWeb::Back, cx);
        } else if self.place == Place::Friends
            && self.chat.is_some()
            && self.friends_collapsed.get()
        {
            self.chat = None;
            self.sync_chat(cx);
            cx.notify();
        } else if self.collapsed() {
            self.show_sidebar(cx);
        }
    }

    /// Whether a place's page has Back in its header: collapsed, or over
    /// a conversation pushed over the friends list.
    pub(super) fn page_has_back(&self) -> bool {
        self.collapsed()
            || (self.place == Place::Friends && self.chat.is_some() && self.friends_collapsed.get())
    }

    /// Collapsed, shows the sidebar in place of the page.
    pub(super) fn show_sidebar(&mut self, cx: &mut Context<'_, Cubby>) {
        self.sidebar_shown = true;
        cx.notify();
    }

    /// Forward again within the place (the mouse's forward button): to a
    /// game gone back from, on the tab it was left on, else on the store,
    /// the store's page after.
    pub(super) fn go_forward(&mut self, cx: &mut Context<'_, Cubby>) {
        // A profile, or its game, that Back closed opens again.
        match self.profile_forward.last().cloned() {
            Some(super::profile::ProfileStep::Profile(person)) if self.profile.is_none() => {
                self.profile_forward.pop();
                self.show_profile(person, cx);
                return;
            }
            Some(super::profile::ProfileStep::Game(game))
                if self.profile.is_some() && self.profile_game.is_none() =>
            {
                self.profile_forward.pop();
                self.show_profile_game(game, cx);
                return;
            }
            _ => {}
        }
        if self
            .forward
            .last()
            .is_some_and(|location| location.place == self.place)
            && let Some(location) = self.forward.pop()
        {
            let here = self.here();
            self.back.push(here);
            self.restore(location, cx);
        } else if self.on_shop_page() {
            self.to_shop(cubby_web::ToWeb::Forward, cx);
        }
    }

    /// Whether [`Cubby::go_forward`] has somewhere to go among Cubby's own
    /// pages.
    pub(super) fn can_go_forward(&self) -> bool {
        match self.profile_forward.last() {
            Some(super::profile::ProfileStep::Profile(_)) if self.profile.is_none() => true,
            Some(super::profile::ProfileStep::Game(_))
                if self.profile.is_some() && self.profile_game.is_none() =>
            {
                true
            }
            _ => self
                .forward
                .last()
                .is_some_and(|location| location.place == self.place),
        }
    }

    /// What's drawn by `draw` with the page on top taken off: the one Back
    /// goes to, for a swipe to uncover, scrolled as it was left.
    pub(super) fn drawn_under<T>(&mut self, draw: impl FnOnce(&mut Cubby) -> T) -> T {
        let (profile, profile_game, game) = (
            self.profile.clone(),
            self.profile_game.clone(),
            self.game.clone(),
        );
        if self.profile_game.take().is_none() && self.profile.take().is_none() {
            self.game = None;
        }
        let top = std::mem::take(&mut self.under_scroll);
        self.under_scroll = self.scroll_under().unwrap_or_default();
        let drawn = self.scrolling_apart(draw);
        self.under_scroll = top;
        (self.profile, self.profile_game, self.game) = (profile, profile_game, game);
        drawn
    }

    /// What's drawn by `draw` with the page [`Cubby::go_forward`] leads to on
    /// top, for a swipe to bring in. `None` with none of Cubby's own to go to.
    /// It scrolls by itself too, from the top.
    pub(super) fn drawn_over<T>(&mut self, draw: impl FnOnce(&mut Cubby) -> T) -> Option<T> {
        use super::profile::ProfileStep;
        if !self.can_go_forward() {
            return None;
        }
        let (profile, profile_game) = (self.profile.clone(), self.profile_game.clone());
        let (game, tab) = (self.game.clone(), self.tab);
        match self.profile_forward.last().cloned() {
            Some(ProfileStep::Profile(person)) if self.profile.is_none() => {
                self.profile = Some(person);
            }
            Some(ProfileStep::Game(game)) if self.profile.is_some() && profile_game.is_none() => {
                self.profile_game = Some(game);
            }
            _ => {
                let location = self.forward.last().cloned()?;
                (self.game, self.tab) = (location.game, location.tab);
            }
        }
        let drawn = self.scrolling_apart(draw);
        (self.profile, self.profile_game) = (profile, profile_game);
        (self.game, self.tab) = (game, tab);
        Some(drawn)
    }

    /// `draw` with the page's scroll and its bar put aside, for one drawn
    /// beside it.
    fn scrolling_apart<T>(&mut self, draw: impl FnOnce(&mut Cubby) -> T) -> T {
        std::mem::swap(&mut self.page_scroll, &mut self.under_scroll);
        std::mem::swap(&mut self.page_bar, &mut self.under_bar);
        let drawn = draw(self);
        std::mem::swap(&mut self.page_scroll, &mut self.under_scroll);
        std::mem::swap(&mut self.page_bar, &mut self.under_bar);
        drawn
    }

    /// The page the window shows, over nothing: its tag, how deep it is (the
    /// library first, a game's page or a profile over it, a game opened from
    /// a profile over that), and the page.
    pub(super) fn page_on_top(
        &mut self,
        width: f32,
        window: &mut skaera::Window,
        theme: &crate::theme::Theme,
        cx: &mut Context<'_, Cubby>,
    ) -> (&'static str, usize, skaera::AnyElement) {
        use skaera::IntoElement as _;
        if let Some(person) = self.profile.clone() {
            let (tag, depth) = match self.profile_game {
                Some(_) => ("profile-game", 2),
                None => ("profile", 1),
            };
            let page = super::profile::profile_page(self, &person, width, theme, cx);
            return (tag, depth, page);
        }
        // A game that left the library closes its page.
        let game = self
            .game
            .as_ref()
            .and_then(|id| self.store.read(cx).game(id).cloned());
        match game {
            Some(game) => {
                let page = super::game::page(self, &game, width, theme, cx).into_any_element();
                ("game", 1, page)
            }
            None => {
                let page = super::library::page(self, window, theme, cx).into_any_element();
                ("library", 0, page)
            }
        }
    }

    /// Shows `location` without adding to the history. A game no longer in
    /// the library shows its place instead.
    pub(super) fn restore(&mut self, location: Location, cx: &mut Context<'_, Cubby>) {
        self.save_arguments(cx);
        if location.place != self.place {
            self.leave_search(cx);
        }
        let was = self.place;
        self.place = location.place;
        self.shop_shown(was, cx);
        let game = location
            .game
            .filter(|id| self.store.read(cx).game(id).is_some());
        if let Some(game) = &game {
            self.store
                .update(cx, |store, cx| store.open_page(game.clone(), cx));
        }
        self.game = game;
        self.tab = location.tab;
        self.page_scroll = skaera::ScrollHandle::new();
        cx.notify();
    }

    /// A shop's page starts or stops drawing as it comes and goes.
    pub(super) fn shop_shown(&mut self, was: Place, cx: &mut Context<'_, Cubby>) {
        match (was.shop(), self.place.shop()) {
            (_, Some(now)) if was.shop() != Some(now) || self.web.is_none() => {
                self.open_shop(now, cx)
            }
            (Some(_), None) => self.hide_shop(cx),
            _ => {}
        }
    }

    /// Leaves the game's page for the place it was opened from: Back on the
    /// page, and its place in the header, do just what the mouse's back
    /// button does, so the game is forward, not back.
    pub(super) fn close_game(&mut self, cx: &mut Context<'_, Cubby>) {
        let place = Location {
            game: None,
            tab: GameTab::Overview,
            ..self.here()
        };
        if self.back.last() == Some(&place) {
            self.go_back(cx);
        } else {
            // Opened some other way (at startup, say): there's no history to
            // go back through, so just show the place.
            self.navigate(cx, |cubby, _| cubby.game = None);
        }
    }
}

/// Where the window opens: `cubby`, `cubby GAME-ID`, or a page by name
/// (`cubby downloads`, `cubby compatibility`, `cubby settings`, `cubby shop`).
#[derive(Debug, Clone)]
pub(crate) enum Start {
    Library,
    /// The library, with the friends panel open.
    Friends,
    Game(GameId),
    Place(Place),
    /// The first service's shop, once the daemon says which have one.
    Shop,
    /// The library, with Settings open at a page.
    Settings(super::settings_page::SettingsPage),
}

/// The library's order, chosen from the Sort menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Title,
    RecentlyPlayed,
    MostPlayed,
    Size,
}

impl Sort {
    pub(super) const ALL: [Sort; 4] = [
        Sort::Title,
        Sort::RecentlyPlayed,
        Sort::MostPlayed,
        Sort::Size,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Sort::Title => "Title",
            Sort::RecentlyPlayed => "Recently played",
            Sort::MostPlayed => "Most played",
            Sort::Size => "Size on disk",
        }
    }

    /// Orders `games` (already by title, which breaks ties).
    pub(super) fn apply(self, games: &mut [Game]) {
        match self {
            Sort::Title => {}
            Sort::RecentlyPlayed => {
                games.sort_by_key(|game| std::cmp::Reverse(game.playtime.last_played))
            }
            Sort::MostPlayed => games.sort_by_key(|game| std::cmp::Reverse(game.playtime.total)),
            Sort::Size => games
                .sort_by_key(|game| std::cmp::Reverse(game.install.installation().map(|i| i.size))),
        }
    }
}

/// Somewhere the window can be, for going back and forward: a place, and a
/// game's page over it on one of its tabs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Location {
    place: Place,
    game: Option<GameId>,
    tab: GameTab,
}

/// A place in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    All,
    Favourites,
    /// A service's games.
    Games(Source),
    /// Games the user added themselves.
    Imported,
    Downloads,
    /// Friends, and messages with them.
    Friends,
    /// A service's shop, its own web site.
    Shop(Source),
    /// The account's wishlist at a service, with what each game costs now.
    Wishlist(Source),
}

/// A game page's tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GameTab {
    Overview,
    Settings,
    Saves,
    AddOns,
    Achievements,
    News,
    Workshop,
}

impl GameTab {
    pub(super) fn label(self) -> &'static str {
        match self {
            GameTab::Overview => "Overview",
            GameTab::Settings => "Settings",
            GameTab::Saves => "Saves",
            GameTab::AddOns => "Add-ons",
            GameTab::Achievements => "Achievements",
            GameTab::News => "News",
            GameTab::Workshop => "Workshop",
        }
    }

    /// Its icon, over its label in the tabs along a phone's foot.
    pub(super) fn icon(self) -> &'static str {
        match self {
            GameTab::Overview => "gamepad",
            GameTab::Settings => "settings",
            GameTab::Saves => "cloud",
            GameTab::AddOns => "package",
            GameTab::Achievements => "trophy",
            GameTab::News => "news",
            GameTab::Workshop => "runners",
        }
    }
}

impl Place {
    /// What the place is called: a service's places by the service's own
    /// names.
    pub(super) fn title(self, store: &Store) -> SharedString {
        match self {
            Place::All => "All games".into(),
            Place::Favourites => "Favourites".into(),
            Place::Games(source) => store.service(source).map_or_else(
                || source.key().into(),
                |service| service.name.clone().into(),
            ),
            Place::Imported => "Local".into(),
            Place::Downloads => "Downloads".into(),
            Place::Friends => "Friends".into(),
            Place::Shop(source) => store
                .service(source)
                .and_then(|service| service.shop.as_ref())
                .map_or_else(|| "Shop".into(), |shop| shop.name.clone().into()),
            Place::Wishlist(_) => "Wishlist".into(),
        }
    }

    /// The service whose shop this is, if it's a shop.
    pub(super) fn shop(self) -> Option<Source> {
        match self {
            Place::Shop(source) => Some(source),
            _ => None,
        }
    }

    /// Whether this place is a page of its own rather than games.
    pub(super) fn is_page(self) -> bool {
        matches!(
            self,
            Place::Downloads | Place::Friends | Place::Shop(_) | Place::Wishlist(_)
        )
    }

    /// Whether `game` belongs in this place. Pages hold no games.
    pub(super) fn holds(self, game: &Game) -> bool {
        match self {
            Place::All => true,
            Place::Favourites => game.favourite,
            Place::Games(source) => game.id.source() == source,
            Place::Imported => game.id.source() == Source::Imported,
            Place::Downloads | Place::Friends | Place::Shop(_) | Place::Wishlist(_) => false,
        }
    }
}
