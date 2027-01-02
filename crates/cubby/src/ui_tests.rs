//! Tests of the real window on Skaera's headless test platform: the views as
//! built, clicked through. Run with `cargo test -p cubby --features ui-tests`.
//!
//! The store is filled directly (`Store::ready`), with no service behind it,
//! so these test what the window does with a library; `cubbyd`'s own tests
//! cover the service.

// Test helpers outside `#[test]` functions; a panic is the right failure here.
#![allow(clippy::unwrap_used)]

use crate::store::Store;
use crate::theme::{DEFAULT_ACCENT, Theme};
use crate::view::Cubby;
use cubby_core::{
    Artwork, ByteCount, Game, GameId, InstallState, Installation, Job, JobId, JobKind, JobState,
    Platform, Playtime, Progress, ProgressPhase, Source,
};
use skaera::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, WindowAppearance};

fn game(source: Source, key: &str, installed: bool) -> Game {
    Game {
        id: GameId::new(source, key).unwrap(),
        title: key.to_uppercase(),
        platforms: vec![Platform::Windows],
        art: Artwork::default(),
        install: if installed {
            InstallState::Installed(Installation {
                path: format!("/games/{key}").into(),
                platform: Platform::Windows,
                version: "1.0".into(),
                size: ByteCount(1_000_000_000),
                update: None,
                options: Vec::new(),
                tags: None,
            })
        } else {
            InstallState::NotInstalled
        },
        playtime: Playtime::default(),
        favourite: false,
        description: None,
        store_page: None,
        extras: Default::default(),
        app_grid: Default::default(),
    }
}

fn library() -> Vec<Game> {
    vec![
        game(Source::Epic, "alpha", true),
        game(Source::Epic, "bravo", false),
        game(Source::Imported, "charlie", true),
    ]
}

fn open(cx: &mut TestAppContext, games: Vec<Game>) -> (Entity<Cubby>, &mut VisualTestContext) {
    open_with_jobs(cx, games, Vec::new())
}

fn open_with_jobs(
    cx: &mut TestAppContext,
    games: Vec<Game>,
    jobs: Vec<Job>,
) -> (Entity<Cubby>, &mut VisualTestContext) {
    cx.update(|cx| {
        // Motion off, so each test sees things where they end; tests of
        // motion turn it on and move time on (`motion::advance`).
        cx.set_animations_enabled(false);
        crate::view::bind_keys(cx);
        cx.set_global(Theme::new(
            "Inter".into(),
            WindowAppearance::Dark,
            DEFAULT_ACCENT,
        ));
        crate::theme::colour_text_fields(cx);
        // The test window can't move, maximize or show a menu: what it's
        // asked to do is kept for tests to check.
        skaera::widgets::window::record_actions(cx);
    });
    let store = cx.new(|_| Store::ready(games, jobs));
    let (cubby, window) =
        cx.add_window_view(|window, cx| Cubby::new(store, crate::view::Start::Library, window, cx));
    window.run_until_parked();
    (cubby, window)
}

/// The selector of a game's tile. `debug_bounds` takes `&'static str`; a few
/// leaked strings in a test are harmless.
fn tile(key: &str) -> &'static str {
    let source = if key == "charlie" { "imported" } else { "epic" };
    Box::leak(format!("tile-{source}:{key}").into_boxed_str())
}

fn shown(window: &mut VisualTestContext) -> Vec<&'static str> {
    ["alpha", "bravo", "charlie"]
        .into_iter()
        .filter(|key| window.debug_bounds(tile(key)).is_some())
        .collect()
}

/// Opens Settings, as Ctrl+, does (the main menu's Settings is
/// `settings_open_from_the_main_menu`).
fn open_settings(window: &mut VisualTestContext) {
    window.simulate_keystrokes("ctrl-,");
    window.run_until_parked();
}

fn click(window: &mut VisualTestContext, selector: &'static str) {
    let at = window
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} isn’t on screen"))
        .center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
}

#[skaera::test]
fn installed_games_come_first_the_rest_after(cx: &mut TestAppContext) {
    // No filter pills: alpha and charlie are installed, bravo isn't.
    let (_, window) = open(cx, library());
    assert!(window.debug_bounds("filter-row").is_none());
    assert_eq!(order(window), ["alpha", "charlie", "bravo"]);
}

#[skaera::test]
fn places_hold_their_games(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, "place-Local");
    assert_eq!(shown(window), ["charlie"]);
    click(window, "place-Epic Games");
    assert_eq!(shown(window), ["alpha", "bravo"]);
}

#[skaera::test]
fn an_empty_place_has_no_scrollbar(cx: &mut TestAppContext) {
    // Enough games to scroll, none of them local.
    let games = (0..60)
        .map(|n| game(Source::Epic, &format!("game{n}"), false))
        .collect();
    let (_, window) = open(cx, games);
    assert!(window.debug_bounds("page-scrollbar").is_some());
    click(window, "place-Favourites");
    assert!(
        window.debug_bounds("page-scrollbar").is_none(),
        "the grid’s last place still measured its scrolling"
    );
}

#[skaera::test]
fn a_cover_opens_its_page_and_back_returns(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    assert!(window.debug_bounds("game-page").is_some());
    // Installed, so its main action is Play.
    assert!(window.debug_bounds("main-action").is_some());
    click(window, "back");
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
}

#[skaera::test]
fn play_says_why_when_it_cannot(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    assert!(window.debug_bounds("toast").is_none());
    click(window, "main-action");
    assert!(
        window.debug_bounds("toast").is_some(),
        "a refused Play explains itself in a notice"
    );
}

#[skaera::test]
fn an_empty_library_says_so(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Vec::new());
    assert!(shown(window).is_empty());
    assert!(window.debug_bounds("library-empty").is_some());
}

/// What the window has been asked to do: move, maximize, show its menu.
fn window_actions(window: &mut VisualTestContext) -> Vec<skaera::widgets::window::WindowAction> {
    window.update(|_, cx| skaera::widgets::window::recorded_actions(cx))
}

#[skaera::test]
fn a_press_on_the_header_survives_a_redraw_and_becomes_a_move(cx: &mut TestAppContext) {
    use skaera::widgets::window::WindowAction;
    use skaera::{MouseButton, MouseDownEvent, MouseMoveEvent, point, px};
    let (cubby, window) = open(cx, library());
    // An empty part of the header: past its title.
    let title = window.debug_bounds("page-title").unwrap();
    let at = point(title.right() + px(40.), title.center().y);
    window.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    // A frame drawn between the press and the drag, as a hover or an event
    // from the service causes, used to forget the press.
    window.update(|_, cx| cubby.update(cx, |_, cx| cx.notify()));
    window.run_until_parked();
    assert!(
        window_actions(window).is_empty(),
        "a press alone moves nothing"
    );
    window.simulate_event(MouseMoveEvent {
        position: at + point(px(12.), px(0.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        window_actions(window),
        [WindowAction::Move],
        "the drag became a move"
    );
}

#[skaera::test]
fn header_buttons_drag_the_window_but_never_maximize_it(cx: &mut TestAppContext) {
    use skaera::widgets::window::WindowAction;
    use skaera::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px};
    let (_cubby, window) = open(cx, library());
    let press = |window: &mut VisualTestContext, at, count| {
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: count,
            first_mouse: false,
        });
        window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: count,
        });
        window.run_until_parked();
    };
    // Two quick clicks on Search never maximize the window...
    let search = window.debug_bounds("search").unwrap().center();
    press(window, search, 1);
    press(window, search, 2);
    assert!(window_actions(window).is_empty());
    // ...but a press on it can become a window move.
    window.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: search,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    window.simulate_event(MouseMoveEvent {
        position: search + point(px(12.), px(0.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    window.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: search,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    window.run_until_parked();
    assert_eq!(window_actions(window), [WindowAction::Move]);
    // A double click on the header's empty space maximizes it.
    let title = window.debug_bounds("page-title").unwrap();
    let empty = point(title.right() + px(40.), title.center().y);
    press(window, empty, 1);
    press(window, empty, 2);
    assert_eq!(
        window_actions(window),
        [WindowAction::Move, WindowAction::ToggleMaximize]
    );
}

#[skaera::test]
fn the_sidebar_header_moves_the_window_too(cx: &mut TestAppContext) {
    use skaera::widgets::window::WindowAction;
    use skaera::{MouseButton, MouseDownEvent, MouseMoveEvent, point, px};
    let (_cubby, window) = open(cx, library());
    // Left of the title, where the sidebar's header is bare (the main
    // menu is at its end).
    let header = window.debug_bounds("sidebar-header").unwrap();
    let at = point(header.left() + px(40.), header.center().y);
    window.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    assert!(window_actions(window).is_empty(), "the press is kept");
    window.simulate_event(MouseMoveEvent {
        position: at + point(px(12.), px(0.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        window_actions(window),
        [WindowAction::Move],
        "the drag became a move"
    );
}

fn sample_jobs() -> Vec<Job> {
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    vec![
        Job {
            ended: None,
            id: JobId(1),
            kind: JobKind::Install {
                game: bravo,
                platform: Platform::Windows,
                path: "/games/bravo".into(),
                options: Vec::new(),
            },
            state: JobState::Running(Progress {
                phase: ProgressPhase::Downloading,
                done: ByteCount(500),
                total: ByteCount(1000),
                network_per_second: ByteCount(10),
            }),
        },
        Job {
            ended: None,
            id: JobId(2),
            kind: JobKind::Runner {
                name: "GE-Proton10-26".into(),
            },
            state: JobState::Queued,
        },
        Job {
            ended: None,
            id: JobId(3),
            kind: JobKind::Verify { game: alpha },
            state: JobState::Finished,
        },
    ]
}

/// The sidebar's card stays as tall whatever its download says.
#[skaera::test]
fn the_current_downloads_card_keeps_its_height(cx: &mut TestAppContext) {
    let height = |cx: &mut TestAppContext, total: u64, speed: u64| {
        let mut jobs = sample_jobs();
        jobs[0].state = JobState::Running(Progress {
            phase: ProgressPhase::Downloading,
            done: ByteCount(total / 4 * 3),
            total: ByteCount(total),
            network_per_second: ByteCount(speed),
        });
        let (_, window) = open_with_jobs(cx, library(), jobs);
        window.debug_bounds("current-download").unwrap().size.height
    };
    let minutes = height(cx, 40_000_000_000, 54_800_000);
    let seconds = height(cx, 4_000_000_000, 54_800_000);
    let hours = height(cx, 990_000_000_000, 12_345_678);
    assert_eq!(minutes, seconds);
    assert_eq!(minutes, hours);
}

#[skaera::test]
fn downloads_show_now_the_queue_and_what_finished(cx: &mut TestAppContext) {
    let (_, window) = open_with_jobs(cx, library(), sample_jobs());
    // Two jobs still to do: the badge counts them, the card shows the first.
    assert!(window.debug_bounds("place-Downloads-count").is_some());
    assert!(window.debug_bounds("current-download").is_some());
    // Bravo's cover shows its download.
    click(window, "current-download");
    assert!(window.debug_bounds("downloads").is_some());
    assert!(window.debug_bounds("now").is_some());
    assert!(window.debug_bounds("queued-2").is_some());
    assert!(window.debug_bounds("finished-3").is_some());
    assert!(window.debug_bounds("pause-all").is_some());
    // The banner's own Pause and Cancel, and Clear for what's finished.
    assert!(window.debug_bounds("now-toggle").is_some());
    assert!(window.debug_bounds("now-cancel").is_some());
    assert!(window.debug_bounds("clear-finished").is_some());
}

/// Clearing what's finished closes the Finished section smoothly, its
/// heading and card with it, rather than it vanishing; then nothing moves.
#[skaera::test]
fn clearing_finished_downloads_closes_their_section(cx: &mut TestAppContext) {
    // Only finished work, so clearing it empties the page: the section
    // closes before the empty page shows.
    let finished: Vec<Job> = sample_jobs()
        .into_iter()
        .filter(|job| job.state.is_over())
        .collect();
    let (cubby, window) = open_with_jobs(cx, library(), finished);
    window.update(|_, cx| cx.set_animations_enabled(true));
    click(window, "place-Downloads");
    assert!(window.debug_bounds("section-Finished").is_some());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::JobRemoved(JobId(3)), cx)
        })
    });
    window.run_until_parked();
    frames(&cubby, window, 64);
    assert!(
        window.debug_bounds("section-Finished").is_some(),
        "still closing"
    );
    assert!(
        window.debug_bounds("downloads").is_some(),
        "the list stays while it closes"
    );
    frames(&cubby, window, 1_000);
    assert!(window.debug_bounds("section-Finished").is_none());
    assert!(
        window.debug_bounds("downloads").is_none(),
        "then the empty page"
    );
    let before = crate::view::motion::frames_requested();
    frames(&cubby, window, 64);
    assert_eq!(crate::view::motion::frames_requested(), before, "settled");
}

#[skaera::test]
fn a_failed_install_offers_another_drive(cx: &mut TestAppContext) {
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    let failed = Job {
        ended: Some(cubby_core::UnixTime::now()),
        id: JobId(9),
        kind: JobKind::Install {
            game: bravo,
            platform: Platform::Windows,
            path: "/games/bravo".into(),
            options: Vec::new(),
        },
        state: JobState::Failed {
            message: "Not enough room on the drive: needs 25.0 GB, 8.0 GB free".into(),
        },
    };
    let (cubby, window) = open_with_jobs(cx, library(), vec![failed]);
    click(window, "place-Downloads");
    assert!(window.debug_bounds("finished-9").is_some());
    // Choose drive drops the failed job and asks where, in the install
    // dialog.
    click(window, "choose-drive");
    window.update(|_, cx| assert!(cubby.read(cx).install_open(), "the install dialog opened"));
}

#[skaera::test]
fn a_games_page_shows_its_download_in_place_of_install(cx: &mut TestAppContext) {
    // Bravo downloads (job 1, half done); alpha is uninstalling.
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let mut jobs = sample_jobs();
    jobs.push(Job {
        ended: None,
        id: JobId(7),
        kind: JobKind::Uninstall {
            game: alpha,
            with_data: false,
        },
        state: JobState::Queued,
    });
    let (_, window) = open_with_jobs(cx, library(), jobs);
    click(window, tile("bravo"));
    assert!(
        window.debug_bounds("main-action").is_none(),
        "no Install while it downloads"
    );
    assert!(window.debug_bounds("job-progress").is_some());
    assert!(window.debug_bounds("pause-job").is_some());
    // The progress opens Downloads, which shows it whole: the sidebar's
    // card for it gives way there.
    click(window, "job-progress");
    assert!(window.debug_bounds("now").is_some());
    assert!(window.debug_bounds("current-download").is_none());
    click(window, "place-All games");
    click(window, tile("alpha"));
    assert!(window.debug_bounds("job-busy").is_some());
    assert!(window.debug_bounds("main-action").is_none());
}

/// `key`'s game, installed, with a newer build ready.
fn with_update(key: &str) -> Game {
    let mut game = game(Source::Epic, key, true);
    if let InstallState::Installed(installation) = &mut game.install {
        installation.update = Some("2.0".into());
    }
    game
}

/// An update of alpha under way: `state`.
fn alpha_updating(state: JobState) -> Job {
    Job {
        ended: None,
        id: JobId(5),
        kind: JobKind::Update {
            game: GameId::new(Source::Epic, "alpha").unwrap(),
        },
        state,
    }
}

/// Whether a screen reader finds a `role` called `label`.
fn heard(window: &mut VisualTestContext, role: skaera::Role, label: &str) -> bool {
    window
        .a11y_tree()
        .iter()
        .any(|node| node.role() == role && node.label() == Some(label))
}

/// Downloads offers "Check for updates" in its header and, with nothing
/// downloading, on its empty page too; either asks the service to check now.
#[skaera::test]
fn downloads_check_for_updates_on_request(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, "place-Downloads");
    assert!(window.debug_bounds("downloads-empty-page").is_some());
    assert!(window.debug_bounds("check-updates").is_some());
    click(window, "check-updates-empty");
    assert_eq!(last_sent(), Some(cubby_proto::Request::CheckUpdates));
}

/// The last request the window sent the service.
fn last_sent() -> Option<cubby_proto::Request> {
    Store::sent_for_test().pop()
}

/// With an update ready, Update takes Play's place (option B), named for
/// its game, and asks the service to update it.
#[skaera::test]
fn an_update_ready_takes_plays_place(cx: &mut TestAppContext) {
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let (_, window) = open(cx, vec![with_update("alpha")]);
    click(window, tile("alpha"));
    assert!(window.debug_bounds("main-action").is_some());
    assert!(heard(window, skaera::Role::Button, "Update ALPHA"));
    assert!(!heard(window, skaera::Role::Button, "Play"));
    click(window, "main-action");
    assert_eq!(last_sent(), Some(cubby_proto::Request::Update(alpha)));
}

/// Play without updating heads More while an update waits, and starts the
/// build there now; a game without an update has no such row.
#[skaera::test]
fn play_without_updating_is_first_in_more(cx: &mut TestAppContext) {
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let (_, window) = open(
        cx,
        vec![with_update("alpha"), game(Source::Epic, "bravo", true)],
    );
    click(window, tile("alpha"));
    click(window, "more");
    assert!(heard(
        window,
        skaera::Role::MenuItem,
        "Play without updating"
    ));
    click(window, "more-menu-row-0");
    assert_eq!(last_sent(), Some(cubby_proto::Request::Launch(alpha)));

    click(window, "back");
    click(window, tile("bravo"));
    assert!(heard(window, skaera::Role::Button, "Play"));
    click(window, "more");
    assert!(heard(window, skaera::Role::MenuItem, "Show game files"));
    assert!(!heard(
        window,
        skaera::Role::MenuItem,
        "Play without updating"
    ));
}

