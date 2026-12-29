//! The window at a phone's width, 360 by 720 points, as GNOME's mobile
//! guidelines take a phone: each view lays out to fit, nothing runs off
//! the side or is cut short, and the sidebar and pages move as pages.

use super::*;
use skaera::{Bounds, Pixels, px, size};

/// A phone's screen, in points: the smallest the window may be.
const WIDTH: f32 = 360.;
const HEIGHT: f32 = 720.;

/// Opens the window with `games`, at a phone's size: given room for its
/// shadow on each side as well when it floats.
fn open_phone(
    cx: &mut TestAppContext,
    games: Vec<Game>,
    jobs: Vec<Job>,
) -> (Entity<Cubby>, &mut VisualTestContext) {
    let (cubby, window) = open_with_jobs(cx, games, jobs);
    let inset = 2. * inset(window);
    window.simulate_resize(size(px(WIDTH + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    (cubby, window)
}

/// The shadow's margin round a floating window, else nothing.
fn inset(window: &mut VisualTestContext) -> f32 {
    window.update(|window, _| {
        if skaera::widgets::window::floating(window) {
            crate::theme::size::RESIZE_INSET
        } else {
            0.
        }
    })
}

/// The surface's bounds: the window less its shadow.
fn surface(window: &mut VisualTestContext) -> Bounds<Pixels> {
    let inset = inset(window);
    Bounds {
        origin: skaera::point(px(inset), px(inset)),
        size: size(px(WIDTH), px(HEIGHT)),
    }
}

/// Every control a screen reader can reach (buttons, tabs, fields, rows,
/// links) whose box leaves the surface at the side, or is squeezed to
/// nothing: what a phone would cut off. Each is its role, name and box.
fn clipped(window: &mut VisualTestContext) -> Vec<String> {
    use skaera::Role;
    let scale = window.update(|window, _| window.scale_factor()) as f64;
    let surface = surface(window);
    let (left, right) = (
        f64::from(f32::from(surface.left())),
        f64::from(f32::from(surface.right())),
    );
    window
        .a11y_tree()
        .into_iter()
        .filter(|node| {
            matches!(
                node.role(),
                Role::Button
                    | Role::Tab
                    | Role::TextInput
                    | Role::SearchInput
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::Switch
                    | Role::Link
                    | Role::ListItem
                    | Role::MenuItem
                    | Role::ComboBox
            )
        })
        .filter_map(|node| {
            let rect = node.bounds()?;
            let (x0, x1) = (rect.x0 / scale, rect.x1 / scale);
            let width = x1 - x0;
            let out = x0 < left - 0.5 || x1 > right + 0.5 || width < 8.;
            out.then(|| {
                format!(
                    "{:?} {:?}: {:.0} to {:.0}",
                    node.role(),
                    node.label().unwrap_or_default(),
                    x0 - left,
                    x1 - left
                )
            })
        })
        .collect()
}

/// Asserts nothing is cut off, saying what is.
fn assert_fits(window: &mut VisualTestContext, view: &str) {
    let clipped = clipped(window);
    assert!(
        clipped.is_empty(),
        "on {view}, cut off at 360: {clipped:#?}"
    );
}

/// Goes to a place on a phone: Back to the sidebar, then its row.
fn go(window: &mut VisualTestContext, place: &'static str) {
    if window.debug_bounds(place).is_none() {
        click(window, "page-back");
    }
    click(window, place);
}

/// The bounds of `selector`, which must be on screen.
fn at(window: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    window
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} isn’t on screen"))
}

/// Whether `selector` is on screen, whole or in part.
fn on_screen(window: &mut VisualTestContext, selector: &'static str) -> bool {
    let surface = surface(window);
    window
        .debug_bounds(selector)
        .is_some_and(|bounds| bounds.intersects(&surface))
}

fn with_friends(cubby: &Entity<Cubby>, window: &mut VisualTestContext) {
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![
                        friend("w", "Wren", Some(120)),
                        friend("o", "Ossian Featherstonehaugh-Wolfe", None),
                    ],
                    incoming: vec![friend("f", "Fen", None)],
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
}

/// The library opens on its page, the sidebar a page of its own behind it:
/// Back shows it, full width, and a place pushes its page again.
#[skaera::test]
fn the_sidebar_is_a_page_and_places_push_over_it(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    assert!(
        !on_screen(window, "place-All games"),
        "no sidebar beside the page"
    );
    assert!(on_screen(window, tile("alpha")));
    assert_fits(window, "the library");
    click(window, "page-back");
    assert!(!on_screen(window, tile("alpha")));
    let row = at(window, "place-All games");
    assert!(
        row.size.width > px(WIDTH - 40.),
        "the sidebar fills the window: {row:?}"
    );
    assert_fits(window, "the sidebar");
    click(window, "place-Local");
    assert!(!on_screen(window, "place-All games"));
    assert_eq!(shown(window), ["charlie"]);
    // Alt+Left from a place's page goes up to the sidebar too.
    window.simulate_keystrokes("alt-left");
    window.run_until_parked();
    assert!(on_screen(window, "place-All games"));
}

/// Two covers across a phone, smaller, inside the page's padding:
/// installed first (alpha, charlie), then bravo.
#[skaera::test]
fn the_library_grid_fits_two_covers_across(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    let surface = surface(window);
    let (alpha, charlie, bravo) = (
        at(window, tile("alpha")),
        at(window, tile("charlie")),
        at(window, tile("bravo")),
    );
    assert_eq!(alpha.top(), charlie.top(), "two across");
    assert!(bravo.top() > alpha.top(), "the third on the next row");
    assert!(alpha.left() > surface.left() && charlie.right() < surface.right());
    // Search and Sort still work.
    click(window, "search");
    window.simulate_input("char");
    window.run_until_parked();
    assert_eq!(shown(window), ["charlie"]);
    assert_fits(window, "the library’s search");
}

/// A game's page is one column (option K): its cover beside its title,
/// Play under them, then the tab's content; the tabs along the foot.
#[skaera::test]
fn a_games_page_stacks_and_its_tabs_go_to_the_foot(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    click(window, tile("alpha"));
    let surface = surface(window);
    let (cover, title, play) = (
        at(window, "cover"),
        at(window, "game-title"),
        at(window, "main-action"),
    );
    assert!(cover.bottom() <= play.top(), "the cover over Play");
    assert!(title.left() >= cover.right(), "the title beside the cover");
    assert!(cover.left() >= surface.left() && title.right() <= surface.right());
    let overview = at(window, "tab-Overview");
    assert!(
        overview.bottom() > surface.bottom() - px(80.),
        "the tabs along the foot: {overview:?}"
    );
    assert_fits(window, "a game’s page");
    click(window, "tab-Settings");
    assert_fits(window, "a game’s settings");
    click(window, "tab-Saves");
    assert_fits(window, "a game’s saves");
    // Back to the library, then up to the sidebar.
    click(window, "back");
    assert!(window.debug_bounds("game-page").is_none());
    assert!(on_screen(window, tile("alpha")));
}

/// Update fits where Play was on a phone, with its menu; so does the
/// update's progress with Pause.
#[skaera::test]
fn an_update_fits_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, vec![with_update("alpha")], Vec::new());
    click(window, tile("alpha"));
    let (cover, update) = (at(window, "cover"), at(window, "main-action"));
    assert!(cover.bottom() <= update.top(), "the cover over Update");
    assert_fits(window, "a game’s page with an update");
    click(window, "more");
    assert_fits(window, "its More menu");
}

