use super::motion::Presence;
use super::navigation::{GameTab, Location, Place, Sort, Start};
use super::{game, library, sidebar};
use crate::store::{Store, StoreEvent};
use crate::theme::Theme;
use cubby_core::{GameId, InstallState};
use cubby_proto::Request;
use skaera::Focusable;
use skaera::prelude::*;
use skaera::widgets::input::search;
use skaera::widgets::navigation::breakpoints::{self, Layout};
use skaera::widgets::window as chrome;
use skaera::widgets::{
    NavigationPage, NavigationSplitView, NavigationView, TextInput, TextInputEvent,
};
use skaera::widgets::{Toast, ToastOverlay, Toasts};
use skaera::{
    Context, Entity, InteractiveElement, IntoElement, MouseButton, NavigationDirection,
    ParentElement, Render, SharedString, Styled, Subscription, Window, div, px,
};
use std::time::Duration;

/// The window's root view: what is chosen, and the store it shows.
pub(crate) struct Cubby {
    pub(super) store: Entity<Store>,
    pub(super) place: Place,
    /// The game whose page is open, over the library.
    pub(super) game: Option<GameId>,
    /// The notice at the foot of the window (the shared toast): why the
    /// service refused the last action. It goes after [`NOTICE_SECONDS`],
    /// or when dismissed.
    toasts: Entity<Toasts>,
    /// The tool whose install command was copied (Compatibility, option
    /// C): a card offers to restart Cubby so it's seen.
    pub(crate) restart_for: Option<String>,
    /// Restart Cubby was pressed: it happens once no game runs.
    pub(crate) restart_asked: bool,
    /// The sidebar's rows that depend on the service, as last kept: shown
    /// until the service has answered, so they don't pop in.
    pub(super) sidebar_kept: std::cell::RefCell<Option<super::remembered::SidebarRows>>,
    /// Whether Settings' download speed limit is open to its figure.
    pub(super) speed_limit_open: bool,
    /// The library's search field, and what it holds.
    pub(super) search: Entity<TextInput>,
    pub(super) query: String,
    /// Search is open: its field shows in place of the filter pills.
    pub(super) search_open: bool,
    /// The Add a game dialog, while open.
    pub(super) adding: Option<super::add_game::AddGame>,
    /// The install dialog, while open.
    pub(super) installing: Option<super::install::Installing>,
    /// The restore dialog, while it's open.
    pub(super) restoring: Option<super::restore::Restoring>,
    /// A question before something that can't be taken back.
    pub(super) confirming: Option<super::confirm::Confirming>,
    /// Signing in with a password or QR code, while its dialog is open.
    pub(super) password_sign_in: Option<super::password_sign_in::PasswordSignIn>,
    /// What Back closed of a profile, for Forward, the latest last.
    pub(super) profile_forward: Vec<super::profile::ProfileStep>,
    /// The profile card at the header's end is open (option DU).
    pub(super) account_open: bool,
    /// About Cubby, while it's open.
    pub(crate) about: Option<super::about::About>,
    /// The Keyboard Shortcuts dialog, while it's open.
    pub(crate) shortcuts: Option<()>,
    /// The Settings dialog, open at a page.
    pub(crate) settings: Option<super::settings_page::SettingsPage>,
    /// Its page's scroll, and the bar beside it.
    pub(crate) settings_scroll: skaera::ScrollHandle,
    pub(crate) settings_bar: skaera::widgets::ScrollBar,
    /// The open menu, if any.
    pub(super) menu: Option<super::menu::OpenMenu>,
    /// Where menu buttons were last drawn, for their menus to open from.