/// While it updates, the main button fills as it goes, with Pause beside
/// it, and nothing offers to play; once it's done, it's Play again.
#[skaera::test]
fn an_update_under_way_fills_the_main_button(cx: &mut TestAppContext) {
    let downloading = JobState::Running(Progress {
        phase: ProgressPhase::Downloading,
        done: ByteCount(420),
        total: ByteCount(1000),
        network_per_second: ByteCount(0),
    });
    let (cubby, window) = open_with_jobs(
        cx,
        vec![with_update("alpha")],
        vec![alpha_updating(downloading)],
    );
    click(window, tile("alpha"));
    assert!(window.debug_bounds("main-action").is_none());
    assert!(window.debug_bounds("job-progress").is_some());
    assert!(heard(window, skaera::Role::Button, "42%"));
    click(window, "pause-job");
    assert_eq!(last_sent(), Some(cubby_proto::Request::Pause(JobId(5))));
    click(window, "more");
    assert!(
        !heard(window, skaera::Role::MenuItem, "Play without updating"),
        "its files are being changed"
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    // Done: the job's over and the game is the new build.
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut job = alpha_updating(JobState::Finished);
            job.ended = Some(cubby_core::UnixTime::now());
            store.apply_for_test(cubby_proto::Event::JobChanged(job), cx);
            store.apply_for_test(
                cubby_proto::Event::GameChanged(Box::new(game(Source::Epic, "alpha", true))),
                cx,
            );
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("job-progress").is_none());
    assert!(window.debug_bounds("main-action").is_some());
    assert!(heard(window, skaera::Role::Button, "Play"));
}

/// A paused update can wait while the build there now is played.
#[skaera::test]
fn a_paused_update_still_lets_the_game_be_played(cx: &mut TestAppContext) {
    let paused = JobState::Paused(Progress {
        phase: ProgressPhase::Downloading,
        done: ByteCount(420),
        total: ByteCount(1000),
        network_per_second: ByteCount(0),
    });
    let (_, window) = open_with_jobs(cx, vec![with_update("alpha")], vec![alpha_updating(paused)]);
    click(window, tile("alpha"));
    assert!(window.debug_bounds("job-progress").is_some());
    assert!(window.debug_bounds("resume-job").is_some());
    click(window, "more");
    assert!(heard(
        window,
        skaera::Role::MenuItem,
        "Play without updating"
    ));
}

#[skaera::test]
fn a_queued_job_drags_to_a_new_place(cx: &mut TestAppContext) {
    use skaera::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px};
    let mut jobs = sample_jobs();
    jobs.push(Job {
        ended: None,
        id: JobId(4),
        kind: JobKind::Runner {
            name: "GE-Proton10-25".into(),
        },
        state: JobState::Queued,
    });
    let (_, window) = open_with_jobs(cx, library(), jobs);
    click(window, "place-Downloads");
    let from = window.debug_bounds("queued-2").unwrap().center();
    let onto = window.debug_bounds("queued-4").unwrap().center();
    window.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: from,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    for at in [from + point(px(0.), px(8.)), onto] {
        window.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
    }
    window.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: onto,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    window.run_until_parked();
    // The drop asks the service to move the job. With no service behind
    // this test's store, the request is refused, and says so.
    assert!(window.debug_bounds("toast").is_some());
}

#[skaera::test]
fn the_downloads_limit_is_the_speed_limit_preference(cx: &mut TestAppContext) {
    let (_, window) = open_with_jobs(cx, library(), sample_jobs());
    click(window, "place-Downloads");
    assert!(window.debug_bounds("downloads-limit").is_some());
}

#[skaera::test]
fn an_empty_queue_says_so(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    assert!(window.debug_bounds("place-Downloads-count").is_none());
    assert!(window.debug_bounds("current-download").is_none());
    click(window, "place-Downloads");
    assert!(window.debug_bounds("downloads").is_none());
    assert!(window.debug_bounds("now").is_none());
}

#[skaera::test]
fn a_notice_can_be_dismissed(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "main-action");
    assert!(window.debug_bounds("toast").is_some());
    let notice = window.debug_bounds("toast").unwrap();
    // The dismiss button sits at the notice's right end.
    let at = skaera::point(notice.right() - skaera::px(20.), notice.center().y);
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("toast").is_none());
}

/// Presses one of the mouse's side buttons over the window.
fn side_button(window: &mut VisualTestContext, direction: skaera::NavigationDirection) {
    // Over the page's header, or the sidebar where a page has none (a
    // profile).
    let at = window
        .debug_bounds("header")
        .or_else(|| window.debug_bounds("place-Friends"))
        .unwrap()
        .center();
    window.simulate_event(skaera::MouseDownEvent {
        button: skaera::MouseButton::Navigate(direction),
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    window.run_until_parked();
}

#[skaera::test]
fn the_mouse_goes_back_and_forward_within_the_place(cx: &mut TestAppContext) {
    use skaera::NavigationDirection::{Back, Forward};
    let (_, window) = open(cx, library());
    click(window, "place-Local");
    click(window, tile("charlie"));
    click(window, "tab-Settings");
    assert!(window.debug_bounds("game-page").is_some());
    // Back from the game: the place it was opened from.
    let at = window.debug_bounds("game-page").unwrap().center();
    window.simulate_event(skaera::MouseDownEvent {
        button: skaera::MouseButton::Navigate(Back),
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    window.run_until_parked();
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(shown(window), ["charlie"]);
    // Back again goes nowhere: All games was another place.
    side_button(window, Back);
    assert_eq!(shown(window), ["charlie"]);
    // Forward: the game, on the tab it was left on.
    side_button(window, Forward);
    assert!(window.debug_bounds("game-page").is_some());
    assert!(
        window.debug_bounds("setting-mangohud").is_some(),
        "on Settings"
    );
    // Alt+Left goes back too.
    window.simulate_keystrokes("alt-left");
    window.run_until_parked();
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(shown(window), ["charlie"]);
}

#[skaera::test]
fn going_back_never_lands_on_a_game_or_another_place(cx: &mut TestAppContext) {
    use skaera::NavigationDirection::{Back, Forward};
    let (_, window) = open(cx, library());
    // Back on the page is the mouse's back: once in the library, back again
    // goes nowhere.
    click(window, tile("alpha"));
    click(window, "back");
    assert!(window.debug_bounds("game-page").is_none());
    side_button(window, Back);
    assert!(window.debug_bounds("game-page").is_none());
    // The game is forward.
    side_button(window, Forward);
    assert!(window.debug_bounds("game-page").is_some());
    // Leaving a game for another place starts that place's history: back
    // stays there.
    click(window, "place-Local");
    side_button(window, Back);
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(shown(window), ["charlie"]);
    side_button(window, Forward);
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(shown(window), ["charlie"]);
}

/// An extra this computer can't have (MangoHud on ARM) has no switches.
#[skaera::test]
fn an_extra_not_made_for_this_computer_is_not_offered(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.drop_tool_for_test("MangoHud");
            cx.notify();
        })
    });
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    assert!(window.debug_bounds("setting-gamescope").is_some());
    assert!(window.debug_bounds("setting-mangohud").is_none());
}

/// Moves two fingers on the touchpad over `at` by each of `by`, a sixtieth of
/// a second apart, and leaves them there.
fn fingers(window: &mut VisualTestContext, at: skaera::Point<skaera::Pixels>, by: &[(f32, f32)]) {
    for (x, y) in by {
        crate::view::motion::advance(std::time::Duration::from_millis(16));
        window.simulate_event(skaera::ScrollWheelEvent {
            position: at,
            delta: skaera::ScrollDelta::Pixels(skaera::point(skaera::px(*x), skaera::px(*y))),
            touch_phase: skaera::TouchPhase::Moved,
            ..Default::default()
        });
        window.run_until_parked();
    }
}

/// Lifts them, after holding still a moment, and waits for what's moving.
fn lift(window: &mut VisualTestContext, at: skaera::Point<skaera::Pixels>) {
    crate::view::motion::advance(std::time::Duration::from_millis(300));
    window.simulate_event(skaera::ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Pixels(skaera::Point::default()),
        touch_phase: skaera::TouchPhase::Ended,
        ..Default::default()
    });
    for _ in 0..60 {
        crate::view::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }
}

/// The page follows the fingers, the library under it, and Back is only
/// gone to once it's past half way; left again, the game comes back.
#[skaera::test]
fn a_swipe_goes_back_from_a_game_and_forward_to_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    assert!(window.debug_bounds(tile("alpha")).is_none());
    let page = window.debug_bounds("game-page").unwrap();
    let at = page.center();
    let step = f32::from(page.size.width) / 10.;
    // A third of the way: it's followed, and comes back.
    fingers(window, at, &[(step, 0.); 3]);
    let moved = window.debug_bounds("game-page").unwrap();
    assert!((f32::from(moved.left() - page.left()) - step * 3.).abs() < 1.);
    assert_eq!(moved.size, page.size);
    let under = window
        .debug_bounds(tile("alpha"))
        .expect("the library is under it");
    lift(window, at);
    assert_eq!(window.debug_bounds("game-page").unwrap(), page);
    assert!(window.debug_bounds(tile("alpha")).is_none());
    // Most of the way: back in the library, which was laid out as it is.
    fingers(window, at, &[(step, 0.); 7]);
    lift(window, at);
    assert!(window.debug_bounds("game-page").is_none());
    assert_eq!(window.debug_bounds(tile("alpha")).unwrap().size, under.size);
    // There's nothing further back.
    fingers(window, at, &[(step, 0.); 7]);
    lift(window, at);
    assert!(window.debug_bounds(tile("alpha")).is_some());
    // Forward, the game comes in with the fingers over the library, and goes
    // again if it's let go of too soon.
    fingers(window, at, &[(-step, 0.); 3]);
    let coming = window
        .debug_bounds("game-page")
        .expect("the game is coming in");
    assert!((f32::from(coming.left() - page.left()) - step * 7.).abs() < 1.);
    assert_eq!(coming.size, page.size);
    assert!(window.debug_bounds(tile("alpha")).is_some());
    lift(window, at);
    assert!(window.debug_bounds("game-page").is_none());
    // Most of the way: there, where it was drawn coming.
    fingers(window, at, &[(-step, 0.); 7]);
    lift(window, at);
    assert_eq!(window.debug_bounds("game-page").unwrap(), page);
    assert!(window.debug_bounds(tile("alpha")).is_none());
}

/// Scrolling down the page, however crookedly, isn't a swipe, and one that is
/// doesn't scroll it.
#[skaera::test]
fn a_game_page_scrolls_or_swipes_never_both(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    let cover = window.debug_bounds("cover").unwrap();
    let at = window.debug_bounds("game-page").unwrap().center();
    fingers(window, at, &[(15., -30.), (40., -20.), (60., -20.)]);
    let scrolled = window.debug_bounds("cover").unwrap();
    assert_eq!(scrolled.left(), cover.left());
    assert!(scrolled.top() < cover.top());
    lift(window, at);
    let scrolled = window.debug_bounds("cover").unwrap();
    fingers(window, at, &[(40., 0.), (30., -40.)]);
    let swiped = window.debug_bounds("cover").unwrap();
    assert_eq!(swiped.top(), scrolled.top());
    assert_eq!(swiped.left() - scrolled.left(), skaera::px(70.));
    lift(window, at);
    assert_eq!(window.debug_bounds("cover").unwrap(), scrolled);
}

/// A dialog over the page keeps swipes from it.
#[skaera::test]
fn a_swipe_over_a_dialog_leaves_the_page(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    let page = window.debug_bounds("game-page").unwrap();
    window.simulate_keystrokes("ctrl-,");
    window.run_until_parked();
    assert!(window.debug_bounds("settings").is_some());
    fingers(window, page.center(), &[(200., 0.); 4]);
    assert_eq!(window.debug_bounds("game-page").unwrap(), page);
}

#[skaera::test]
fn back_and_close_stay_put_as_a_game_page_scrolls(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    // Settings: long enough to scroll.
    click(window, "tab-Settings");
    let back = window.debug_bounds("back").unwrap();
    let cover = window.debug_bounds("cover").unwrap();
    let at = window.debug_bounds("game-page").unwrap().center();
    window.simulate_event(skaera::ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Pixels(skaera::point(skaera::px(0.), skaera::px(-400.))),
        ..Default::default()
    });
    window.run_until_parked();
    // The page moved up under the header; Back didn't.
    assert!(window.debug_bounds("cover").unwrap().top() < cover.top());
    assert_eq!(window.debug_bounds("back").unwrap(), back);
}

/// Covers of one fixed size left wide gaps between them at some widths.
#[skaera::test]
fn covers_keep_the_space_between_them_as_the_window_resizes(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    for width in [1400., 1200., 1000., 900., 820., 760.] {
        window.simulate_resize(skaera::size(skaera::px(width), skaera::px(700.)));
        window.run_until_parked();
        let mut tiles =
            ["alpha", "bravo", "charlie"].map(|game| window.debug_bounds(tile(game)).unwrap());
        tiles.sort_by_key(|tile| (tile.top(), tile.left()));
        let gap = f32::from(tiles[1].left() - tiles[0].right());
        assert!((24. ..26.).contains(&gap), "{gap} between them at {width}");
    }
}

#[skaera::test]
fn going_to_another_place_closes_search(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, "search");
    window.simulate_input("alp");
    window.run_until_parked();
    click(window, "place-Local");
    window.update(|_, cx| assert!(!cubby.read(cx).searching()));
    assert_eq!(shown(window), ["charlie"]);
    // Back to All games: no search left behind.
    click(window, "place-All games");
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
    // A game opened from search, and Back: the search is still there.
    click(window, "search");
    window.simulate_input("alp");
    window.run_until_parked();
    click(window, tile("alpha"));
    click(window, "back");
    window.update(|_, cx| assert!(cubby.read(cx).searching()));
    assert_eq!(shown(window), ["alpha"]);
}

#[skaera::test]
fn escape_closes_search_from_anywhere(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, "search");
    window.simulate_input("alp");
    window.run_until_parked();
    // The caret leaves the field, to the window.
    window.update(|window, cx| cubby.read(cx).refocus(window));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(!cubby.read(cx).searching()));
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
}

/// Closed, the search lights nothing that wasn't lit as it opened.
#[skaera::test]
fn closing_search_lights_only_what_was_lit(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let lit = |window: &mut VisualTestContext| {
        window.run_until_parked();
        window.update(|window, _| window.focus_visible())
    };
    window.simulate_keystrokes("ctrl-f escape");
    assert!(!lit(window), "the first game isn’t lit");
    window.simulate_keystrokes("ctrl-f");
    window.simulate_input("alp");
    window.simulate_keystrokes("ctrl-f");
    assert!(!lit(window), "nor after typing");
    window.simulate_keystrokes("right");
    assert!(lit(window), "an arrow lights it");
    window.simulate_keystrokes("ctrl-f escape");
    assert!(lit(window), "back to what was lit");
}

#[skaera::test]
fn ctrl_f_closes_search_when_it_is_open(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.simulate_keystrokes("ctrl-f");
    window.run_until_parked();
    window.update(|_, cx| assert!(cubby.read(cx).searching()));
    window.simulate_input("alp");
    window.simulate_keystrokes("ctrl-f");
    window.run_until_parked();
    window.update(|_, cx| assert!(!cubby.read(cx).searching()));
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
}

#[skaera::test]
fn search_opens_a_row_under_the_header_and_closes_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    assert!(window.debug_bounds("search-row").is_none());
    click(window, "search");
    // The row opens under the header, over 180 ms.
    std::thread::sleep(std::time::Duration::from_millis(250));
    window.update(|_, cx| cx.refresh_windows());
    window.run_until_parked();
    let header = window.debug_bounds("header").unwrap();
    let field = window.debug_bounds("library-search-field").unwrap();
    assert!(field.top() >= header.bottom());
    window.simulate_input("alp");
    window.run_until_parked();
    assert_eq!(shown(window), ["alpha"]);
    // The search button again closes it, emptying it.
    click(window, "search");
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
    // Once its 180 ms close has run, the row is gone.
    std::thread::sleep(std::time::Duration::from_millis(250));
    window.update(|_, cx| cx.refresh_windows());
    window.run_until_parked();
    assert!(window.debug_bounds("search-row").is_none());
}

#[skaera::test]
fn typing_over_the_library_starts_a_search(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    window.simulate_keystrokes("b");
    window.run_until_parked();
    assert!(window.debug_bounds("library-search-field").is_some());
    assert_eq!(shown(window), ["bravo"]);
    // The rest of what's typed goes into the field.
    window.simulate_input("rav");
    window.run_until_parked();
    assert_eq!(shown(window), ["bravo"]);
}

#[skaera::test]
fn typing_starts_a_search_after_a_press_on_a_place(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    // The sidebar's row takes the keyboard; typing still goes to search.
    click(window, "place-All games");
    window.simulate_keystrokes("b");
    window.run_until_parked();
    assert!(window.debug_bounds("library-search-field").is_some());
    assert_eq!(shown(window), ["bravo"]);
}

#[skaera::test]
fn typing_starts_a_search_when_nothing_has_the_keyboard(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    window.update(|window, _| window.blur());
    window.simulate_keystrokes("c");
    window.run_until_parked();
    assert_eq!(shown(window), ["charlie"]);
}

#[skaera::test]
fn ctrl_f_brings_the_caret_back_to_an_open_search(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.simulate_keystrokes("ctrl-f");
    window.simulate_input("alp");
    window.run_until_parked();
    // The caret leaves the field; Ctrl+F brings it back rather than
    // closing, with what's there selected, so typing replaces it.
    window.update(|window, cx| cubby.read(cx).refocus(window));
    window.simulate_keystrokes("ctrl-f");
    window.run_until_parked();
    window.update(|_, cx| assert!(cubby.read(cx).searching()));
    window.simulate_input("bra");
    window.run_until_parked();
    assert_eq!(shown(window), ["bravo"]);
}

#[skaera::test]
fn typing_in_search_narrows_the_grid(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, "search");
    window.simulate_input("alp");
    window.run_until_parked();
    assert_eq!(shown(window), ["alpha"]);
    // Every word must appear, in any order, ignoring case.
    window.simulate_input("ha z");
    window.run_until_parked();
    assert!(shown(window).is_empty());
    // Escape empties the search.
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(shown(window), ["alpha", "bravo", "charlie"]);
}

