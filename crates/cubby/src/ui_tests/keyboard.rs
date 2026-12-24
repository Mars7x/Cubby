//! The window by keyboard alone, and what screen readers hear: real
//! keystrokes, from what has the focus.

use super::*;
use cubby_proto::{Chat, ChatMessage, Friends, SignInStep};
use skaera::Role;

/// What has the keyboard, as its name; empty when nothing says one.
fn focused(window: &mut VisualTestContext) -> String {
    window
        .a11y_focused()
        .and_then(|node| node.label().map(str::to_owned))
        .unwrap_or_default()
}

fn press(window: &mut VisualTestContext, keys: &str) {
    window.simulate_keystrokes(keys);
    window.run_until_parked();
}

/// The first node with `role` and `label`.
fn node(window: &mut VisualTestContext, role: Role, label: &str) -> skaera::accesskit::Node {
    window
        .a11y_tree()
        .into_iter()
        .find(|node| node.role() == role && node.label() == Some(label))
        .unwrap_or_else(|| panic!("no {role:?} called {label:?}"))
}

/// Presses Tab until `label` has the keyboard.
fn tab_to(window: &mut VisualTestContext, label: &str) {
    for _ in 0..20 {
        if focused(window) == label {
            return;
        }
        press(window, "tab");
    }
    panic!("Tab never reached {label:?}");
}

fn store(
    cubby: &Entity<Cubby>,
    window: &mut VisualTestContext,
    change: impl FnOnce(&mut Store, &mut skaera::Context<'_, Store>),
) {
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            change(store, cx);
            cx.notify();
        })
    });
    window.run_until_parked();
}

fn with_friends(cubby: &Entity<Cubby>, window: &mut VisualTestContext) {
    store(cubby, window, |store, _| {
        store.set_friends_for_test(
            Source::Epic,
            Some(Friends {
                friends: vec![friend("w", "Wren", Some(120)), friend("o", "Ossian", None)],
                incoming: vec![friend("f", "Fen", None), friend("g", "Gale", None)],
                outgoing: vec![friend("s", "Sorrel", None)],
                blocked: vec![friend("b", "Bram", None)],
            }),
        );
        let played = |set: &str| cubby_proto::FriendGame {
            title: set.to_uppercase(),
            achievement_set: set.into(),
            game: Some(GameId::new(Source::Epic, "alpha").unwrap()),
            unlocked: 31,
            total: 50,
            yours: Some(12),
        };
        store.set_profile_for_test(
            epic("w"),
            cubby_proto::FriendProfile {
                picture: None,
                games: Some(vec![played("one"), played("two")]),
            },
        );
    });
}

/// A long library, more than one screen of it.
fn long_library() -> Vec<Game> {
    (0..60)
        .map(|n| game(Source::Epic, &format!("game{n:02}"), true))
        .collect()
}

#[skaera::test]
fn the_window_opens_on_the_first_game(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    assert_eq!(focused(window), "ALPHA");
    press(window, "right");
    assert_eq!(focused(window), "CHARLIE");
}

#[skaera::test]
fn a_game_opens_on_play_and_goes_back_to_its_cover(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    press(window, "right enter");
    assert_eq!(focused(window), "Play");
    press(window, "escape");
    assert_eq!(focused(window), "CHARLIE");
    // Not installed: Install. Back by the browser's keys too, and Forward.
    press(window, "right enter");
    assert_eq!(focused(window), "Install");
    press(window, "alt-left");
    assert_eq!(focused(window), "BRAVO");
    press(window, "alt-right");
    assert_eq!(focused(window), "Install");
    press(window, "backspace");
    assert_eq!(focused(window), "BRAVO");
}