#[skaera::test]
fn an_update_under_way_fits_a_phone(cx: &mut TestAppContext) {
    let downloading = JobState::Running(Progress {
        phase: ProgressPhase::Downloading,
        done: ByteCount(420),
        total: ByteCount(1000),
        network_per_second: ByteCount(12_300_000),
    });
    let (_, window) = open_phone(
        cx,
        vec![with_update("alpha")],
        vec![alpha_updating(downloading)],
    );
    click(window, tile("alpha"));
    assert!(window.debug_bounds("job-progress").is_some());
    assert!(window.debug_bounds("pause-job").is_some());
    assert_fits(window, "a game’s page while it updates");
}

/// Friends: the list is a page, a conversation pushed over it, Back going
/// back to the list.
#[skaera::test]
fn friends_list_then_chat_as_pages(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    with_friends(&cubby, window);
    go(window, "place-Friends");
    click(window, "friends-tab-Friends");
    assert!(on_screen(window, "friend-w"));
    assert_fits(window, "the friends list");
    click(window, "friend-w");
    assert_eq!(
        cubby.update(window, |cubby, _| cubby.chat_open()),
        Some(cubby_proto::Chat::Friend(epic("w")))
    );
    assert!(!on_screen(window, "friend-w"), "the chat replaces the list");
    assert!(on_screen(window, "chat-field"));
    assert_fits(window, "a conversation");
    click(window, "page-back");
    assert_eq!(cubby.update(window, |cubby, _| cubby.chat_open()), None);
    assert!(on_screen(window, "friend-w"));
    click(window, "friends-tab-Requests");
    assert_fits(window, "friend requests");
    // Up again, to the sidebar.
    click(window, "page-back");
    assert!(on_screen(window, "place-Friends"));
}