#[skaera::test]
fn ctrl_f_puts_the_caret_in_search(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    window.simulate_keystrokes("ctrl-f");
    window.simulate_input("CHAR");
    window.run_until_parked();
    assert_eq!(shown(window), ["charlie"]);
}

#[skaera::test]
fn launch_options_save_as_they_are_typed(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    // Down past the art, to the field.
    cubby.update(window, |cubby, cx| cubby.scroll_page_to_bottom(cx));
    window.run_until_parked();
    click(window, "arguments-field");
    window.simulate_input("-x 'two words'");
    window.run_until_parked();
    // Nothing goes until typing pauses...
    assert!(window.debug_bounds("toast").is_none());
    window
        .executor()
        .advance_clock(std::time::Duration::from_millis(600));
    window.run_until_parked();
    // ...then the change goes to the service; with none behind this test's
    // store, the refusal shows as a notice. The field stays as typed.
    assert!(window.debug_bounds("toast").is_some());
    assert!(window.debug_bounds("arguments-field").is_some());
}

#[skaera::test]
fn escape_keeps_and_saves_the_launch_options(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    // Down past the art, to the field.
    cubby.update(window, |cubby, cx| cubby.scroll_page_to_bottom(cx));
    window.run_until_parked();
    click(window, "arguments-field");
    window.simulate_input("-dx12");
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    // Saved at once, without waiting for the pause.
    assert!(window.debug_bounds("toast").is_some());
}

#[skaera::test]
fn an_untouched_field_saves_nothing(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    click(window, "arguments-field");
    window.simulate_keystrokes("escape");
    window
        .executor()
        .advance_clock(std::time::Duration::from_millis(600));
    window.run_until_parked();
    assert!(window.debug_bounds("toast").is_none());
}

fn played(mut game: Game, hours: u64, days_ago: u64) -> Game {
    game.playtime.total = std::time::Duration::from_secs(hours * 3600);
    game.playtime.last_played = Some(cubby_core::UnixTime(1_000_000_000 - days_ago * 86_400));
    game
}

fn order(window: &mut VisualTestContext) -> Vec<&'static str> {
    let mut keys: Vec<(&'static str, f32, f32)> = ["alpha", "bravo", "charlie"]
        .into_iter()
        .filter_map(|key| {
            let bounds = window.debug_bounds(tile(key))?;
            Some((key, f32::from(bounds.top()), f32::from(bounds.left())))
        })
        .collect();
    keys.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
    keys.into_iter().map(|(key, ..)| key).collect()
}

#[skaera::test]
fn sort_orders_the_grid(cx: &mut TestAppContext) {
    let games = vec![
        played(game(Source::Epic, "alpha", true), 5, 30),
        // All installed, so the sort alone orders them.
        played(game(Source::Epic, "bravo", true), 50, 10),
        played(game(Source::Imported, "charlie", true), 1, 1),
    ];
    let (cubby, window) = open(cx, games);
    assert_eq!(order(window), ["alpha", "bravo", "charlie"]);
    for (sort, expected) in [
        (
            crate::view::Sort::RecentlyPlayed,
            ["charlie", "bravo", "alpha"],
        ),
        (crate::view::Sort::MostPlayed, ["bravo", "alpha", "charlie"]),
    ] {
        window
            .update(|window, cx| cubby.update(cx, |cubby, cx| cubby.choose_sort(sort, window, cx)));
        window.run_until_parked();
        assert_eq!(order(window), expected, "{sort:?}");
    }
}

#[skaera::test]
fn the_sort_button_opens_a_menu_and_a_press_elsewhere_closes_it(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let at = window.debug_bounds("sort").unwrap().center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| assert!(cubby.read(cx).menu_open(), "the menu opened"));
    // A press on a cover only closes the menu; the cover doesn't open.
    click(window, tile("alpha"));
    window.update(|_, cx| assert!(!cubby.read(cx).menu_open(), "the menu closed"));
    assert!(window.debug_bounds("game-page").is_none());
}

#[skaera::test]
fn the_wheel_under_an_open_menu_closes_it_and_scrolls_nothing(cx: &mut TestAppContext) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase};
    let games = (0..80)
        .map(|n| game(Source::Epic, &format!("game{n:03}"), true))
        .collect();
    let (cubby, window) = open(cx, games);
    let first = tile("game000");
    let before = window.debug_bounds(first).unwrap();
    let at = window.debug_bounds("sort").unwrap().center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| assert!(cubby.read(cx).menu_open(), "the menu opened"));
    let over = before.center();
    window.simulate_mouse_move(over, None, Modifiers::default());
    window.simulate_event(ScrollWheelEvent {
        position: over,
        delta: ScrollDelta::Pixels(skaera::point(skaera::px(0.), skaera::px(-400.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    window.run_until_parked();
    window.update(|_, cx| assert!(!cubby.read(cx).menu_open(), "the menu closed"));
    assert_eq!(
        window.debug_bounds(first).unwrap(),
        before,
        "nothing scrolled"
    );
}

#[skaera::test]
fn adding_a_program_asks_for_its_title(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|window, cx| {
        cubby.update(cx, |cubby, cx| {
            cubby.test_add_game("/games/Lowland/Lowland-Signal.exe".into(), window, cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("add-game-dialog").is_some());
    click(window, "confirm-add");
    // The dialog closes and the import goes to the service; with none behind
    // this test's store, the refusal shows as a notice.
    assert!(window.debug_bounds("add-game-dialog").is_none());
    assert!(window.debug_bounds("toast").is_some());
}

#[skaera::test]
fn add_game_offers_a_flatpak_or_a_program(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, library());
    click(window, "add-game");
    assert!(window.debug_bounds("add-flatpak").is_some());
    assert!(window.debug_bounds("add-program").is_some());
    click(window, "add-flatpak");
    // The Flatpak step, with a way back to the choice.
    assert!(window.debug_bounds("add-program").is_none());
    click(window, "add-back");
    assert!(window.debug_bounds("add-program").is_some());
    click(window, "add-game-dialog-close");
    assert!(window.debug_bounds("add-game-dialog").is_none());
}

#[skaera::test]
fn flatpak_picker_scrolls_only_when_it_needs_to(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let mut present = |count| {
        let list = (0..count)
            .map(|i| cubby_proto::Flatpak {
                app: format!("games.Game{i}"),
                name: format!("Game {i}"),
                icon: None,
                added: i == 0,
            })
            .collect();
        cubby.update(window, |cubby, cx| cubby.test_flatpak_list(list, cx));
        window.run_until_parked();
        assert!(
            window
                .a11y_tree()
                .iter()
                .any(|node| node.label() == Some("Added") && node.is_disabled()),
            "the already added Flatpak must be disabled"
        );
        // The overlay uses the range measured at the preceding layout.
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        (
            window.debug_bounds("flatpak-list").unwrap().size.height,
            window.debug_bounds("flatpak-list-scrollbar").is_some(),
        )
    };
    let (short, bar) = present(1);
    assert!(short > skaera::px(0.) && short < skaera::px(360.) && !bar);
    let (long, bar) = present(20);
    assert!(
        long > short && long <= skaera::px(360.) && bar,
        "{long:?} {bar}"
    );
}

#[skaera::test]
fn local_shows_only_once_there_are_local_games(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, vec![game(Source::Epic, "alpha", true)]);
    assert!(window.debug_bounds("place-Local").is_none());
    let (_cubby, window) = open(cx, library());
    assert!(window.debug_bounds("place-Local").is_some());
}

/// A cover stays still under the pointer, and a click opens its page.
#[skaera::test]
fn a_cover_stays_still_under_the_pointer(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let rest = window.debug_bounds("cover-epic:alpha").unwrap();
    let over = window.debug_bounds(tile("alpha")).unwrap().center();
    window.simulate_mouse_move(over, None, Modifiers::default());
    window.run_until_parked();
    frames(&cubby, window, 32);
    assert_eq!(window.debug_bounds("cover-epic:alpha").unwrap(), rest);
    click(window, tile("alpha"));
    assert!(window.debug_bounds("game-page").is_some());
}

#[skaera::test]
fn escape_closes_the_add_game_dialog(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|window, cx| {
        cubby.update(cx, |cubby, cx| {
            cubby.test_add_game("/games/x/start.sh".into(), window, cx)
        })
    });
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("add-game-dialog").is_none());
    assert!(window.debug_bounds("toast").is_none());
}

#[skaera::test]
fn game_tabs_switch_and_suit_the_game(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("alpha"));
    // No Add-ons tab until it's known to have some.
    assert!(window.debug_bounds("tab-Add-ons").is_none());
    with_an_add_on(&cubby, window, &GameId::new(Source::Epic, "alpha").unwrap());
    // An Epic game: Overview first, and the store's tabs (Achievements has
    // its own test: `achievements_are_there_from_the_start_and_fill_in`).
    assert!(window.debug_bounds("overview").is_some());
    for (tab, content) in [
        ("tab-Saves", "saves"),
        ("tab-Add-ons", "add-ons"),
        ("tab-Settings", "arguments-field"),
        ("tab-Overview", "overview"),
    ] {
        click(window, tab);
        assert!(
            window.debug_bounds(content).is_some(),
            "{tab} shows {content}"
        );
    }
    // An imported game has no store, so no Achievements; its Saves are
    // those on this computer.
    click(window, "back");
    click(window, tile("charlie"));
    assert!(window.debug_bounds("tab-Overview").is_some());
    // Installed, it has a Saves tab: its saves on this computer.
    assert!(window.debug_bounds("tab-Saves").is_some());
    assert!(window.debug_bounds("tab-Achievements").is_none());
}

#[skaera::test]
fn compatibility_shows_which_extras_are_installed(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    open_settings(window);
    click(window, "settings-compatibility");
    assert!(window.debug_bounds("compatibility").is_some());
    for tool in ["tool-Gamescope", "tool-MangoHud", "tool-GameMode"] {
        assert!(window.debug_bounds(tool).is_some(), "{tool}");
    }
    assert!(window.debug_bounds("default-proton").is_some());
}

/// A missing tool that's a Flatpak extension offers its install command,
/// copied for a terminal, and says so.
#[skaera::test]
fn a_missing_extension_copies_its_install_command(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    open_settings(window);
    click(window, "settings-compatibility");
    click(window, "install-Gamescope");
    let copied = window
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text());
    assert!(
        copied.as_deref().is_some_and(|text| text
            .starts_with("flatpak install flathub org.freedesktop.Platform.VulkanLayer.gamescope")),
        "{copied:?}"
    );
    assert!(window.debug_bounds("toast").is_some());
}

/// Once an install command is copied, a card offers to restart Cubby so it
/// sees the new extension (option C); pressed while a game runs, it says
/// it waits for that.
#[skaera::test]
fn a_copied_install_offers_a_restart_that_waits_for_play(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    open_settings(window);
    click(window, "settings-compatibility");
    assert!(window.debug_bounds("restart-card").is_none());
    click(window, "install-Gamescope");
    assert!(window.debug_bounds("restart-card").is_some());
    let alpha = library()[0].id.clone();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::GameStarted(alpha), cx)
        })
    });
    window.run_until_parked();
    click(window, "restart-card-button");
    // Asked of the service (refused here, with none behind the store); the
    // card now says it waits for the game, with no button.
    assert!(window.debug_bounds("restart-card-button").is_none());
    assert!(cubby.update(window, |cubby, _| cubby.restart_asked));
}

#[skaera::test]
fn settings_change_through_the_service(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    open_settings(window);
    assert!(window.debug_bounds("settings").is_some());
    // With no service behind this test's store, a change is refused and
    // says so; with one, it shows when the service confirms it.
    click(window, "preference-auto-update-epic");
    assert!(window.debug_bounds("toast").is_some());
}

/// About Cubby opens from the foot of Settings with the version, its pages
/// open and Back returns, and Escape closes it.
#[skaera::test]
fn about_opens_from_settings_and_its_pages_come_back(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, "main-menu");
    click(window, "main-menu-menu-menu-about");
    assert!(window.debug_bounds("about").is_some());
    // The version, in its pill and first among the details to copy.
    assert!(window.debug_bounds("about-version").is_some());
    let details = cubby.update(window, |cubby, _| cubby.about.clone().unwrap().details);
    assert_eq!(
        details[0],
        (
            "Version".into(),
            format!("Cubby {}", env!("CARGO_PKG_VERSION")).into()
        )
    );
    click(window, "about-new");
    assert!(window.debug_bounds("about-page-What’s new").is_some());
    assert!(window.debug_bounds("about-main").is_none());
    click(window, "about-back");
    assert!(window.debug_bounds("about-main").is_some());
    assert!(window.debug_bounds("about-page-What’s new").is_none());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("about").is_none());
    assert!(cubby.update(window, |cubby, _| cubby.about.is_none()));
}

/// A pressed notification shows its game's page, or Downloads for a
/// failure, whatever the window was showing.
#[skaera::test]
fn a_pressed_notification_shows_its_page(cx: &mut TestAppContext) {
    let (cubby, window) = open_with_jobs(cx, library(), sample_jobs());
    open_settings(window);
    let show = |what: cubby_proto::Shown, window: &mut VisualTestContext| {
        cubby.update(window, |cubby, cx| {
            cubby.store_for_test().update(cx, |store, cx| {
                store.apply_for_test(cubby_proto::Event::Show { what, token: None }, cx)
            })
        });
        window.run_until_parked();
    };
    let alpha = library()[0].id.clone();
    show(cubby_proto::Shown::Game(alpha), window);
    assert!(window.debug_bounds("game-page").is_some());
    show(cubby_proto::Shown::Downloads, window);
    assert!(window.debug_bounds("game-page").is_none());
    assert!(window.debug_bounds("downloads").is_some());
}

/// Updates are chosen per store: a switch for each one signed in to, and
/// none for a store that isn't.
#[skaera::test]
fn each_store_signed_in_to_has_its_own_update_switch(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_steam(&cubby, window);
    open_settings(window);
    assert!(window.debug_bounds("preference-auto-update-epic").is_some());
    assert!(
        window
            .debug_bounds("preference-auto-update-steam")
            .is_none()
    );
}

/// A game's own Updates choice: a menu of like its store, always, or only
/// when asked, sent to the service when picked. Imported games have none.
#[skaera::test]
fn a_game_chooses_how_it_updates(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    cubby.update(window, |cubby, cx| cubby.scroll_page_to_bottom(cx));
    window.run_until_parked();
    let at = window
        .debug_bounds("game-updates")
        .expect("the Updates menu")
        .center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    assert!(cubby.update(window, |cubby, _| cubby.menu_open()));
    assert!(window.debug_bounds("menu-row-2").is_some());
    // "Only when I ask": with no service behind this test's store, the
    // change is refused and says so.
    click(window, "menu-row-2");
    assert!(window.debug_bounds("toast").is_some());

    window.simulate_keystrokes("escape");
    click(window, "place-Local");
    click(window, tile("charlie"));
    click(window, "tab-Settings");
    assert!(window.debug_bounds("game-updates").is_none());
}

/// A page's controls stay inside their sections, never pushed to the
/// window's edge by long text beside them.
#[skaera::test]
fn page_controls_stay_inside_their_sections(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    open_settings(window);
    click(window, "settings-compatibility");
    let section = window.debug_bounds("group-Proton").unwrap();
    let pill = window.debug_bounds("default-proton").unwrap();
    assert!(
        pill.right() <= section.right() && pill.left() >= section.left(),
        "{pill:?} sits inside {section:?}"
    );
    let status = window.debug_bounds("status-card").unwrap();
    assert!(status.right() <= section.right() + skaera::px(0.5));
    for tool in ["tool-Gamescope", "tool-MangoHud", "tool-GameMode"] {
        let tile = window.debug_bounds(tool).unwrap();
        assert!(tile.right() <= section.right() + skaera::px(0.5), "{tool}");
    }
}

/// How long the window's own work takes for the moves people make most, in
/// a large library: opening a game, changing its tab, going back, scrolling
/// the grid. Run with `cargo test --release -p cubby --features ui-tests
/// -- --ignored --nocapture timings`; Skaera's test platform builds, lays out
/// and paints every frame as the real one does, without the GPU.
#[skaera::test]
#[ignore]
fn timings(cx: &mut TestAppContext) {
    use std::time::Instant;
    let games: Vec<Game> = (0..500)
        .map(|n| game(Source::Epic, &format!("game{n:03}"), n % 2 == 0))
        .collect();
    let (_, window) = open(cx, games);
    let time =
        |label: &str, window: &mut VisualTestContext, act: &dyn Fn(&mut VisualTestContext)| {
            let mut runs = Vec::new();
            for _ in 0..20 {
                let start = Instant::now();
                act(window);
                runs.push(start.elapsed().as_secs_f64() * 1000.);
                // Undo, untimed, where the move needs it.
            }
            runs.sort_by(f64::total_cmp);
            eprintln!(
                "{label:<28} median {:>7.2} ms  worst {:>7.2} ms",
                runs[10], runs[19]
            );
        };
    time("redraw library", window, &|w| {
        w.update(|_, cx| cx.refresh_windows());
        w.run_until_parked();
    });
    time("open game, then back", window, &|w| {
        click(w, tile("game000"));
        click(w, "back");
    });
    click(window, tile("game000"));
    time("switch tab", window, &|w| {
        click(w, "tab-Settings");
        click(w, "tab-Overview");
    });
    click(window, "back");
    time("choose a place", window, &|w| {
        click(w, "place-Favourites");
        click(w, "place-All games");
    });
    let at = window.debug_bounds("header").unwrap().center()
        + skaera::point(skaera::px(0.), skaera::px(200.));
    time("scroll the grid", window, &|w| {
        w.simulate_event(skaera::ScrollWheelEvent {
            position: at,
            delta: skaera::ScrollDelta::Pixels(skaera::point(skaera::px(0.), skaera::px(-40.))),
            ..Default::default()
        });
        w.run_until_parked();
    });
}