#[skaera::test]
fn end_and_page_keys_reach_games_off_screen_and_back_returns_there(cx: &mut TestAppContext) {
    let (_, window) = open(cx, long_library());
    press(window, "pagedown");
    let paged = focused(window);
    assert!(paged.as_str() > "GAME00", "a screen down: {paged:?}");
    press(window, "end");
    assert_eq!(focused(window), "GAME59");
    press(window, "enter");
    assert_eq!(focused(window), "Play");
    press(window, "escape");
    assert_eq!(focused(window), "GAME59");
    let tile = window.debug_bounds("tile-epic:game59").expect("drawn");
    let page = window.debug_bounds("library-page").unwrap();
    assert!(
        tile.top() >= page.top() && tile.bottom() <= page.bottom(),
        "in view: {tile:?} in {page:?}"
    );
    press(window, "home");
    assert_eq!(focused(window), "GAME00");
}

#[skaera::test]
fn what_a_dialog_was_opened_from_has_the_keyboard_after_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    press(window, "enter");
    // From a menu's row: its button.
    press(window, "right right");
    assert_eq!(focused(window), "More");
    press(window, "enter end enter");
    assert!(window.debug_bounds("confirm-action").is_some());
    press(window, "escape");
    assert_eq!(focused(window), "More");
    // From a shortcut: what had it.
    press(window, "ctrl-?");
    press(window, "escape");
    assert_eq!(focused(window), "More");
}

#[skaera::test]
fn settings_keeps_the_keyboard_as_its_pages_change(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    press(window, "ctrl-, tab");
    let at = focused(window);
    press(window, "down");
    let moved = focused(window);
    assert_ne!(at, moved);
    press(window, "up");
    assert_eq!(focused(window), at);
    // A question over it gives the keyboard back to Settings.
    tab_to(window, "Sign out");
    press(window, "enter");
    assert!(window.debug_bounds("confirm-action").is_some());
    press(window, "escape");
    assert_eq!(focused(window), "Sign out");
    press(window, "escape");
    assert!(cubby.update(window, |cubby, _| cubby.settings.is_none()));
    assert_eq!(focused(window), "ALPHA");
}

#[skaera::test]
fn add_game_keeps_the_keyboard_from_step_to_step(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    tab_to(window, "Search");
    while focused(window) != "Add game" {
        press(window, "right");
    }
    press(window, "enter");
    assert_eq!(focused(window), "Add game", "the dialog itself");
    press(window, "tab");
    assert_eq!(focused(window), "Flatpak");
    press(window, "enter");
    assert_eq!(focused(window), "Back");
    press(window, "enter");
    assert_eq!(focused(window), "Flatpak");
    press(window, "escape");
    assert!(window.debug_bounds("add-game-dialog").is_none());
    assert_eq!(focused(window), "Add game", "the button it opened from");
}

#[skaera::test]
fn signing_in_keeps_the_keyboard_from_step_to_step(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, Vec::new());
    with_steam(&cubby, window);
    open_settings(window);
    tab_to(window, "Sign in");
    press(window, "enter");
    assert_eq!(focused(window), "Account name");
    sign_in_event(&cubby, window, SignInStep::NeedsApproval { or_code: true });
    assert_eq!(focused(window), "Enter a code instead");
    press(window, "enter");
    assert_eq!(focused(window), "Code");
    sign_in_event(&cubby, window, SignInStep::WrongCode);
    let wrong = "That code is wrong, or has expired";
    assert!(heard(window, Role::Alert, wrong), "why it failed is read");
    sign_in_event(&cubby, window, SignInStep::Failed("Too slow".into()));
    assert_eq!(focused(window), "Password");
    press(window, "escape");
    assert_eq!(focused(window), "Sign in");
}

#[skaera::test]
fn escape_leaves_a_game_found_then_the_search(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    press(window, "c h a");
    // Enter goes to what was found; so does Down.
    press(window, "enter");
    assert_eq!(focused(window), "CHARLIE");
    press(window, "ctrl-f down");
    assert_eq!(focused(window), "CHARLIE");
    press(window, "enter");
    assert_eq!(focused(window), "Play");
    press(window, "escape");
    assert_eq!(shown(window), ["charlie"], "the results are still there");
    assert_eq!(focused(window), "CHARLIE");
    press(window, "escape");
    window.update(|_, cx| assert!(!cubby.read(cx).searching()));
    assert_eq!(focused(window), "CHARLIE");
    // From the field, back to what had the keyboard before.
    press(window, "ctrl-f");
    press(window, "ctrl-f");
    assert_eq!(focused(window), "CHARLIE");
}

