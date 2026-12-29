use super::art_colours::{GameColours, hex, palette};
use super::navigation::{Place, Sort};
use super::parts::icon;
use super::root::Cubby;
use crate::store::Status;
use crate::theme::{Theme, size};
use cubby_core::{Game, InstallState, Job, JobState, Platform, Source};
use skaera::prelude::*;
use skaera::widgets::collections::press_in;
use skaera::widgets::navigation::breakpoints::{self, Layout};
use skaera::widgets::preferences::page_padding;
use skaera::widgets::{
    Button, ButtonSize, GridLayout, GridView, Item, MenuButton, SelectionMode, Windowing,
};
use skaera::widgets::{SearchBar, SearchEntry, StatusPage, Tag, ToolbarView};
use skaera::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, px,
};

/// The page beside the sidebar: its header, then the chosen place.
/// The bar for a service that signed out unasked, opening into place and
/// fading in, and out again once dealt with.
fn signed_out_bar(
    cubby: &Cubby,
    window: &Window,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Vec<AnyElement> {
    let shown = (!cubby.place.is_page() && cubby.place.shop().is_none())
        .then(|| super::accounts::signed_out(cubby, cx))
        .flatten();
    let animate = super::motion::animate(cx);
    if cubby
        .signed_out_reveal
        .borrow_mut()
        .sync(shown.map(|shown| ((), shown)), animate)
    {
        super::motion::next_frame(window);
    }
    let reveal = cubby.signed_out_reveal.borrow();
    reveal
        .rows()
        .filter_map(|row| {
            let bar = super::accounts::signed_out_bar(cubby, row.value, theme, cx)?;
            Some(super::motion::gap(&row, bar))
        })
        .collect()
}

pub(super) fn page(
    cubby: &Cubby,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    // Whether the grid's list is drawn: its scroll handle otherwise still
    // measures the last place's, which would show a scrollbar over nothing.
    let mut grid_drawn = false;
    let body = match cubby.store.read(cx).status().clone() {
        Status::Connecting => StatusPage::new("connecting", "Connecting to Cubby’s service")
            .icon("refresh-cw")
            .description("Starting cubbyd if it isn’t running.")
            .build(theme)
            .into_any_element(),
        Status::Failed(message) => {
            let store = cubby.store.clone();
            StatusPage::new("not-answering", "Cubby’s service isn’t answering")
                .icon("circle-alert")
                .description(message)
                .child(
                    Button::new("retry")
                        .primary()
                        .label("Try again")
                        .build(theme)
                        .on_click(move |_, _, cx| store.update(cx, |store, cx| store.connect(cx))),
                )
                .build(theme)
                .into_any_element()
        }
        Status::Ready if cubby.place == Place::Downloads => {
            super::downloads::body(cubby, header_width(window), window, theme, cx)
        }
        Status::Ready if cubby.place.shop().is_some() => super::shop_page::body(cubby, theme, cx),
        Status::Ready if cubby.place == Place::Friends => {
            super::friends::page(cubby, header_width(window), theme, cx)
        }
        Status::Ready if matches!(cubby.place, Place::Wishlist(_)) => {
            let Place::Wishlist(source) = cubby.place else {
                unreachable!()
            };
            super::wishlist::body(cubby, source, header_width(window), theme, cx)
        }
        Status::Ready => {
            let (body, drawn) = grid(cubby, window, theme, cx);
            grid_drawn = drawn;
            body
        }
    };

    let (scroll, bar) = if cubby.place.is_page() {
        (cubby.page_scroll.clone(), &cubby.page_bar)
    } else {
        (cubby.grid_scroll.clone(), &cubby.grid_bar)
    };
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        // Clear: the window's colour is under it (`Cubby::render`), so a
        // game's art can fade out behind it.
        .relative()
        .flex()
        .flex_col()
        // Friends: the list's column, a shade between the sidebar's and the
        // page's, from the top, its title over it (option DV). Not where
        // the list is a page of its own.
        .when(
            cubby.place == Place::Friends
                && !super::friends::collapsed(header_width(window))
                && matches!(cubby.store.read(cx).status(), Status::Ready),
            |page| {
                page.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(super::friends::LIST_WIDTH))
                        .bg(theme.pane),
                )
            },
        )
        .child({
            // Skaera's toolbar view, as every page: the header and the rows
            // under it on top, casting the standard shadow over the page
            // once it's scrolled under them. The store runs into the header
            // and draws its own scrollbar (for the web page's scrolling);
            // the grid scrolls its own list; the other pages share one,
            // which still holds where the last page was.
            let shared_scroll = cubby.place.shop().is_none()
                && cubby.place != Place::Friends
                && (cubby.place.is_page() || grid_drawn);
            let content = div()
                .flex_1()
                .min_h_0()
                .relative()
                // Another place comes in rising; the header stays.
                .child(super::motion::appear("page-body", cubby.place, body).rise())
                .when(shared_scroll, |page| {
                    page.children(bar.overlay(scroll.clone(), "page-scrollbar", theme))
                });
            let mut view = ToolbarView::new("library-page")
                .palette(theme)
                .top_bar(header(cubby, header_width(window), theme, cx))
                .top_bar(search_row(cubby, header_width(window), theme, cx))
                .content(content);
            for bar in signed_out_bar(cubby, window, theme, cx) {
                view = view.top_bar(bar);
            }
            if shared_scroll {
                view = view.scroll(&scroll);
            }
            view.build(theme).flex_1().min_h_0()
        })
}