#[skaera::test]
fn downloads_fit_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), super::sample_jobs());
    go(window, "place-Downloads");
    assert_fits(window, "Downloads");
}

/// Settings' pages fit, their tabs along the foot.
#[skaera::test]
fn settings_fit_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    open_settings(window);
    let general = at(window, "settings-general");
    assert!(general.bottom() > surface(window).bottom() - px(80.));
    assert_fits(window, "Settings");
    click(window, "settings-compatibility");
    assert_fits(window, "Compatibility");
}

/// Dialogs rise from the foot as sheets across the window.
#[skaera::test]
fn dialogs_are_sheets_on_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    click(window, "add-game");
    let surface = surface(window);
    let dialog = at(window, "add-game-dialog");
    assert!(
        dialog.size.width >= surface.size.width - px(1.),
        "{dialog:?}"
    );
    assert!(dialog.bottom() >= surface.bottom() - px(1.), "{dialog:?}");
    assert_fits(window, "Add game");
}

/// A profile, from a conversation, fits; a game on it too; Back goes
/// back through them.
#[skaera::test]
fn a_profile_fits_a_phone(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    with_friends(&cubby, window);
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_profile_for_test(
                epic("w"),
                cubby_proto::FriendProfile {
                    picture: None,
                    games: Some(vec![cubby_proto::FriendGame {
                        title: "Alpha".into(),
                        achievement_set: "alpha-ns".into(),
                        game: Some(alpha.clone()),
                        unlocked: 31,
                        total: 50,
                        yours: Some(12),
                    }]),
                },
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    go(window, "place-Friends");
    click(window, "friends-tab-Friends");
    click(window, "friend-w");
    click(window, "chat-profile");
    assert!(on_screen(window, "profile-page"));
    assert_fits(window, "a profile");
    click(window, "profile-game-alpha-ns");
    assert!(on_screen(window, "profile-game"));
    assert_fits(window, "a game on a profile");
    click(window, "profile-back");
    click(window, "profile-back");
    assert!(window.debug_bounds("profile-page").is_none());
}

/// The wishlist fits.
#[skaera::test]
fn the_wishlist_fits_a_phone(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    let wished = |key: &str, discount: u32| cubby_proto::Wished {
        game: GameId::new(Source::Epic, key).unwrap(),
        title: key.to_owned(),
        added: cubby_core::UnixTime(1_700_000_000),
        price: Some("£7.99".into()),
        was: (discount > 0).then(|| "£19.99".into()),
        discount,
        sale_ends: (discount > 0).then_some(cubby_core::UnixTime(1_800_000_000)),
        picture: None,
        store_page: format!("https://example.com/{key}"),
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_wishlist_for_test(Source::Epic, vec![wished("calm", 0), wished("deal", 60)]);
            cx.notify();
        })
    });
    window.run_until_parked();
    go(window, "place-Wishlist");
    assert!(on_screen(window, "wished-deal"));
    assert_fits(window, "the wishlist");
}

/// A swipe goes back a page at a time: from a game to its place, and from
/// that to the sidebar.
#[skaera::test]
fn swipes_go_back_to_the_sidebar(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    click(window, tile("alpha"));
    let middle = surface(window).center();
    fingers(window, middle, &[(60., 0.); 4]);
    assert!(!on_screen(window, "place-All games"), "one page at a time");
    lift(window, middle);
    assert!(window.debug_bounds("game-page").is_none());
    assert!(on_screen(window, tile("alpha")));
    fingers(window, middle, &[(60., 0.); 4]);
    assert!(on_screen(window, "place-All games"), "uncovered");
    lift(window, middle);
    assert!(on_screen(window, "place-All games"));
    assert!(!on_screen(window, tile("alpha")));
    assert_fits(window, "the sidebar");
}