    /// The scroll of the page beside the sidebar, for the shadow under its
    /// header. One for all pages: only one shows at a time, and choosing
    /// another puts it back at the top.
    pub(super) page_scroll: skaera::ScrollHandle,
    /// The library grid's scroll: it's a virtual list, with its own handle.
    pub(super) grid_scroll: skaera::ScrollHandle,
    /// Each scroll area's overlay scrollbar, as Jellyfiche's.
    pub(super) page_bar: skaera::widgets::ScrollBar,
    /// Long lists in the page, built only near the screen.
    pub(super) lazy: skaera::widgets::LazyRows,
    /// The downloads waiting and finished, as drawn: a row joining opens a
    /// gap and fades in; one leaving fades and closes its gap.
    pub(super) queue_rows:
        std::cell::RefCell<super::motion::Joins<cubby_core::JobId, cubby_core::Job>>,
    /// A game's save notice, as drawn.
    pub(super) save_notice_reveal:
        std::cell::RefCell<super::motion::Joins<cubby_core::GameId, cubby_proto::SaveNotice>>,
    /// A game's start card, as drawn.
    pub(super) starting_reveal:
        std::cell::RefCell<super::motion::Joins<cubby_core::GameId, crate::store::Starting>>,
    /// Whether something drawn this frame is still moving, so another frame
    /// is wanted: for what's drawn without the window to ask.
    pub(super) wants_frame: std::cell::Cell<bool>,
    /// The window's colours as drawn, blending into each new palette, and a
    /// game's art behind it, fading in and out.
    pub(super) backdrop: Backdrop,
    /// The bar for a service that signed out unasked, as drawn.
    pub(super) signed_out_reveal:
        std::cell::RefCell<super::motion::Joined<(cubby_core::Source, String)>>,
    /// Whether Downloads shows its Up next and Finished sections, as drawn:
    /// a section opens and closes as a whole (Clear empties Finished at once).
    pub(super) queue_section: std::cell::RefCell<super::motion::Joined<()>>,
    pub(super) finished_section: std::cell::RefCell<super::motion::Joined<()>>,
    /// The downloads finished, as drawn, as `queue_rows`.
    pub(super) finished_rows:
        std::cell::RefCell<super::motion::Joins<cubby_core::JobId, cubby_core::Job>>,
    /// Each dialog, menu and notice as drawn: fading in as it opens and out
    /// after it closes, from what it last was (`sync_overlays`).
    overlays: Overlays,
    pub(super) grid_bar: skaera::widgets::ScrollBar,
    pub(super) sidebar_bar: skaera::widgets::ScrollBar,
    /// The friends list's scrollbar, and the open conversation's.
    pub(super) friends_bar: skaera::widgets::ScrollBar,
    pub(super) chat_bar: skaera::widgets::ScrollBar,
    /// The sidebar's places' scroll, for the shadow under its header.
    pub(super) sidebar_scroll: skaera::ScrollHandle,
    /// How the window laid out when last drawn, from its width (Skaera's
    /// breakpoints): on a phone, or a window too narrow for the sidebar
    /// beside the page, one shows at a time.
    pub(super) layout: std::cell::Cell<Layout>,
    /// Collapsed, whether the sidebar shows rather than the page: Back from
    /// a place's page shows it, choosing a place pushes the page again.
    pub(super) sidebar_shown: bool,
    /// Whether the Friends page was last drawn one pane at a time: the
    /// list, then a conversation pushed over it.
    pub(super) friends_collapsed: std::cell::Cell<bool>,
    /// How far a swipe back or forward has moved the page, and, collapsed,
    /// one back to the sidebar.
    pub(super) swipe: skaera::widgets::navigation::SwipeState,
    sidebar_swipe: skaera::widgets::navigation::SwipeState,
    /// The scroll and its bar of the page a swipe uncovers or brings in,
    /// while it does.
    pub(super) under_scroll: skaera::ScrollHandle,
    pub(super) under_bar: skaera::widgets::ScrollBar,
    /// The window's focus ring: round whatever Tab or the arrows moved the
    /// keyboard focus to, while the keyboard is in use.
    pub(super) ring: skaera::widgets::focus::Ring,
    /// Where the window has been, for the mouse's back and forward buttons
    /// (and Alt+Left, Alt+Right), as a browser keeps it.
    pub(super) back: Vec<Location>,
    pub(super) forward: Vec<Location>,
    /// Key art read for the game page, by its file: `None` while it's being
    /// read, or if it couldn't be.
    art: std::cell::RefCell<super::key_art::ArtCache>,
    /// The display's pixels per point, as last drawn: art is read for it.
    scale: std::cell::Cell<f32>,
    /// The library's order.
    pub(super) sort: Sort,
    /// The game page's tab.
    pub(super) tab: GameTab,
    /// The launch options field on a game's Settings tab: always there, and
    /// saved as it's typed in (`save_arguments`).
    pub(super) arguments: Entity<TextInput>,
    /// Signing in to a service in its store, while its page is awaited.
    pub(super) sign_in: Option<super::accounts::SignIn>,
    /// The game whose launch options the field holds.
    pub(super) arguments_for: std::cell::RefCell<Option<GameId>>,
    /// Counts edits to the field, so a save waits for typing to pause.
    arguments_edits: u64,
    /// The window's own focus, where its key bindings (Ctrl+F) live when no
    /// field has the caret.
    pub(super) focus: skaera::FocusHandle,
    /// The friends panel is open.
    /// The panel's side: friends or requests.
    pub(super) friends_tab: super::friends::FriendsTab,
    /// The panel's search field, and what it holds.
    pub(super) friend_search: Entity<TextInput>,
    pub(super) friend_query: String,
    /// The add-a-friend field shows in the panel.
    pub(super) adding_friend: bool,
    /// The service a friend request goes to, when more than one has
    /// friends; else the one.
    pub(super) friend_source: Option<cubby_core::Source>,
    pub(super) friend_name: Entity<TextInput>,
    /// The conversation open in the friends panel, in place of the list.
    pub(super) chat: Option<cubby_proto::Chat>,
    pub(super) chat_input: Entity<TextInput>,
    pub(super) chat_scroll: skaera::ScrollHandle,
    /// The game a beta code is being entered for, while its dialog is open.
    pub(super) beta_code: Option<super::beta_code::PromptFor>,
    pub(super) beta_code_input: Entity<TextInput>,
    /// The friend whose profile is open, in place of the page.
    pub(super) profile: Option<cubby_proto::Person>,
    pub(super) profile_tab: super::profile::ProfileTab,
    /// A game opened from a profile, its achievements compared.
    pub(super) profile_game: Option<super::profile::ProfileGame>,
    pub(super) compare_filter: super::profile::CompareFilter,
    /// The friends list's scroll, for the shadow under the panel's top.
    pub(super) friends_scroll: skaera::ScrollHandle,
    /// Retain each dialog's viewport and indicator between frames.
    pub(super) install_bar: skaera::widgets::ScrollBar,
    pub(super) flatpak_scroll: skaera::ScrollHandle,
    pub(super) flatpak_bar: skaera::widgets::ScrollBar,
    pub(super) install_scroll: skaera::ScrollHandle,
    /// The store's browser, once the store has been opened.
    pub(super) web: Option<Entity<crate::web::WebView>>,
    /// Its keyboard focus, a stop Tab comes to, and where its page was last
    /// drawn.
    pub(super) web_focus: skaera::FocusHandle,
    pub(super) web_origin: std::rc::Rc<std::cell::Cell<skaera::Point<skaera::Pixels>>>,
    /// The install dialog's height when last drawn, to place it on whole
    /// pixels.
    /// News posts shown whole, by their address (the rest show their
    /// start).
    pub(super) news_open: std::collections::HashSet<String>,
    /// The cover the pointer rests on, while it does: its page's facts are
    /// asked for ahead once it has rested a moment.
    pub(super) resting_on: Option<GameId>,
    /// The store page's wheel glide.
    pub(super) web_glide: std::rc::Rc<std::cell::RefCell<super::shop_page::WebGlide>>,
    /// The store page's overlay scrollbar.
    pub(super) web_bar: skaera::widgets::ScrollBar,
    /// A launcher link waiting for its game to reach the library: the game,
    /// whether to play it, and whether the service has been asked again for it.
    pub(super) launcher_pending: Option<(GameId, bool)>,
    pub(super) launcher_refreshed: bool,
    /// The store's first page waits for the service, to sign it in.
    pub(super) shop_sign_in_pending: bool,
    /// Whose shop the web view shows, once one has opened.
    pub(super) shop_source: Option<cubby_core::Source>,
    /// Started with `cubby shop`: the first shop opens once the daemon says
    /// which services have one.
    pub(super) shop_at_start: bool,
    /// Whether the store was connected and loaded when last seen, so what
    /// was left waiting on the service is asked for once it's back, not on
    /// every change after.
    pub(super) was_ready: bool,
    /// Closing the shop's browser, a little after the shop was left.
    pub(super) shop_closing: Option<skaera::Task<()>>,
    /// The shop's page when its browser closed, to open again there.
    pub(super) shop_last: Option<String>,
    /// The account a sign-in through the service is under way for: noted
    /// as this browser's once the shop's page shows.
    pub(super) shop_signing_in: Option<String>,
    /// Sign-outs whose bar the user closed (service and why): one that
    /// happens again shows again.
    pub(super) dismissed_sign_outs: std::collections::HashSet<(cubby_core::Source, String)>,
    /// The controls the keyboard is sent to, the pages as last drawn, and
    /// whether the window has yet to give the keyboard its first
    /// (`pages.rs`).
    pub(super) stops: super::pages::Stops,
    pub(super) shown: Vec<super::pages::ShownPage>,
    pub(super) landing: bool,
    /// The cover to scroll into view as the grid is next drawn, by its stop.
    pub(super) reveal: std::cell::RefCell<Option<SharedString>>,
    /// What had the keyboard as the search opened, to go back to.
    search_from: Option<skaera::FocusHandle>,
    /// Whether that showed the focus ring.
    search_from_lit: bool,
    _subscriptions: [Subscription; 11],
}