/// The page's header: the place's name in its middle, as every header's
/// title, and Search, Sort, Add a
/// game and the close button at its end. Dragging any empty part of it moves the window.
///
/// Search is an icon, as in Jellyfiche's toolbar: it (or Ctrl+F, or typing over
/// the library) opens the search bar under the header; Escape or its clear
/// button closes it.
fn header(
    cubby: &Cubby,
    width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let library = !cubby.place.is_page();
    let searching = library && cubby.searching();
    // Collapsed, the page is alone: Back to the sidebar at its start, and
    // the window buttons GNOME puts there. On a phone the header's room is
    // tight, so its parts sit closer.
    let collapsed = cubby.collapsed();
    let phone = Layout::of(width) == Layout::Phone;
    // Its middle is the page's title, as every header's.
    let title = cubby.place.title(cubby.store.read(cx));
    let middle = skaera::widgets::navigation::page_title("page-title", title, theme);
    // Friends beside a conversation is a split view: each lane has its own
    // header, so "Friends" is centred over the list's lane, not over both
    // (the conversation brings its own).
    let friends_split = cubby.place == Place::Friends && !super::friends::collapsed(width);

    // The sidebar's header has the window buttons GNOME puts at the start.
    skaera::widgets::HeaderBar::new("header")
        .palette(theme)
        .lit(cubby.menu.is_some())
        .start_buttons(collapsed)
        .gap(px(if phone { 8. } else { 12. }))
        .when(cubby.page_has_back(), |header| {
            header.back(
                super::parts::back("page-back", phone, theme)
                    .track_focus(&cubby.stops.get(super::pages::PAGE_BACK, cx))
                    .on_click(cx.listener(|cubby, _, _, cx| cubby.page_back(cx))),
            )
        })
        // The store's page has its own history: Back, Forward, Reload
        // before its name, as a browser's toolbar (option BB).
        .when(cubby.place.shop().is_some(), |header| {
            header.start(super::shop_page::navigation(
                cubby,
                cubby.web.as_ref(),
                collapsed,
                phone,
                theme,
                cx,
            ))
        })
        .map(|header| {
            if friends_split {
                // The list's lane less the header's padding either side,
                // so the title sits on the lane's middle.
                header.start(
                    div()
                        .flex_none()
                        .w(px(super::friends::LIST_WIDTH
                            - 2. * skaera::widgets::header_bar::padding(false)))
                        .flex()
                        .justify_center()
                        .child(middle),
                )
            } else {
                header.title(middle)
            }
        })
        .when(library, |header| {
            let palette = super::parts::header_palette(phone, theme);
            let round = |button: Button| match phone {
                true => button.in_pill(),
                false => button.flat(),
            };
            header.end(super::parts::side_by_side(
                "library-buttons",
                phone,
                theme,
                [
                    // Lit while the search row is open, as Jellyfiche's; a second
                    // press closes it.
                    round(Button::new("search"))
                        .size(ButtonSize::Icon)
                        .icon("search")
                        .label("Search")
                        .shortcut("ctrl-f")
                        .chosen(searching)
                        .build(&palette)
                        .debug_selector(|| "search".into())
                        .aria_toggled(if searching {
                            skaera::Toggled::True
                        } else {
                            skaera::Toggled::False
                        })
                        .on_click(cx.listener(move |cubby, _, window, cx| {
                            if searching {
                                cubby.close_search(window, cx)
                            } else {
                                cubby.open_search(window, cx)
                            }
                        }))
                        .into_any_element(),
                    {
                        let rows: Vec<super::menu::MenuRow> = Sort::ALL
                            .map(|sort| {
                                super::menu::MenuRow::new(
                                    sort.label(),
                                    super::menu::MenuAction::Sort(sort),
                                )
                                .checked(cubby.sort == sort)
                            })
                            .to_vec();
                        let sort = MenuButton::new("sort")
                            .icon("sort")
                            .label("Sort")
                            .menu(super::menu::menu_of(&rows, cx.entity().downgrade()))
                            .min_width(220.)
                            .palette(&palette)
                            .open(cubby.menu_open_from("sort"))
                            .on_toggle(cx.listener(|cubby, open: &bool, _, cx| {
                                cubby.toggle_menu_button("sort", *open, cx)
                            }));
                        if phone { sort.in_pill() } else { sort }.into_any_element()
                    },
                    round(Button::new("add-game"))
                        .size(ButtonSize::Icon)
                        .icon("plus")
                        .label("Add game")
                        .build(&palette)
                        .debug_selector(|| "add-game".into())
                        .on_click(cx.listener(|cubby, _, window, cx| cubby.add_game(window, cx)))
                        .into_any_element(),
                ],
            ))
        })
        .when(cubby.place == Place::Downloads, |header| {
            header.end(super::downloads::header_actions(
                cubby,
                width < NARROW_HEADER,
                theme,
                cx,
            ))
        })
        // The people button, beside Close in every header.
        .when_some(
            super::account::account_button(cubby, theme, cx),
            |header, people| header.trailing(people),
        )
}