#[skaera::test]
fn signing_in_to_epic_happens_in_its_store_and_can_be_left(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, Vec::new());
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
                sign_in_answer: Some("https://store.example/answer".into()),
                sign_in_hosts: Vec::new(),
            });
            store.set_services_for_test(services);
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(Source::Epic, Default::default()),
                cx,
            )
        })
    });
    open_settings(window);
    // Sign in goes to the store, where the sign-in page opens. With no
    // daemon, the page can't be had, and a notice says so.
    click(window, "sign-in-epic");
    assert!(cubby.update(window, |cubby, _| cubby.shows_store_of(Source::Epic)));
    assert!(window.debug_bounds("toast").is_some());
    // Waiting for the page's answer: the row says where, with Cancel.
    cubby.update(window, |cubby, cx| {
        cubby.await_store_sign_in(Source::Epic, cx)
    });
    open_settings(window);
    assert!(window.debug_bounds("cancel-sign-in").is_some());
    assert!(window.debug_bounds("sign-in-epic").is_none());
    // The page's answer goes to the service; with none to take it, the row
    // says why and waits on.
    cubby.update(window, |cubby, cx| {
        cubby.sign_in_answer("{\"authorizationCode\":\"x\"}".into(), cx)
    });
    window.run_until_parked();
    assert!(window.debug_bounds("sign-in-error").is_some());
    assert!(window.debug_bounds("cancel-sign-in").is_some());
    click(window, "cancel-sign-in");
    assert!(window.debug_bounds("cancel-sign-in").is_none());
    assert!(window.debug_bounds("sign-in-epic").is_some());
}

/// A Steam-like service beside Epic: signed in with a password or QR
/// code, its games installed in its own app.
fn with_steam(cubby: &Entity<Cubby>, window: &mut VisualTestContext) {
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut services = store.services().to_vec();
            services.push(cubby_proto::ServiceInfo {
                source: Source::Steam,
                name: "Steam".into(),
                badge: "STEAM".into(),
                icon: "steam".into(),
                features: cubby_proto::Features::default(),
                shop: None,
                sign_in: cubby_proto::SignInWay::PasswordOrQr,
                add_friend_by: "Friend code".into(),
            });
            store.set_services_for_test(services);
            cx.notify();
        })
    });
    window.run_until_parked();
}

fn sign_in_event(
    cubby: &Entity<Cubby>,
    window: &mut VisualTestContext,
    step: cubby_proto::SignInStep,
) {
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::SignIn(Source::Steam, step), cx)
        })
    });
    window.run_until_parked();
}

#[skaera::test]
fn signing_in_with_a_password_or_qr_code_follows_what_the_service_asks(cx: &mut TestAppContext) {
    use cubby_proto::SignInStep;
    let (cubby, window) = open(cx, Vec::new());
    with_steam(&cubby, window);
    open_settings(window);
    click(window, "sign-in-steam");
    let shows = |window: &mut VisualTestContext| {
        cubby.update(window, |cubby, _| cubby.password_sign_in_shows())
    };
    assert_eq!(shows(window), Some("form"));
    assert!(window.debug_bounds("sign-in-name").is_some());
    assert!(window.debug_bounds("sign-in-password").is_some());
    let submit = window.debug_bounds("send-password").unwrap();
    let cancel = window.debug_bounds("password-sign-in-cancel").unwrap();
    assert_eq!(submit.top(), cancel.top());
    assert!(submit.bottom() <= window.debug_bounds("sign-in-name").unwrap().top());
    // The QR code the service gives is drawn; the form stays.
    sign_in_event(
        &cubby,
        window,
        SignInStep::Qr("https://s.team/q/1/2".into()),
    );
    assert_eq!(shows(window), Some("form"));
    // Steam Guard: approval in the app, or a code instead.
    sign_in_event(&cubby, window, SignInStep::NeedsApproval { or_code: true });
    assert_eq!(shows(window), Some("approval"));
    assert!(window.debug_bounds("send-password").is_none());
    click(window, "use-a-code");
    assert_eq!(shows(window), Some("code"));
    assert!(window.debug_bounds("sign-in-code").is_some());
    // Done: the dialog closes.
    sign_in_event(&cubby, window, SignInStep::Done);
    assert_eq!(shows(window), None);
    // Escape closes it too.
    click(window, "sign-in-steam");
    assert_eq!(shows(window), Some("form"));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(shows(window), None);
}

#[skaera::test]
fn a_failed_sign_in_says_why_and_starts_over(cx: &mut TestAppContext) {
    use cubby_proto::SignInStep;
    let (cubby, window) = open(cx, Vec::new());
    with_steam(&cubby, window);
    open_settings(window);
    click(window, "sign-in-steam");
    sign_in_event(
        &cubby,
        window,
        SignInStep::NeedsCode {
            email: Some("m•••@gmail.com".into()),
        },
    );
    assert_eq!(
        cubby.update(window, |cubby, _| cubby.password_sign_in_shows()),
        Some("code")
    );
    sign_in_event(
        &cubby,
        window,
        SignInStep::Failed("That took too long".into()),
    );
    assert_eq!(
        cubby.update(window, |cubby, _| cubby.password_sign_in_shows()),
        Some("form")
    );
}

#[skaera::test]
fn a_game_with_linux_and_windows_builds_offers_both(cx: &mut TestAppContext) {
    let mut both = game(Source::Epic, "alpha", false);
    both.platforms = vec![Platform::Linux, Platform::Windows];
    let (cubby, window) = open(cx, vec![both, game(Source::Epic, "bravo", false)]);
    click(window, tile("alpha"));
    click(window, "main-action");
    assert!(cubby.update(window, |cubby, _| cubby.install_open()));
    assert!(window.debug_bounds("build-linux").is_some());
    click(window, "build-windows");
    assert!(window.debug_bounds("build-windows").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    // One build: nothing to choose.
    click(window, "back");
    click(window, tile("bravo"));
    click(window, "main-action");
    assert!(window.debug_bounds("build-linux").is_none());
}

/// Your profile, left by Back, then a game opened, left by Back: Forward is
/// the game, not the profile from before it.
#[skaera::test]
fn forward_after_a_profile_then_a_game_is_the_game(cx: &mut TestAppContext) {
    use skaera::NavigationDirection::{Back, Forward};
    let (cubby, window) = open(cx, library());
    with_steam(&cubby, window);
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut services = store.services().to_vec();
            services[1].features.friends = true;
            store.set_services_for_test(services);
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(
                    Source::Steam,
                    cubby_proto::AccountState {
                        account: Some(cubby_proto::Account {
                            id: "76561197960287930".into(),
                            name: "Sam".into(),
                        }),
                        ..Default::default()
                    },
                ),
                cx,
            );
        })
    });
    window.run_until_parked();
    click(window, "account");
    click(window, "account-profile-steam");
    assert!(
        cubby
            .update(window, |cubby, _| cubby.profile_open())
            .is_some()
    );
    side_button(window, Back);
    assert!(
        cubby
            .update(window, |cubby, _| cubby.profile_open())
            .is_none()
    );
    // A swipe forward brings it in, without going there until it's let go.
    let at = window.debug_bounds(tile("alpha")).unwrap().center();
    fingers(window, at, &[(-60., 0.); 3]);
    assert!(window.debug_bounds("profile-page").is_some());
    let open = cubby.update(window, |cubby, _| cubby.profile_open());
    assert!(open.is_none());
    lift(window, at);
    assert!(window.debug_bounds("profile-page").is_none());
    click(window, tile("alpha"));
    side_button(window, Back);
    assert!(window.debug_bounds("game-page").is_none());
    side_button(window, Forward);
    assert!(
        cubby
            .update(window, |cubby, _| cubby.profile_open())
            .is_none()
    );
    assert!(window.debug_bounds("game-page").is_some());
}

#[skaera::test]
fn with_two_services_one_status_and_requests_choose_where(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_steam(&cubby, window);
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut services = store.services().to_vec();
            services[1].features.friends = true;
            store.set_services_for_test(services);
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(
                    Source::Steam,
                    cubby_proto::AccountState {
                        account: Some(cubby_proto::Account {
                            id: "76561197960287930".into(),
                            name: "Sam".into(),
                        }),
                        ..Default::default()
                    },
                ),
                cx,
            );
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    // The profile card at the header's end (option DU): a row for each
    // account opens its profile.
    click(window, "account");
    assert!(window.debug_bounds("account-card").is_some());
    assert!(window.debug_bounds("account-profile-epic").is_some());
    click(window, "account-profile-steam");
    assert!(!cubby.update(window, |cubby, _| cubby.account_open()));
    let shown = cubby.update(window, |cubby, _| cubby.profile_open());
    assert_eq!(shown.map(|person| person.source), Some(Source::Steam));
    click(window, "place-Friends");
    // Adding a friend asks which service first.
    click(window, "add-friend");
    assert!(window.debug_bounds("friend-source-epic").is_some());
    click(window, "friend-source-steam");
    assert!(window.debug_bounds("friend-source-steam").is_some());
}

#[skaera::test]
fn the_friends_title_sits_over_the_friends_list(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, library());
    click(window, "place-Friends");
    // Beside a conversation, "Friends" heads the list's lane, not both.
    let title = window.debug_bounds("page-title").unwrap();
    let page = window.debug_bounds("friends-page").unwrap();
    // The middle of the list, 340 wide.
    let lane = page.left() + skaera::px(340. / 2.);
    let off = (title.center().x - lane).abs();
    assert!(off < skaera::px(1.), "title {title:?} on page {page:?}");
}

#[skaera::test]
fn downloads_lists_updates_waiting_to_be_asked_for(cx: &mut TestAppContext) {
    let mut games = library();
    let alpha = games[0].id.clone();
    if let InstallState::Installed(installation) = &mut games[0].install {
        installation.update = Some("2.0".into());
    } else {
        games[0] = game(alpha.source(), "alpha", true);
        if let InstallState::Installed(installation) = &mut games[0].install {
            installation.update = Some("2.0".into());
        }
    }
    let (_cubby, window) = open(cx, games);
    // Not a library filter any more...
    assert!(window.debug_bounds("filter-Updates").is_none());
    // ...but in Downloads, with Update and Update all.
    click(window, "place-Downloads");
    assert!(window.debug_bounds("section-Updates").is_some());
    let selector = format!("update-{alpha}");
    let selector: &'static str = Box::leak(selector.into_boxed_str());
    assert!(window.debug_bounds(selector).is_some(), "{selector}");
    assert!(window.debug_bounds("update-all").is_some());
}

#[skaera::test]
fn a_game_getting_ready_shows_its_steps_until_it_starts(cx: &mut TestAppContext) {
    let mut games = library();
    let alpha = games[0].id.clone();
    games[0].install = cubby_core::InstallState::Installed(cubby_core::Installation {
        path: "/games/alpha".into(),
        platform: cubby_core::Platform::Windows,
        version: "1".into(),
        size: cubby_core::ByteCount(1),
        update: None,
        options: Vec::new(),
        tags: None,
    });
    let (cubby, window) = open(cx, games);
    click(window, tile("alpha"));
    assert!(window.debug_bounds("starting-card").is_none());
    let event =
        |event: cubby_proto::Event, cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
            cubby.update(window, |cubby, cx| {
                cubby
                    .store_for_test()
                    .update(cx, |store, cx| store.apply_for_test(event, cx))
            });
            window.run_until_parked();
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
    assert!(window.debug_bounds("starting-card").is_some());
    assert!(window.debug_bounds("show-log").is_some());
    // While it starts, a small stop sits beside Starting…; once it runs,
    // Stop takes Play's place instead.
    assert!(window.debug_bounds("stop-start").is_some());
    event(
        cubby_proto::Event::GameStarted(alpha.clone()),
        &cubby,
        window,
    );
    assert!(window.debug_bounds("starting-card").is_none());
    // While it runs, Play is Stop; once it exits, Play again.
    assert!(window.debug_bounds("stop").is_some());
    assert!(window.debug_bounds("main-action").is_none());
    assert!(window.debug_bounds("stop-start").is_none());
    event(
        cubby_proto::Event::GameExited {
            game: alpha.clone(),
            played: std::time::Duration::from_secs(90),
            note: None,
        },
        &cubby,
        window,
    );
    assert!(window.debug_bounds("stop").is_none());
    assert!(window.debug_bounds("main-action").is_some());
}

#[skaera::test]
fn compatibility_sets_proton_up_on_request(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    open_settings(window);
    click(window, "settings-compatibility");
    assert!(window.debug_bounds("set-up-proton").is_some());
    assert!(
        window
            .debug_bounds("group-What runs Windows games")
            .is_some()
    );
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(
                cubby_proto::Event::RunnerSetup(cubby_proto::RunnerSetup::Step(
                    cubby_proto::SetupStep::Runtime,
                )),
                cx,
            )
        })
    });
    window.run_until_parked();
    // Under way, it says so instead of offering again.
    assert!(window.debug_bounds("set-up-proton").is_none());
}

#[skaera::test]
fn the_saves_tab_shows_both_sides_and_what_to_do(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    // Tall enough that the backups are on screen.
    window.simulate_resize(skaera::size(skaera::px(1200.), skaera::px(2400.)));
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    click(window, "tab-Saves");
    // Until the service answers, it says it's checking.
    assert!(window.debug_bounds("saves").is_some());
    assert!(window.debug_bounds("sync-saves-now").is_none());
    let status = cubby_proto::SaveStatus {
        state: cubby_proto::SaveState::CloudNewer,
        local_saved: Some(cubby_core::UnixTime(1_000)),
        local_files: 3,
        cloud_saved: Some(cubby_core::UnixTime(2_000)),
        cloud_from_here: false,
        cloud_saves: 12,
        backups: vec![
            cubby_proto::SaveBackup {
                id: "2026.01.02-03.04.05 before download".into(),
                made: cubby_core::UnixTime(1_500),
                reason: cubby_proto::BackupReason::Download,
                files: 3,
                size: cubby_core::ByteCount(214_000),
            },
            cubby_proto::SaveBackup {
                id: "2026.01.01-03.04.05 before restore".into(),
                made: cubby_core::UnixTime(1_400),
                reason: cubby_proto::BackupReason::Restore,
                files: 1,
                size: cubby_core::ByteCount(98_000),
            },
        ],
        folder: "/games/alpha/save".into(),
        backups_folder: "/data/save-backups/epic_alpha".into(),
        synced: None,
        problem: None,
        notice: None,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_saves_for_test(alpha.clone(), crate::store::Saves::Known(Some(status)), cx)
        })
    });
    window.run_until_parked();
    for part in [
        "status-card",
        "sync-saves-now",
        "saves-switch",
        "see-backups",
        "open-saves",
        "restore-backup-0",
        "restore-backup-1",
    ] {
        assert!(window.debug_bounds(part).is_some(), "{part}");
    }
    // Restore asks first; Escape leaves it.
    click(window, "restore-backup-0");
    assert!(cubby.update(window, |cubby, _| cubby.restore_open()));
    assert!(window.debug_bounds("confirm-restore").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(!cubby.update(window, |cubby, _| cubby.restore_open()));
    // A game Epic keeps no saves for says so, with nothing to press.
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_saves_for_test(alpha.clone(), crate::store::Saves::Known(None), cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("status-card").is_some());
    assert!(window.debug_bounds("sync-saves-now").is_none());
}

#[skaera::test]
fn an_uninstalled_game_shows_whether_epic_keeps_its_saves(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    click(window, tile("bravo"));
    click(window, "tab-Saves");
    let status = cubby_proto::SaveStatus {
        state: cubby_proto::SaveState::NotInstalled,
        local_saved: None,
        local_files: 0,
        cloud_saved: Some(cubby_core::UnixTime(2_000)),
        cloud_from_here: false,
        cloud_saves: 3,
        backups: Vec::new(),
        folder: std::path::PathBuf::new(),
        backups_folder: "/data/save-backups/epic_bravo".into(),
        synced: None,
        problem: None,
        notice: None,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_saves_for_test(bravo.clone(), crate::store::Saves::Known(Some(status)), cx)
        })
    });
    window.run_until_parked();
    // Where they stand and the switch, but nothing to sync or open yet.
    assert!(window.debug_bounds("status-card").is_some());
    assert!(window.debug_bounds("saves-switch").is_some());
    for absent in [
        "sync-saves-now",
        "open-saves",
        "see-backups",
        "restore-backup-0",
    ] {
        assert!(window.debug_bounds(absent).is_none(), "{absent}");
    }
}