#[skaera::test]
fn a_page_with_nothing_to_press_scrolls_by_keyboard(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let achievements = (0..60)
        .map(|n| cubby_proto::Achievement {
            id: format!("a{n:02}"),
            title: format!("Medal {n}"),
            description: "Do it".into(),
            icon: None,
            hidden: false,
            unlocked: None,
            rarity: None,
            xp: 5,
        })
        .collect();
    let list = cubby_proto::Achievements {
        list: achievements,
        progress_known: true,
    };
    store(&cubby, window, |store, _| {
        let known = crate::store::AchievementsState::Known(Some(list));
        store.set_achievements_for_test(alpha, known)
    });
    press(window, "enter");
    click(window, "tab-Achievements");
    let first = |window: &mut VisualTestContext| {
        window
            .debug_bounds("achievements-progress")
            .map_or(f32::MIN, |at| f32::from(at.top()))
    };
    let mut at = first(window);
    for key in ["pagedown", "down"] {
        press(window, key);
        let now = first(window);
        assert!(now < at, "{key}: {at} to {now}");
        at = now;
    }
    // What's written there is read.
    assert!(
        window
            .a11y_tree()
            .iter()
            .any(|node| node.label().is_some_and(|label| label.contains("Medal"))),
        "achievements are read"
    );
}

/// Narrow, each page is over the sidebar: Escape goes up to it.
#[skaera::test]
fn escape_goes_up_to_the_sidebar_on_a_narrow_window(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    window.simulate_resize(skaera::size(skaera::px(420.), skaera::px(720.)));
    window.run_until_parked();
    press(window, "enter");
    assert_eq!(focused(window), "Play");
    press(window, "escape");
    assert_eq!(focused(window), "ALPHA");
    press(window, "b r a escape escape");
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
    assert_ne!(focused(window), "All games", "the search first");
    press(window, "escape");
    assert_eq!(focused(window), "All games", "its row in the sidebar");
    press(window, "enter");
    assert_eq!(focused(window), "ALPHA");
}

#[skaera::test]
fn a_search_with_no_match_is_read_out(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    press(window, "z z");
    let page = node(window, Role::Group, "No matches");
    assert_eq!(page.live(), Some(skaera::Live::Polite));
}

#[skaera::test]
fn search_leaves_a_profile_and_nothing_dead_behind_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    // Your own profile, over the library.
    click(window, "account");
    click(window, "account-profile-epic");
    assert!(window.debug_bounds("profile-page").is_some());
    press(window, "ctrl-f");
    assert!(window.debug_bounds("profile-page").is_none());
    press(window, "b r a");
    assert_eq!(shown(window), ["bravo"]);
    // From a game: Alt+Left has no step that goes nowhere, and Alt+Right
    // is the game again.
    press(window, "enter enter");
    assert_eq!(focused(window), "Install");
    press(window, "ctrl-f");
    assert!(window.debug_bounds("game-page").is_none());
    press(window, "alt-left");
    assert!(window.debug_bounds("game-page").is_none());
    press(window, "alt-right");
    assert!(window.debug_bounds("game-page").is_some());
}

