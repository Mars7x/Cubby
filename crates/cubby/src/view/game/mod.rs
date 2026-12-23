//! A game's page, as the design mockup (direction A) draws it.
//!
//! Facts the service can't know yet say so ("Checking…", "Not made yet")
//! rather than inventing a value. While the game runs, Play becomes Stop;
//! with an update ready, Update.

mod achievements;
mod add_ons;
mod news;
mod overview;
mod saves;
mod settings;
mod workshop;

use super::art_colours::{GameColours, Rgb, hex, palette};
use super::format::{ago, played, since};
use super::key_art::Art;
use super::menu::{MenuAction, MenuRow};
use super::navigation::GameTab;
use super::root::Cubby;
use crate::store::{AchievementsState, NewsState, Saves, WorkshopShown};
use crate::theme::{Theme, size};
use achievements::achievements;
use add_ons::add_ons;
use cubby_core::{AppGrid, Game, GameSettings, InstallState, Platform, Runner, Source, UnixTime};
use cubby_proto::SaveState;
use news::news;
use overview::overview;
use saves::saves;
use settings::settings_tab;
use skaera::prelude::*;
use skaera::widgets::navigation::breakpoints;
use skaera::widgets::preferences::{column, column_width};
use skaera::widgets::{
    Button, ButtonSize, MenuButton, ToolbarView, ViewSwitcher, ViewSwitcherBar, ViewSwitcherItem,
};
use skaera::widgets::{LinkButton, PreferencesGroup};
use skaera::{
    AnyElement, Context, Div, FontWeight, ImageSource, ObjectFit, SharedString, div, img, px,
};
use workshop::workshop;
/// The whole page (docs/design.md, "The game page"): the art's colours
/// washed across the page behind everything, a header with Back and Close,
/// then, in the centred content column, the key art whole as a rounded
/// card, the title row, facts, tabs and the tab's content, all scrolling
/// over the still colour.
pub(super) fn page(
    cubby: &Cubby,
    game: &Game,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let settings = cubby.store.read(cx).settings(&game.id).cloned();
    let path = game.art.hero.as_ref().or(game.art.cover.as_ref()).cloned();
    let art = path.as_ref().and_then(|path| cubby.art(path, cx));
    // Over the art's colour, the page's colours are worked out from it
    // (option K): cards and fills shades of its text, its accent the art's.
    let coloured = art.as_deref().map(|art| palette(theme, &art.colours));
    let theme = coloured.as_ref().unwrap_or(theme);
    // The chosen tab, an accent tint with its text checked against it.
    let tab_theme = art.as_deref().map(|art| tab_palette(theme, &art.colours));
    let tab_theme = tab_theme.as_ref().unwrap_or(theme);
    let column = column_width(page_width);
    // Narrow, the tabs go along the page's foot, as libadwaita's view
    // switcher bar, rather than among the content.
    // Narrow (the tabs at the foot, the title and Play centred) once the
    // page is too narrow beside the sidebar, and from then on: still so once
    // the sidebar folds away and the page has more room, so narrowing the
    // window changes it once, never back and forth.
    let tabs_at_foot = cubby.collapsed() || breakpoints::switcher_at_foot(page_width);

    let body = div()
        .flex_1()
        .min_h_0()
        .relative()
        // Another game comes in rising; the header stays.
        .child(
            super::motion::appear(
                "game-body",
                &game.id,
                div()
                    .id("game-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&cubby.page_scroll)
                    .child(
                        div()
                            .pt(px(8.))
                            .pb(px(size::PAGE_BOTTOM))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                div()
                                    .w(px(column))
                                    .flex()
                                    .flex_col()
                                    .gap(px(24.))
                                    .child(title_row(
                                        cubby,
                                        game,
                                        cover(
                                            game,
                                            art.as_deref(),
                                            path.as_deref()
                                                .and_then(|path| cubby.art_aspect(path, cx)),
                                            tabs_at_foot,
                                            theme,
                                        ),
                                        tabs_at_foot,
                                        theme,
                                        cx,
                                    ))
                                    .children(shown_starting(cubby, game, theme, cx))
                                    .children(shown_save_notice(cubby, game, theme, cx))
                                    .when(!tabs_at_foot, |column| {
                                        column.child(tabs(cubby, game, false, tab_theme, cx))
                                    })
                                    .child(
                                        super::motion::appear(
                                            "tab-body",
                                            cubby.tab,
                                            super::motion::arrive(
                                                SharedString::from(format!(
                                                    "tab-ready-{}",
                                                    cubby.tab.label()
                                                )),
                                                tab_ready(cubby, game, cx),
                                                match cubby.tab {
                                                    GameTab::Overview => overview(
                                                        game,
                                                        achieved(cubby, game, cx),
                                                        run_facts(
                                                            cubby,
                                                            game,
                                                            settings.as_ref(),
                                                            cx,
                                                        ),
                                                        cubby
                                                            .store
                                                            .read(cx)
                                                            .service(game.id.source()),
                                                        cubby
                                                            .store
                                                            .read(cx)
                                                            .anti_cheat(&game.id)
                                                            .cloned()
                                                            .flatten()
                                                            .as_ref(),
                                                        page_width,
                                                        theme,
                                                    )
                                                    .into_any_element(),
                                                    GameTab::Settings => settings_tab(
                                                        cubby, game, settings, page_width, theme,
                                                        cx,
                                                    )
                                                    .into_any_element(),
                                                    GameTab::Saves => saves(
                                                        cubby,
                                                        game,
                                                        settings.as_ref(),
                                                        page_width,
                                                        theme,
                                                        cx,
                                                    ),
                                                    GameTab::AddOns => {
                                                        add_ons(cubby, game, page_width, theme, cx)
                                                    }
                                                    GameTab::Achievements => achievements(
                                                        cubby, game, page_width, theme, cx,
                                                    ),
                                                    GameTab::News => {
                                                        news(cubby, game, page_width, theme, cx)
                                                    }
                                                    GameTab::Workshop => {
                                                        workshop(cubby, game, page_width, theme, cx)
                                                    }
                                                },
                                            ),
                                        )
                                        // Another tab comes in rising; the page comes in with its first.
                                        .rise()
                                        .changes_only(),
                                    ),
                            ),
                    ),
            )
            .rise(),
        )
        .children(
            cubby
                .page_bar
                .overlay(cubby.page_scroll.clone(), "page-scrollbar", theme),
        );
    // As every page: Skaera's toolbar view, its header on top and, narrow,
    // the tabs along its foot, each casting the standard shadow over the
    // page scrolled under it. Clear: the window's colour is under it, and
    // the art's over that as it fades in (`root.rs`).
    let page = ToolbarView::new("game-page")
        .palette(theme)
        .top_bar(header(cubby, theme, cx))
        .content(body)
        .scroll(&cubby.page_scroll);
    let page = if tabs_at_foot {
        page.bottom_bar(tabs(cubby, game, true, tab_theme, cx))
    } else {
        page
    };
    page.build(theme)
        .debug_selector(|| "game-page".into())
        .flex_1()
        .min_w_0()
        .h_full()
}