impl Cubby {
    /// The root view over `store`, opening where `start` says.
    pub(crate) fn new(
        store: Entity<Store>,
        start: Start,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) -> Cubby {
        let search = cx.new(|cx| TextInput::new("", "Search library", cx));
        let arguments = cx.new(|cx| TextInput::new("", "For example, -dx12 -skipintro", cx));
        let shop_at_start = matches!(start, Start::Shop);
        let settings_at_start = match start {
            Start::Settings(page) => Some(page),
            _ => None,
        };
        let friend_search = cx.new(|cx| TextInput::new("", "Search friends", cx));
        let friend_name = cx.new(|cx| TextInput::new("", "Name", cx));
        let beta_code_input = cx.new(|cx| TextInput::new("", "Beta code", cx));
        let chat_input = cx.new(|cx| TextInput::new("", "Message", cx));
        let focus = cx.focus_handle();
        window.focus(&focus);
        let web_focus = cx.focus_handle().tab_stop(true);
        // Started on a game's page: its data loads once connected.
        if let Start::Game(game) = &start {
            let game = game.clone();
            store.update(cx, |store, cx| store.open_page(game, cx));
        }
        let mut cubby =
            Cubby {
                _subscriptions: [
                    // The shop's page knows whether it has the keyboard.
                    cx.on_focus(&web_focus, window, |cubby, _, cx| {
                        cubby.to_shop(cubby_web::ToWeb::Focus(true), cx)
                    }),
                    cx.on_blur(&web_focus, window, |cubby, _, cx| {
                        cubby.to_shop(cubby_web::ToWeb::Focus(false), cx)
                    }),
                    cx.subscribe_in(&search, window, |cubby, search, event, window, cx| {
                        match event {
                            TextInputEvent::Changed => {
                                cubby.query = search.read(cx).text().trim().to_owned();
                                cx.notify();
                            }
                            // Escape empties the search, and leaves it on a
                            // second press.
                            TextInputEvent::Cancelled => {
                                if search::escape(search, cx) {
                                    cubby.close_search(window, cx);
                                }
                                cx.notify();
                            }
                            // Enter goes to the first game found.
                            TextInputEvent::Submitted => cubby.focus_page(window, cx),
                        }
                    }),
                    // Launch options are what's typed: saved once typing pauses,
                    // or at once on Enter or Escape, which go on to the next
                    // control.
                    cx.subscribe_in(
                        &arguments,
                        window,
                        |cubby, _, event, window, cx| match event {
                            TextInputEvent::Changed => cubby.save_arguments_soon(cx),
                            TextInputEvent::Submitted | TextInputEvent::Cancelled => {
                                cubby.save_arguments(cx);
                                window.focus_next();
                            }
                        },
                    ),
                    cx.observe(&store, |cubby, store, cx| {
                        cubby.sign_in_shop(cx);
                        // A game the store asked to install has arrived.
                        if cubby.launcher_pending.is_some() {
                            cubby.act_on_launcher(cx);
                        }
                        // Started with `cubby shop`: the first shop, once the
                        // daemon has said which services have one.
                        let ready = matches!(store.read(cx).status(), crate::store::Status::Ready);
                        if cubby.shop_at_start && ready {
                            cubby.shop_at_start = false;
                            let store = store.read(cx);
                            let first = store
                                .active_services()
                                .map(|service| service.source)
                                .find(|source| store.shows_shop(*source));
                            if let Some(source) = first {
                                cubby.choose_place(Place::Shop(source), cx);
                            }
                        }
                        // Signed out of a service: its shop, and the friends
                        // panel and profiles once no service has friends, go.
                        if ready {
                            if let Some(source) = cubby.place.shop()
                                && !store.read(cx).shows_shop(source)
                            {
                                cubby.choose_place(Place::All, cx);
                            }
                            if !store.read(cx).has_friends() {
                                if cubby.place == Place::Friends {
                                    cubby.choose_place(Place::All, cx);
                                }
                                cubby.profile = None;
                            }
                        }
                        // Opened with the panel showing: its list loads once
                        // the service is there.
                        if cubby.place == Place::Friends && store.read(cx).friends().is_none() {
                            cubby.load_friends_page(cx);
                        }
                        // Back after the service was away (or there at first):
                        // what was left waiting on it is asked for once. Not
                        // on every change: each answer is a change, so asking
                        // again then would ask without end.
                        let became_ready = ready && !cubby.was_ready;
                        cubby.was_ready = ready;
                        if became_ready {
                            // The user's own pictures, for the profile button.
                            cubby.load_own_pictures(cx);
                            // A profile, or a game's achievements on one, open
                            // while the service was away.
                            if let Some(person) = cubby.profile.clone() {
                                store.update(cx, |store, cx| store.load_profile(person, cx));
                            }
                            if let Some(game) = cubby.profile_game.clone() {
                                let (person, set) = (game.person, game.achievement_set);
                                store.update(cx, |store, cx| store.load_compared(person, set, cx));
                            }
                            // The wishlists, for the sidebar's count of
                            // what's on sale.
                            store.update(cx, |store, cx| store.load_wishlists(cx));
                        }
                        // An open page loads its settings once the service is
                        // there: at startup, and after reconnecting.
                        if let Some(game) = cubby.game.clone() {
                            store.update(cx, |store, cx| {
                                store.load_settings(game.clone(), cx);
                                store.load_saves(game.clone(), cx);
                                store.prefetch_install(game, cx);
                            });
                        }
                        cx.notify();
                    }),
                    // Skaera follows the desktop's colour scheme through the portal.
                    cx.observe_window_appearance(window, |_, window, cx| {
                        Theme::follow_window(window, cx);
                        cx.notify();
                    }),
                    cx.subscribe_in(
                        &store,
                        window,
                        |cubby, _, event: &StoreEvent, window, cx| match event {
                            StoreEvent::Refused(why) => cubby.show_notice(why.clone(), cx),
                            StoreEvent::SignIn(source, step) => {
                                cubby.sign_in_step(*source, step, window, cx)
                            }
                            StoreEvent::SignedOut(source) => cubby.forget_shop_sign_in(*source, cx),
                            StoreEvent::Show(what, token) => {
                                cubby.show(what.clone(), token.clone(), window, cx)
                            }
                        },
                    ),
                    cx.subscribe_in(
                        &friend_search,
                        window,
                        |cubby, search, event, window, cx| match event {
                            TextInputEvent::Changed => {
                                cubby.friend_query = search.read(cx).text().trim().to_owned();
                                cx.notify();
                            }
                            // Escape empties the search, then leaves it for
                            // the list.
                            TextInputEvent::Cancelled => {
                                if search::escape(search, cx) {
                                    window.focus_next();
                                }
                            }
                            TextInputEvent::Submitted => {}
                        },
                    ),
                    // Enter sends; Escape empties the field, then goes back to
                    // the list.
                    cx.subscribe_in(&chat_input, window, |cubby, input, event, window, cx| {
                        match event {
                            TextInputEvent::Changed => {}
                            TextInputEvent::Submitted => cubby.send_chat(cx),
                            TextInputEvent::Cancelled => {
                                if search::escape(input, cx) {
                                    cubby.close_chat(window, cx);
                                }
                            }
                        }
                    }),
                    // Enter gives the code; Escape closes the dialog.
                    cx.subscribe_in(
                        &beta_code_input,
                        window,
                        |cubby, _, event, _, cx| match event {
                            TextInputEvent::Changed => {}
                            TextInputEvent::Submitted => cubby.confirm_beta_code(cx),
                            TextInputEvent::Cancelled => cubby.close_beta_code(cx),
                        },
                    ),
                    // Enter sends the request; Escape puts the field away.
                    cx.subscribe_in(
                        &friend_name,
                        window,
                        |cubby, _, event, window, cx| match event {
                            TextInputEvent::Changed => {}
                            TextInputEvent::Submitted => cubby.send_friend_request(window, cx),
                            TextInputEvent::Cancelled => {
                                cubby.adding_friend = false;
                                window.focus(&cubby.stops.get("add-friend", cx));
                                cx.notify();
                            }
                        },
                    ),
                ],
                store,
                place: match start {
                    Start::Place(place) => place,
                    Start::Friends => Place::Friends,
                    _ => Place::All,
                },
                // As left last time.
                sidebar_kept: std::cell::RefCell::new(super::remembered::sidebar()),
                game: match start {
                    Start::Game(game) => Some(game),
                    _ => None,
                },
                toasts: cx.new(|_| Toasts::new(NOTICE_SECONDS)),
                restart_for: None,
                restart_asked: false,
                search,
                query: String::new(),
                search_open: false,
                speed_limit_open: false,
                arguments,
                sign_in: None,
                arguments_for: Default::default(),
                arguments_edits: 0,
                adding: None,
                installing: None,
                restoring: None,
                confirming: None,
                password_sign_in: None,
                menu: None,
                account_open: false,
                about: None,
                shortcuts: None,
                settings: settings_at_start,
                settings_scroll: skaera::ScrollHandle::new(),
                settings_bar: Default::default(),
                profile_forward: Vec::new(),
                art: Default::default(),
                scale: std::cell::Cell::new(1.),
                back: Vec::new(),
                forward: Vec::new(),
                page_scroll: skaera::ScrollHandle::new(),
                sidebar_scroll: skaera::ScrollHandle::new(),
                layout: std::cell::Cell::new(Layout::Wide),
                sidebar_shown: false,
                friends_collapsed: std::cell::Cell::new(false),
                ring: Default::default(),
                grid_scroll: skaera::ScrollHandle::new(),
                page_bar: Default::default(),
                swipe: Default::default(),
                sidebar_swipe: Default::default(),
                under_scroll: skaera::ScrollHandle::new(),
                stops: Default::default(),
                shown: Vec::new(),
                landing: false,
                reveal: Default::default(),
                search_from: None,
                search_from_lit: false,
                under_bar: Default::default(),
                lazy: Default::default(),
                overlays: Overlays::new(),
                queue_rows: std::cell::RefCell::new(super::motion::Joins::new()),
                finished_rows: std::cell::RefCell::new(super::motion::Joins::new()),
                signed_out_reveal: std::cell::RefCell::new(super::motion::Joins::new()),
                queue_section: std::cell::RefCell::new(super::motion::Joins::new()),
                finished_section: std::cell::RefCell::new(super::motion::Joins::new()),
                save_notice_reveal: std::cell::RefCell::new(super::motion::Joins::new()),
                starting_reveal: std::cell::RefCell::new(super::motion::Joins::new()),
                wants_frame: std::cell::Cell::new(false),
                backdrop: Backdrop::default(),
                grid_bar: Default::default(),
                sidebar_bar: Default::default(),
                friends_bar: Default::default(),
                chat_bar: Default::default(),
                // As left last time.
                sort: super::remembered::sort().unwrap_or(Sort::Title),
                tab: GameTab::Overview,
                focus,
                friends_tab: super::friends::FriendsTab::Friends,
                friend_search,
                friend_query: String::new(),
                adding_friend: false,
                friend_source: None,
                friend_name,
                chat: None,
                chat_input,
                chat_scroll: skaera::ScrollHandle::new(),
                beta_code: None,
                beta_code_input,
                profile: None,
                profile_tab: super::profile::ProfileTab::Both,
                profile_game: None,
                compare_filter: super::profile::CompareFilter::All,
                friends_scroll: skaera::ScrollHandle::new(),
                install_bar: Default::default(),
                flatpak_scroll: skaera::ScrollHandle::new(),
                flatpak_bar: Default::default(),
                install_scroll: skaera::ScrollHandle::new(),
                web: None,
                web_focus,
                web_origin: Default::default(),
                shop_sign_in_pending: false,
                shop_source: None,
                shop_at_start,
                was_ready: false,
                shop_closing: None,
                shop_last: None,
                shop_signing_in: None,
                dismissed_sign_outs: Default::default(),
                launcher_pending: None,
                launcher_refreshed: false,
                web_bar: Default::default(),
                web_glide: Default::default(),
                resting_on: None,
                news_open: std::collections::HashSet::new(),
            };
        // Started on a shop: its browser starts with the window.
        if let Some(source) = cubby.place.shop() {
            cubby.open_shop(source, cx);
        }
        cubby
    }