#[skaera::test]
fn shortcuts_do_nothing_behind_what_is_open(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    press(window, "enter");
    let open_page = |window: &mut VisualTestContext| {
        cubby.update(window, |cubby, _| cubby.game_and_ring_for_test().0)
    };
    // The question before uninstalling, Settings, the shortcuts, Add game.
    let behind = |window: &mut VisualTestContext, what: &str| {
        press(window, "ctrl-f ctrl-, ctrl-? alt-left backspace x");
        assert!(open_page(window).is_some(), "behind {what}");
        window.update(|_, cx| assert!(!cubby.read(cx).searching(), "behind {what}"));
    };
    click(window, "more");
    behind(window, "a menu");
    press(window, "escape");
    click(window, "more");
    press(window, "end enter");
    behind(window, "a question");
    cubby.update(window, |cubby, _| assert!(cubby.settings.is_none()));
    press(window, "escape");
    assert!(window.debug_bounds("confirm-action").is_none());
    assert!(
        open_page(window).is_some(),
        "Escape closed the dialog alone"
    );
    // Nor in the account card, over the library.
    press(window, "escape");
    click(window, "account");
    press(window, "x ctrl-f");
    window.update(|_, cx| assert!(!cubby.read(cx).searching(), "behind the card"));
    press(window, "escape");
    assert!(!cubby.update(window, |cubby, _| cubby.account_open()));
    // Typing on a dialog's button searches nothing behind it.
    click(window, "add-game");
    press(window, "tab x ctrl-f");
    window.update(|_, cx| assert!(!cubby.read(cx).searching()));
    press(window, "escape");
    assert!(window.debug_bounds("add-game-dialog").is_none());
}

#[skaera::test]
fn enter_in_the_install_dialog_presses_what_has_the_keyboard(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    let options = |free: u64| cubby_proto::InstallOptions {
        download: Some(ByteCount(1)),
        size: Some(ByteCount(1_000)),
        drives: vec![cubby_proto::Drive {
            name: "Home".into(),
            hint: String::new(),
            mount: "/mnt/Home".into(),
            root: "/mnt/Home/Games".into(),
            total: ByteCount(1_000_000_000_000),
            free: ByteCount(free),
        }],
        chosen: Some(0),
        after: None,
        parts: vec![cubby_proto::OptionalPart {
            id: "HQ".into(),
            title: "High quality".into(),
            description: String::new(),
            default: false,
            download: ByteCount(4),
            size: ByteCount(5),
            dlc: false,
            installable: true,
        }],
    };
    press(window, "right right enter enter");
    assert!(cubby.update(window, |cubby, _| cubby.install_open()));
    store(&cubby, window, |store, cx| {
        store.set_install_for_test(bravo.clone(), options(500_000_000_000), cx)
    });
    // On an add-on, Enter ticks it, and nothing is installed.
    tab_to(window, "High quality");
    press(window, "enter");
    assert!(cubby.update(window, |cubby, _| cubby.install_open()));
    let part = node(window, Role::CheckBox, "High quality");
    assert_eq!(part.toggled(), Some(skaera::Toggled::True));
    // On the dialog itself, it installs.
    press(window, "escape");
    assert_eq!(focused(window), "Install");
    press(window, "enter");
    press(window, "enter");
    assert!(!cubby.update(window, |cubby, _| cubby.install_open()));
    assert!(matches!(
        last_sent(),
        Some(cubby_proto::Request::Install { .. })
    ));
}

#[skaera::test]
fn install_without_room_says_its_disabled(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    click(window, tile("bravo"));
    click(window, "main-action");
    store(&cubby, window, |store, cx| {
        store.set_install_for_test(
            bravo,
            cubby_proto::InstallOptions {
                download: Some(ByteCount(1)),
                size: Some(ByteCount(1)),
                drives: Vec::new(),
                chosen: None,
                after: None,
                parts: Vec::new(),
            },
            cx,
        )
    });
    assert!(
        window
            .a11y_tree()
            .iter()
            .any(|node| node.label() == Some("Install") && node.is_disabled())
    );
    press(window, "enter");
    assert!(cubby.update(window, |cubby, _| cubby.install_open()));
}