/// Wider than a phone but too narrow for the sidebar beside the page: one
/// at a time still, as on a phone; from 600 points, side by side.
#[skaera::test]
fn the_sidebar_comes_back_beside_the_page_when_there_is_room(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    let inset = 2. * inset(window);
    window.simulate_resize(size(px(520. + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    assert!(!on_screen(window, "place-All games"));
    assert!(on_screen(window, "page-back"));
    window.simulate_resize(size(px(900. + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    assert!(on_screen(window, "place-All games"));
    assert!(on_screen(window, tile("alpha")));
    assert!(
        window.debug_bounds("page-back").is_none(),
        "no Back beside the sidebar"
    );
}

/// The store's page: one Back, the store's pages first, then the sidebar;
/// its header fits beside the web view.
#[skaera::test]
fn the_store_fits_a_phone(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut services = store.services().to_vec();
            services[0].shop = Some(cubby_proto::Shop {
                name: "Epic Games Store".into(),
                home: "https://store.example/".into(),
                hosts: vec!["store.example".into()],
                launcher_scheme: None,
                hidden: Vec::new(),
                handed_off: None,
                product_path: None,
                page_colour: 0x101014,
                sidebar_colour: None,
                sign_in_hours: None,
                sign_in_answer: None,
                sign_in_hosts: Vec::new(),
            });
            store.set_services_for_test(services);
            cx.notify();
        })
    });
    window.run_until_parked();
    go(window, "place-Epic Games Store");
    assert!(window.debug_bounds("store-back").is_none(), "one Back");
    assert!(on_screen(window, "store-reload"));
    assert_fits(window, "the store");
    click(window, "page-back");
    assert!(on_screen(window, "place-Epic Games Store"));
}

/// About and the keyboard shortcuts, from the main menu, are sheets that fit.
#[skaera::test]
fn about_and_shortcuts_fit_a_phone(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    // The main menu is in the sidebar's header: its page, on a phone.
    go(window, "main-menu");
    click(window, "main-menu-menu-menu-shortcuts");
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_some()));
    assert_fits(window, "the keyboard shortcuts");
    // A sheet has no close button.
    assert!(window.debug_bounds("shortcuts-close").is_none());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_none()));
    go(window, "main-menu");
    click(window, "main-menu-menu-menu-about");
    assert!(cubby.update(window, |cubby, _| cubby.about.is_some()));
    assert_fits(window, "About");
}