/// `now`, one game's thing at a time on its page (the save notice, the
/// start card), opening into place and fading in, and out again once gone,
/// drawn by `draw` from what it last was; afresh on another game's page.
fn revealed<T: Clone>(
    reveal: &std::cell::RefCell<super::motion::Joins<cubby_core::GameId, T>>,
    cubby: &Cubby,
    game: &Game,
    now: Option<T>,
    animate: bool,
    mut draw: impl FnMut(&T) -> Option<AnyElement>,
) -> Vec<AnyElement> {
    {
        let mut reveal = reveal.borrow_mut();
        if reveal.rows().any(|row| *row.key != game.id) {
            reveal.reset();
        }
        if reveal.sync(now.map(|now| (game.id.clone(), now)), animate) {
            cubby.wants_frame.set(true);
        }
    }
    let reveal = reveal.borrow();
    reveal
        .rows()
        .filter_map(|row| Some(super::motion::gap(&row, draw(row.value)?)))
        .collect()
}

/// The save notice, as [`revealed`].
fn shown_save_notice(
    cubby: &Cubby,
    game: &Game,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Vec<AnyElement> {
    let notice = saves::notice_of(cubby, game, cx);
    let animate = super::motion::animate(cx);
    revealed(
        &cubby.save_notice_reveal,
        cubby,
        game,
        notice,
        animate,
        |notice| saves::save_notice(cubby, game, notice, theme, cx),
    )
}

/// The card of the steps while the game gets ready, as [`revealed`].
fn shown_starting(
    cubby: &Cubby,
    game: &Game,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Vec<AnyElement> {
    let starting = cubby.store.read(cx).starting(&game.id).cloned();
    let animate = super::motion::animate(cx);
    let app: &skaera::App = cx;
    revealed(
        &cubby.starting_reveal,
        cubby,
        game,
        starting,
        animate,
        |starting| Some(starting_card(starting, theme, app).into_any_element()),
    )
}

/// Whether the tab shown has its content, rather than its "Checking…"
/// card: it fades in as it comes.
fn tab_ready(cubby: &Cubby, game: &Game, cx: &skaera::App) -> bool {
    let store = cubby.store.read(cx);
    let id = &game.id;
    match cubby.tab {
        GameTab::Overview => true,
        GameTab::Settings => store.settings(id).is_some(),
        GameTab::Saves => !matches!(store.saves(id), None | Some(Saves::Checking)),
        GameTab::AddOns => store.install_prep(id).is_some_and(|prep| {
            prep.sizes_failed.is_some()
                || prep
                    .options
                    .as_ref()
                    .is_some_and(|options| options.size.is_some())
        }),
        GameTab::Achievements => !matches!(
            store.achievements(id),
            None | Some(AchievementsState::Checking)
        ),
        GameTab::News => !matches!(store.news(id), None | Some(NewsState::Checking)),
        GameTab::Workshop => !matches!(store.workshop(id), None | Some(WorkshopShown::Checking)),
    }
}

/// The art's colours across the whole window, behind the sidebar, the
/// header and the scrolling content (the window draws it: `root.rs`): its small blurred copy, already washed with the page's
/// own colour deepening downward (`key_art::wash`), stretched to cover, so
/// text reads on it in either palette.
/// The sidebar's panel over the art's colour: the copy of the colour with
/// the panel baked in (`key_art`), laid out exactly as [`ambient`] lays out
/// the whole window's, and shown only where the sidebar is.
pub(super) fn sidebar_panel(art: &Art, window: skaera::Size<skaera::Pixels>) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .bottom_0()
        .w(size::SIDEBAR)
        .overflow_hidden()
        .child(
            img(ImageSource::Render(
                if skaera::widgets::style::blur_allowed() {
                    art.panel.clone()
                } else {
                    art.panel_flat.clone()
                },
            ))
            .absolute()
            .top_0()
            .left_0()
            .w(window.width)
            .h(window.height)
            .object_fit(ObjectFit::Cover),
        )
}

///
/// `collapsed`, no sidebar is beside the page, and it covers the window.
pub(super) fn ambient(
    art: &Art,
    window: skaera::Size<skaera::Pixels>,
    collapsed: bool,
) -> impl IntoElement {
    // Only beside the sidebar: under it, the panel's own copy is the one
    // layer (`sidebar_panel`), as two at the window's rounded corners let
    // the one beneath show through. Both are laid out as the whole window,
    // so they meet seamlessly.
    let beside = if collapsed { px(0.) } else { size::SIDEBAR };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(beside)
        .right_0()
        .overflow_hidden()
        .child(
            // The art blurred, or with blur off, its colour alone.
            img(ImageSource::Render(
                if skaera::widgets::style::blur_allowed() {
                    art.ambient.clone()
                } else {
                    art.ambient_flat.clone()
                },
            ))
            .absolute()
            .top_0()
            .left(-beside)
            .w(window.width)
            .h(window.height)
            .object_fit(ObjectFit::Cover),
        )
}

/// The page's palette for its tabs: the chosen one filled with a tint of
/// the accent, its text the accent's deeper (or lighter) shade.
fn tab_palette(theme: &Theme, colours: &GameColours) -> Theme {
    let mut tabs = theme.clone();
    if !theme.high_contrast {
        let colour = |c: Rgb| -> skaera::Hsla { skaera::rgb(hex(c)).into() };
        tabs.selected = colour(colours.tab);
        tabs.text = colour(colours.tab_ink);
    }
    tabs
}

/// The cover's size beside the title, on the desktop and on a phone.
const COVER: (f32, f32) = (172., 258.);
const PHONE_COVER: (f32, f32) = (112., 168.);
/// How wide wide art is, in the cover's place, for a game without a cover.
const WIDE_COVER: f32 = 300.;
const PHONE_WIDE_COVER: f32 = 136.;

/// The game's art beside its title (option K): its portrait cover, whole
/// and rounded; for a game with only wide art, that, as a smaller wide
/// card in the cover's place; for one with none, a card with a gamepad.
/// Never cropped.
fn cover(
    game: &Game,
    art: Option<&Art>,
    aspect: Option<f32>,
    phone: bool,
    theme: &Theme,
) -> AnyElement {
    let (width, height) = if phone { PHONE_COVER } else { COVER };
    let card = |width: f32, height: f32| {
        // nothing-custom: game-art, the cover whole as a card over its
        // colour (docs/design.md, the game page).
        div()
            .id("cover")
            .debug_selector(|| "cover".into())
            .flex_none()
            .w(px(width.round()))
            .h(px(height.round()))
            .rounded(px(if phone { 10. } else { 14. }))
            .overflow_hidden()
            .bg(theme.fill)
            // Soft and below the card, as the library's covers.
            .shadow(vec![skaera::BoxShadow {
                color: skaera::black().opacity(if theme.light { 0.18 } else { 0.4 }),
                offset: skaera::point(px(0.), px(16.)),
                blur_radius: px(20.),
                spread_radius: px(-6.),
            }])
    };
    if let Some(path) = &game.art.cover {
        // Shrunk to the pixels it fills, as the library's covers are.
        return card(width, height)
            .child(
                img(super::key_art::sharp(path.clone(), width))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element();
    }
    if game.art.hero.is_some() {
        // Its shape from the file before the picture's read, so the card
        // keeps its height when it comes.
        let aspect = art.map(|art| art.aspect).or(aspect).unwrap_or(16. / 9.);
        let wide = if phone { PHONE_WIDE_COVER } else { WIDE_COVER };
        let picture = super::motion::arrive(
            "hero-art",
            art.is_some(),
            match art {
                Some(art) => img(ImageSource::Render(art.picture.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div().size_full().into_any_element(),
            },
        );
        return card(wide, (wide / aspect).min(height))
            .child(picture)
            .into_any_element();
    }
    card(width, height)
        .flex()
        .items_center()
        .justify_center()
        .child(super::parts::icon(
            "gamepad",
            if phone { 32. } else { 48. },
            theme.muted,
        ))
        .into_any_element()
}

/// How many of the game's achievements are unlocked, of how many, for
/// Overview's bar: once known, and only where the account's progress is.
fn achieved(cubby: &Cubby, game: &Game, cx: &skaera::App) -> Option<(usize, usize)> {
    match cubby.store.read(cx).achievements(&game.id) {
        Some(AchievementsState::Known(Some(list)))
            if list.progress_known && !list.list.is_empty() =>
        {
            let unlocked = list.list.iter().filter(|item| item.unlocked.is_some());
            Some((unlocked.count(), list.list.len()))
        }
        _ => None,
    }
}

/// The game page's header, as every page's: Back and Close. Dragging it
/// moves the window.
///
/// Collapsed, no sidebar is beside it: it has the window buttons GNOME puts
/// at the start too.
fn header(cubby: &Cubby, theme: &Theme, cx: &mut Context<'_, Cubby>) -> impl IntoElement {
    skaera::widgets::HeaderBar::new("game-header")
        .palette(theme)
        .lit(cubby.menu.is_some())
        .start_buttons(cubby.collapsed())
        .gap(px(8.))
        // A plain arrow, lit under the pointer, as Jellyfiche's Back and the
        // library header's buttons are; only the window buttons wear a disc.
        // Where every page's Back is (`HeaderBar::back`).
        .back(
            Button::new("back")
                .flat()
                .size(ButtonSize::Icon)
                .icon("back")
                .label("Back")
                .shortcut("alt-left")
                .build(theme)
                .debug_selector(|| "back".into())
                .on_click(cx.listener(|cubby, _, _, cx| cubby.close_game(cx))),
        )
        .when_some(
            super::account::account_button(cubby, theme, cx),
            |header, people| header.trailing(people),
        )
}

/// The top of the page (option K, from mockups): the cover, and beside it
/// the title, where the game is from, Install (or Play, or Update) with
/// the favourite and More, and the numbers that matter.
fn title_row(
    cubby: &Cubby,
    game: &Game,
    cover: AnyElement,
    narrow: bool,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let installed = game.install.installation().is_some();
    let service = cubby.store.read(cx).service(game.id.source()).cloned();
    let features = service
        .as_ref()
        .map(|service| service.features)
        .unwrap_or_default();
    // Under the title, quietly: where it's from and what it runs on.
    let mut about: Vec<String> = vec![
        service
            .as_ref()
            .map_or_else(|| "Added by you".to_owned(), |service| service.name.clone()),
    ];
    about.extend(game.platforms.iter().map(|platform| {
        match platform {
            Platform::Linux => "Linux",
            Platform::Windows => "Windows",
        }
        .to_owned()
    }));
    // The phone's layout wherever the page is narrow enough for its tabs
    // to go along its foot, a phone's or a narrow window's alike: one
    // breakpoint for both.
    let phone = narrow;
    let job = cubby
        .store
        .read(cx)
        .job_for(&game.id)
        .filter(|job| !matches!(job.kind, cubby_core::JobKind::Runner { .. }))
        .cloned();
    let running = cubby.store.read(cx).is_running(&game.id);
    let starting = cubby.store.read(cx).starting(&game.id).is_some();
    // A newer build Cubby can install (option B, from mockups): Update
    // takes Play's place, and Play without updating goes into More.
    let update_ready = features.install
        && game
            .install
            .installation()
            .is_some_and(|installation| installation.update.is_some());
    // The page's main action, in whichever of its forms, is a capsule. The
    // keyboard stays on it as it changes.
    let main = cubby.stops.get(super::pages::MAIN_ACTION, cx);
    let action = if installed && running {
        // While it runs, Play becomes Stop (option AG), in plain fill.
        let (id, store) = (game.id.clone(), cubby.store.clone());
        Button::new("stop")
            .pill()
            .icon("stop")
            .label("Stop")
            .build(theme)
            .debug_selector(|| "stop".into())
            .track_focus(&main)
            .on_click(move |_, _, cx| store.update(cx, |store, cx| store.stop(id.clone(), cx)))
    } else if update_ready && !starting {
        // Queued as an update that came on its own would be; while it runs,
        // its job takes this place (`job_action`), then Play comes back.
        let (id, store) = (game.id.clone(), cubby.store.clone());
        Button::new("update")
            .pill()
            .primary()
            .icon("download")
            .label("Update")
            .build(theme)
            // Skaera: an accessible name of its own, saying which game.
            .aria_label(format!("Update {}", game.title))
            .debug_selector(|| "main-action".into())
            .track_focus(&main)
            .on_click(move |_, _, cx| {
                store.update(cx, |store, cx| store.update_game(id.clone(), cx))
            })
    } else if installed {
        let label = if starting { "Starting…" } else { "Play" };
        Button::new("play")
            .pill()
            .primary()
            .icon("play")
            .busy(starting)
            .label(label)
            .build(theme)
            .debug_selector(|| "main-action".into())
            .track_focus(&main)
            .on_click(cx.listener(|cubby, _, _, cx| cubby.play(cx)))
    } else {
        Button::new("install")
            .pill()
            .primary()
            .icon("download")
            .label("Install")
            .build(theme)
            .debug_selector(|| "main-action".into())
            .track_focus(&main)
            .on_click(cx.listener(|cubby, _, _, cx| cubby.play(cx)))
    };

    let (id, favourite) = (game.id.clone(), game.favourite);
    let store = cubby.store.clone();
    let heart = Button::new("favourite")
        .circular()
        .size(ButtonSize::Large)
        .icon(if favourite { "heart-filled" } else { "heart" })
        .label(if favourite {
            "Remove from favourites"
        } else {
            "Add to favourites"
        })
        .build(theme)
        .on_click(move |_, _, cx| {
            store.update(cx, |store, cx| {
                store.set_favourite(id.clone(), !favourite, cx)
            })
        });
    // More: what else can be done with the game, in a menu.
    let mut rows = Vec::new();
    // The build there now, while the update waits: none yet, queued or
    // paused. One running is changing its files, so it can't start then.
    let update_waits = job.as_ref().is_none_or(|job| {
        matches!(job.kind, cubby_core::JobKind::Update { .. })
            && !matches!(job.state, cubby_core::JobState::Running(_))
    });
    if update_ready && update_waits && !running && !starting {
        rows.push(MenuRow::new(
            "Play without updating",
            MenuAction::PlayWithoutUpdating,
        ));
    }
    if installed {
        rows.push(MenuRow::new("Show game files", MenuAction::ShowFiles));
        // Its own launcher, so the dock shows it as itself (decision 0025).
        match game.app_grid {
            AppGrid::Absent => rows.push(MenuRow::new("Add to app grid", MenuAction::AddToAppGrid)),
            AppGrid::Added => rows.push(MenuRow::new(
                "Remove from app grid",
                MenuAction::RemoveFromAppGrid,
            )),
            AppGrid::Outdated => {
                rows.push(MenuRow::new(
                    "Update app grid icon",
                    MenuAction::AddToAppGrid,
                ));
                rows.push(MenuRow::new(
                    "Remove from app grid",
                    MenuAction::RemoveFromAppGrid,
                ));
            }
        }
    }
    if installed && features.verify {
        rows.push(MenuRow::new("Check and repair files", MenuAction::Verify));
    }
    // Move: one item, opening the install dialog to choose where (as
    // installing does), rather than a row for each drive.
    if installed && features.uninstall {
        rows.push(MenuRow::new("Move…", MenuAction::Move));
    }
    if installed && features.uninstall {
        rows.push(MenuRow::new("Uninstall", MenuAction::Uninstall));
    }
    if game.id.source() == Source::Imported {
        rows.push(MenuRow::new("Remove from library", MenuAction::Forget));
    }
    // Only when there's something in it: a game not installed, from a
    // service, has nothing to show, check or remove.
    let more =
        (!rows.is_empty()).then(|| {
            // Over the art's blur, the menu is frosted (the surface rule).
            MenuButton::new("more")
                .circular(ButtonSize::Large)
                .icon("more")
                .label("More")
                .menu(super::menu::menu_of(&rows, cx.entity().downgrade()))
                .min_width(220.)
                .palette(&theme.over_blur())
                .open(cubby.menu_open_from("more"))
                .on_toggle(cx.listener(|cubby, open: &bool, _, cx| {
                    cubby.toggle_menu_button("more", *open, cx)
                }))
        });

    // The title, large and heavy, and under it where the game is from.
    let heading = div()
        .flex()
        .flex_col()
        .gap(px(if phone { 6. } else { 8. }))
        .min_w_0()
        .child(
            super::parts::heading("game-title", 1, game.title.clone())
                // Smaller on a phone, beside the smaller cover: there a
                // short title such as "A Short Hike" keeps to one line.
                .text_size(px(if phone { 24. } else { 40. }))
                .line_height(skaera::relative(1.05))
                .font_weight(FontWeight::EXTRA_BOLD)
                .debug_selector(|| "game-title".into())
                .child(game.title.clone()),
        )
        .child(
            div()
                .text_size(skaera::widgets::text::SECONDARY.px())
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(about.join(", ")),
        );
    let stats = stats(cubby, game, phone, theme, cx);
    {
        // A job under way takes Install's (or Play's) place: what it's
        // doing, and the one thing that can be done about it.
        let (shown, control) = match &job {
            Some(job) => job_action(cubby, job, theme, cx),
            // Starting: a small stop beside it, which ends the start at
            // whatever step it's on.
            None if starting && !running => {
                let (id, store) = (game.id.clone(), cubby.store.clone());
                let stop = Button::new("stop-start")
                    .circular()
                    .size(ButtonSize::Large)
                    .icon("stop")
                    .label("Stop")
                    .build(theme)
                    .debug_selector(|| "stop-start".into())
                    .on_click(move |_, _, cx| {
                        store.update(cx, |store, cx| store.stop(id.clone(), cx))
                    });
                (action.into_any_element(), Some(stop))
            }
            None => (action.into_any_element(), None),
        };
        // Anti-cheat (option ER): where it keeps Linux out, a word that
        // online won't work.
        let anti_cheat = cubby
            .store
            .read(cx)
            .anti_cheat(&game.id)
            .cloned()
            .flatten()
            .filter(|_| installed && job.is_none() && !running && !starting);
        let offline_only = anti_cheat.as_ref().is_some_and(|found| {
            matches!(
                found.linux,
                cubby_proto::AntiCheatLinux::Denied | cubby_proto::AntiCheatLinux::Broken
            )
        });
        let warning = offline_only.then(|| {
            div()
                .debug_selector(|| "online-wont-work".into())
                .text_size(skaera::widgets::text::SECONDARY.px())
                .text_color(super::friends::gold(theme))
                .child("Online won't work on Linux")
        });
        if phone {
            // Phone: the cover beside the title, where it's from and the
            // play time; under them Play as wide as the page, the
            // favourite and More beside it.
            div()
                .flex()
                .flex_col()
                .gap(px(18.))
                .child(
                    div().flex().items_end().gap(px(16.)).child(cover).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(heading)
                            .child(stats),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().flex().flex_col().child(shown))
                        .children(control)
                        .child(heart)
                        .children(more),
                )
                .children(warning)
        } else {
            // Desktop: the cover, and beside it, down to its foot, the
            // title, then Play with the favourite and More, then the
            // numbers.
            div().flex().items_end().gap(px(28.)).child(cover).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .pb(px(4.))
                    .child(heading)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(shown)
                            .children(control)
                            .child(heart)
                            .children(more),
                    )
                    .children(warning)
                    .child(stats),
            )
        }
    }
}

/// What the main button shows while `job` runs for the game (options CR,
/// CS and CU, from mockups), and the round button beside it:
///
/// - **Queued:** "Queued", and × to cancel it.
/// - **Downloading:** the button fills as it goes, with its share and
///   speed, and opens Downloads; Pause beside it.
/// - **Paused:** the same, still, with Resume.
/// - **Getting ready, finishing, checking files, uninstalling:** a spinner
///   and what it's doing; nothing to press until it's done.
fn job_action(
    cubby: &Cubby,
    job: &cubby_core::Job,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> (AnyElement, Option<skaera::Stateful<Div>>) {
    use cubby_core::{JobKind, JobState, ProgressPhase};
    let id = job.id;
    let store = cubby.store.clone();
    let main = cubby.stops.get(super::pages::MAIN_ACTION, cx);
    // Pause, Resume and Cancel in one place, the keyboard staying there.
    let beside = cubby.stops.get("job-control", cx);
    let busy = |label: String| {
        Button::new("job-busy")
            .busy(true)
            .label(label)
            .build(theme)
            .debug_selector(|| "job-busy".into())
            .track_focus(&main)
            .into_any_element()
    };
    let control = |key: &'static str, glyph: &'static str, label: &'static str| {
        Button::new(key)
            .circular()
            .size(ButtonSize::Large)
            .icon(glyph)
            .label(label)
            .build(theme)
            .debug_selector(move || key.into())
            .track_focus(&beside)
    };
    match (&job.kind, &job.state) {
        (JobKind::Uninstall { .. }, _) => (busy("Uninstalling…".into()), None),
        (JobKind::Verify { .. }, JobState::Running(progress)) => (
            busy(format!(
                "Checking files, {}%",
                percent(progress.done.0, progress.total.0)
            )),
            None,
        ),
        (_, JobState::Queued) => {
            let cancel = control("cancel-job", "window-close", "Cancel")
                .on_click(move |_, _, cx| store.update(cx, |store, cx| store.cancel(id, cx)));
            (
                Button::new("job-queued")
                    .icon("history")
                    .label("Queued")
                    .build(theme)
                    // It only says so: Cancel is beside it.
                    .aria_disabled(true)
                    .debug_selector(|| "job-queued".into())
                    .track_focus(&main)
                    .into_any_element(),
                Some(cancel),
            )
        }
        (_, JobState::Running(progress)) if progress.phase == ProgressPhase::Downloading => {
            let pause = control("pause-job", "pause", "Pause")
                .on_click(move |_, _, cx| store.update(cx, |store, cx| store.pause(id, cx)));
            let speed = progress.network_per_second;
            let label = if speed.0 > 0 {
                format!(
                    "{}% at {speed}/s",
                    percent(progress.done.0, progress.total.0)
                )
            } else {
                format!("{}%", percent(progress.done.0, progress.total.0))
            };
            (
                progress_pill(
                    cubby,
                    progress.done.fraction_of(progress.total),
                    label,
                    theme,
                    cx,
                ),
                Some(pause),
            )
        }
        (_, JobState::Running(progress)) => {
            let label = match progress.phase {
                ProgressPhase::Preparing => "Getting ready…".to_owned(),
                ProgressPhase::Verifying => format!(
                    "Checking files, {}%",
                    percent(progress.done.0, progress.total.0)
                ),
                ProgressPhase::Moving => {
                    format!("Moving, {}%", percent(progress.done.0, progress.total.0))
                }
                _ => "Finishing…".to_owned(),
            };
            (busy(label), None)
        }
        (_, JobState::Paused(progress)) => {
            let resume = control("resume-job", "play", "Resume")
                .on_click(move |_, _, cx| store.update(cx, |store, cx| store.resume(id, cx)));
            let label = format!("Paused at {}%", percent(progress.done.0, progress.total.0));
            (
                progress_pill(
                    cubby,
                    progress.done.fraction_of(progress.total),
                    label,
                    theme,
                    cx,
                ),
                Some(resume),
            )
        }
        // Over: it leaves the list as it ends.
        (_, JobState::Failed { .. } | JobState::Finished) => (busy("Finishing…".into()), None),
    }
}

/// `done` of `total` as a whole percentage, never 100 until it's done.
fn percent(done: u64, total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    (done.saturating_mul(100) / total).min(if done >= total { 100 } else { 99 })
}

/// The main button while a download runs (option CS): a button that fills
/// with the download as it goes, saying how far it's got. Opens Downloads.
fn progress_pill(
    cubby: &Cubby,
    fraction: f32,
    label: String,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    // On a phone, narrower, so it, its round button, the favourite and More
    // fit the column across (320 points at the narrowest); still room for
    // "42% at 12.3 MB/s".
    let width = if cubby.layout.get() == breakpoints::Layout::Phone {
        160.
    } else {
        200.
    };
    Button::new("job-progress")
        .label(label)
        .progress(Some(fraction))
        .build(theme)
        .w(px(width))
        .debug_selector(|| "job-progress".into())
        .track_focus(&cubby.stops.get(super::pages::MAIN_ACTION, cx))
        .on_click(cx.listener(|cubby, _, _, cx| {
            cubby.choose_place(super::navigation::Place::Downloads, cx)
        }))
        .into_any_element()
}

/// What a start's `step` says while under way, and once done.
pub(crate) fn start_step_words(step: cubby_proto::StartStep) -> (&'static str, &'static str) {
    use cubby_proto::StartStep;
    match step {
        StartStep::Tools => ("Setting up what runs this game", "Ready to run it"),
        StartStep::Proton => ("Downloading Proton", "Proton ready"),
        StartStep::Runtime => ("Updating the Steam runtime", "Steam runtime up to date"),
        StartStep::Prefix => (
            "Creating Windows files for this game",
            "Windows files ready",
        ),
        StartStep::Fixes => ("Applying fixes", "Fixes applied"),
        StartStep::Libraries => (
            "Installing Windows runtime libraries",
            "Runtime libraries installed",
        ),
        StartStep::Shaders => ("Preparing shader cache", "Shader cache checked"),
        StartStep::Steam => ("Starting Steam", "Steam ready"),
        StartStep::SteamAsking => (
            "Steam is waiting for you in its window",
            "Steam had a question",
        ),
        StartStep::Saves => ("Checking cloud saves", "Cloud saves up to date"),
        StartStep::AntiCheat => ("Installing anti-cheat support", "Anti-cheat support ready"),
    }
}

/// While a game gets ready to start (option FD): every step it takes,
/// listed from the start, ticked off in place as each is done, then
/// starting the game itself; work that couldn't be foreseen shows as a
/// line under the current step, never as a new one. And the game's log.
fn starting_card(
    starting: &crate::store::Starting,
    theme: &Theme,
    cx: &skaera::App,
) -> impl IntoElement + use<> {
    use cubby_proto::StartStep;
    let words = start_step_words;
    // Unforeseen work, under the current step.
    let aside = |step: StartStep| match step {
        StartStep::Prefix => "Updating this game's Windows files",
        other => words(other).0,
    };
    let progress = &starting.progress;
    let first = progress
        .plan
        .iter()
        .any(|step| matches!(step, StartStep::Prefix | StartStep::Libraries));
    let marker = |child: AnyElement| {
        div()
            .size(px(16.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(child)
    };
    let check = || super::parts::icon("check", 16., theme.accent).into_any_element();
    let turning = |key: usize| {
        skaera::widgets::Spinner::new(("start-step", key), 14., theme.text).into_any_element()
    };
    // A step still to come has no mark; its words are muted.
    let waiting = || div().into_any_element();
    // A row: its marker, its words, and under the current one any aside.
    let row = |index: usize, doing: &'static str, done: &'static str| {
        let (mark, text, muted, note): (_, String, _, _) = match index.cmp(&progress.done) {
            std::cmp::Ordering::Less => (check(), done.into(), false, None),
            // With how far it's got, where the step can tell.
            std::cmp::Ordering::Equal => (
                turning(index),
                match progress.percent {
                    Some(percent) => format!("{doing}, {percent}%"),
                    None => doing.into(),
                },
                false,
                progress.aside.map(aside),
            ),
            std::cmp::Ordering::Greater => (waiting(), doing.into(), true, None),
        };
        // The step under way is read out as each comes.
        let words = if index == progress.done {
            super::parts::spoken("start-step-now", doing)
        } else {
            super::parts::readable(
                format!("start-step-{index}"),
                if index < progress.done { done } else { doing },
            )
        };
        words
            .debug_selector(move || format!("start-step-{index}"))
            .flex()
            .gap(px(12.))
            .text_color(if muted { theme.muted } else { theme.text })
            .child(marker(mark).mt(px(3.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(text)
                    .children(note.map(|note| {
                        div()
                            .debug_selector(|| "start-aside".into())
                            .text_size(skaera::widgets::text::CAPTION.px())
                            .text_color(theme.muted)
                            .font_weight(FontWeight::NORMAL)
                            .child(note)
                    })),
            )
            .into_any_element()
    };
    let mut rows: Vec<AnyElement> = progress
        .plan
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let (doing, done) = words(*step);
            row(index, doing, done)
        })
        .collect();
    rows.push(row(
        progress.plan.len(),
        "Starting the game",
        "Starting the game",
    ));
    let log = starting.log.clone();
    PreferencesGroup::new()
        .heading(if first {
            "Getting ready for its first start"
        } else {
            "Getting ready to start"
        })
        .header_suffix(
            LinkButton::new("show-log", "", "Show log")
                .external(false)
                .on_click(move |_, _, cx| cx.open_with_system(&log))
                .build(theme, cx),
        )
        .rows(rows.into_iter().map(|row| div().py(px(10.)).child(row)))
        .build(theme)
        .debug_selector(|| "starting-card".into())
}

/// The numbers that matter, under Play: play time in the accent, when it
/// was last played (or how long this session has lasted), and its size on
/// disk, each large over its label. On a phone, beside the cover, the play
/// time alone, with when it was last played in its label.
fn stats(cubby: &Cubby, game: &Game, phone: bool, theme: &Theme, cx: &skaera::App) -> Div {
    let size = match &game.install {
        InstallState::Installed(i) if i.size.0 > 0 => Some(i.size.to_string()),
        _ => None,
    };
    let playing = cubby.store.read(cx).playing_since(&game.id);
    let recent = match playing {
        Some(since) if since.elapsed().as_secs() < 60 => {
            ("Playing for", "Under a minute".to_owned())
        }
        Some(since) => ("Playing for", played(since.elapsed())),
        None => (
            "Last played",
            ago(game.playtime.last_played, UnixTime::now()),
        ),
    };
    let total = played(game.playtime.total);
    let stats: Vec<(String, String)> = if phone {
        let label = match (playing, game.playtime.last_played) {
            (Some(_), _) => "Played, playing now".to_owned(),
            (None, Some(_)) => format!("Played, {}", recent.1.to_lowercase()),
            (None, None) => "Played".to_owned(),
        };
        vec![(label, total)]
    } else {
        [
            Some(("Played".to_owned(), total)),
            Some((recent.0.to_owned(), recent.1)),
        ]
        .into_iter()
        .chain([size.map(|size| ("On disk".to_owned(), size))])
        .flatten()
        .collect()
    };
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(28.))
        .gap_y(px(12.))
        .debug_selector(|| "stats".into())
        .children(stats.into_iter().enumerate().map(|(at, (label, value))| {
            super::parts::readable(format!("stat-{at}"), format!("{label}: {value}"))
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(if phone { 19. } else { 24. }))
                        .line_height(skaera::relative(1.15))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        // The play time in the accent: the game's own colour.
                        .when(at == 0, |value| value.text_color(theme.accent))
                        .whitespace_nowrap()
                        .child(value),
                )
                .child(
                    div()
                        .text_size(skaera::widgets::text::CAPTION.px())
                        .text_color(theme.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(label),
                )
        }))
}

/// The rest of what's known about how it runs, for Overview's details:
/// what runs it, ProtonDB's rating, and its cloud saves.
fn run_facts(
    cubby: &Cubby,
    game: &Game,
    settings: Option<&GameSettings>,
    cx: &mut Context<'_, Cubby>,
) -> Vec<(&'static str, String)> {
    let mut facts = vec![(
        "Runs with",
        settings.map_or("…".to_owned(), |settings| runs_with(&settings.runner)),
    )];
    facts.extend(linux_facts(cubby, game, cx));
    facts.extend(cloud_saves_fact(cubby, game, settings, cx).map(|value| ("Cloud saves", value)));
    facts
}

/// How a Steam game is rated for Linux: ProtonDB's rating, holding its
/// place with "Checking…" until known.
fn linux_facts(
    cubby: &Cubby,
    game: &Game,
    cx: &mut Context<'_, Cubby>,
) -> Vec<(&'static str, String)> {
    if game.id.source() != Source::Steam {
        return Vec::new();
    }
    let known = cubby.store.read(cx).compatibility(&game.id).cloned();
    let protondb = match &known {
        None => "Checking…".to_owned(),
        Some(found) => found.protondb.as_deref().map_or_else(
            || "No reports".to_owned(),
            crate::view::game::settings::language_name,
        ),
    };
    vec![("ProtonDB", protondb)]
}

/// The Cloud saves fact: how the last sync went, or what's under way;
/// before installing, whether the service keeps the game's saves ("Kept
/// by Epic Games", "Not supported"). Left out for games whose service keeps
/// none.
fn cloud_saves_fact(
    cubby: &Cubby,
    game: &Game,
    settings: Option<&GameSettings>,
    cx: &mut Context<'_, Cubby>,
) -> Option<String> {
    let store = cubby.store.read(cx);
    if !store.features(game.id.source()).cloud_saves {
        return None;
    }
    let service = store.service_name(game.id.source());
    let installed = game.install.installation().is_some();
    if store.saves_syncing(&game.id) {
        return Some("Syncing…".to_owned());
    }
    // Its place is kept while it's asked, so nothing shifts when it comes.
    let checking = Saves::Checking;
    let saves = store.saves(&game.id).unwrap_or(&checking);
    if matches!(saves, Saves::Known(None)) {
        return Some("Not supported".to_owned());
    }
    if installed && settings.is_some_and(|settings| !settings.sync_saves) {
        return Some("Off".to_owned());
    }
    Some(match saves {
        Saves::Checking => "Checking…".to_owned(),
        Saves::Failed(_) => "Couldn't check".to_owned(),
        Saves::Known(None) => "Not supported".to_owned(),
        Saves::Known(Some(status)) if status.problem.is_some() => "Couldn't sync".to_owned(),
        Saves::Known(Some(status)) => match status.state {
            SaveState::CloudNewer => format!("Newer save on {service}"),
            SaveState::LocalNewer => "Not sent yet".to_owned(),
            SaveState::NotSynced => "Not synced yet".to_owned(),
            SaveState::Empty => "No saves yet".to_owned(),
            SaveState::NotInstalled => format!("Kept by {service}"),
            SaveState::InSync => match status.synced {
                Some(when) => format!("Synced {}", since(when, UnixTime::now()).to_lowercase()),
                None => "In sync".to_owned(),
            },
        },
    })
}

/// What runs the game, in a word, for the facts row: the version shows on
/// the Settings tab.
fn runs_with(runner: &Runner) -> String {
    match runner {
        Runner::Native => "Linux".to_owned(),
        Runner::Proton { .. } => "Proton".to_owned(),
    }
}

/// The page's tabs: Overview and Settings, then what the game's service
/// offers (Saves, Add-ons, Achievements); imported games have only the
/// first two.
///
/// `at_foot`, they're a bar along the page's foot, each its icon over its
/// label.
fn tabs(
    cubby: &Cubby,
    game: &Game,
    at_foot: bool,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let mut shown = vec![GameTab::Overview, GameTab::Settings];
    let features = cubby.store.read(cx).features(game.id.source());
    // Saves: the service's cloud saves, else (installed) those on this
    // computer alone.
    if features.cloud_saves || game.install.installation().is_some() {
        shown.push(GameTab::Saves);
    }
    // Settled when the page opens, so no tab arrives late (or leaves):
    // what nearly every game of its store has is always there, and what
    // few have is there when the store's said so ahead (`Game::extras`),
    // else once its answer says so, or while it's open.
    let steam = game.id.source() == cubby_core::Source::Steam;
    let has_add_ons = game.extras.add_ons == Some(true)
        || cubby
            .store
            .read(cx)
            .install_prep(&game.id)
            .and_then(|prep| prep.options.as_ref())
            .is_some_and(|options| !options.parts.is_empty());
    if features.add_ons && (has_add_ons || cubby.tab == GameTab::AddOns) {
        shown.push(GameTab::AddOns);
    }
    // Achievements: Steam's and Epic's games nearly all have some; a game
    // without says so on the tab.
    if features.achievements {
        shown.push(GameTab::Achievements);
    }
    // News: every Steam game's page has its news.
    if steam {
        shown.push(GameTab::News);
    }
    // Workshop: a Steam game's that has one.
    let has_workshop = game.extras.workshop == Some(true)
        || matches!(
            cubby.store.read(cx).workshop(&game.id),
            Some(crate::store::WorkshopShown::Known(Some(_)))
        );
    if has_workshop || cubby.tab == GameTab::Workshop {
        shown.push(GameTab::Workshop);
    }
    // No scrolling container: the tabs always fit the narrowest window.
    // Each fills in place as it's chosen (the shared view switcher).
    let active = shown
        .iter()
        .position(|tab| *tab == cubby.tab)
        .unwrap_or(usize::MAX);
    let labels: Vec<&'static str> = shown.iter().map(|tab| tab.label()).collect();
    let item = |tab: &GameTab| ViewSwitcherItem::new(tab.label(), tab.label()).icon(tab.icon());
    let choose = cx.listener({
        let shown = shown.clone();
        move |cubby, index: &usize, _, cx| {
            if let Some(tab) = shown.get(*index) {
                cubby.choose_tab(*tab, cx)
            }
        }
    });
    let each = move |index: usize, tab: skaera::Stateful<Div>| {
        let label = labels[index];
        tab.debug_selector(move || format!("tab-{label}"))
    };
    if at_foot {
        shown
            .iter()
            .fold(ViewSwitcherBar::new("tabs"), |bar, tab| bar.item(item(tab)))
            .label("Game page")
            .active(active)
            .on_activate(choose)
            .build_with(theme, each)
            .into_any_element()
    } else {
        shown
            .iter()
            .fold(
                ViewSwitcher::new("tabs").label("Game page"),
                |switcher, tab| switcher.item(ViewSwitcherItem::new(tab.label(), tab.label())),
            )
            .active(active)
            .on_activate(choose)
            .build_with(theme, each)
            .into_any_element()
    }
}

/// A tab's content: one column of sections, as the settings-style pages.
fn tab_column(page_width: f32) -> Div {
    column(column_width(page_width))
}