#[skaera::test]
fn the_keyboard_stays_on_the_main_button_as_it_changes(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    press(window, "enter");
    assert_eq!(focused(window), "Play");
    let event = |event, cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
        store(cubby, window, |store, cx| store.apply_for_test(event, cx));
    };
    event(
        cubby_proto::Event::GameStarting {
            game: alpha.clone(),
            progress: cubby_proto::StartProgress::new(vec![cubby_proto::StartStep::Prefix]),
            log: "/data/logs/alpha.log".into(),
        },
        &cubby,
        window,
    );
    assert_eq!(focused(window), "Starting…");
    // The step under way is read out.
    let step = node(window, Role::Status, "Creating Windows files for this game");
    assert_eq!(step.live(), Some(skaera::Live::Polite));
    event(
        cubby_proto::Event::GameStarted(alpha.clone()),
        &cubby,
        window,
    );
    assert_eq!(focused(window), "Stop");
    event(
        cubby_proto::Event::GameExited {
            game: alpha,
            played: std::time::Duration::from_secs(90),
            note: None,
        },
        &cubby,
        window,
    );
    assert_eq!(focused(window), "Play");
}

#[skaera::test]
fn covers_say_what_they_show(cx: &mut TestAppContext) {
    let mut games = library();
    games[0] = with_update("alpha");
    games[0].favourite = true;
    let (_, window) = open(cx, games);
    let says = |window: &mut VisualTestContext, title: &str| {
        node(window, Role::Button, title)
            .description()
            .unwrap_or_default()
            .to_owned()
    };
    let alpha = says(window, "ALPHA");
    assert!(alpha.starts_with("Update ready, Favourite"), "{alpha}");
    let bravo = says(window, "BRAVO");
    assert!(bravo.starts_with("Not installed"), "{bravo}");
}

#[skaera::test]
fn a_profiles_games_open_by_keyboard(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_friends(&cubby, window);
    click(window, "place-Friends");
    tab_to(window, "Wren");
    press(window, "enter");
    assert_eq!(focused(window), "Message Wren", "the conversation's field");
    tab_to(window, "Profile");
    press(window, "enter");
    assert_eq!(focused(window), "ONE", "the profile's first game");
    let row = node(window, Role::Button, "TWO");
    assert_eq!(
        row.description(),
        Some("Wren: 31 of 50 achievements. You: 12 of 50 achievements")
    );
    press(window, "down enter");
    assert!(window.debug_bounds("profile-game").is_some());
    assert!(heard(window, Role::Heading, "TWO"));
    press(window, "escape");
    assert_eq!(focused(window), "TWO");
    press(window, "escape");
    assert!(window.debug_bounds("profile-page").is_none());
    assert!(window.debug_bounds("friends-page").is_some());
}

/// Up from a profile goes to what's nearest in the header, the arrows go
/// along it from end to end, and Down comes back to the page.
#[skaera::test]
fn a_profiles_header_is_up_from_it_and_back(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_friends(&cubby, window);
    click(window, "place-Friends");
    tab_to(window, "Wren");
    press(window, "enter");
    tab_to(window, "Profile");
    press(window, "enter");
    press(window, "up up");
    assert_eq!(focused(window), "Remove friend");
    press(window, "up");
    assert_eq!(focused(window), "Your profile", "over the page's end");
    press(window, "left");
    assert_eq!(focused(window), "Back");
    press(window, "right");
    assert_eq!(focused(window), "Your profile");
    press(window, "left down");
    assert_eq!(focused(window), "Remove friend");
}

#[skaera::test]
fn escape_empties_a_message_then_leaves_the_chat(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_friends(&cubby, window);
    click(window, "place-Friends");
    tab_to(window, "Wren");
    press(window, "enter");
    let chat = |window: &mut VisualTestContext| cubby.update(window, |cubby, _| cubby.chat_open());
    press(window, "h i escape");
    assert!(chat(window).is_some(), "the first empties the field");
    press(window, "escape");
    assert_eq!(chat(window), None);
    assert_eq!(focused(window), "Wren");
    // With the keyboard elsewhere in it, too.
    press(window, "enter");
    tab_to(window, "Profile");
    press(window, "escape");
    assert_eq!(chat(window), None);
    assert_eq!(focused(window), "Wren");
}