/// Below this header width, the Downloads page's actions fold to their
/// shortest forms.
const NARROW_HEADER: f32 = 560.;

/// The search bar under the library's header, as Jellyfiche's: it slides down
/// open as search opens and up as it closes (the toolkit's `SearchBar`,
/// at once with animations off).
fn search_row(
    cubby: &Cubby,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> SearchBar {
    let open = !cubby.place.is_page() && cubby.searching();
    SearchBar::new("search-row", open)
        .inset(page_padding(page_width))
        .entry(SearchEntry::new("library-search", cubby.search.clone()).build(theme, cx))
}

/// Whether `title` matches a search: every word of `query` appears in it,
/// ignoring case.
pub(super) fn matches_query(title: &str, query: &str) -> bool {
    let title = title.to_lowercase();
    query
        .split_whitespace()
        .all(|word| title.contains(&word.to_lowercase()))
}

/// How long the pointer rests on a cover before its page's facts are asked
/// for ahead.
const REST: std::time::Duration = std::time::Duration::from_millis(200);

/// The page's width: the window's less the frame and, beside it, the
/// sidebar. Collapsed (a phone, or too narrow for both), the page is the
/// window's whole width.
pub(super) fn header_width(window: &Window) -> f32 {
    let room = breakpoints::available_width(window);
    if Layout::of(room).collapsed() {
        room
    } else {
        room - f32::from(size::SIDEBAR)
    }
}

/// The games in the chosen place that the search leaves, in the order
/// they show.
pub(super) fn games_shown(cubby: &Cubby, cx: &App) -> Vec<Game> {
    let store = cubby.store.read(cx);
    let mut games: Vec<Game> = store
        .games()
        .into_iter()
        .filter(|game| cubby.place.holds(game))
        .filter(|game| matches_query(&game.title, &cubby.query))
        .cloned()
        .collect();
    cubby.sort.apply(&mut games);
    // Installed games (and those installing) first, then the rest, each in
    // the sort's order: what can be played is what comes first.
    games.sort_by_key(|game| {
        game.install.installation().is_none() && store.job_for(&game.id).is_none()
    });
    games
}

/// Scrolls the grid to the cover `cubby` was asked to reveal, if it's out of
/// view, before the rows near the screen are chosen.
fn reveal(cubby: &Cubby, games: &[Game], layout: &GridLayout) {
    let Some(stop) = cubby.reveal.take() else {
        return;
    };
    let Some(index) = games
        .iter()
        .position(|game| super::pages::tile(&game.id) == stop)
    else {
        return;
    };
    let room = f32::from(cubby.grid_scroll.bounds().size.height);
    let row = (index / layout.columns.max(1)) as f32 * layout.pitch();
    let mut at = cubby.grid_scroll.offset();
    let top = f32::from(at.y);
    // The page's own room over the first row and under the last shows too.
    let shown = top.clamp(
        (room - row - layout.pitch() - size::PAGE_TOP).min(-row),
        -row,
    );
    if room > 0. && shown != top {
        at.y = px(shown);
        cubby.grid_scroll.set_offset(at);
    }
}

/// The covers in the chosen place, installed games first and the rest
/// after (faded), as many across as fit; and whether that's the scrolled list, not a notice with none.
fn grid(
    cubby: &Cubby,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> (AnyElement, bool) {
    let store = cubby.store.read(cx);
    let games = games_shown(cubby, cx);
    let jobs: std::collections::HashMap<cubby_core::GameId, Job> = games
        .iter()
        .filter_map(|game| Some((game.id.clone(), store.job_for(&game.id)?.clone())))
        .collect();
    // Each service's mark for its games' covers, where games of more than
    // one store show together: a library that's all from one needs none.
    let several = store
        .games()
        .windows(2)
        .any(|pair| pair[0].id.source() != pair[1].id.source());
    let mixed = several && matches!(cubby.place, Place::All | Place::Favourites);
    let badges: std::collections::HashMap<Source, SharedString> = store
        .services()
        .iter()
        .map(|service| (service.source, service.badge.clone().into()))
        .collect();
    if games.is_empty() {
        let nothing_local = cubby.place == Place::Imported
            && !store
                .games()
                .iter()
                .any(|game| game.id.source() == Source::Imported);
        let (heading, detail, add): (SharedString, SharedString, bool) =
            if store.games().is_empty() || (nothing_local && cubby.query.is_empty()) {
                ("No games yet".into(), "".into(), true)
            } else if !cubby.query.is_empty() {
                (
                    "No matches".into(),
                    format!(
                        "No game here has \u{201c}{}\u{201d} in its title.",
                        cubby.query
                    )
                    .into(),
                    false,
                )
            } else {
                ("Nothing here".into(), "".into(), false)
            };
        let action = add.then(|| {
            Button::new("add-first-game")
                .primary()
                .icon("plus")
                .label("Add game")
                .build(theme)
                .debug_selector(|| "add-first-game".into())
                .on_click(cx.listener(|cubby, _, window, cx| cubby.add_game(window, cx)))
        });
        return (
            StatusPage::new("library-empty", heading)
                .icon("gamepad")
                .description(detail)
                .children(action)
                .build(theme)
                // Read out as a search finds nothing.
                .aria_live(skaera::Live::Polite)
                .into_any_element(),
            false,
        );
    }

    // The gaps between cards are one size at any window width; the covers
    // share what's left, near `size::COVER` (`cover_size`).
    let padding = page_padding(header_width(window));
    let width = header_width(window) - 2. * padding;
    let (cover, gap) = cover_size(width);
    // Each cover on its card (option G): the card's padding round it.
    let card = cover + 2. * CARD_PAD;
    let row_height = cover * 4. / 3. + TILE_TEXT + 2. * CARD_PAD + CARD_FOOT;
    let layout = GridLayout::spread_gaps(width, card, row_height, gap, gap);

    // Skaera's grid in the page, which scrolls as a whole: only the rows
    // near the screen are built, so a large library costs no more per
    // frame than a small one, and covers off screen aren't decoded. The
    // covers keep their own look (they sink in under a press, with no
    // fill or marks), their own Tab stops and clicks.
    let count = games.len();
    reveal(cubby, &games, &layout);
    let stops = cubby.stops.clone();
    let games = std::rc::Rc::new(games);
    let theme_for_items = theme.clone();
    let cubby_entity = cx.entity().downgrade();
    let across = layout.columns.max(1);
    let item = move |index: usize, window: &mut Window, cx: &mut skaera::App| {
        // Its card in its game's colours, as its page has them, read from
        // the same art once it's in view.
        let colour_art = |game: &Game| game.art.hero.clone().or_else(|| game.art.cover.clone());
        let light = theme_for_items.light;
        // A row's cards come in from the left.
        if index.is_multiple_of(across) {
            let cards = read_order(index, across, count).map(|at| super::key_art::CardArt {
                cover: games[at].art.cover.clone(),
                colour: colour_art(&games[at]),
            });
            super::key_art::read_row(cards, read_width(cover), light, window, cx);
        }
        let game = &games[index];
        let colours =
            colour_art(game).and_then(|path| super::key_art::colours_for(&path, light, cx));
        let job = jobs.get(&game.id).cloned();
        // Reading a game's key art, and asking for its achievements and
        // saves, starts under the pointer, so they're usually there by the
        // time its page opens rather than arriving after.
        let art = game.art.hero.clone().or_else(|| game.art.cover.clone());
        let prefetch = game.id.clone();
        // Its store's mark only where stores mix.
        let badge = mixed.then(|| {
            badges
                .get(&game.id.source())
                .cloned()
                .unwrap_or_else(|| match game.platforms.first() {
                    Some(Platform::Windows) => "WINDOWS".into(),
                    _ => "LINUX".into(),
                })
        });
        let (hovering, opening) = (cubby_entity.clone(), cubby_entity.clone());
        let open = {
            let (id, opening) = (game.id.clone(), opening.clone());
            move |_: &skaera::ClickEvent, _: &mut Window, cx: &mut App| {
                let id = id.clone();
                opening.update(cx, |cubby, cx| cubby.open_game(id, cx)).ok();
            }
        };
        let content = tile(
            game.clone(),
            cover,
            stops.get(super::pages::tile(&game.id), cx),
            colours,
            badge,
            job,
            &theme_for_items,
            open,
        )
        .on_hover(move |hovered: &bool, _, cx| {
            let hovered = *hovered;
            let (art, prefetch) = (art.clone(), prefetch.clone());
            hovering
                .update(cx, |cubby, cx| {
                    if let Some(art) = art.as_ref().filter(|_| hovered) {
                        cubby.art(art, cx);
                    }
                    // Asked ahead once the pointer rests on it, not as
                    // it sweeps across the grid.
                    if hovered {
                        let game = prefetch.clone();
                        cubby.resting_on = Some(game.clone());
                        cx.spawn(async move |cubby, cx| {
                            cx.background_executor().timer(REST).await;
                            let _ = cubby.update(cx, |cubby, cx| {
                                if cubby.resting_on.as_ref() == Some(&game) {
                                    cubby
                                        .store
                                        .update(cx, |store, cx| store.prefetch_page(game, cx));
                                }
                            });
                        })
                        .detach();
                    } else if cubby.resting_on.as_ref() == Some(&prefetch) {
                        cubby.resting_on = None;
                    }
                })
                .ok();
        });
        Item::new(game.title.clone(), content)
    };
    let covers = GridView::new(
        "library-grid",
        Windowing::in_page(&cubby.lazy, &cubby.grid_scroll),
        count,
        layout,
        item,
    )
    .label("Library")
    .mode(SelectionMode::None)
    .fill(None)
    .build(theme, window, cx);
    let list = div()
        .id("library")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&cubby.grid_scroll)
        .px(px(padding))
        .pt(px(size::PAGE_TOP))
        .pb(px(size::PAGE_BOTTOM))
        .child(covers);
    (list.into_any_element(), true)
}

/// The covers' width in a grid `room` points across, and the gap between
/// their cards: as many across as brings them closest to [`size::COVER`], two
/// at least, sharing the row, so it's full at any width with the same gap
/// throughout. On a phone, where two that size don't fit, the gap is smaller.
fn cover_size(room: f32) -> (f32, f32) {
    let usual = size::COVER + 2. * CARD_PAD;
    let gap = if room >= 2. * usual + PHONE_GAP {
        size::GRID_GAP
    } else {
        PHONE_GAP
    };
    let across = ((room + gap) / (usual + gap)).round().max(2.);
    let card = ((room - gap * (across - 1.)) / across).floor();
    ((card - 2. * CARD_PAD).max(1.), gap)
}

/// The order the covers of the row starting at `first` are read in, `across`
/// to a row and `count` in all: from the left.
fn read_order(first: usize, across: usize, count: usize) -> impl Iterator<Item = usize> {
    first..(first + across).min(count)
}

/// The width a cover `width` points across is read at: the next step of 16
/// up, so a window being resized doesn't read every cover again at every
/// width it passes through.
fn read_width(width: f32) -> f32 {
    (width / 16.).ceil() * 16.
}

/// A card's padding round its cover, and the gap between cards on a phone.
/// The cover's corners are the card's less its padding, so the two curves
/// run side by side.
const CARD_PAD: f32 = 8.;
const PHONE_GAP: f32 = 12.;
/// A little more room under a card's words than round its cover.
const CARD_FOOT: f32 = 4.;

/// One game: its cover with badges, its title, and a line of status.
/// `mark` is the game's service's badge, `None` for an imported game.
/// The height under a cover: a line of title and one of what it says
/// (an update, a download), kept whether or not it's used, so a row of
/// covers lines up.
const TILE_TEXT: f32 = 10. + TITLE_LINE + LINE_GAP + STATUS_LINE;
/// A title line's height under a cover.
const TITLE_LINE: f32 = 19.;
/// The line under the title, as tall as the store's tag in it, and the room
/// between the two.
const STATUS_LINE: f32 = 22.;
const LINE_GAP: f32 = 6.;

#[allow(clippy::too_many_arguments)]
fn tile(
    game: Game,
    width: f32,
    focus: skaera::FocusHandle,
    colours: Option<GameColours>,
    mark: Option<SharedString>,
    job: Option<Job>,
    theme: &Theme,
    open: impl Fn(&skaera::ClickEvent, &mut Window, &mut App) + 'static,
) -> skaera::Stateful<skaera::Div> {
    let installation = game.install.installation();
    let installed = installation.is_some();
    let update = installation.is_some_and(|i| i.update.is_some());
    // A download shows on the cover as a bar and in the status line; work
    // with no bar to show (uninstalling, checking files) as a spinner there.
    let uninstalling = job
        .as_ref()
        .is_some_and(|job| matches!(job.kind, cubby_core::JobKind::Uninstall { .. }));
    let checking = job
        .as_ref()
        .is_some_and(|job| matches!(job.kind, cubby_core::JobKind::Verify { .. }));
    let progress = job.as_ref().and_then(|job| match job.state {
        JobState::Running(progress) | JobState::Paused(progress) if !uninstalling && !checking => {
            Some(progress.fraction())
        }
        _ => None,
    });
    let busy = job.as_ref().is_some_and(|job| {
        uninstalling
            || checking
            || matches!(job.state, JobState::Running(progress)
            if progress.phase != cubby_core::ProgressPhase::Downloading)
    });
    // A second line only when it says something: not "Not installed" under
    // nearly every cover of a store's library.
    let status = match (&job, &game.install) {
        (Some(_), _) if uninstalling => "Uninstalling…".to_owned(),
        (Some(_), _) if checking => "Checking files…".to_owned(),
        (Some(job), _) if matches!(job.kind, cubby_core::JobKind::Move { .. }) => {
            "Moving…".to_owned()
        }
        (Some(job), _) => match job.state {
            JobState::Running(progress)
                if progress.phase == cubby_core::ProgressPhase::Downloading =>
            {
                "Downloading".to_owned()
            }
            JobState::Running(_) => "Getting ready…".to_owned(),
            JobState::Paused(_) => "Paused".to_owned(),
            _ => "Queued".to_owned(),
        },
        (None, InstallState::NotInstalled) => String::new(),
        // In words: the cover takes no badge.
        (None, InstallState::Installed(_)) if update => "Update ready".to_owned(),
        // Nothing else: the card's colour and the cover say it's there.
        (None, InstallState::Installed(_)) => String::new(),
    };

    let favourite = game.favourite;
    // All the card shows, in words.
    let described = [
        (installation.is_none() && job.is_none()).then_some("Not installed"),
        Some(status.as_str()).filter(|status| !status.is_empty()),
        favourite.then_some("Favourite"),
        mark.as_ref().map(SharedString::as_ref),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    // Its card (option G, from mockups): its game's colour, the colour its
    // page opens in, once read, and the text in that palette; a game not
    // installed (nor on its way) a grey card.
    let coloured = colours.filter(|_| installed || job.is_some());
    let card_theme = coloured.map(|colours| palette(theme, &colours));
    let grey = theme.text.opacity(0.05);
    let theme = card_theme.as_ref().unwrap_or(theme);
    // The colour comes in over the grey as the cover does over its card, not
    // all at once when it's read.
    // nothing-custom: game-art, a card's own colour (option G).
    let colour = super::motion::arrive(
        skaera::ElementId::Name(format!("card-colour-{}", game.id).into()),
        coloured.is_some(),
        div()
            .absolute()
            .inset_0()
            .rounded(px(skaera::widgets::style::radius::SURFACE))
            .when_some(coloured, |card, colours| {
                card.bg(skaera::rgb(hex(colours.top)))
            }),
    );

    let picture: AnyElement = match &game.art.cover {
        // The cover clips it to its rounded corners; it's drawn from a copy
        // shrunk to the pixels it fills (`motion::picture`).
        Some(path) => super::motion::picture(
            skaera::SharedString::from(format!("cover-{}", game.id)),
            path,
            read_width(width),
        )
        // However soon it's read: the covers there as the library opens fade
        // in as those scrolled to do, rather than popping in.
        .fade_after(std::time::Duration::ZERO)
        .size_full()
        .object_fit(ObjectFit::Cover)
        .into_any_element(),
        None => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(icon("gamepad", 40., theme.muted))
            .into_any_element(),
    };

    // A favourite carries a small heart in its line under the cover:
    // nothing goes over a game's art. Favouriting is on the game's page.
    let heart = favourite.then(|| {
        div()
            .debug_selector({
                let id = game.id.clone();
                move || format!("favourite-{id}")
            })
            .child(icon("heart-filled", 12., theme.muted))
    });

    let selector = format!("tile-{}", game.id);
    div()
        .id(skaera::ElementId::Name(selector.clone().into()))
        .debug_selector(move || selector)
        .child(press_in(
            skaera::ElementId::Name(format!("press-{}", game.id).into()),
            // nothing-custom: game-art, the cover on a card of its game's
            // own colour (option G; docs/design.md, the library).
            div()
                .id(skaera::ElementId::Name(format!("card-{}", game.id).into()))
                .relative()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(CARD_PAD))
                .pb(px(CARD_PAD + CARD_FOOT))
                .rounded(px(skaera::widgets::style::radius::SURFACE))
                .bg(grey)
                // The card is what the keyboard focuses and opens, so the
                // focus ring is round it, at its corners, rising with it.
                .tab_index(0)
                .track_focus(&focus)
                .on_click(open)
                .role(skaera::Role::Button)
                .aria_label(game.title.clone())
                .aria_description(described)
                .child(colour)
                // nothing-custom: game-art, the cover clipped to its card.
                .child(
                    div()
                        .debug_selector({
                            let id = game.id.clone();
                            move || format!("cover-{id}")
                        })
                        .relative()
                        .w(px(width))
                        .h(px(width * 4. / 3.))
                        .rounded(size::COVER_RADIUS)
                        .overflow_hidden()
                        .bg(theme.fill)
                        // A game that isn't installed is faded (docs/design.md);
                        // one on its way in, less.
                        .when(!installed, |cover| {
                            cover.opacity(if job.is_some() { 0.7 } else { 0.45 })
                        })
                        .child(picture)
                        .children(progress.map(|fraction| {
                            div()
                                .absolute()
                                .left(px(10.))
                                .right(px(10.))
                                .bottom(px(40.))
                                .child(super::downloads::bar(
                                    skaera::ElementId::Name(
                                        format!("cover-bar-{}", game.id).into(),
                                    ),
                                    fraction,
                                    4.,
                                    theme,
                                ))
                        })),
                )
                .child(
                    div()
                        // The cover's width: a long title ends in an ellipsis there
                        // rather than running past it.
                        .w(px(width))
                        .px(px(2.))
                        .flex()
                        .flex_col()
                        .gap(px(LINE_GAP))
                        // One line: the cover, wider now, says the rest.
                        .child(
                            div()
                                .h(px(TITLE_LINE))
                                .line_height(px(TITLE_LINE))
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                // Muted with its faded cover, not installed.
                                .when(!installed && job.is_none(), |title| {
                                    title.text_color(theme.muted)
                                })
                                .child(game.title.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(skaera::widgets::text::CAPTION.px())
                                .text_color(theme.muted)
                                .font_weight(FontWeight::NORMAL)
                                .h(px(STATUS_LINE))
                                .children(heart)
                                .when(busy, |line| {
                                    line.child(skaera::widgets::Spinner::new(
                                        skaera::ElementId::Name(format!("busy-{}", game.id).into()),
                                        12.,
                                        theme.muted,
                                    ))
                                })
                                // Its store's mark beside the words, never on the
                                // cover: nothing goes over a game's art.
                                .children(
                                    mark.map(|label| Tag::new(label).max_width(80.).build(theme)),
                                )
                                .child(div().min_w_0().truncate().child(status)),
                        ),
                ),
        ))
}

#[cfg(test)]
mod tests {
    use super::{CARD_PAD, cover_size, matches_query, read_order, read_width};

    #[test]
    fn a_rows_covers_are_read_from_the_left() {
        assert!(read_order(0, 4, 10).eq([0, 1, 2, 3]));
        assert!(read_order(8, 4, 10).eq([8, 9]), "a row not full");
    }

    #[test]
    fn covers_fill_the_row_near_their_usual_size() {
        for room in 280..2600 {
            let room = room as f32;
            let (cover, gap) = cover_size(room);
            let card = cover + 2. * CARD_PAD;
            // A whole number of them meets both sides, but for the points
            // lost to keeping them whole.
            let across = ((room + gap) / (card + gap)).floor();
            let left = room - across * card - (across - 1.) * gap;
            assert!(
                across >= 2. && (0. ..across).contains(&left),
                "{room}: {left}"
            );
            // Never far from the usual size, but on a phone.
            if room >= 444. {
                assert_eq!(gap, 24.);
                assert!((158. ..=262.).contains(&cover), "{room}: {cover}");
            }
        }
        // The width that had two covers and a gulf between them.
        assert_eq!(cover_size(505.), (224., 24.));
    }

    #[test]
    fn a_resize_reads_covers_again_only_every_16_points() {
        assert_eq!(read_width(200.), 208.);
        assert_eq!(read_width(208.), 208.);
        assert_eq!(read_width(209.), 224.);
    }

    #[test]
    fn search_matches_every_word() {
        assert!(matches_query("Hollow Meridian", "meri hol"));
        assert!(matches_query("Hollow Meridian", ""));
        assert!(!matches_query("Hollow Meridian", "meridian x"));
    }
}