    /// Scrolls the page to its foot, as a person would to reach what's
    /// there, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn scroll_page_to_bottom(&self, cx: &mut Context<'_, Cubby>) {
        self.page_scroll.scroll_to_bottom();
        cx.notify();
    }

    /// The game whose page is open, and the window's focus ring, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn game_and_ring_for_test(
        &self,
    ) -> (Option<cubby_core::GameId>, skaera::widgets::focus::Ring) {
        (self.game.clone(), self.ring.clone())
    }

    /// The window's store, for tests that play the service's part.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn store_for_test(&self) -> Entity<Store> {
        self.store.clone()
    }

    /// Shows shops' pages in `web`, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_web_for_test(&mut self, web: Entity<crate::web::WebView>) {
        self.web = Some(web);
    }

    /// Scrolls the page to its end, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn scroll_page_to_end_for_test(&self) {
        // Settings' page, while it's open; else the page.
        let scroll = if self.settings.is_some() {
            &self.settings_scroll
        } else {
            &self.page_scroll
        };
        let end = scroll.max_offset().height;
        scroll.set_offset(skaera::point(skaera::px(0.), -end));
    }

    /// Scrolls the friends list by `by` points (down when positive), for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn scroll_friends_for_test(&self, by: f32) {
        let mut at = self.friends_scroll.offset();
        at.y -= skaera::px(by);
        self.friends_scroll.set_offset(at);
    }

    /// Whether a menu is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// Carries out a sort choice as its menu row would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn choose_sort(
        &mut self,
        sort: Sort,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.menu_chosen(super::menu::MenuAction::Sort(sort), window, cx);
    }

    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn test_flatpak_list(
        &mut self,
        games: Vec<cubby_proto::Flatpak>,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.adding = Some(super::add_game::AddGame::Flatpaks(Some(Ok(games))));
        cx.notify();
    }

    /// Opens the Add a game dialog for `executable`, as the file chooser
    /// would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn test_add_game(
        &mut self,
        executable: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.add_game(window, cx);
        self.open_add_game(executable, window, cx);
    }

    pub(super) fn choose_place(&mut self, place: Place, cx: &mut Context<'_, Cubby>) {
        self.profile = None;
        self.profile_forward.clear();
        let was = self.place;
        self.navigate(cx, |cubby, _| {
            cubby.place = place;
            cubby.game = None;
        });
        self.shop_shown(was, cx);
        if place == Place::Friends && was != Place::Friends {
            self.load_friends_page(cx);
        }
        if matches!(place, Place::Wishlist(_)) {
            self.store.update(cx, |store, cx| store.load_wishlists(cx));
        }
        self.sync_chat(cx);
    }

    /// The key art's shape at `path`, from its file's header: `None` until
    /// it's been read (reading starts on the background executor, and the
    /// window redraws when it's done; `open_game` starts it as the page
    /// opens, so it's there by its first frames), or if it can't be.
    pub(super) fn art_aspect(
        &self,
        path: &std::path::Path,
        cx: &mut Context<'_, Cubby>,
    ) -> Option<f32> {
        if let Some(known) = self.art.borrow().aspect(path) {
            return known;
        }
        if self.art.borrow_mut().begin_probe(path) {
            let path = path.to_owned();
            cx.spawn(async move |this, cx| {
                let reading = path.clone();
                let aspect = cx
                    .background_executor()
                    .spawn(async move { super::key_art::probe(&reading) })
                    .await;
                let _ = this.update(cx, |cubby, cx| {
                    cubby.art.borrow_mut().set_aspect(path, aspect);
                    cx.notify();
                });
            })
            .detach();
        }
        None
    }

    /// The key art at `path`, read; `None` until it has been (reading it
    /// starts in the background, and the window redraws when it's done), or
    /// if it can't be.
    pub(super) fn art(
        &self,
        path: &std::path::Path,
        cx: &mut Context<'_, Cubby>,
    ) -> Option<std::rc::Rc<super::key_art::Art>> {
        // Its colours are washed for the palette in use; a change of palette
        // reads it again.
        let light = cx.global::<Theme>().light;
        let scale = self.scale.get();
        if let Some(known) = self.art.borrow_mut().get(path, light, scale) {
            return known;
        }
        self.art
            .borrow_mut()
            .insert(path.to_owned(), light, scale, None);
        let path = path.to_owned();
        let known = super::key_art::known_colours(&path, light, cx);
        cx.spawn(async move |this, cx| {
            // Its card's colours first, so its page opens in them; the
            // picture takes far longer.
            if let Some(colours) = known {
                let tinted = cx
                    .background_executor()
                    .spawn(async move { super::key_art::Art::tinted(colours, light) })
                    .await;
                let _ = this.update(cx, |cubby, cx| {
                    let tinted = Some(std::rc::Rc::new(tinted));
                    cubby
                        .art
                        .borrow_mut()
                        .insert(path.clone(), light, scale, tinted);
                    cx.notify();
                });
            }
            let reading = path.clone();
            let art = cx
                .background_executor()
                .spawn(async move { super::key_art::Art::read(&reading, light, scale) })
                .await;
            let _ = this.update(cx, |cubby, cx| {
                cubby
                    .art
                    .borrow_mut()
                    .insert(path, light, scale, art.map(std::rc::Rc::new));
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Shows what a pressed notification is about, and comes forward:
    /// with the desktop's token, which it honours, else asking.
    fn show(
        &mut self,
        what: cubby_proto::Shown,
        token: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        match what {
            cubby_proto::Shown::Game(game) => self.open_game(game, cx),
            cubby_proto::Shown::Downloads => self.choose_place(Place::Downloads, cx),
        }
        match token {
            Some(token) => window.activate_window_with_token(token),
            None => window.activate_window(),
        }
    }

    pub(super) fn open_game(&mut self, game: GameId, cx: &mut Context<'_, Cubby>) {
        self.navigate(cx, |cubby, cx| {
            cubby
                .store
                .update(cx, |store, cx| store.open_page(game.clone(), cx));
            cubby.game = Some(game);
            cubby.tab = GameTab::Overview;
        });
        // Its art's shape is read now, off the UI thread, so the art card
        // has its height by the time the page shows.
        let path = self.game.as_ref().and_then(|id| {
            let game = self.store.read(cx).game(id)?;
            game.art.hero.clone().or_else(|| game.art.cover.clone())
        });
        if let Some(path) = path {
            self.art_aspect(&path, cx);
        }
    }

    /// Gives the keyboard to the window itself, no control of it, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn refocus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    /// Asks before uninstalling `game`, offering to remove its data too, once
    /// the service says how much there is (option UA).
    fn ask_to_uninstall(&mut self, game: GameId, cx: &mut Context<'_, Cubby>) {
        let Some(found) = self.store.read(cx).game(&game).cloned() else {
            return;
        };
        let size = found
            .install
            .installation()
            .map(|installation| installation.size)
            .filter(|size| size.0 > 0);
        let body = match size {
            Some(size) => {
                format!("Removes its {size} of game files. Cloud saves stay in the cloud.")
            }
            None => "Removes its game files. Cloud saves stay in the cloud.".to_owned(),
        };
        let windows = found
            .install
            .installation()
            .is_some_and(|installation| installation.platform == cubby_core::Platform::Windows);
        self.ask(
            super::confirm::Confirming {
                title: format!("Uninstall {}?", found.title).into(),
                body: body.into(),
                label: "Uninstall",
                action: super::confirm::ConfirmAction::Uninstall(game.clone()),
                choice: None,
                second: None,
            },
            cx,
        );
        // The tick box shows once the service says there's data to remove.
        let reply = self.store.update(cx, |store, cx| {
            store.request(Request::GameData(game.clone()), cx)
        });
        cx.spawn(async move |this, cx| {
            let Ok(cubby_proto::Response::GameData(bytes)) = reply.await else {
                return;
            };
            if bytes.0 == 0 {
                return;
            }
            let _ = this.update(cx, |cubby, cx| {
                let Some(confirming) = cubby.confirming.as_mut().filter(|confirming| {
                    confirming.action == super::confirm::ConfirmAction::Uninstall(game.clone())
                }) else {
                    return;
                };
                confirming.choice = Some(super::confirm::Choice {
                    label: if windows {
                        "Also remove its Windows files and shader cache".into()
                    } else {
                        "Also remove its shader cache".into()
                    },
                    detail: format!("{bytes} more. Saves kept only there are lost.").into(),
                    on: false,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Carries out a menu's choice.
    pub(super) fn menu_chosen(
        &mut self,
        choice: super::menu::MenuAction,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        use super::menu::MenuAction;
        let game = self.game.clone();
        match choice {
            MenuAction::Sort(sort) => {
                self.sort = sort;
                super::remembered::keep_sort(sort);
            }
            MenuAction::DefaultProton(build) => {
                self.change_preferences(cx, |p| p.new_games.proton = build)
            }
            MenuAction::SpeedLimit(limit) => self.change_preferences(cx, |p| p.speed_limit = limit),
            MenuAction::Proton(build) => {
                let Some(game) = game else { return };
                let Some(mut settings) = self.store.read(cx).settings(&game).cloned() else {
                    return;
                };
                settings.runner = cubby_core::Runner::Proton { build };
                self.store
                    .update(cx, |store, cx| store.set_settings(game, settings, cx));
            }
            MenuAction::GameUpdates(choice) => {
                let Some(game) = game else { return };
                let Some(mut settings) = self.store.read(cx).settings(&game).cloned() else {
                    return;
                };
                settings.updates = choice;
                self.store
                    .update(cx, |store, cx| store.set_settings(game, settings, cx));
            }
            // The build installed now: a launch never updates (the update
            // waits, as one queued waits while the game is played).
            MenuAction::PlayWithoutUpdating => {
                let Some(game) = game else { return };
                self.launch_game(game, false, cx);
            }
            MenuAction::Uninstall => {
                let Some(game) = game else { return };
                self.ask_to_uninstall(game, cx);
            }
            MenuAction::Verify | MenuAction::Forget => {
                let Some(game) = game else { return };
                let request = match choice {
                    MenuAction::Verify => Request::Verify(game),
                    _ => Request::Forget(game),
                };
                self.store.update(cx, |store, cx| store.send(request, cx));
            }
            MenuAction::Branch(branch) => {
                let Some(game) = game else { return };
                self.store
                    .update(cx, |store, cx| store.choose_branch(&game, &branch, cx));
            }
            MenuAction::Move => {
                let Some(game) = game.and_then(|id| self.store.read(cx).game(&id).cloned()) else {
                    return;
                };
                self.open_move(&game, cx);
            }
            MenuAction::Language(language) => {
                let Some(game) = game else { return };
                self.store
                    .update(cx, |store, cx| store.choose_language(&game, &language, cx));
            }
            MenuAction::BetaCode => {
                let Some(game) = game else { return };
                self.open_beta_code(game, window, cx);
            }
            MenuAction::Status(status) => {
                self.store
                    .update(cx, |store, cx| store.set_status(status, cx));
            }
            MenuAction::AddToAppGrid | MenuAction::RemoveFromAppGrid => {
                let Some(game) = game else { return };
                let add = choice == MenuAction::AddToAppGrid;
                self.store
                    .update(cx, |store, cx| store.app_grid(game, add, cx));
            }
            MenuAction::ShowFiles => {
                let folder = game
                    .and_then(|id| self.store.read(cx).game(&id).cloned())
                    .and_then(|game| game.install.installation().map(|i| i.path.clone()));
                if let Some(folder) = folder {
                    // The desktop's file manager, through Skaera.
                    cx.open_with_system(&folder);
                }
            }
        }
        cx.notify();
    }

    /// Changes the preferences with `change` and sends them to the service.
    pub(super) fn change_preferences(
        &mut self,
        cx: &mut Context<'_, Cubby>,
        change: impl FnOnce(&mut cubby_core::Preferences),
    ) {
        let Some(mut preferences) = self.store.read(cx).preferences().cloned() else {
            return;
        };
        change(&mut preferences);
        self.store
            .update(cx, |store, cx| store.set_preferences(preferences, cx));
    }

    pub(super) fn choose_tab(&mut self, tab: GameTab, cx: &mut Context<'_, Cubby>) {
        self.tab = tab;
        // What add-ons the game has, and their sizes, fresh.
        if tab == GameTab::AddOns
            && let Some(game) = self.game.clone()
        {
            self.store
                .update(cx, |store, cx| store.prepare_install(game, cx));
        }
        // Where its saves are on this computer, fresh: the game may have
        // saved since.
        if tab == GameTab::Saves
            && let Some(game) = self.game.clone()
        {
            self.store
                .update(cx, |store, cx| store.refresh_local_saves(game, cx));
        }
        cx.notify();
    }

    /// Saves the launch options once typing has paused for half a second.
    fn save_arguments_soon(&mut self, cx: &mut Context<'_, Cubby>) {
        self.arguments_edits += 1;
        let edits = self.arguments_edits;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |cubby, cx| {
                if cubby.arguments_edits == edits {
                    cubby.save_arguments(cx);
                }
            });
        })
        .detach();
    }

    /// Sends what's in the launch options field to the service, if it
    /// differs from what's saved for its game.
    pub(super) fn save_arguments(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some(game) = self.arguments_for.borrow().clone() else {
            return;
        };
        let Some(mut settings) = self.store.read(cx).settings(&game).cloned() else {
            return;
        };
        let typed = super::format::split_arguments(self.arguments.read(cx).text());
        if typed == settings.arguments {
            return;
        }
        settings.arguments = typed;
        self.store
            .update(cx, |store, cx| store.set_settings(game, settings, cx));
    }

    /// The game page's main action: start the open game, or install it if
    /// it isn't installed, into the folder chosen in Settings. A refusal
    /// shows as a notice.
    pub(super) fn play(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some(game) = self
            .game
            .as_ref()
            .and_then(|id| self.store.read(cx).game(id).cloned())
        else {
            return;
        };
        // Not installed: the install dialog asks where it goes.
        match game.install {
            InstallState::Installed(_) => self.launch_game(game.id, false, cx),
            InstallState::NotInstalled => self.open_install(&game, cx),
        }
    }

    /// Starts `game` (`without_saves`: though its cloud saves can't be
    /// brought down). If they can't, asks: try again, play anyway from the
    /// saves here, or leave it (option SA).
    pub(super) fn launch_game(
        &mut self,
        game: GameId,
        without_saves: bool,
        cx: &mut Context<'_, Cubby>,
    ) {
        let request = if without_saves {
            Request::LaunchWithoutSaves(game.clone())
        } else {
            Request::Launch(game.clone())
        };
        let reply = self
            .store
            .update(cx, |store, cx| store.request(request, cx));
        cx.spawn(async move |this, cx| {
            let err = match reply.await {
                Ok(_) => return,
                Err(crate::client::RequestError::Refused(err))
                    if err.kind == cubby_proto::ErrorKind::SavesUnavailable =>
                {
                    err
                }
                // Stopped by the player while it got ready: nothing to say.
                Err(crate::client::RequestError::Refused(err))
                    if err.kind == cubby_proto::ErrorKind::Cancelled =>
                {
                    return;
                }
                Err(other) => {
                    let _ = this.update(cx, |cubby, cx| {
                        cubby.show_notice(other.to_string().into(), cx)
                    });
                    return;
                }
            };
            let _ = this.update(cx, |cubby, cx| {
                cubby.confirming = Some(super::confirm::Confirming {
                    title: "Couldn’t get your cloud save".into(),
                    body: format!(
                        "{}. Playing now starts from the save on this computer, \
                             which may be older; Steam may ask which to keep afterwards.",
                        err.message
                    )
                    .into(),
                    label: "Try again",
                    action: super::confirm::ConfirmAction::Launch(game.clone()),
                    choice: None,
                    second: Some((
                        "Play anyway",
                        super::confirm::ConfirmAction::LaunchWithoutSaves(game.clone()),
                    )),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether a dialog, a menu or the account card is open over the page:
    /// the page behind it then takes no keys.
    pub(super) fn something_open(&self) -> bool {
        self.adding.is_some()
            || self.installing.is_some()
            || self.beta_code.is_some()
            || self.confirming.is_some()
            || self.restoring.is_some()
            || self.password_sign_in.is_some()
            || self.menu.is_some()
            || self.account_open
            || self.about.is_some()
            || self.shortcuts.is_some()
            || self.settings.is_some()
    }

    /// Whether the window's shortcuts are the page's: nothing is open over
    /// it, nor a button's own menu.
    fn keys_reach_page(&self, window: &Window) -> bool {
        let in_menu = window
            .context_stack()
            .iter()
            .any(|context| context.contains(skaera::widgets::menu::MENU_CONTEXT));
        !self.something_open() && !in_menu
    }

    /// A key nothing else took: Escape and Backspace
    /// go back a step. Typing over the library starts a search with what's
    /// typed, as GNOME's apps do.
    fn key_down(
        &mut self,
        event: &skaera::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        // What's open takes its own keys, Escape among them.
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if !self.keys_reach_page(window) {
            return;
        }
        let in_field = window
            .context_stack()
            .iter()
            .any(|context| context.contains(skaera::widgets::text_input::TEXT_INPUT_CONTEXT));
        let on_page = self.game.is_some() || self.profile.is_some();
        match key {
            // Escape and Backspace leave a game's page, or a profile, as its
            // Back does (a controller's B button will send the same), unless
            // the caret is in a field: those keys are the field's.
            "escape" | "backspace" if !modifiers.modified() && !in_field && on_page => {
                if self.profile.is_some() {
                    self.go_back(cx);
                } else {
                    self.close_game(cx);
                }
            }
            "escape" if !modifiers.modified() && self.searching() => self.close_search(window, cx),
            // From a conversation, and on a narrow window up to the sidebar.
            "escape" if !modifiers.modified() && !in_field && self.chat_shown() => {
                self.close_chat(window, cx)
            }
            "escape" if !modifiers.modified() && !in_field && self.collapsed() => {
                self.page_back(cx)
            }
            // From the search to the first game found.
            "down"
                if !modifiers.modified()
                    && self.search.read(cx).focus_handle(cx).is_focused(window) =>
            {
                self.focus_page(window, cx)
            }
            _ => {
                // Typing goes to search unless the caret is in a field already
                // (`search::typed` checks the "TextInput" key context).
                if on_page || self.place.is_page() {
                    return;
                }
                let Some(text) = search::typed(event, window) else {
                    return;
                };
                self.open_search(window, cx);
                self.search
                    .update(cx, |search, cx| search.set_text(text, cx));
            }
        }
        cx.stop_propagation();
    }

    /// Whether a conversation shows, on the Friends page.
    fn chat_shown(&self) -> bool {
        self.place == Place::Friends && self.chat.is_some()
    }

    /// Whether the library is being searched: its field is open, or holds
    /// text.
    pub(crate) fn searching(&self) -> bool {
        self.search_open || !self.query.is_empty()
    }

    /// Empties and closes the search, bringing the filter pills back. From
    /// its field the keyboard goes back to what had it as the search opened;
    /// a cover found keeps it.
    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        self.leave_search(cx);
        let in_field = self.search.read(cx).focus_handle(cx).is_focused(window);
        let keep = if in_field {
            self.search_from.take()
        } else {
            window.focused(cx)
        };
        match keep {
            Some(stop) => self.focus_and_reveal(&stop, window),
            None => self.focus_page(window, cx),
        }
        if in_field {
            window.set_focus_visible(self.search_from_lit);
        }
    }

    /// Empties and closes the search, as on going to another place.
    pub(super) fn leave_search(&mut self, cx: &mut Context<'_, Cubby>) {
        self.search.update(cx, |search, cx| search.set_text("", cx));
        // Now, not once its change is told of: what's shown next is drawn
        // without it.
        self.query.clear();
        self.search_open = false;
        cx.notify();
    }

    /// Opens the library's search and puts the caret in it (Ctrl+F, or the
    /// search icon), leaving a game, a profile or a place without games.
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        let search = self.search.read(cx).focus_handle(cx);
        self.sidebar_shown = false;
        if self.place.is_page() {
            self.choose_place(Place::All, cx);
        } else {
            self.profile = None;
            self.profile_game = None;
            self.profile_forward.clear();
            if self.game.is_some() {
                self.close_game(cx);
            }
        }
        if !search.is_focused(window) {
            self.search_from = window.focused(cx).filter(|focus| *focus != self.focus);
            self.search_from_lit = window.focus_was_visible();
        }
        self.search_open = true;
        window.focus(&search);
        self.search.update(cx, |search, cx| search.select_all(cx));
        cx.notify();
    }

    /// Shows `why` at the foot of the window for a few seconds.
    pub(super) fn show_notice(&mut self, why: SharedString, cx: &mut Context<'_, Cubby>) {
        self.toasts
            .update(cx, |toasts, cx| toasts.push(Toast::new(why), cx));
    }
}

/// What's behind the window's content: its palette as drawn, and a game's
/// art.
pub(super) struct Backdrop {
    /// The palette, blending into each new one.
    palette: Option<super::motion::ThemeFade>,
    /// The art last shown, by the file it's from, kept while it fades out.
    art: Option<(std::path::PathBuf, std::rc::Rc<super::key_art::Art>)>,
    /// How far the art is in: 0 gone, 1 there.
    shown: super::motion::Fade,
}

impl Default for Backdrop {
    fn default() -> Self {
        Backdrop {
            palette: None,
            art: None,
            shown: super::motion::Fade::new(super::motion::LOAD, 0.),
        }
    }
}

impl Render for Cubby {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) -> impl IntoElement {
        self.scale.set(window.scale_factor());
        let layout = Layout::of(breakpoints::available_width(window));
        self.layout.set(layout);
        let collapsed = layout.collapsed();
        // Side by side, nothing is pushed: narrowed again, the window shows
        // the page, as it opens.
        if !collapsed {
            self.sidebar_shown = false;
        }
        // The focus ring goes round whatever has the keyboard focus: Cubby's
        // controls are plain Tab stops.
        self.ring.begin();
        self.ring.follow_focus(true);
        self.sync_overlays(window, cx);
        self.follow_pages(window, cx);
        // A closed search keeps no caret, though its field is still fading.
        if !self.searching() && self.search.read(cx).focus_handle(cx).is_focused(window) {
            self.focus_page(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        // Over a service's shop, the window takes its colours.
        let shop_colour = self
            .place
            .shop()
            .filter(|_| self.on_shop_page())
            .and_then(|source| {
                let shop = self.store.read(cx).service(source)?.shop.clone()?;
                Some((shop.page_colour, shop.sidebar_colour))
            });
        let theme = match shop_colour {
            Some((bar, page)) => theme.shop(bar, page),
            None => theme,
        };
        // The window's colours blend into a shop's, or back, or into the
        // desktop's other palette, rather than change at once.
        let animate = super::motion::animate(cx);
        let palette = self
            .backdrop
            .palette
            .get_or_insert_with(|| super::motion::ThemeFade::new(theme.clone()));
        palette.head_for(&theme, animate);
        let (theme, blending) = palette.sample();
        let floating = chrome::floating(window);
        chrome::set_inset(floating, window);
        // A game that left the library closes its page.
        let game = self
            .game
            .as_ref()
            .and_then(|id| self.store.read(cx).game(id).cloned());
        let width = library::header_width(window);
        // A game page's art colour, behind the whole window; the sidebar
        // becomes a panel over it, its fills shades of it.
        // Not behind a profile opened from it: that page is the window's own.
        let ambient_path = game
            .as_ref()
            .filter(|_| self.profile.is_none())
            .and_then(|game| game.art.hero.clone().or_else(|| game.art.cover.clone()));
        // The art fades in over the window's own colour once it's read, and
        // out again after the page; kept meanwhile, so it has something to
        // fade.
        let ambient = ambient_path.and_then(|path| Some((path.clone(), self.art(&path, cx)?)));
        let here = ambient.is_some();
        // A swipe takes the art with the page as far as it's gone, or brings
        // that of the game it goes to: the one a profile was opened from, or
        // one forward.
        let (uncovered, covered) = (self.swipe.uncovered(), self.swipe.covered());
        let gone = uncovered + covered;
        let under_art = (uncovered > 0. && self.profile.is_some() && self.profile_game.is_none())
            .then_some(game.as_ref())
            .flatten()
            .and_then(|game| game.art.hero.clone().or_else(|| game.art.cover.clone()))
            .and_then(|path| Some((path.clone(), self.art(&path, cx)?)));
        let over_art = (covered > 0. && !here)
            .then(|| {
                let path = self.drawn_over(|cubby| {
                    let game = cubby.game.as_ref().filter(|_| cubby.profile.is_none())?;
                    let game = cubby.store.read(cx).game(game)?;
                    game.art.hero.clone().or_else(|| game.art.cover.clone())
                })??;
                Some((path.clone(), self.art(&path, cx)?))
            })
            .flatten();
        let next_art = under_art.or(over_art);
        let swiped = match (here, next_art.is_some()) {
            _ if gone == 0. => None,
            (true, false) => Some(1. - gone),
            (false, true) => Some(gone),
            _ => None,
        };
        if let Some(art) = ambient.or(next_art) {
            self.backdrop.art = Some(art);
        }
        match swiped {
            Some(at) => self.backdrop.shown = super::motion::Fade::new(super::motion::LOAD, at),
            None => self
                .backdrop
                .shown
                .head_for(if here { 1. } else { 0. }, animate),
        }
        let (art_shown, fading) = self.backdrop.shown.sample();
        if !here && !fading && swiped.is_none() {
            self.backdrop.art = None;
        }
        if blending || fading {
            self.wants_frame.set(true);
        }
        // The surface's size: the window, less its shadow's margin when
        // floating; the art's colour is laid out over all of it.
        let surface_size = {
            let inset = px(if floating {
                crate::theme::size::RESIZE_INSET * 2.
            } else {
                0.
            });
            let viewport = window.viewport_size();
            skaera::size(viewport.width - inset, viewport.height - inset)
        };
        // Over the art, the sidebar's fills are shades of it, coming as the
        // art does.
        let sidebar_theme = theme.mix(&theme.over_art(), art_shown);
        let ambient = self.backdrop.art.clone();
        let (page_tag, page_depth, page) = self.page_on_top(width, window, &theme, cx);
        // The page a swipe back uncovers. A shop's isn't drawn until it's
        // gone to: its browser is asleep behind a game.
        let under = (uncovered > 0. && page_depth > 0)
            .then(|| {
                self.drawn_under(|cubby| {
                    (!cubby.on_shop_page()).then(|| cubby.page_on_top(width, window, &theme, cx))
                })
            })
            .flatten();
        // The page a swipe forward brings in.
        let over = (covered > 0.)
            .then(|| self.drawn_over(|cubby| cubby.page_on_top(width, window, &theme, cx)))
            .flatten();
        // A shop's page has its site's own sideways scrolling, and a
        // conversation goes back to the friends list, not the sidebar.
        let swipes = !self.on_shop_page();
        let to_sidebar = swipes
            && page_depth == 0
            && !(self.place == Place::Friends
                && self.chat.is_some()
                && self.friends_collapsed.get());
        let surface =
            div()
                .id("surface")
                .flex()
                .size_full()
                .text_color(theme.text)
                .font_family(theme.font.clone())
                .text_size(skaera::widgets::text::BODY.px())
                // Inter Medium is the base weight, as Jellyfiche's: Regular renders thin
                // light on dark. Muted secondary text is Regular, titles and
                // headings Semibold.
                .font_weight(skaera::FontWeight::MEDIUM)
                .relative()
                // The window's own colour, under everything: the pages are
                // clear, so a game's art can fade in and out behind them
                // without the window ever showing through.
                .bg(theme.main)
                // The art's colours behind the window, fading in as they
                // come; another game's fades in afresh over the window's
                // colour.
                .children(ambient.as_ref().map(|(key, art)| {
                    super::motion::layer(
                        super::motion::appear(
                            "ambient",
                            key,
                            game::ambient(art, surface_size, collapsed),
                        )
                        .seconds(super::motion::LOAD)
                        .changes_only(),
                    )
                    .opacity(art_shown)
                }))
                // Collapsed, no sidebar stands beside the page.
                .children(ambient.as_ref().filter(|_| !collapsed).map(|(key, art)| {
                    super::motion::layer(
                        super::motion::appear(
                            "ambient-panel",
                            key,
                            game::sidebar_panel(art, surface_size),
                        )
                        .seconds(super::motion::LOAD)
                        .changes_only(),
                    )
                    .opacity(art_shown)
                }))
                // The sidebar full height beside the page.
                .child({
                    let sidebar_colour = sidebar::sidebar_colour(&theme, art_shown);
                    NavigationSplitView::new("library-split")
                        .sidebar(sidebar::sidebar(self, &sidebar_theme, collapsed, cx))
                        // Collapsed, the sidebar is a page of its own and the
                        // place's page is pushed over it, Back in its header
                        // going back to it (`Cubby::show_sidebar`).
                        .collapsed(collapsed)
                        .show_content(!self.sidebar_shown)
                        .when(to_sidebar, |split| split.swipe(&self.sidebar_swipe))
                        .on_show_sidebar({
                            let cubby = cx.entity().downgrade();
                            move |window, cx| {
                                cubby
                                    .update(cx, |cubby, cx| {
                                        if cubby.keys_reach_page(window) {
                                            cubby.show_sidebar(cx)
                                        }
                                    })
                                    .ok();
                            }
                        })
                        .content(
                            NavigationPage::new("page", "Cubby")
                                .no_header()
                                // Clear, collapsed too: a game's art is
                                // behind the whole window.
                                .background(skaera::transparent_black())
                                .content(
                                    // A game's page and a profile are pushed over the
                                    // library, Back (and Alt+Left, and the mouse's
                                    // buttons) going back through where the window
                                    // has been. Cubby brings each page in rising
                                    // itself, and keeps Escape for search and menus.
                                    NavigationView::new("pages")
                                        .page(
                                            // Cubby's keys first: Escape leaves the
                                            // search before the views round it go up
                                            // to the sidebar.
                                            NavigationPage::new(page_tag, page_tag)
                                                .no_header()
                                                .content(
                                                    div()
                                                        .size_full()
                                                        .flex()
                                                        .on_key_down(cx.listener(Cubby::key_down))
                                                        .child(page),
                                                ),
                                        )
                                        .depth(page_depth)
                                        .transition(None)
                                        .pop_on_escape(false)
                                        .when(swipes, |pages| pages.swipe(&self.swipe))
                                        .forward_follows(true)
                                        .when_some(under, |pages, (tag, _, page)| {
                                            pages.under(
                                                NavigationPage::new(tag, tag)
                                                    .no_header()
                                                    .content(page),
                                            )
                                        })
                                        .when_some(over, |pages, (tag, _, page)| {
                                            pages.over(
                                                NavigationPage::new(tag, tag)
                                                    .no_header()
                                                    .content(page),
                                            )
                                        })
                                        .on_pop({
                                            let cubby = cx.entity().downgrade();
                                            move |window, cx| {
                                                cubby
                                                    .update(cx, |cubby, cx| {
                                                        if !cubby.keys_reach_page(window) {
                                                            return;
                                                        }
                                                        // As Back on the page.
                                                        if cubby.profile.is_none()
                                                            && cubby.game.is_some()
                                                        {
                                                            cubby.close_game(cx);
                                                        } else {
                                                            cubby.go_back(cx);
                                                        }
                                                    })
                                                    .ok();
                                            }
                                        })
                                        // On a shop's page, its site's own.
                                        .when(
                                            self.can_go_forward() || self.on_shop_page(),
                                            |pages| {
                                                let cubby = cx.entity().downgrade();
                                                pages.on_forward(move |window, cx| {
                                                    cubby
                                                        .update(cx, |cubby, cx| {
                                                            if cubby.keys_reach_page(window) {
                                                                cubby.go_forward(cx)
                                                            }
                                                        })
                                                        .ok();
                                                })
                                            },
                                        ),
                                ),
                        )
                        .sidebar_width(f32::from(crate::theme::size::SIDEBAR))
                        .sidebar_background(sidebar_colour)
                        .palette(&theme)
                })
                // Settings first, under every dialog it opens (signing in, a
                // question, Keyboard Shortcuts, About).
                .children(self.overlays.settings.shown().map(|(page, phase)| {
                    super::settings_page::dialog(self, *page, phase, window, &theme, cx)
                }))
                .children(self.overlays.adding.shown().map(|(adding, phase)| {
                    super::add_game::dialog(self, adding, phase, &theme, cx)
                }))
                .children(self.overlays.installing.shown().map(|(installing, phase)| {
                    super::install::dialog(self, installing, phase, window, &theme, cx)
                }))
                .children(self.overlays.beta_code.shown().map(|(prompt, phase)| {
                    super::beta_code::dialog(self, prompt, phase, &theme, cx)
                }))
                .children(self.overlays.confirming.shown().map(|(confirming, phase)| {
                    super::confirm::dialog(confirming, phase, &theme, cx)
                }))
                .children(
                    self.overlays.restoring.shown().map(|(restoring, phase)| {
                        super::restore::dialog(restoring, phase, &theme, cx)
                    }),
                )
                .children(
                    self.overlays
                        .password_sign_in
                        .shown()
                        .map(|(dialog, phase)| {
                            let name = self.store.read(cx).service_name(dialog.source);
                            super::password_sign_in::dialog(self, dialog, phase, &name, &theme, cx)
                        }),
                )
                .children(self.overlays.menu.shown().and_then(|(menu, phase)| {
                    super::menu::overlay(menu, phase.leaving, &theme, cx)
                }))
                .children(
                    self.overlays
                        .about
                        .shown()
                        .map(|(about, phase)| super::about::dialog(about, phase, &theme, cx)),
                )
                .children(
                    self.overlays
                        .shortcuts
                        .shown()
                        .map(|(_, phase)| super::shortcuts::dialog(phase, &theme, cx)),
                )
                // Over any dialog, which may be what it's about.
                .child(ToastOverlay::new(&self.toasts).palette(&theme))
                // Last, over everything.
                .child(self.ring.overlay(window.focus_visible(), animate));
        // Something drawn above is still moving: another frame.
        if self.wants_frame.take() {
            super::motion::next_frame(window);
        }
        // The window's key bindings sit on its outermost element, which holds
        // its focus, so they work wherever the caret is (or isn't).
        div()
            .size_full()
            .key_context("Cubby")
            .track_focus(&self.focus)
            // A program dropped anywhere on the window is added as a game.
            .on_drop(
                cx.listener(|cubby, paths: &skaera::ExternalPaths, window, cx| {
                    cubby.drop_files(paths.paths(), window, cx)
                }),
            )
            .on_action(cx.listener(|cubby, _: &HistoryBack, window, cx| {
                if cubby.keys_reach_page(window) {
                    cubby.go_back(cx)
                } else {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|cubby, _: &HistoryForward, window, cx| {
                if cubby.keys_reach_page(window) {
                    cubby.go_forward(cx)
                } else {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|cubby, _: &ToggleSearch, window, cx| {
                if !cubby.keys_reach_page(window) {
                    return;
                }
                // On the Friends page, Ctrl+F searches friends.
                if cubby.place == Place::Friends && cubby.profile.is_none() {
                    if cubby.friends_tab == super::friends::FriendsTab::Requests {
                        cubby.friends_tab = super::friends::FriendsTab::Friends;
                    }
                    let field = cubby.friend_search.clone();
                    window.focus(&field.read(cx).focus_handle(cx));
                    field.update(cx, |field, cx| field.select_all(cx));
                    cx.notify();
                    return;
                }
                // Ctrl+F closes search only from inside it; anywhere else it
                // brings the caret to it, open or not.
                let in_search = search::find_closes(&cubby.search, window, cx);
                if in_search && !cubby.place.is_page() && cubby.game.is_none() {
                    cubby.close_search(window, cx)
                } else {
                    cubby.open_search(window, cx)
                }
            }))
            .on_action(cx.listener(|_, _: &CloseWindow, window, _| window.remove_window()))
            .on_action(cx.listener(|cubby, _: &ShowShortcuts, window, cx| {
                if cubby.keys_reach_page(window) {
                    cubby.open_shortcuts(cx)
                }
            }))
            .on_action(cx.listener(|cubby, _: &ShowSettings, window, cx| {
                if cubby.keys_reach_page(window) {
                    cubby.open_settings(super::settings_page::SettingsPage::General, cx)
                }
            }))
            .on_key_down(cx.listener(Cubby::key_down))
            // The mouse's back and forward buttons move through where the
            // window has been.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|cubby, _, _, cx| cubby.go_back(cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|cubby, _, _, cx| cubby.go_forward(cx)),
            )
            .child(chrome::frame(
                chrome::surface(surface, floating, &theme),
                floating,
                &theme,
            ))
    }
}

/// Each overlay as drawn: what it last was, kept while it fades out after
/// its state (`Cubby::adding`, `Cubby::confirming` and the rest) closes.
struct Overlays {
    adding: Presence<super::add_game::AddGame>,
    installing: Presence<super::install::Installing>,
    beta_code: Presence<super::beta_code::PromptFor>,
    confirming: Presence<super::confirm::Confirming>,
    restoring: Presence<super::restore::Restoring>,
    password_sign_in: Presence<super::password_sign_in::PasswordSignIn>,
    menu: Presence<super::menu::OpenMenu>,
    about: Presence<super::about::About>,
    shortcuts: Presence<()>,
    settings: Presence<super::settings_page::SettingsPage>,
}

impl Overlays {
    fn new() -> Self {
        Overlays {
            adding: Presence::new(),
            installing: Presence::new(),
            beta_code: Presence::new(),
            confirming: Presence::new(),
            restoring: Presence::new(),
            password_sign_in: Presence::new(),
            menu: Presence::new(),
            about: Presence::new(),
            shortcuts: Presence::new(),
            settings: Presence::new(),
        }
    }
}

impl Cubby {
    /// Takes each overlay's state as it is now, before drawing: one that
    /// opened fades in, one that closed fades out from what it was. A
    /// clone of each open one's small state, once a frame while drawn.
    fn sync_overlays(&mut self, window: &Window, cx: &skaera::App) {
        let animate = super::motion::animate(cx);
        let overlays = &mut self.overlays;
        overlays.adding.sync(self.adding.as_ref(), animate);
        overlays.installing.sync(self.installing.as_ref(), animate);
        overlays.beta_code.sync(self.beta_code.as_ref(), animate);
        overlays.confirming.sync(self.confirming.as_ref(), animate);
        overlays.restoring.sync(self.restoring.as_ref(), animate);
        overlays
            .password_sign_in
            .sync(self.password_sign_in.as_ref(), animate);
        overlays.menu.sync(self.menu.as_ref(), animate);
        overlays.about.sync(self.about.as_ref(), animate);
        overlays.shortcuts.sync(self.shortcuts.as_ref(), animate);
        overlays.settings.sync(self.settings.as_ref(), animate);
        // The menu is drawn by its phase alone.
        if overlays.menu.moving() {
            super::motion::next_frame(window);
        }
    }
}

skaera::actions!(
    cubby,
    [
        HistoryBack,
        HistoryForward,
        ToggleSearch,
        CloseWindow,
        ShowShortcuts,
        ShowSettings
    ]
);

/// Binds the window's own keys. Call once at startup. Ctrl+F opens search,
/// or closes it when open; Ctrl+W and Ctrl+Q close the window (the service
/// keeps downloads going); Ctrl+? shows the keyboard shortcuts, as GNOME's
/// apps do. The shortcuts dialog lists them (`shortcuts::sections`).
pub(crate) fn bind_keys(cx: &mut skaera::App) {
    cx.bind_keys([
        skaera::KeyBinding::new("alt-left", HistoryBack, Some("Cubby")),
        skaera::KeyBinding::new("alt-right", HistoryForward, Some("Cubby")),
        skaera::KeyBinding::new("ctrl-f", ToggleSearch, Some("Cubby")),
        skaera::KeyBinding::new("ctrl-w", CloseWindow, Some("Cubby")),
        skaera::KeyBinding::new("ctrl-q", CloseWindow, Some("Cubby")),
        skaera::KeyBinding::new("ctrl-?", ShowShortcuts, Some("Cubby")),
        // "?" is Shift+/ on most layouts, and may come as that.
        skaera::KeyBinding::new("ctrl-shift-/", ShowShortcuts, Some("Cubby")),
        // Settings, as GNOME's apps open their preferences.
        skaera::KeyBinding::new("ctrl-,", ShowSettings, Some("Cubby")),
    ]);
}

/// How long a notice stays.
const NOTICE_SECONDS: Duration = Duration::from_secs(6);