#[skaera::test]
fn messages_are_read_and_new_ones_read_out(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_friends(&cubby, window);
    click(window, "place-Friends");
    click(window, "friend-w");
    let message = |mine: bool, text: &str| ChatMessage {
        mine,
        from: None,
        text: text.into(),
        at: cubby_core::UnixTime(1_700_000_000),
    };
    store(&cubby, window, |store, _| {
        store.set_chat_for_test(
            Chat::Friend(epic("w")),
            vec![message(true, "tonight?"), message(false, "after dinner")],
        )
    });
    assert!(heard(window, Role::Label, "You: tonight?"));
    let latest = node(window, Role::Status, "Wren: after dinner");
    assert_eq!(latest.live(), Some(skaera::Live::Polite));
}

#[skaera::test]
fn request_buttons_say_who_and_the_next_takes_the_keyboard(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_friends(&cubby, window);
    click(window, "place-Friends");
    click(window, "friends-tab-Requests");
    for name in [
        "Accept Fen",
        "Decline Gale",
        "Cancel the request to Sorrel",
        "Unblock Bram",
    ] {
        assert!(heard(window, Role::Button, name), "{name}");
    }
    assert!(heard(window, Role::ListItem, "Fen"));
    press(window, "down");
    while focused(window) != "Accept Fen" {
        press(window, "right");
    }
    // Answered, its row goes: the next one's button is where it was.
    store(&cubby, window, |store, _| {
        store.set_friends_for_test(
            Source::Epic,
            Some(Friends {
                friends: vec![friend("w", "Wren", Some(120))],
                incoming: vec![friend("g", "Gale", None)],
                outgoing: Vec::new(),
                blocked: Vec::new(),
            }),
        );
    });
    assert_eq!(focused(window), "Accept Gale");
}

#[skaera::test]
fn the_first_in_the_queue_cannot_move_up(cx: &mut TestAppContext) {
    let queued = |id: u64, key: &str| Job {
        ended: None,
        id: JobId(id),
        kind: JobKind::Verify {
            game: GameId::new(Source::Epic, key).unwrap(),
        },
        state: JobState::Queued,
    };
    let (_, window) = open_with_jobs(cx, library(), vec![queued(1, "alpha"), queued(2, "bravo")]);
    click(window, "place-Downloads");
    let mut up = window.a11y_tree();
    up.retain(|node| node.label() == Some("Move up"));
    up.sort_by(|a, b| {
        let top = |node: &skaera::accesskit::Node| node.bounds().unwrap().y0;
        top(a).total_cmp(&top(b))
    });
    let up: Vec<bool> = up.iter().map(|node| node.is_disabled()).collect();
    assert_eq!(up, [true, false]);
}

#[skaera::test]
fn checking_for_updates_is_read_out(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, "place-Downloads");
    assert_eq!(
        node(window, Role::Button, "Check for updates").live(),
        None,
        "nothing to say yet"
    );
    use crate::store::UpdatesCheck::{Checking, UpToDate};
    for (check, says) in [(Checking, "Checking…"), (UpToDate, "Up to date")] {
        store(&cubby, window, |store, _| {
            store.set_updates_check_for_test(check)
        });
        assert_eq!(
            node(window, Role::Button, says).live(),
            Some(skaera::Live::Polite)
        );
    }
}