#[skaera::test]
fn a_save_notice_shows_on_the_page_until_dismissed(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    let status = cubby_proto::SaveStatus {
        state: cubby_proto::SaveState::InSync,
        local_saved: Some(cubby_core::UnixTime(1_000)),
        local_files: 1,
        cloud_saved: Some(cubby_core::UnixTime(1_000)),
        cloud_from_here: false,
        cloud_saves: 1,
        backups: Vec::new(),
        folder: "/games/alpha/save".into(),
        backups_folder: "/data/save-backups/epic_alpha".into(),
        synced: None,
        problem: None,
        notice: Some(cubby_proto::SaveNotice::UsedNewer {
            at: cubby_core::UnixTime(1_000),
            replaced: Some(cubby_core::UnixTime(900)),
        }),
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_saves_for_test(alpha.clone(), crate::store::Saves::Known(Some(status)), cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("save-notice").is_some());
    // See backups goes to the Saves tab; the notice stays there too.
    click(window, "save-notice-button");
    assert!(window.debug_bounds("saves").is_some());
    click(window, "save-notice-dismiss");
    assert!(window.debug_bounds("save-notice").is_none());
}

/// A Steam game's page has its tabs from the start: News always, and
/// Workshop when Steam said ahead it has one. A local game's has only its
/// own.
#[skaera::test]
fn a_games_tabs_are_settled_when_its_page_opens(cx: &mut TestAppContext) {
    let mut modded = game(Source::Steam, "620", true);
    modded.extras.workshop = Some(true);
    let mut plain = game(Source::Steam, "440", true);
    plain.extras = cubby_core::Extras {
        add_ons: Some(false),
        workshop: Some(false),
    };
    let games = vec![modded, plain, game(Source::Imported, "charlie", true)];
    let (cubby, window) = open(cx, games);
    with_steam(&cubby, window);
    let tabs = |window: &mut VisualTestContext| {
        ["Saves", "Add-ons", "Achievements", "News", "Workshop"]
            .into_iter()
            .filter(|tab| {
                let selector: &'static str = Box::leak(format!("tab-{tab}").into_boxed_str());
                window.debug_bounds(selector).is_some()
            })
            .collect::<Vec<_>>()
    };
    click(window, "tile-steam:620");
    assert_eq!(tabs(window), ["Saves", "News", "Workshop"]);
    click(window, "place-All games");
    click(window, "tile-steam:440");
    assert_eq!(tabs(window), ["Saves", "News"]);
    click(window, "place-Local");
    click(window, tile("charlie"));
    assert_eq!(tabs(window), ["Saves"]);
}

#[skaera::test]
fn achievements_are_there_from_the_start_and_fill_in(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    // There before Epic answers, so it doesn't arrive late.
    assert!(window.debug_bounds("tab-Achievements").is_some());
    let item =
        |id: &str, unlocked: Option<u64>, hidden: bool, rarity: f32| cubby_proto::Achievement {
            id: id.into(),
            title: format!("Title {id}"),
            description: "Do the thing".into(),
            hidden,
            xp: 50,
            rarity: Some(rarity),
            unlocked: unlocked.map(cubby_core::UnixTime),
            icon: None,
        };
    let list = cubby_proto::Achievements {
        list: vec![
            item("a", Some(1_000), false, 3.0),
            item("b", None, false, 40.0),
            item("c", None, true, 1.0),
        ],
        progress_known: true,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_achievements_for_test(
                alpha.clone(),
                crate::store::AchievementsState::Known(Some(list)),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "tab-Achievements");
    for part in [
        "achievements-progress",
        "section-Unlocked",
        "section-Locked",
    ] {
        assert!(window.debug_bounds(part).is_some(), "{part}");
    }
}

#[skaera::test]
fn the_overview_shows_the_stores_description(cx: &mut TestAppContext) {
    let mut games = library();
    games[0].description = Some("A game about alpha.".into());
    games[1].description = Some(String::new());
    let (_, window) = open(cx, games);
    click(window, tile("alpha"));
    assert!(window.debug_bounds("about").is_some(), "described");
    click(window, "back");
    // The store describes bravo no further: no About at all.
    click(window, tile("bravo"));
    assert!(window.debug_bounds("overview").is_some());
    assert!(window.debug_bounds("about").is_none(), "nothing to say");
}

#[skaera::test]
fn install_asks_where_with_each_drives_room(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("bravo"));
    click(window, "main-action");
    assert!(
        window.debug_bounds("install").is_some(),
        "the dialog opened"
    );
    let gb = |n: u64| ByteCount(n * 1_000_000_000);
    let drive = |name: &str, free: u64| cubby_proto::Drive {
        name: name.into(),
        hint: String::new(),
        mount: format!("/mnt/{name}").into(),
        root: format!("/mnt/{name}/Games").into(),
        total: gb(1_000),
        free: gb(free),
    };
    let options = cubby_proto::InstallOptions {
        download: Some(gb(18)),
        size: Some(gb(25)),
        drives: vec![drive("Home", 186), drive("Full", 8)],
        chosen: Some(0),
        after: Some("ALPHA".into()),
        parts: Vec::new(),
    };
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(bravo.clone(), options, cx)
        })
    });
    window.run_until_parked();
    for part in [
        "install-figures",
        "install-drive-0",
        "install-drive-1",
        "confirm-install",
        "install-cancel",
    ] {
        assert!(window.debug_bounds(part).is_some(), "{part}");
    }
    // The drive without room can't be chosen.
    click(window, "install-drive-1");
    assert!(window.debug_bounds("install").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(!cubby.read(cx).install_open(), "Escape closed it"));
}

#[skaera::test]
fn install_lists_a_games_optional_parts_to_tick(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    click(window, tile("bravo"));
    click(window, "main-action");
    let gb = |n: u64| ByteCount(n * 1_000_000_000);
    let options = cubby_proto::InstallOptions {
        download: Some(gb(20)),
        size: Some(gb(25)),
        parts: vec![cubby_proto::OptionalPart {
            id: "HQ".into(),
            title: "High Quality Assets".into(),
            description: "Streamed by default.".into(),
            default: false,
            download: gb(7),
            size: gb(7),
            dlc: false,
            installable: true,
        }],
        drives: vec![cubby_proto::Drive {
            name: "Home".into(),
            hint: String::new(),
            mount: "/home".into(),
            root: "/home/me/Games".into(),
            total: gb(1_000),
            free: gb(500),
        }],
        chosen: Some(0),
        after: None,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(bravo.clone(), options, cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("install-parts").is_some());
    // Where it goes comes before the add-ons.
    assert!(
        window.debug_bounds("change-install-folder").unwrap().top()
            < window.debug_bounds("install-parts").unwrap().top()
    );
    // Ticking it is a click on its row; the dialog stays open.
    click(window, "install-part-0");
    assert!(window.debug_bounds("install").is_some());
}

#[skaera::test]
fn the_add_ons_tab_offers_each_add_on_on_its_own(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    with_an_add_on(&cubby, window, &alpha);
    click(window, "tab-Add-ons");
    assert!(window.debug_bounds("add-ons").is_some());
    let gb = |n: u64| ByteCount(n * 1_000_000_000);
    let part = |id: &str, dlc: bool, installable: bool| cubby_proto::OptionalPart {
        id: id.into(),
        title: id.into(),
        description: String::new(),
        default: false,
        download: gb(4),
        size: gb(5),
        dlc,
        installable,
    };
    let options = cubby_proto::InstallOptions {
        download: Some(gb(20)),
        size: Some(gb(25)),
        parts: vec![
            part("dlc:expansion", true, true),
            part("dlc:unlock", true, false),
            part("HQ", false, true),
        ],
        drives: Vec::new(),
        chosen: None,
        after: None,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(alpha.clone(), options, cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("group-DLC you own").is_some());
    assert!(window.debug_bounds("group-Optional content").is_some());
    // Alpha is installed: the expansion and the optional part can each be
    // installed; the unlock is just included.
    assert!(window.debug_bounds("add-on-0").is_some());
    assert!(window.debug_bounds("add-on-1").is_none());
    assert!(window.debug_bounds("add-on-2").is_some());
}

/// Says `game` has one optional part, as the daemon would.
fn with_an_add_on(cubby: &Entity<Cubby>, window: &mut VisualTestContext, game: &GameId) {
    let options = cubby_proto::InstallOptions {
        download: Some(ByteCount(1)),
        size: Some(ByteCount(1)),
        parts: vec![cubby_proto::OptionalPart {
            id: "HQ".into(),
            title: "High quality".into(),
            description: String::new(),
            default: false,
            download: ByteCount(4_000_000_000),
            size: ByteCount(5_000_000_000),
            dlc: false,
            installable: true,
        }],
        drives: Vec::new(),
        chosen: None,
        after: None,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(game.clone(), options, cx)
        })
    });
    window.run_until_parked();
}

/// An Epic account, as requests name people.
fn epic(id: &str) -> cubby_proto::Person {
    cubby_proto::Person {
        source: Source::Epic,
        id: id.into(),
    }
}

fn friend(id: &str, name: &str, online_ago: Option<u64>) -> cubby_proto::Friend {
    let now = cubby_core::UnixTime::now().0;
    cubby_proto::Friend {
        source: Source::Epic,
        id: id.into(),
        name: name.into(),
        since: Some(cubby_core::UnixTime(1_622_800_800)),
        last_online: online_ago.map(|ago| cubby_core::UnixTime(now - ago)),
        mutual: 2,
        presence: None,
        picture: None,
    }
}

#[skaera::test]
fn the_friends_panel_lists_friends_and_requests(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![
                        friend("w", "Wren", Some(120)),
                        friend("o", "Ossian", Some(90_000)),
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
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    assert!(cubby.update(window, |cubby, _| cubby.friends_open()));
    assert!(window.debug_bounds("friends-page").is_some());
    assert!(window.debug_bounds("friend-w").is_some());
    assert!(window.debug_bounds("friend-o").is_some());
    click(window, "friends-tab-Requests");
    assert!(window.debug_bounds("accept-f").is_some());
    // Another place leaves it.
    click(window, "place-All games");
    assert!(!cubby.update(window, |cubby, _| cubby.friends_open()));
}

#[skaera::test]
fn a_friends_profile_shows_their_games_or_that_its_private(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![friend("w", "Wren", Some(120)), friend("i", "Isolde", None)],
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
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
            store.set_profile_for_test(
                epic("i"),
                cubby_proto::FriendProfile {
                    picture: None,
                    games: None,
                },
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    click(window, "friend-w");
    // A friend opens your chat; their name there opens the profile.
    click(window, "chat-profile");
    assert!(
        window.debug_bounds("friends-page").is_none(),
        "the profile shows in place of the page"
    );
    assert!(window.debug_bounds("profile-page").is_some());
    assert!(window.debug_bounds("profile-games").is_some());
    click(window, "remove-friend");
    assert!(window.debug_bounds("confirm-action").is_some());
    click(window, "confirm-cancel");
    assert!(window.debug_bounds("profile-page").is_some());
    // A game on it opens its achievements, theirs beside yours.
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_compared_for_test(
                epic("w"),
                "alpha-ns".into(),
                cubby_proto::Compared {
                    list: vec![cubby_proto::ComparedAchievement {
                        achievement: cubby_proto::Achievement {
                            id: "a".into(),
                            title: "First".into(),
                            description: "Do it".into(),
                            hidden: false,
                            xp: 10,
                            rarity: Some(3.0),
                            unlocked: None,
                            icon: None,
                        },
                        theirs: Some(cubby_core::UnixTime(1_000)),
                        yours: None,
                    }],
                    theirs_known: true,
                    yours_known: true,
                },
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "profile-game-alpha-ns");
    assert!(window.debug_bounds("profile-game").is_some());
    assert!(window.debug_bounds("compared-list").is_some());
    click(window, "compare-OnlyYou");
    click(window, "profile-back");
    assert!(
        window.debug_bounds("profile-page").is_some(),
        "back to the profile"
    );
    click(window, "profile-back");
    assert!(window.debug_bounds("profile-page").is_none());
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    click(window, "friend-i");
    click(window, "chat-profile");
    assert!(window.debug_bounds("private-profile").is_some());
}

/// A press outside the profile card only closes it: the friend under the
/// press doesn't open. Its switch sets the status.
#[skaera::test]
fn a_press_outside_the_profile_card_opens_nothing(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![friend("w", "Wren", Some(120))],
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    click(window, "account");
    assert!(
        cubby.update(window, |cubby, _| cubby.account_open()),
        "opened"
    );
    assert!(window.debug_bounds("account-status-away").is_some());
    click(window, "friend-w");
    assert!(
        !cubby.update(window, |cubby, _| cubby.account_open()),
        "closed"
    );
    assert_eq!(cubby.update(window, |cubby, _| cubby.chat_open()), None);
    // Pressed again, the button closes it.
    click(window, "account");
    click(window, "account");
    assert!(!cubby.update(window, |cubby, _| cubby.account_open()));
}

#[skaera::test]
fn the_install_dialog_fits_a_short_window(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, tile("bravo"));
    window.simulate_resize(skaera::size(skaera::px(900.), skaera::px(560.)));
    window.run_until_parked();
    click(window, "main-action");
    let gb = |n: u64| ByteCount(n * 1_000_000_000);
    let drive = |name: &str| cubby_proto::Drive {
        name: name.into(),
        hint: String::new(),
        mount: format!("/mnt/{name}").into(),
        root: format!("/mnt/{name}/Games").into(),
        total: gb(1_000),
        free: gb(500),
    };
    let part = |id: &str| cubby_proto::OptionalPart {
        id: id.into(),
        title: format!("Part {id}"),
        description: "Something to install, described at some length so it wraps".into(),
        default: false,
        download: gb(4),
        size: gb(5),
        dlc: false,
        installable: true,
    };
    let options = cubby_proto::InstallOptions {
        download: Some(gb(18)),
        size: Some(gb(25)),
        drives: vec![drive("Home"), drive("Games"), drive("Gallery")],
        chosen: Some(0),
        after: None,
        parts: vec![part("a"), part("b"), part("c"), part("d")],
    };
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(bravo.clone(), options, cx)
        })
    });
    window.run_until_parked();
    // The dialog places itself by its height when last drawn: a frame
    // later it's where it settles, as in a running window.
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let height = skaera::px(560.);
    for part in ["install", "confirm-install", "install-cancel"] {
        let bounds = window
            .debug_bounds(part)
            .unwrap_or_else(|| panic!("{part}"));
        assert!(
            bounds.top() >= skaera::px(0.),
            "{part} starts inside the window"
        );
        assert!(
            bounds.bottom() <= height,
            "{part} ends inside the window: {bounds:?}"
        );
    }
}

/// A menu's button toggles it: pressed again, the menu closes and stays
/// closed, whichever way the press reached the window first.
#[skaera::test]
fn pressing_a_menus_button_again_closes_it(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    click(window, "sort");
    assert!(cubby.update(window, |cubby, _| cubby.menu_open()), "opened");
    click(window, "sort");
    assert!(
        !cubby.update(window, |cubby, _| cubby.menu_open()),
        "the second press closed it"
    );
}

#[skaera::test]
fn the_window_shows_only_what_the_daemon_says_a_service_has(cx: &mut TestAppContext) {
    // With Epic's service, its place, its shop and its game's Saves tab.
    let (_, window) = open(cx, library());
    assert!(window.debug_bounds("place-Epic Games").is_some());
    click(window, tile("alpha"));
    assert!(window.debug_bounds("tab-Saves").is_some());

    // A build without it: the same games, but nothing of the service.
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_services_for_test(Vec::new());
            cx.notify();
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("place-Epic Games").is_none());
    assert!(window.debug_bounds("place-Local").is_some());
    click(window, tile("alpha"));
    assert!(window.debug_bounds("tab-Overview").is_some());
    // Installed, it has a Saves tab: its saves on this computer.
    assert!(window.debug_bounds("tab-Saves").is_some());
    assert!(window.debug_bounds("tab-Add-ons").is_none());
}

#[skaera::test]
fn a_service_shows_only_while_signed_in(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    assert!(window.debug_bounds("place-Friends").is_some());
    // Signed out: no people button, and its games offer only what needs
    // no account.
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(Source::Epic, Default::default()),
                cx,
            )
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("place-Friends").is_none());
    // Alpha is still installed, so its service's place stays for it.
    assert!(window.debug_bounds("place-Epic Games").is_some());
    click(window, tile("alpha"));
    // Installed, it has a Saves tab: its saves on this computer.
    assert!(window.debug_bounds("tab-Saves").is_some());
    assert!(window.debug_bounds("tab-Add-ons").is_none());

    // Local only: no service's games left, so no place for it either.
    let (cubby, window) = open(cx, vec![game(Source::Imported, "charlie", true)]);
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(Source::Epic, Default::default()),
                cx,
            )
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("place-Epic Games").is_none());
    assert!(window.debug_bounds("place-Friends").is_none());
    assert!(window.debug_bounds("place-Local").is_some());
}

#[skaera::test]
fn a_services_parts_can_each_be_left_out(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    open_settings(window);
    // Signed in: a switch for each part it has.
    assert!(window.debug_bounds("part-epic-games").is_some());
    assert!(window.debug_bounds("part-epic-friends").is_some());
    assert!(
        window.debug_bounds("part-epic-shop").is_none(),
        "no shop here"
    );
    assert!(window.debug_bounds("place-Friends").is_some());
    // Its games and its friends left out, as the daemon confirms.
    let mut preferences = cubby_core::Preferences::default();
    preferences.services.insert(
        Source::Epic,
        cubby_core::ServiceParts {
            games: false,
            shop: true,
            friends: false,
            updates: None,
        },
    );
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::PreferencesChanged(preferences), cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("place-Friends").is_none());
    assert!(window.debug_bounds("place-Epic Games").is_none());
    click(window, "place-All games");
    assert_eq!(shown(window), ["charlie"]);
}

#[skaera::test]
fn the_shops_browser_closes_a_little_after_the_shop_is_left(cx: &mut TestAppContext) {
    // The shop opens only where Chromium is set up.
    if crate::web::chromium().is_none() {
        return;
    }
    let (cubby, window) = open(cx, library());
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
    let open =
        |window: &mut VisualTestContext| cubby.update(window, |cubby, _| cubby.shop_browser_open());
    let wait = |window: &mut VisualTestContext, seconds: u64| {
        window
            .executor()
            .advance_clock(std::time::Duration::from_secs(seconds));
        window.run_until_parked();
    };
    click(window, "place-Epic Games Store");
    assert!(open(window));
    // Away and back within a few seconds: still the same browser.
    click(window, "place-All games");
    wait(window, 5);
    assert!(open(window));
    click(window, "place-Epic Games Store");
    wait(window, 20);
    assert!(open(window), "it stays open while shown");
    // Away for longer: it closes.
    click(window, "place-All games");
    wait(window, 11);
    assert!(!open(window));
}

#[skaera::test]
fn the_more_button_shows_only_with_something_in_it(cx: &mut TestAppContext) {
    // Not installed, from a service: nothing to show, check or remove.
    let (_, window) = open(cx, library());
    click(window, tile("bravo"));
    assert!(window.debug_bounds("more").is_none());
    // Installed: its files, checking them, uninstalling.
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    assert!(window.debug_bounds("more").is_some());
    // A game added by hand can always be removed from the library.
    let (_, window) = open(cx, library());
    click(window, "place-Local");
    click(window, tile("charlie"));
    assert!(window.debug_bounds("more").is_some());
}