/// Wide enough for the sidebar but not for the friends list beside a
/// conversation: the conversation is pushed over the list, with Back.
#[skaera::test]
fn a_conversation_has_back_where_the_friends_page_is_narrow(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    let inset = 2. * inset(window);
    window.simulate_resize(size(px(760. + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    with_friends(&cubby, window);
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    assert!(window.debug_bounds("page-back").is_none());
    click(window, "friend-w");
    assert!(!on_screen(window, "friend-w"));
    click(window, "page-back");
    assert_eq!(cubby.update(window, |cubby, _| cubby.chat_open()), None);
    assert!(on_screen(window, "friend-w"));
    assert!(
        on_screen(window, "place-Friends"),
        "the sidebar stays beside"
    );
}

/// The sidebar as a page of its own has the window buttons at its
/// header's end, where every page's header has them, however short its
/// title.
#[skaera::test]
fn the_sidebar_pages_window_buttons_are_at_its_end(cx: &mut TestAppContext) {
    let (_, window) = open_phone(cx, library(), Vec::new());
    let close = at(window, "close-window");
    click(window, "page-back");
    let header = at(window, "sidebar-header");
    let sidebars = at(window, "close-window");
    // At the header's end, Skaera's standard room from the edge.
    assert_eq!(
        header.right() - sidebars.right(),
        px(skaera::widgets::header_bar::padding(false)),
        "close after the title, at {sidebars:?} in {header:?}"
    );
    assert_eq!(sidebars, close, "the library’s header has it there too");
}

/// Back is at one place in every page's header, collapsed, at a phone's
/// width and wider: on the library, a game's page, Friends and Settings.
#[skaera::test]
fn back_stays_put_from_page_to_page(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    with_friends(&cubby, window);
    let inset = 2. * inset(window);
    for width in [WIDTH, 520.] {
        window.simulate_resize(size(px(width + inset), px(HEIGHT + inset)));
        window.run_until_parked();
        go(window, "place-All games");
        let back = at(window, "page-back");
        click(window, tile("alpha"));
        assert_eq!(at(window, "back"), back, "a game’s page at {width}");
        click(window, "back");
        for place in ["place-Friends", "place-Downloads"] {
            go(window, place);
            assert_eq!(at(window, "page-back"), back, "{place} at {width}");
        }
    }
}

/// A short title stays on one line on a phone, its page's actions under
/// it, rather than wrapping beside them.
#[skaera::test]
fn a_short_game_title_keeps_to_one_line(cx: &mut TestAppContext) {
    let mut games = library();
    let mut hike = game(Source::Epic, "hike", true);
    hike.title = "A Short Hike".into();
    games.push(hike);
    let (_, window) = open_phone(cx, games, Vec::new());
    let inset = 2. * inset(window);
    // A phone, and a narrow window a little wider, its tabs still at its
    // foot: laid out alike.
    for width in [WIDTH, 400., 430., 500.] {
        window.simulate_resize(size(px(width + inset), px(HEIGHT + inset)));
        window.run_until_parked();
        click(window, "tile-epic:hike");
        let title = at(window, "game-title");
        // One line of the phone's title.
        assert!(title.size.height < px(40.), "wrapped at {width}: {title:?}");
        let (cover, play) = (at(window, "cover"), at(window, "main-action"));
        // Phone (option K): the title beside the cover, Play under both
        // nearly the page's width.
        assert!(title.left() >= cover.right());
        assert!(play.top() >= cover.bottom());
        assert!(
            play.size.width > px(width * 0.55),
            "Play {play:?} at {width}"
        );
        click(window, "back");
    }
}

/// Narrowing the window, a game's page turns narrow (Play under the cover,
/// the tabs at its foot) once and stays so: never back to the wide page as the
/// sidebar folds away and the page has more room.
#[skaera::test]
fn narrowing_the_window_turns_the_game_page_narrow_once(cx: &mut TestAppContext) {
    let mut games = library();
    let mut hike = game(Source::Epic, "hike", true);
    hike.title = "A Short Hike".into();
    games.push(hike);
    let (_, window) = open_phone(cx, games, Vec::new());
    let inset = 2. * inset(window);
    window.simulate_resize(size(px(1300. + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    click(window, "tile-epic:hike");
    let mut narrow_from = None;
    for width in (360..=1300).rev().step_by(20) {
        let width = width as f32;
        window.simulate_resize(size(px(width + inset), px(HEIGHT + inset)));
        window.run_until_parked();
        let (cover, play) = (at(window, "cover"), at(window, "main-action"));
        let narrow = play.top() >= cover.bottom();
        match narrow_from {
            None if narrow => narrow_from = Some(width),
            Some(from) => assert!(narrow, "narrow from {from}, wide again at {width}"),
            None => {}
        }
    }
    assert!(narrow_from.is_some(), "narrow by a phone’s width");
}

/// A long friends list in a narrow window scrolls steadily: the rows on
/// screen only ever move forward while it scrolls down (they jumped back
/// and forth, a screen at a time).
#[skaera::test]
fn a_long_friends_list_scrolls_steadily(cx: &mut TestAppContext) {
    let (cubby, window) = open_phone(cx, library(), Vec::new());
    let inset = 2. * inset(window);
    window.simulate_resize(size(px(400. + inset), px(HEIGHT + inset)));
    window.run_until_parked();
    let count = 150;
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: (0..count)
                        // Spread over the bands (hours, this week, earlier).
                        .map(|at| {
                            friend(
                                &format!("f{at:03}"),
                                &format!("Friend {at}"),
                                Some(3_000 * (at as u64 + 1) * (at as u64 + 1)),
                            )
                        })
                        .collect(),
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    go(window, "place-Friends");
    let first = |window: &mut VisualTestContext| {
        (0..count)
            .find(|at| {
                let selector: &'static str = Box::leak(format!("friend-f{at:03}").into_boxed_str());
                on_screen(window, selector)
            })
            .unwrap_or(0)
    };
    let mut last = first(window);
    for step in 0..120 {
        cubby.update(window, |cubby, cx| {
            cubby.scroll_friends_for_test(30.);
            cx.notify();
        });
        window.run_until_parked();
        let now = first(window);
        assert!(now >= last, "step {step}: back from friend {last} to {now}");
        last = now;
    }
    assert!(last > 20, "it scrolled: friend {last} first");
}