/// The shop's page: a stop Tab comes to, that keeps the site its own keys
/// and Cubby's to Cubby.
#[skaera::test]
fn the_shops_page_is_reached_and_left_by_keyboard(cx: &mut TestAppContext) {
    use cubby_web::ToWeb;
    let (cubby, window) = open(cx, library());
    let (web, sent) = crate::web::WebView::for_test();
    cubby.update(window, |cubby, cx| {
        let web = cx.new(|_| web);
        cubby.set_web_for_test(web)
    });
    store(&cubby, window, |store, _| {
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
    });
    window.update(|window, _| window.activate_window());
    click(window, "place-Epic Games Store");
    assert!(heard(window, Role::WebView, "Epic Games Store page"));
    tab_to(window, "Epic Games Store page");
    let took = |sent: &std::sync::mpsc::Receiver<ToWeb>| sent.try_iter().collect::<Vec<_>>();
    assert!(took(&sent).iter().any(|m| matches!(m, ToWeb::Focus(true))));
    // Escape and Tab are the site's.
    press(window, "escape tab");
    let keys = took(&sent)
        .iter()
        .filter(|message| matches!(message, ToWeb::Key(_)))
        .count();
    assert!(keys >= 2, "the site had {keys} keys");
    assert_eq!(focused(window), "Epic Games Store page");
    // Back goes through the shop's pages, and isn't the site's key.
    press(window, "alt-left");
    let messages = took(&sent);
    assert!(messages.iter().any(|m| matches!(m, ToWeb::Back)));
    // Ctrl+L leaves it for the header.
    press(window, "ctrl-l");
    assert_eq!(focused(window), "Reload");
    assert!(took(&sent).iter().any(|m| matches!(m, ToWeb::Focus(false))));
    // Forward can't go anywhere: it says so.
    assert!(node(window, Role::Button, "Forward").is_disabled());
    // Cubby's own shortcuts work from the page.
    tab_to(window, "Epic Games Store page");
    press(window, "ctrl-,");
    assert!(cubby.update(window, |cubby, _| cubby.settings.is_some()));
    press(window, "escape");
    assert_eq!(focused(window), "Epic Games Store page");
    window.simulate_keystrokes("ctrl-w");
    assert!(window.windows().is_empty(), "Ctrl+W closed the window");
}

#[skaera::test]
fn services_with_the_same_place_name_are_told_apart(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_steam(&cubby, window);
    store(&cubby, window, |store, cx| {
        let account = cubby_proto::Account {
            id: "76561197960287930".into(),
            name: "Sam".into(),
        };
        let account = cubby_proto::AccountState {
            account: Some(account),
            ..Default::default()
        };
        let signed_in = cubby_proto::Event::AccountChanged(Source::Steam, account);
        store.apply_for_test(signed_in, cx);
        for source in [Source::Epic, Source::Steam] {
            store.set_wishlist_for_test(source, Vec::new());
        }
    });
    // The one with the keyboard is the one chosen, and the only one.
    let chosen = |window: &mut VisualTestContext| {
        let focused = window.a11y_focused().expect("a row has the keyboard");
        assert_eq!(focused.label(), Some("Wishlist"));
        assert_eq!(focused.is_selected(), Some(true));
        let rows = window
            .a11y_tree()
            .into_iter()
            .filter(|node| node.label() == Some("Wishlist") && node.is_selected() == Some(true));
        assert_eq!(rows.count(), 1);
        focused.bounds()
    };
    click(window, "place-All games");
    while focused(window) != "Wishlist" {
        press(window, "down");
    }
    press(window, "enter");
    let first = chosen(window);
    press(window, "down enter");
    assert_ne!(chosen(window), first);
}

#[skaera::test]
fn launch_options_hand_the_keyboard_on(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    cubby.update(window, |cubby, cx| cubby.scroll_page_to_bottom(cx));
    window.run_until_parked();
    for key in ["enter", "escape"] {
        click(window, "arguments-field");
        let field = focused(window);
        press(window, key);
        let next = focused(window);
        assert!(!next.is_empty() && next != field, "{key}: {next:?}");
        assert!(window.debug_bounds("game-page").is_some());
    }
}

#[skaera::test]
fn the_launchers_window_works_by_keyboard(cx: &mut TestAppContext) {
    // For the app's setup.
    open(cx, library());
    let store = cx.new(|_| Store::ready(library(), Vec::new()));
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let (_, window) =
        cx.add_window_view(|window, cx| crate::view::LaunchWindow::new(store, alpha, window, cx));
    window.run_until_parked();
    assert_eq!(
        node(window, Role::Status, "Getting ready").live(),
        Some(skaera::Live::Polite)
    );
    press(window, "tab");
    assert_eq!(focused(window), "Cancel");
    // Escape cancels the start, as Cancel does.
    press(window, "escape");
    assert!(matches!(last_sent(), Some(cubby_proto::Request::Stop(_))));
}