#[skaera::test]
fn a_games_saves_on_this_computer_show_with_their_folder(cx: &mut TestAppContext) {
    let charlie = GameId::new(Source::Imported, "charlie").unwrap();
    let local = |folder: Option<&str>| cubby_proto::LocalSaves {
        folder: folder.map(Into::into),
        chosen: false,
        files: u32::from(folder.is_some()),
        saved: folder.map(|_| cubby_core::UnixTime(1_700_000_000)),
        backups: Vec::new(),
        backups_folder: "/data/save-backups/imported_charlie".into(),
    };
    // Found: where they are, to open and back up.
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_local_saves_for_test(
                charlie.clone(),
                Some(local(Some("/games/charlie/saves"))),
            );
            cx.notify();
        })
    });
    click(window, "place-Local");
    click(window, tile("charlie"));
    click(window, "tab-Saves");
    assert!(window.debug_bounds("open-saves").is_some());
    assert!(window.debug_bounds("back-up-saves").is_some());
    // Not found: a folder to choose.
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_local_saves_for_test(charlie.clone(), Some(local(None)));
            cx.notify();
        })
    });
    click(window, "place-Local");
    click(window, tile("charlie"));
    click(window, "tab-Saves");
    assert!(window.debug_bounds("open-saves").is_none());
    assert!(window.debug_bounds("choose-saves-folder").is_some());
}

/// A game with branches has a Version menu in Settings (option DH): its
/// branches, the chosen one checked, and a beta code while some branch is
/// behind one.
#[skaera::test]
fn the_version_menu_chooses_a_branch_or_asks_for_a_code(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_branches_for_test(
                alpha.clone(),
                cubby_proto::Branches {
                    list: vec![
                        cubby_proto::Branch {
                            name: "public".into(),
                            description: None,
                        },
                        cubby_proto::Branch {
                            name: "beta".into(),
                            description: Some("Beta for 2.0".into()),
                        },
                    ],
                    chosen: "public".into(),
                    locked: true,
                    languages: vec!["english".into(), "german".into()],
                    language: "english".into(),
                },
            );
            cx.notify();
        })
    });
    click(window, tile("alpha"));
    click(window, "tab-Settings");
    cubby.update(window, |cubby, cx| cubby.scroll_page_to_bottom(cx));
    window.run_until_parked();
    let press = |window: &mut VisualTestContext| {
        let at = window
            .debug_bounds("branch")
            .expect("the Version menu")
            .center();
        window.simulate_click(at, Modifiers::default());
        window.run_until_parked();
    };
    press(window);
    assert!(cubby.update(window, |cubby, _| cubby.menu_open()));
    // Public, beta, and the code.
    assert!(window.debug_bounds("menu-row-2").is_some());
    click(window, "menu-row-1");
    let chosen = cubby.update(window, |cubby, cx| {
        cubby
            .store_for_test()
            .read(cx)
            .branches(&alpha)
            .map(|branches| branches.chosen.clone())
    });
    assert_eq!(chosen.as_deref(), Some("beta"));
    // "Enter a beta code…" opens its dialog; Escape closes it.
    press(window);
    click(window, "menu-row-2");
    assert!(window.debug_bounds("beta-code").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("beta-code").is_none());
    // Its files come in two languages: a menu for them too.
    assert!(window.debug_bounds("language").is_some());
}

/// Pressing a friend opens your conversation in the panel (option DJ):
/// messages as bubbles, Enter sends, a message from someone else counts as
/// unread on their row, and Back returns to the list.
#[skaera::test]
fn a_friend_opens_your_chat_and_unread_messages_count(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![friend("w", "Wren", Some(120)), friend("o", "Ossian", None)],
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    click(window, "friend-w");
    assert_eq!(
        cubby.update(window, |cubby, _| cubby.chat_open()),
        Some(cubby_proto::Chat::Friend(epic("w")))
    );
    assert!(window.debug_bounds("chat-field").is_some());
    let message = |mine: bool, text: &str| cubby_proto::ChatMessage {
        mine,
        from: None,
        text: text.into(),
        at: cubby_core::UnixTime(1_700_000_000),
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_chat_for_test(
                cubby_proto::Chat::Friend(epic("w")),
                vec![message(false, "you on tonight?")],
            );
            // The open conversation's messages are seen as they come;
            // another friend's wait.
            store.apply_for_test(
                cubby_proto::Event::Message {
                    chat: cubby_proto::Chat::Friend(epic("w")),
                    message: message(true, "yeah after dinner"),
                },
                cx,
            );
            store.apply_for_test(
                cubby_proto::Event::Message {
                    chat: cubby_proto::Chat::Friend(epic("o")),
                    message: message(false, "gg"),
                },
                cx,
            );
            // The same message echoed back isn't shown twice.
            store.apply_for_test(
                cubby_proto::Event::Message {
                    chat: cubby_proto::Chat::Friend(epic("w")),
                    message: message(true, "yeah after dinner"),
                },
                cx,
            );
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("chat-messages").is_some());
    let (known, unread_w, unread_o) = cubby.update(window, |cubby, cx| {
        let store = cubby.store_for_test().read(cx);
        let known = match store.chat(&cubby_proto::Chat::Friend(epic("w"))) {
            Some(crate::store::ChatState::Known(messages)) => messages.len(),
            _ => 0,
        };
        (
            known,
            store.unread(&cubby_proto::Chat::Friend(epic("w"))),
            store.unread(&cubby_proto::Chat::Friend(epic("o"))),
        )
    });
    assert_eq!((known, unread_w, unread_o), (2, 0, 1));
    // Typing and Enter sends; with no service behind this test's store,
    // the refusal shows as a notice, and the field empties.
    click(window, "chat-field");
    window.simulate_input("bring the boss summon");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(window.debug_bounds("toast").is_some());
    // Escape takes the notice away, then leaves the conversation.
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(cubby.update(window, |cubby, _| cubby.chat_open()).is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(cubby.update(window, |cubby, _| cubby.chat_open()), None);
    // Both conversations are on the Chats tab, Ossian's with its unread
    // message.
    click(window, "friends-tab-Chats");
    assert!(window.debug_bounds("chat-epic-w").is_some());
    assert!(window.debug_bounds("chat-epic-o").is_some());
}

/// A press outside a dialog only closes it: the cover under the press
/// doesn't open, though the dialog is gone by the time the button rises.
#[skaera::test]
fn a_press_outside_a_dialog_only_closes_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let cover = window.debug_bounds(tile("alpha")).unwrap().center();
    click(window, "add-game");
    assert!(window.debug_bounds("add-game-dialog").is_some());
    window.simulate_click(cover, Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("add-game-dialog").is_none());
    assert!(window.debug_bounds("game-page").is_none());
}

/// A group chat (option DV) lists with the others; opened, each speaker's
/// name shows above their lines.
#[skaera::test]
fn a_group_chat_shows_who_said_what(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let group = cubby_proto::Chat::Group {
        source: Source::Epic,
        id: "1/2".into(),
    };
    let said = |from: Option<&str>, text: &str| cubby_proto::ChatMessage {
        mine: from.is_none(),
        from: from.map(str::to_owned),
        text: text.into(),
        at: cubby_core::UnixTime(1_700_000_000),
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![friend("w", "Wren", Some(120))],
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            store.set_conversations_for_test(
                Source::Epic,
                vec![cubby_proto::Conversation {
                    chat: group.clone(),
                    name: "Friday raid".into(),
                    last: Some(said(Some("Fen"), "who has the key?")),
                    at: cubby_core::UnixTime(1_700_000_000),
                    unread: 1,
                    members_on: Some(3),
                    members: vec!["Fen".into(), "Wren".into()],
                }],
            );
            store.set_chat_for_test(
                group.clone(),
                vec![
                    said(Some("Fen"), "who has the key?"),
                    said(Some("Wren"), "me, on at 8"),
                    said(None, "I’ll bring potions"),
                ],
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Chats");
    click(window, "chat-epic-group-1/2");
    assert_eq!(
        cubby.update(window, |cubby, _| cubby.chat_open()),
        Some(group)
    );
    assert!(window.debug_bounds("chat-messages").is_some());
    // A group has no profile to open; it can be left, after a question.
    assert!(window.debug_bounds("chat-profile").is_none());
    click(window, "leave-chat");
    assert!(window.debug_bounds("confirm").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("confirm").is_none());
    assert!(cubby.update(window, |cubby, _| cubby.chat_open()).is_some());
}

/// Back from a profile, by the mouse or its own arrow, then Forward, opens
/// it again.
#[skaera::test]
fn forward_reopens_a_profile_back_closed(cx: &mut TestAppContext) {
    use skaera::NavigationDirection::{Back, Forward};
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: vec![friend("w", "Wren", Some(120))],
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friend-w");
    click(window, "chat-profile");
    assert!(window.debug_bounds("profile-page").is_some());
    let press = |window: &mut VisualTestContext, button| {
        let at = window.debug_bounds("friends-page").map_or_else(
            || window.debug_bounds("profile-page").unwrap().center(),
            |bounds| bounds.center(),
        );
        window.simulate_event(skaera::MouseDownEvent {
            button: skaera::MouseButton::Navigate(button),
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        window.run_until_parked();
    };
    press(window, Back);
    assert!(window.debug_bounds("profile-page").is_none());
    press(window, Forward);
    assert!(
        window.debug_bounds("profile-page").is_some(),
        "forward again"
    );
    // Its own Back arrow keeps the way forward too.
    click(window, "profile-back");
    assert!(window.debug_bounds("profile-page").is_none());
    press(window, Forward);
    assert!(window.debug_bounds("profile-page").is_some());
}

/// Someone blocked shows under Requests with Unblock.
#[skaera::test]
fn blocked_people_can_be_unblocked_from_requests(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends: Vec::new(),
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: vec![friend("b", "Bram", None)],
                }),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Requests");
    assert!(window.debug_bounds("unblock-b").is_some());
}

/// The wishlist (option EB): a place under Shop counting what's on sale,
/// those on sale first, each with Store page.
#[skaera::test]
fn the_wishlist_lists_what_is_on_sale_first(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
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
    // One on sale, counted.
    assert!(window.debug_bounds("wishlist-count").is_some());
    click(window, "place-Wishlist");
    assert!(window.debug_bounds("wishlist").is_some());
    let deal = window.debug_bounds("wished-deal").unwrap();
    let calm = window.debug_bounds("wished-calm").unwrap();
    assert!(deal.origin.y < calm.origin.y, "on sale first");
}

#[skaera::test]
fn your_own_profile_says_what_youre_playing(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let apply =
        |event: cubby_proto::Event, cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
            cubby.update(window, |cubby, cx| {
                cubby
                    .store_for_test()
                    .update(cx, |store, cx| store.apply_for_test(event, cx))
            });
            window.run_until_parked();
        };
    apply(
        cubby_proto::Event::AccountChanged(
            Source::Epic,
            cubby_proto::AccountState {
                account: Some(cubby_proto::Account {
                    id: "me".into(),
                    name: "You".into(),
                }),
                ..Default::default()
            },
        ),
        &cubby,
        window,
    );
    click(window, "account");
    click(window, "account-profile-epic");
    assert!(window.debug_bounds("profile-page").is_some());
    assert!(
        window.debug_bounds("profile-playing").is_none(),
        "nothing running"
    );
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    apply(
        cubby_proto::Event::GameStarted(alpha.clone()),
        &cubby,
        window,
    );
    assert!(window.debug_bounds("profile-playing").is_some());
    apply(
        cubby_proto::Event::GameExited {
            game: alpha,
            played: std::time::Duration::from_secs(60),
            note: None,
        },
        &cubby,
        window,
    );
    assert!(window.debug_bounds("profile-playing").is_none(), "it ended");
}

#[skaera::test]
fn a_long_profile_scrolls_with_the_pages_bar(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(
                    Source::Epic,
                    cubby_proto::AccountState {
                        account: Some(cubby_proto::Account {
                            id: "me".into(),
                            name: "You".into(),
                        }),
                        ..Default::default()
                    },
                ),
                cx,
            );
            let games = (0..40)
                .map(|n| cubby_proto::FriendGame {
                    title: format!("Game {n}"),
                    achievement_set: format!("set-{n}"),
                    game: None,
                    unlocked: n,
                    total: 50,
                    yours: None,
                })
                .collect();
            store.set_profile_for_test(
                epic("me"),
                cubby_proto::FriendProfile {
                    picture: None,
                    games: Some(games),
                },
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "account");
    click(window, "account-profile-epic");
    assert!(window.debug_bounds("profile-page").is_some());
    assert!(
        window.debug_bounds("profile-scrollbar").is_some(),
        "a profile longer than the window has the overlay scrollbar"
    );
}

/// Keyboard shortcuts, About and Settings are in the main menu at the end
/// of the sidebar's header, Settings last.
#[skaera::test]
fn settings_open_from_the_main_menu(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    assert!(
        window.debug_bounds("place-Settings").is_none(),
        "not a place"
    );
    let menu = window.debug_bounds("main-menu").expect("the main menu");
    let header = window.debug_bounds("sidebar-header").unwrap();
    assert!(menu.right() <= header.right() && menu.left() > header.center().x);
    click(window, "main-menu");
    let rows = ["shortcuts", "about", "settings"].map(|row| {
        let selector: &'static str = format!("main-menu-menu-menu-{row}").leak();
        window.debug_bounds(selector).expect(row).top()
    });
    assert!(rows.is_sorted());
    click(window, "main-menu-menu-menu-settings");
    assert!(cubby.update(window, |cubby, _| cubby.settings.is_some()));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    click(window, "main-menu");
    click(window, "main-menu-menu-menu-shortcuts");
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_some()));
}

#[skaera::test]
fn the_install_dialog_is_centred_as_it_opens_grows_and_resizes(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let centred = |window: &mut VisualTestContext| {
        let dialog = window.debug_bounds("install").expect("the dialog");
        let scrim = window.debug_bounds("install-scrim").expect("its backdrop");
        let gap = |a: skaera::Pixels, b: skaera::Pixels| f32::from(a - b);
        let (left, right) = (
            gap(dialog.left(), scrim.left()),
            gap(scrim.right(), dialog.right()),
        );
        let (top, bottom) = (
            gap(dialog.top(), scrim.top()),
            gap(scrim.bottom(), dialog.bottom()),
        );
        assert!((left - right).abs() <= 1., "across: {left} and {right}");
        assert!((top - bottom).abs() <= 1., "down: {top} and {bottom}");
    };
    click(window, tile("bravo"));
    click(window, "main-action");
    // Opened, drives still coming.
    centred(window);
    // Grown once they've come.
    let drive = cubby_proto::Drive {
        name: "Home".into(),
        hint: String::new(),
        mount: "/home".into(),
        root: "/home/Games".into(),
        total: ByteCount(1_000_000_000_000),
        free: ByteCount(500_000_000_000),
    };
    let options = cubby_proto::InstallOptions {
        download: Some(ByteCount(1_000_000_000)),
        size: Some(ByteCount(2_000_000_000)),
        drives: vec![drive],
        chosen: Some(0),
        after: None,
        parts: Vec::new(),
    };
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_install_for_test(bravo, options, cx)
        })
    });
    window.run_until_parked();
    centred(window);
    // And in a window resized under it.
    window.simulate_resize(skaera::size(skaera::px(1000.), skaera::px(700.)));
    window.run_until_parked();
    centred(window);
    // The drive list scrolls below the fixed header actions.
    let fits = |window: &mut VisualTestContext| {
        let dialog = window.debug_bounds("install").unwrap();
        let body = window.debug_bounds("install-body").unwrap();
        let install = window.debug_bounds("confirm-install").unwrap();
        assert!(body.size.height > skaera::px(40.), "{body:?}");
        assert!(install.bottom() <= body.top());
        assert!(body.bottom() <= dialog.bottom());
        assert!(install.bottom() <= dialog.bottom());
    };
    fits(window);
    window.simulate_resize(skaera::size(skaera::px(1000.), skaera::px(420.)));
    window.run_until_parked();
    fits(window);
}

#[skaera::test]
fn a_narrow_window_fits_two_covers_across(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    window.simulate_resize(skaera::size(skaera::px(840.), skaera::px(700.)));
    window.run_until_parked();
    let mut top = |key| window.debug_bounds(tile(key)).unwrap().top();
    // Installed first: alpha and charlie, then bravo.
    let (alpha, charlie, bravo) = (top("alpha"), top("charlie"), top("bravo"));
    assert_eq!(alpha, charlie, "two across");
    assert!(bravo > alpha, "the third on the next row");
}

#[skaera::test]
fn a_games_anti_cheat_shows_in_its_overview(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let bravo = GameId::new(Source::Epic, "bravo").unwrap();
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_anti_cheat_for_test(
                alpha,
                Some(cubby_proto::AntiCheat {
                    systems: vec!["BattlEye".into()],
                    kernel: true,
                    linux: cubby_proto::AntiCheatLinux::Denied,
                    ban_risk: Some(cubby_proto::BanRisk::Yes),
                    sources: vec!["AreWeAntiCheatYet".into(), "Steam".into()],
                }),
            );
            store.set_anti_cheat_for_test(bravo, None);
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, tile("alpha"));
    assert!(
        window.debug_bounds("anti-cheat").is_some(),
        "the card shows"
    );
    click(window, "back");
    click(window, tile("bravo"));
    assert!(window.debug_bounds("overview").is_some());
    assert!(
        window.debug_bounds("anti-cheat").is_none(),
        "none known: no card"
    );
}

#[skaera::test]
fn play_says_when_online_wont_work(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let charlie = GameId::new(Source::Imported, "charlie").unwrap();
    let report = |linux| cubby_proto::AntiCheat {
        systems: vec!["Easy Anti-Cheat".into()],
        kernel: false,
        linux,
        ban_risk: None,
        sources: vec!["AreWeAntiCheatYet".into()],
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_anti_cheat_for_test(
                alpha,
                Some(report(cubby_proto::AntiCheatLinux::Supported)),
            );
            store.set_anti_cheat_for_test(
                charlie,
                Some(report(cubby_proto::AntiCheatLinux::Denied)),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    // Allowed on Linux: Play, with nothing to say.
    click(window, tile("alpha"));
    assert!(window.debug_bounds("main-action").is_some());
    assert!(window.debug_bounds("online-wont-work").is_none());
    click(window, "back");
    // Kept out of Linux: why online won't work.
    click(window, tile("charlie"));
    assert!(window.debug_bounds("online-wont-work").is_some());
}

#[skaera::test]
fn a_steam_games_news_shows_in_its_own_tab(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, vec![game(Source::Steam, "620", true)]);
    with_steam(&cubby, window);
    let portal = GameId::new(Source::Steam, "620").unwrap();
    let long = cubby_proto::NewsPost {
        title: "Update 12".into(),
        date: cubby_core::UnixTime(1_800_000_000),
        patch_notes: true,
        url: "https://store.steampowered.com/news/1".into(),
        blocks: (0..9)
            .map(|n| cubby_proto::NewsBlock::Item(format!("Fixed thing {n}")))
            .collect(),
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_news_for_test(portal, vec![long]);
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "tile-steam:620");
    click(window, "tab-News");
    assert!(window.debug_bounds("news").is_some());
    let before = window.debug_bounds("news-post-0").unwrap().size.height;
    // A long post shows its start, and all of it once asked.
    let at = window.debug_bounds("game-page").unwrap().center();
    window.simulate_event(skaera::ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Pixels(skaera::point(skaera::px(0.), skaera::px(-2000.))),
        ..Default::default()
    });
    window.run_until_parked();
    click(window, "news-more-0");
    let after = window.debug_bounds("news-post-0").unwrap().size.height;
    assert!(after > before, "{before:?} then {after:?}");
}

#[skaera::test]
fn a_steam_games_workshop_lists_its_subscriptions(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, vec![game(Source::Steam, "620", true)]);
    with_steam(&cubby, window);
    let portal = GameId::new(Source::Steam, "620").unwrap();
    let item = |id: u64, state: cubby_proto::WorkshopState| cubby_proto::WorkshopItem {
        id,
        title: format!("Map {id}"),
        size: 12_000_000,
        updated: cubby_core::UnixTime(1_800_000_000),
        state,
    };
    let workshop = cubby_proto::Workshop {
        items: vec![
            item(1, cubby_proto::WorkshopState::Ready),
            item(
                2,
                cubby_proto::WorkshopState::Downloading { done: 4, total: 10 },
            ),
        ],
        folder: "/tmp".into(),
    };
    // Every tab a Steam game can have, at once.
    let list = cubby_proto::Achievements {
        list: vec![cubby_proto::Achievement {
            id: "a".into(),
            title: "A".into(),
            description: "Do it".into(),
            hidden: false,
            xp: 0,
            rarity: None,
            unlocked: None,
            icon: None,
        }],
        progress_known: true,
    };
    let post = cubby_proto::NewsPost {
        title: "Update".into(),
        date: cubby_core::UnixTime(1_800_000_000),
        patch_notes: false,
        url: "u".into(),
        blocks: vec![],
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_workshop_for_test(portal.clone(), Some(workshop));
            store.set_news_for_test(portal.clone(), vec![post]);
            store.set_achievements_for_test(
                portal,
                crate::store::AchievementsState::Known(Some(list)),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "tile-steam:620");
    // All the tabs fit the narrowest window.
    window.simulate_resize(skaera::size(skaera::px(800.), skaera::px(600.)));
    window.run_until_parked();
    let page = window.debug_bounds("game-page").unwrap();
    let last = window.debug_bounds("tab-Workshop").unwrap();
    assert!(last.right() <= page.right(), "{last:?} in {page:?}");
    eprintln!(
        "DBG tab {last:?} page {page:?} stats {:?} more {:?}",
        window.debug_bounds("stats"),
        window.debug_bounds("more")
    );
    click(window, "tab-Workshop");
    eprintln!(
        "DBG overview {:?} workshop {:?}",
        window.debug_bounds("overview"),
        window.debug_bounds("workshop-browse")
    );
    for part in [
        "workshop",
        "workshop-item-1",
        "workshop-item-2",
        "workshop-browse",
        "workshop-folder",
    ] {
        assert!(window.debug_bounds(part).is_some(), "{part}");
    }
}

#[skaera::test]
fn a_signed_in_steam_account_offers_to_choose_the_client_s_folder(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, Vec::new());
    with_steam(&cubby, window);
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(
                cubby_proto::Event::AccountChanged(
                    Source::Steam,
                    cubby_proto::AccountState {
                        account: Some(cubby_proto::Account {
                            id: "76561198000000000".into(),
                            name: "mars".into(),
                        }),
                        ..Default::default()
                    },
                ),
                cx,
            )
        })
    });
    window.run_until_parked();
    open_settings(window);
    assert!(window.debug_bounds("steam-folder").is_some());
    assert!(window.debug_bounds("choose-steam-folder").is_some());
    // Nothing chosen yet: nothing to stop using.
    assert!(window.debug_bounds("forget-steam-folder").is_none());
}

#[skaera::test]
fn every_start_step_shows_from_the_start_and_none_is_added(cx: &mut TestAppContext) {
    use cubby_proto::{StartProgress, StartStep};
    let mut games = library();
    games[0].install = cubby_core::InstallState::Installed(cubby_core::Installation {
        path: "/games/alpha".into(),
        platform: cubby_core::Platform::Windows,
        version: "1".into(),
        size: cubby_core::ByteCount(1),
        options: Vec::new(),
        tags: None,
        update: None,
    });
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    let (cubby, window) = open(cx, games);
    click(window, tile("alpha"));
    let starting =
        |progress: StartProgress, cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
            cubby.update(window, |cubby, cx| {
                cubby.store_for_test().update(cx, |store, cx| {
                    store.apply_for_test(
                        cubby_proto::Event::GameStarting {
                            game: alpha.clone(),
                            progress,
                            log: "/data/logs/alpha.log".into(),
                        },
                        cx,
                    )
                })
            });
            window.run_until_parked();
        };
    let rows = |window: &mut VisualTestContext| {
        (0..10)
            .filter(|index| {
                window
                    .debug_bounds(format!("start-step-{index}").leak())
                    .is_some()
            })
            .count()
    };
    let mut progress =
        StartProgress::new(vec![StartStep::Steam, StartStep::Saves, StartStep::Prefix]);
    starting(progress.clone(), &cubby, window);
    // Its three steps and starting the game, at once.
    assert_eq!(rows(window), 4);
    assert!(window.debug_bounds("start-aside").is_none());
    // umu updating its runtime: under the current step, not a new row.
    progress.reach(StartStep::Saves);
    progress.reach(StartStep::Runtime);
    starting(progress.clone(), &cubby, window);
    assert_eq!(rows(window), 4);
    assert!(window.debug_bounds("start-aside").is_some());
    progress.finish();
    starting(progress, &cubby, window);
    assert_eq!(rows(window), 4);
    assert!(window.debug_bounds("start-aside").is_none());
}

fn account_state(
    cubby: &Entity<Cubby>,
    window: &mut VisualTestContext,
    source: Source,
    state: cubby_proto::AccountState,
) {
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::AccountChanged(source, state), cx)
        })
    });
    window.run_until_parked();
}

fn you() -> Option<cubby_proto::Account> {
    Some(cubby_proto::Account {
        id: "1".into(),
        name: "You".into(),
    })
}

#[skaera::test]
fn sign_out_asks_first(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    open_settings(window);
    click(window, "sign-out-epic");
    assert!(window.debug_bounds("confirm-action").is_some());
    // Not signed out until confirmed.
    assert!(cubby.update(window, |cubby, cx| {
        cubby
            .store_for_test()
            .read(cx)
            .account(Source::Epic)
            .is_some()
    }));
}

#[skaera::test]
fn a_sign_out_not_asked_for_says_why_until_closed(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    account_state(
        &cubby,
        window,
        Source::Epic,
        cubby_proto::AccountState {
            signed_out: Some("Your sign-in expired".into()),
            ..Default::default()
        },
    );
    assert!(window.debug_bounds("signed-out-bar").is_some());
    click(window, "signed-out-bar-dismiss");
    assert!(window.debug_bounds("signed-out-bar").is_none());
    // The account's row still says so, with the way back in.
    open_settings(window);
    assert!(window.debug_bounds("sign-in-epic").is_some());
}

#[skaera::test]
fn steams_client_offers_to_switch_from_another_account(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    with_steam(&cubby, window);
    account_state(
        &cubby,
        window,
        Source::Steam,
        cubby_proto::AccountState {
            account: you(),
            client: Some(cubby_proto::ClientAccount::Other("Someone".into())),
            ..Default::default()
        },
    );
    open_settings(window);
    assert!(window.debug_bounds("sign-in-client-steam").is_some());
    account_state(
        &cubby,
        window,
        Source::Steam,
        cubby_proto::AccountState {
            account: you(),
            client: Some(cubby_proto::ClientAccount::Same),
            ..Default::default()
        },
    );
    assert!(window.debug_bounds("sign-in-client-steam").is_none());
    assert!(window.debug_bounds("client-ready").is_some());
    // Starting it to sign in: a spinner says so, and nothing to press.
    account_state(
        &cubby,
        window,
        Source::Steam,
        cubby_proto::AccountState {
            account: you(),
            client: Some(cubby_proto::ClientAccount::Starting),
            ..Default::default()
        },
    );
    assert!(window.debug_bounds("client-waiting").is_some());
    assert!(window.debug_bounds("sign-in-client-steam").is_none());
}

#[skaera::test]
fn uninstall_asks_first(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, vec![game(Source::Epic, "alpha", true)]);
    click(window, tile("alpha"));
    click(window, "more");
    // Show game files, Add to app grid, Check and repair files, Move…,
    // Uninstall.
    click(window, "more-menu-row-4");
    assert!(window.debug_bounds("confirm-action").is_some());
    // With no service to say how much data it keeps, no tick box yet.
    assert!(window.debug_bounds("confirm-choice").is_none());
}

/// Move… is one item, opening the install dialog to choose where, moving.
#[skaera::test]
fn move_opens_a_dialog_to_choose_where(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, vec![game(Source::Epic, "alpha", true)]);
    click(window, tile("alpha"));
    click(window, "more");
    click(window, "more-menu-row-3");
    assert!(cubby.update(window, |cubby, _| cubby.install_open()));
    let nodes = window.a11y_tree();
    assert!(
        nodes.iter().any(|node| node.label() == Some("Move ALPHA")),
        "the dialog is titled Move ALPHA"
    );
}

/// A question closes, doing nothing, on Escape and on Cancel.
#[skaera::test]
fn a_question_closes_on_escape_and_cancel(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, vec![game(Source::Epic, "alpha", true)]);
    click(window, tile("alpha"));
    click(window, "more");
    click(window, "more-menu-row-4");
    assert!(window.debug_bounds("confirm-action").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("confirm-action").is_none());
    click(window, "more");
    click(window, "more-menu-row-4");
    click(window, "confirm-cancel");
    assert!(window.debug_bounds("confirm-action").is_none());
    assert!(
        window.debug_bounds("game-page").is_some(),
        "still on its page"
    );
}

#[skaera::test]
fn only_achievements_near_the_screen_are_built(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    // As many as Geometry Dash has; every third unlocked.
    let list = cubby_proto::Achievements {
        list: (0..547)
            .map(|n| cubby_proto::Achievement {
                id: n.to_string(),
                title: format!("Achievement number {n}"),
                description: "Collect all the coins in a level without dying once".into(),
                hidden: false,
                xp: 0,
                rarity: Some(n as f32 / 10.),
                unlocked: (n % 3 == 0).then_some(cubby_core::UnixTime(1_000 + n as u64)),
                icon: None,
            })
            .collect(),
        progress_known: true,
    };
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.set_achievements_for_test(
                alpha.clone(),
                crate::store::AchievementsState::Known(Some(list)),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "tab-Achievements");
    let built = |window: &mut VisualTestContext| {
        (0..547)
            .filter(|n| {
                let selector: &'static str = format!("achievement-{n}").leak();
                window.debug_bounds(selector).is_some()
            })
            .count()
    };
    // The newest unlocked first, and a few screens' worth, not all 547.
    assert!(window.debug_bounds("achievement-546").is_some());
    assert!(window.debug_bounds("achievement-1").is_none());
    assert!(built(window) < 100, "{} built", built(window));

    // Scrolled to the end: the last (the rarest locked) is there.
    for _ in 0..4 {
        cubby.update(window, |cubby, cx| {
            cubby.scroll_page_to_end_for_test();
            cx.notify();
        });
        window.run_until_parked();
    }
    assert!(window.debug_bounds("achievement-1").is_some());
    assert!(window.debug_bounds("achievement-546").is_none());
    assert!(built(window) < 100, "{} built", built(window));
}

/// Hundreds of friends, and a long chat with one, lay out only what's
/// near the screen; the chat opens on its newest message.
#[skaera::test]
fn long_friend_lists_and_chats_build_only_what_shows(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            let mut friends: Vec<_> = (0..300)
                .map(|n| {
                    let name = format!("Friend {n:03}");
                    friend(&format!("f{n}"), &name, Some(120 + n as u64 * 1_000))
                })
                .collect();
            friends.insert(0, friend("w", "Wren", Some(60)));
            store.set_friends_for_test(
                Source::Epic,
                Some(cubby_proto::Friends {
                    friends,
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                    blocked: Vec::new(),
                }),
            );
            store.set_chat_for_test(
                cubby_proto::Chat::Friend(epic("w")),
                (0..300)
                    .map(|n| cubby_proto::ChatMessage {
                        mine: n % 2 == 0,
                        from: None,
                        text: format!("message {n}"),
                        at: cubby_core::UnixTime(1_700_000_000 + n * 60),
                    })
                    .collect(),
            );
            cx.notify();
        })
    });
    window.run_until_parked();
    click(window, "place-Friends");
    click(window, "friends-tab-Friends");
    // Seen most recently first: Wren, then the first of the others.
    assert!(window.debug_bounds("friend-w").is_some());
    assert!(window.debug_bounds("friend-f0").is_some());
    assert!(window.debug_bounds("friend-f299").is_none());

    click(window, "friend-w");
    for _ in 0..3 {
        window.run_until_parked();
    }
    assert!(window.debug_bounds("chat-message-299").is_some());
    assert!(window.debug_bounds("chat-message-0").is_none());
    let field = window.debug_bounds("chat-field").unwrap();
    let newest = window.debug_bounds("chat-message-299").unwrap();
    assert!(
        newest.bottom() <= field.top(),
        "the newest message shows above the field"
    );
}

/// With the desktop's animations off, nothing eases: once a change is
/// drawn, nothing asks for another frame.
#[skaera::test]
fn with_animations_off_nothing_keeps_drawing(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let settled = |cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
        window.run_until_parked();
        let before = crate::view::motion::frames_requested();
        for _ in 0..3 {
            cubby.update(window, |_, cx| cx.notify());
            window.run_until_parked();
        }
        crate::view::motion::frames_requested() - before
    };
    assert_eq!(settled(&cubby, window), 0, "the library");
    click(window, tile("alpha"));
    assert_eq!(settled(&cubby, window), 0, "a game’s page");
    click(window, "back");
    window.simulate_keystrokes("ctrl-f");
    assert_eq!(settled(&cubby, window), 0, "search opening");
    window.simulate_keystrokes("escape");
    assert_eq!(settled(&cubby, window), 0, "search closing");
}

/// Moves time on by `ms` in 16 ms frames, drawing each.
fn frames(cubby: &Entity<Cubby>, window: &mut VisualTestContext, ms: u64) {
    for _ in 0..ms.div_ceil(16) {
        crate::view::motion::advance(std::time::Duration::from_millis(16));
        cubby.update(window, |_, cx| cx.notify());
        window.run_until_parked();
    }
}

/// A dialog grows in as it opens and fades out after it closes, taking no
/// clicks while it does: they go to the page.
#[skaera::test]
fn a_dialog_grows_in_place_and_fades_out_without_taking_clicks(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|_, cx| cx.set_animations_enabled(true));
    open_settings(window);
    click(window, "sign-out-epic");
    let opening = window.debug_bounds("confirm").unwrap();
    // Skaera's spring, settled.
    frames(&cubby, window, 450);
    let open = window.debug_bounds("confirm").unwrap();
    // It grows about its centre as GNOME's do (only how it's drawn): laid
    // out where it settles from its first frame, it doesn't move.
    assert_eq!(opening.origin, open.origin);

    window.simulate_keystrokes("escape");
    window.run_until_parked();
    frames(&cubby, window, 48);
    assert!(
        window.debug_bounds("confirm").is_some(),
        "still drawn while it fades"
    );
    // A press on Settings, under its dimmed layer, reaches it.
    assert!(window.debug_bounds("compatibility").is_none());
    click(window, "settings-compatibility");
    assert!(window.debug_bounds("compatibility").is_some());
    frames(&cubby, window, 300);
    assert!(window.debug_bounds("confirm").is_none());
}

/// A game's page on the desktop (option K): the cover, and beside it the
/// title, Play and the numbers, down to the cover's foot; the tabs under.
#[skaera::test]
fn a_games_cover_sits_beside_its_title_and_play(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    click(window, tile("alpha"));
    let at = |window: &mut VisualTestContext, selector: &'static str| {
        window
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} isn’t on screen"))
    };
    let cover = at(window, "cover");
    let (title, play, stats) = (
        at(window, "game-title"),
        at(window, "main-action"),
        at(window, "stats"),
    );
    for (name, beside) in [("title", title), ("Play", play), ("numbers", stats)] {
        assert!(
            beside.left() > cover.right(),
            "{name} {beside:?} beside {cover:?}"
        );
        assert!(
            beside.bottom() <= cover.bottom(),
            "{name} within the cover’s height"
        );
    }
    assert!(title.bottom() <= play.top() && play.bottom() <= stats.top());
    assert!(at(window, "tab-Overview").top() >= cover.bottom());
}

/// A game's page comes in rising, as does another tab; drawn again, it
/// stays put.
#[skaera::test]
fn a_page_and_a_tab_come_in_rising(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|_, cx| cx.set_animations_enabled(true));
    click(window, tile("alpha"));
    let coming = window.debug_bounds("cover").unwrap().origin.y;
    frames(&cubby, window, 300);
    let settled = window.debug_bounds("cover").unwrap().origin.y;
    let rose = f32::from(coming - settled);
    let rise = skaera::widgets::motion::RISE;
    assert!((rose - rise).abs() < 0.5, "rose {rose}");
    // Drawn again, nothing moves.
    frames(&cubby, window, 48);
    assert_eq!(window.debug_bounds("cover").unwrap().origin.y, settled);

    // Another tab comes in rising under the page, which stays.
    click(window, "tab-Settings");
    let tab_coming = window.debug_bounds("game-settings").unwrap().origin.y;
    assert_eq!(window.debug_bounds("cover").unwrap().origin.y, settled);
    frames(&cubby, window, 300);
    let tab_settled = window.debug_bounds("game-settings").unwrap().origin.y;
    assert!((f32::from(tab_coming - tab_settled) - rise).abs() < 0.5);
}

/// Something that arrives after loading fades in once, then is still;
/// ready from the first, it's simply there.
#[skaera::test]
fn content_fades_in_once_it_arrives(cx: &mut TestAppContext) {
    struct Loading {
        ready: bool,
    }
    impl skaera::Render for Loading {
        fn render(
            &mut self,
            _: &mut skaera::Window,
            _: &mut skaera::Context<'_, Self>,
        ) -> impl skaera::IntoElement {
            crate::view::motion::arrive(
                "content",
                self.ready,
                skaera::Styled::size(skaera::div(), skaera::px(10.)),
            )
        }
    }
    let frames_while = |view: &Entity<Loading>, window: &mut VisualTestContext, ms: u64| {
        let before = crate::view::motion::frames_requested();
        for _ in 0..ms.div_ceil(16) {
            crate::view::motion::advance(std::time::Duration::from_millis(16));
            view.update(window, |_, cx| cx.notify());
            window.run_until_parked();
        }
        crate::view::motion::frames_requested() - before
    };
    // Ready from the first: no fade.
    let (view, window) = cx.add_window_view(|_, _| Loading { ready: true });
    assert_eq!(frames_while(&view, window, 100), 0);

    let (view, window) = cx.add_window_view(|_, _| Loading { ready: false });
    assert_eq!(frames_while(&view, window, 100), 0, "waiting asks nothing");
    view.update(window, |view, cx| {
        view.ready = true;
        cx.notify();
    });
    assert!(frames_while(&view, window, 300) > 0, "it fades in");
    assert_eq!(frames_while(&view, window, 300), 0, "then it’s still");
}

/// A bar joining the page opens its place, the covers under it gliding
/// down to make room, rather than jumping.
#[skaera::test]
fn a_bar_joining_opens_its_place_smoothly(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|_, cx| cx.set_animations_enabled(true));
    let cover = |window: &mut VisualTestContext| {
        f32::from(window.debug_bounds(tile("alpha")).unwrap().origin.y)
    };
    let before = cover(window);
    account_state(
        &cubby,
        window,
        Source::Epic,
        cubby_proto::AccountState {
            signed_out: Some("Your sign-in expired".into()),
            ..Default::default()
        },
    );
    let mut places = vec![cover(window)];
    for _ in 0..30 {
        frames(&cubby, window, 16);
        places.push(cover(window));
    }
    let after = *places.last().unwrap();
    assert!(after > before + 20., "room made: {before} to {after}");
    assert!(places[0] < before + 1., "it starts closed");
    // Down a little each frame, never back.
    assert!(
        places.windows(2).all(|pair| pair[1] >= pair[0]),
        "{places:?}"
    );
    assert!(places.windows(2).filter(|pair| pair[1] > pair[0]).count() > 3);
}

/// Every motion settles: once it has, nothing keeps asking for frames.
#[skaera::test]
fn motion_settles(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.update(|_, cx| cx.set_animations_enabled(true));
    let asked = |cubby: &Entity<Cubby>, window: &mut VisualTestContext| {
        let before = crate::view::motion::frames_requested();
        frames(cubby, window, 64);
        crate::view::motion::frames_requested() - before
    };
    let settled = |cubby: &Entity<Cubby>, window: &mut VisualTestContext, what: &str| {
        frames(cubby, window, 2_000);
        assert_eq!(asked(cubby, window), 0, "{what} still moving");
    };
    // A place's fill fades in as it's chosen.
    click(window, "place-Local");
    assert!(asked(&cubby, window) > 0, "the place’s fill fades in");
    settled(&cubby, window, "the place");
    // A game's page, and a tab.
    click(window, "place-Epic Games");
    click(window, tile("alpha"));
    settled(&cubby, window, "the page");
    click(window, "tab-Settings");
    settled(&cubby, window, "the tab");
    click(window, "back");
    // A dialog opening and closing.
    open_settings(window);
    click(window, "sign-out-epic");
    settled(&cubby, window, "the dialog opening");
    window.simulate_keystrokes("escape");
    settled(&cubby, window, "the dialog closing");
}

/// The window's shortcuts work after what had the keyboard's focus is gone:
/// a pressed Play turns into Stop while its game runs, and Ctrl+Q closes
/// the window without a click on it first.
#[skaera::test]
fn shortcuts_work_after_the_focused_button_is_gone(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let alpha = GameId::new(Source::Epic, "alpha").unwrap();
    click(window, tile("alpha"));
    click(window, "main-action");
    cubby.update(window, |cubby, cx| {
        cubby.store_for_test().update(cx, |store, cx| {
            store.apply_for_test(cubby_proto::Event::GameStarted(alpha), cx)
        })
    });
    window.run_until_parked();
    assert!(window.debug_bounds("stop").is_some());
    window.simulate_keystrokes("ctrl-q");
    assert!(window.windows().is_empty(), "Ctrl+Q closes the window");
}

/// Tab moves the focus from section to section (the sidebar, the header
/// bar, the covers), not through every control, and Shift+Tab back; the
/// arrows move within one.
#[skaera::test]
fn tab_moves_between_the_windows_sections(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let focused = |window: &mut VisualTestContext| {
        window
            .a11y_focused()
            .map(|node| (node.role(), node.label().unwrap_or_default().to_owned()))
    };
    let mut seen = Vec::new();
    for _ in 0..12 {
        window.simulate_keystrokes("tab");
        seen.extend(focused(window));
    }
    // Round the window in a few steps: one place of the sidebar's, never
    // the next.
    let places = |seen: &[(skaera::Role, String)]| {
        seen.iter()
            .filter(|(role, _)| *role == skaera::Role::ListItem)
            .map(|(_, label)| label.clone())
            .collect::<Vec<_>>()
    };
    let round = seen
        .iter()
        .skip(1)
        .position(|node| *node == seen[0])
        .unwrap()
        + 1;
    assert!(round <= 6, "{seen:?}");
    assert_eq!(places(&seen[..round]).len(), 1, "{seen:?}");
    assert!(
        seen[..round]
            .iter()
            .any(|(_, label)| label.eq_ignore_ascii_case("alpha")),
        "a cover: {seen:?}"
    );
    // In the sidebar, Down goes to the next place; Tab and Shift+Tab come
    // back to it there, where it was left.
    for _ in 0..round {
        if focused(window).is_some_and(|(role, _)| role == skaera::Role::ListItem) {
            break;
        }
        window.simulate_keystrokes("tab");
    }
    window.simulate_keystrokes("down");
    let place = focused(window);
    window.simulate_keystrokes("tab");
    assert_ne!(focused(window), place);
    window.simulate_keystrokes("shift-tab");
    assert_eq!(focused(window), place);
}

/// Screen readers hear the sidebar as the window's places, and a game's
/// page's tabs as tabs.
#[skaera::test]
fn screen_readers_hear_the_places_and_a_games_tabs(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let nodes = window.a11y_tree();
    assert!(
        nodes.iter().any(|node| {
            node.role() == skaera::Role::Navigation && node.label() == Some("Places")
        })
    );
    let all = nodes
        .iter()
        .find(|node| node.role() == skaera::Role::ListItem && node.label() == Some("All games"))
        .expect("All games");
    assert_eq!(all.is_selected(), Some(true));
    click(window, tile("alpha"));
    let nodes = window.a11y_tree();
    assert!(
        nodes
            .iter()
            .any(|node| node.role() == skaera::Role::TabList)
    );
    let overview = nodes
        .iter()
        .find(|node| node.role() == skaera::Role::Tab && node.label() == Some("Overview"))
        .expect("Overview");
    assert_eq!(overview.is_selected(), Some(true));
}

/// Uninstalling can't be taken back: the question opens with the keyboard
/// on Cancel, so Enter never uninstalls by accident.
#[skaera::test]
fn uninstalling_opens_on_cancel(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, vec![game(Source::Epic, "alpha", true)]);
    click(window, tile("alpha"));
    click(window, "more");
    click(window, "more-menu-row-4");
    let focused = window
        .a11y_focused()
        .map(|node| (node.role(), node.label().unwrap_or_default().to_owned()));
    assert_eq!(focused, Some((skaera::Role::Button, "Cancel".to_owned())));
    let nodes = window.a11y_tree();
    let alert = nodes
        .iter()
        .find(|node| node.role() == skaera::Role::AlertDialog)
        .expect("an alert dialog");
    assert!(alert.is_modal());
    // Enter, let go, presses Cancel.
    window.simulate_keystrokes("enter");
    assert!(window.debug_bounds("confirm-action").is_none());
}

/// Ctrl+? shows the keyboard shortcuts, as GNOME's apps do, and so does
/// Settings beside About; typing filters them and Escape closes them.
#[skaera::test]
fn keyboard_shortcuts_open_with_ctrl_question_mark_and_from_settings(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    window.simulate_keystrokes("ctrl-?");
    window.run_until_parked();
    assert!(window.debug_bounds("shortcuts").is_some());
    // The dialog's rows: list items whose keys are their description (the
    // sidebar's places behind it have counts there, or nothing).
    let shortcut = |window: &mut VisualTestContext| -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = window
            .a11y_tree()
            .iter()
            .filter(|node| {
                node.role() == skaera::Role::ListItem
                    && node
                        .description()
                        .is_some_and(|keys| keys.chars().any(char::is_alphabetic))
            })
            .map(|node| {
                (
                    node.label().unwrap_or_default().to_owned(),
                    node.description().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        rows.sort();
        rows
    };
    let all = shortcut(window);
    assert!(
        all.contains(&("Back".into(), "Alt+\u{2190}".into())),
        "{all:?}"
    );
    assert!(all.contains(&("Search".into(), "Ctrl+F or start typing".into())));
    let nodes = window.a11y_tree();
    assert!(nodes.iter().any(|node| {
        node.role() == skaera::Role::Dialog && node.label() == Some("Keyboard shortcuts")
    }));
    window.simulate_input("close");
    window.run_until_parked();
    assert_eq!(
        shortcut(window)
            .into_iter()
            .map(|(title, _)| title)
            .collect::<Vec<_>>(),
        ["Close search, a menu or a dialog", "Close the window"]
    );
    // Escape empties the search, then closes the dialog.
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_some()));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_none()));
    // From Settings, beside About.
    click(window, "main-menu");
    click(window, "main-menu-menu-menu-shortcuts");
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_some()));
    click(window, "shortcuts-close");
    assert!(cubby.update(window, |cubby, _| cubby.shortcuts.is_none()));
}

/// The dialogs' titles and their ways out are in their header bars, as
/// libadwaita's: the install dialog's × at its header's end.
#[skaera::test]
fn adding_a_game_has_its_title_and_close_in_its_header(cx: &mut TestAppContext) {
    let (_cubby, window) = open(cx, library());
    click(window, "add-game");
    let card = window.debug_bounds("add-game-dialog").unwrap();
    let header = window.debug_bounds("add-game-dialog-header").unwrap();
    let close = window.debug_bounds("add-game-dialog-close").unwrap();
    assert!(header.top() - card.top() <= skaera::px(1.));
    assert!(header.contains(&close.center()));
    assert!(close.center().x > card.center().x);
    let nodes = window.a11y_tree();
    assert!(
        nodes.iter().any(|node| {
            node.role() == skaera::Role::Dialog && node.label() == Some("Add game")
        })
    );
}

/// The sidebar's rows span it and Settings keeps to its foot, from the
/// first frame and after frames that change the page beside it (which lay
/// the sidebar out again under a new parent): they once came out as wide
/// as their text, Settings under the last row.
#[skaera::test]
fn the_sidebars_rows_span_it_from_frame_to_frame(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let check = |window: &mut VisualTestContext, when: &str| {
        let places = window.debug_bounds("places").unwrap();
        let sidebar = window.debug_bounds("library-split-sidebar").unwrap();
        // The page's height less its header's.
        assert!(
            places.bottom() >= sidebar.bottom() - skaera::px(1.),
            "{when}: the rows' scroller is short: {places:?} in {sidebar:?}"
        );
        for row in ["place-All games", "place-Downloads"] {
            let row = window.debug_bounds(row).unwrap();
            assert_eq!(
                row.size.width,
                places.size.width - skaera::px(16.),
                "{when}: {row:?} in {places:?}"
            );
        }
    };
    check(window, "the first frame");
    click(window, tile("alpha"));
    check(window, "a game’s page");
    click(window, "back");
    check(window, "back");
    click(window, "search");
    check(window, "search");
    click(window, "place-Local");
    check(window, "another place");
    window.simulate_resize(skaera::size(skaera::px(900.), skaera::px(700.)));
    window.run_until_parked();
    check(window, "a resize");
}

/// The window at a phone's width: every view adapts (`ui_tests/phone.rs`).
mod keyboard;
mod phone;

/// Every header's title is the same, centred on its header: the app's name
/// over the sidebar, the place's over the page.
#[skaera::test]
fn the_sidebar_and_the_page_have_one_kind_of_title_centred(cx: &mut TestAppContext) {
    let (_, window) = open(cx, library());
    let headings = window.a11y_tree();
    assert!(
        headings
            .iter()
            .any(|node| node.role() == skaera::Role::Heading && node.label() == Some("Cubby")),
        "the sidebar is titled with the app’s name"
    );
    let pairs = [
        ("sidebar-title", "sidebar-header"),
        ("page-title", "header"),
    ];
    let mut heights = Vec::new();
    for (title, header) in pairs {
        let title = window.debug_bounds(title).unwrap();
        let header = window.debug_bounds(header).unwrap();
        assert!(
            (f32::from(title.center().x) - f32::from(header.center().x)).abs() < 1.,
            "{title:?} centred in {header:?}"
        );
        heights.push(title.size.height);
    }
    assert_eq!(heights[0], heights[1], "the same size");
}

/// The arrows reach everything by where it is: from a place in the
/// sidebar across to the covers, along them, back to the sidebar; Enter
/// opens a game, Escape leaves it. The ring is round the card, rising with
/// it, at its corners: never a capsule.
#[skaera::test]
fn the_arrows_walk_the_sidebar_and_the_covers(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let game = |window: &mut VisualTestContext| {
        cubby.update(window, |cubby, _| cubby.game_and_ring_for_test().0)
    };
    // Nothing focused: the first arrow takes the stop nearest the top left.
    click(window, "place-Local");
    click(window, "place-All games");
    window.simulate_keystrokes("right");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert_eq!(
        game(window).map(|id| id.to_string()),
        Some("epic:alpha".into())
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(game(window).is_none(), "Escape left the game’s page");

    // Along the covers: alpha, charlie, bravo in order.
    click(window, "place-All games");
    window.simulate_keystrokes("right right");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert_eq!(
        game(window).map(|id| id.to_string()),
        Some("imported:charlie".into())
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    // From the first cover, Left is the sidebar again: Down there moves
    // through the places.
    click(window, "place-All games");
    window.simulate_keystrokes("right left down");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(game(window).is_none(), "a place, not a game");

    // The ring round a cover's card is the card's shape, just outside it.
    click(window, "place-All games");
    window.simulate_keystrokes("right");
    window.run_until_parked();
    let ring = cubby.update(window, |cubby, _| cubby.game_and_ring_for_test().1);
    let (_, settled) = ring.trajectory().expect("a ring");
    let tile = window.debug_bounds(tile("alpha")).unwrap();
    assert!(
        settled.size.width > tile.size.width - skaera::px(1.)
            && settled.size.height < tile.size.height + skaera::px(13.),
        "round the card ({settled:?} for {tile:?})"
    );
}

/// Up and down keep to the page, spatially: from a tab, Up is what's
/// above it in the page (Play above Overview), never the sidebar beside;
/// from the covers' top row it never lands in the sidebar either.
#[skaera::test]
fn up_keeps_to_the_page_and_never_reaches_the_sidebar(cx: &mut TestAppContext) {
    let (cubby, window) = open(cx, library());
    let ring = cubby.update(window, |cubby, _| cubby.game_and_ring_for_test().1);
    let ringed = |window: &mut VisualTestContext| {
        window.run_until_parked();
        ring.trajectory().expect("a ring").1
    };
    let sidebar_edge = window.debug_bounds("place-All games").unwrap().right();
    click(window, tile("alpha"));
    click(window, "tab-Overview");
    window.simulate_keystrokes("up");
    let play = window.debug_bounds("main-action").unwrap();
    let (at, round) = (
        ringed(window),
        play.dilate(skaera::px(skaera::widgets::focus::REACH)),
    );
    assert!(
        round.dilate(skaera::px(0.01)).contains(&at.origin)
            && round.dilate(skaera::px(0.01)).contains(&at.bottom_right())
            && (at.size.width - round.size.width).abs() < skaera::px(0.01),
        "Play is above Overview: {at:?} for {round:?}"
    );
    click(window, "tab-Settings");
    let tab = window.debug_bounds("tab-Settings").unwrap();
    window.simulate_keystrokes("up");
    let above = ringed(window);
    assert!(
        above.bottom() <= tab.top() && above.left() > sidebar_edge,
        "{above:?}"
    );
    click(window, "back");
    // From a cover in the top row, Up stays over the page's column.
    click(window, "place-All games");
    window.simulate_keystrokes("right up");
    assert!(
        ringed(window).left() > sidebar_edge,
        "up from a cover stayed out of the sidebar"
    );
}
