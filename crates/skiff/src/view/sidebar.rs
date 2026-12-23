use super::navigation::Place;
use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{
    Menu, MenuButton, MenuItem, NavigationPage, PreferencesGroup, ProgressRow, ProgressState,
    Sidebar, SidebarItem, SidebarSection, Tag, TagTone,
};
use skaera::{AnyElement, Context, ElementId, SharedString, div, px};

/// The sidebar's page, as the mockup draws it: the title, Library's places,
/// Sources, Activity, and Settings last, at the bottom, on the shared
/// [`Sidebar`] widget. Installed isn't a place: the filter
/// pills already narrow any place to installed games, in every source.
///
/// The current-download card and the Downloads count show running jobs, so
/// they appear once the service has jobs to report.
///
/// `collapsed`, it's a page of its own, full screen, and its header has
/// every window button.
pub(super) fn sidebar(
    skiff: &Skiff,
    theme: &Theme,
    collapsed: bool,
    cx: &mut Context<'_, Skiff>,
) -> NavigationPage {
    let store = skiff.store.read(cx);
    let to_do = store.jobs_to_do();
    let current = store.current_job().cloned().map(|job| {
        let title = job
            .kind
            .game()
            .and_then(|id| store.game(id))
            .map(|game| game.title.clone());
        (job, title)
    });
    let games = store.games();
    let count = |place: Place| Some(games.iter().filter(|game| place.holds(game)).count());
    let imported = count(Place::Imported);
    // A service's games show while it's signed in, or while games of it
    // are still installed; its shop only while signed in.
    let loaded = matches!(store.status(), crate::store::Status::Ready);
    // Until the service has answered: the rows as last shown.
    let kept = skiff.sidebar_kept.borrow().clone().filter(|_| !loaded);
    let services: Vec<(Place, Option<usize>)> = store
        .services()
        .iter()
        .map(|service| {
            let place = Place::Games(service.source);
            (place, count(place))
        })
        .filter(|(place, count)| {
            matches!(place, Place::Games(source)
                if store.active(*source) && store.parts(*source).games)
                || count.is_some_and(|count| count > 0)
        })
        .collect();
    let shops: Vec<Place> = store
        .active_services()
        .filter(|service| store.shows_shop(service.source))
        .map(|service| Place::Shop(service.source))
        .collect();
    // A wishlist shows from the start too: as last shown, until the
    // service has fetched it.
    let mut wishlists: Vec<(Place, usize)> = Vec::new();
    for service in store.active_services() {
        let source = service.source;
        match store.wishlist(source) {
            Some(wished) => {
                let on_sale = wished.iter().filter(|item| item.discount > 0).count();
                wishlists.push((Place::Wishlist(source), on_sale));
            }
            None if skiff
                .sidebar_kept
                .borrow()
                .as_ref()
                .is_some_and(|kept| kept.wishlists.contains(&source)) =>
            {
                wishlists.push((Place::Wishlist(source), 0));
            }
            None => {}
        }
    }
    let (services, shops, wishlists) = match &kept {
        Some(kept) => (
            kept.libraries
                .iter()
                .map(|(source, _)| (Place::Games(*source), count(Place::Games(*source))))
                .collect(),
            kept.shops
                .iter()
                .map(|(source, _)| Place::Shop(*source))
                .collect(),
            kept.wishlists
                .iter()
                .map(|source| (Place::Wishlist(*source), 0))
                .collect(),
        ),
        None => (services, shops, wishlists),
    };
    let titles: std::collections::HashMap<Place, SharedString> = [
        Place::All,
        Place::Favourites,
        Place::Imported,
        Place::Downloads,
        Place::Friends,
    ]
    .into_iter()
    .chain(services.iter().map(|(place, _)| *place))
    .chain(shops.iter().copied())
    .chain(wishlists.iter().map(|(place, _)| *place))
    .map(|place| {
        // Named as last shown until the service has said.
        let kept_name = kept.as_ref().and_then(|kept| match place {
            Place::Games(source) => kept.libraries.iter().find(|(at, _)| *at == source),
            Place::Shop(source) => kept.shops.iter().find(|(at, _)| *at == source),
            _ => None,
        });
        let title = kept_name.map_or_else(|| place.title(store), |(_, name)| name.clone().into());
        (place, title)
    })
    .collect();
    // Once the service has answered, the rows as shown are kept for the
    // next launch.
    if loaded {
        let named = |place: Place, source: skiff_core::Source| {
            (
                source,
                titles
                    .get(&place)
                    .map(|title| title.to_string())
                    .unwrap_or_default(),
            )
        };
        let shown = super::remembered::SidebarRows {
            libraries: services
                .iter()
                .filter_map(|(place, _)| match place {
                    Place::Games(source) => Some(named(*place, *source)),
                    _ => None,
                })
                .collect(),
            shops: shops
                .iter()
                .filter_map(|place| place.shop().map(|source| named(*place, source)))
                .collect(),
            wishlists: wishlists
                .iter()
                .filter_map(|(place, _)| match place {
                    Place::Wishlist(source) => Some(*source),
                    _ => None,
                })
                .collect(),
            friends: store.has_friends(),
        };
        let mut kept = skiff.sidebar_kept.borrow_mut();
        if kept.as_ref() != Some(&shown) {
            super::remembered::keep_sidebar(&shown);
            *kept = Some(shown);
        }
    }

    // Friends while a service with them is signed in, with what waits:
    // unseen messages and requests.
    let friends: Option<(usize, bool)> =
        (store.has_friends() || kept.as_ref().is_some_and(|kept| kept.friends)).then(|| {
            let (requests, online) = match store.friends() {
                Some(crate::store::FriendsState::Known(Some(friends))) => (
                    friends.incoming.len(),
                    friends.friends.iter().any(|friend| {
                        friend
                            .presence
                            .as_ref()
                            .is_some_and(|presence| presence.status != skiff_proto::Status::Offline)
                    }),
                ),
                _ => (0, false),
            };
            (store.unread_total() as usize + requests, online)
        });
    // Built first: the place rows below borrow `cx` for their clicks.
    let card = current_card(current, theme, cx);
    let mut places_by_row: std::collections::HashMap<ElementId, Place> =
        std::collections::HashMap::new();
    // Each place by its name alone: no counts beside them.
    let mut place = |place: Place, icon_name: &'static str| {
        let chosen = skiff.place == place;
        let title = titles.get(&place).cloned().unwrap_or_default();
        // By the place, not its title: two services each have a Wishlist.
        let id = ElementId::Name(super::pages::place_row(place));
        places_by_row.insert(id.clone(), place);
        SidebarItem::new(id, title)
            .icon(service_icon(place).unwrap_or(icon_name))
            .selected(chosen)
            .on_activate(cx.listener(move |skiff, _, _, cx| skiff.choose_place(place, cx)))
    };
    // Your library, then each service's ("Libraries"), then you (friends
    // and downloads), then where you buy ("Shop"): named apart from Shop,
    // which "Stores" wasn't.
    let yours = SidebarSection::new()
        .item(place(Place::All, "library"))
        .item(place(Place::Favourites, "heart"));
    // Each service by its logo, and its shop by a bag with its mark.
    let mut libraries = SidebarSection::titled("Libraries").items(
        services
            .iter()
            .map(|(service, _)| place(*service, "store"))
            .collect::<Vec<_>>(),
    );
    // Games added by hand: only once there are some (or it's open).
    if imported.is_some_and(|count| count > 0) || skiff.place == Place::Imported {
        libraries = libraries.item(place(Place::Imported, "monitor"));
    }
    let mut you = SidebarSection::titled("You");
    if let Some((waiting, online)) = friends {
        let row = place(Place::Friends, "people");
        // What waits for you first; else that a friend is online, in
        // words as well as green.
        you = you.item(if waiting > 0 {
            row.count(waiting)
        } else if online {
            row.end(
                Tag::new("Online")
                    .tone(TagTone::Success)
                    .build(theme)
                    .debug_selector(|| "friends-online".into()),
            )
        } else {
            row
        });
    }
    let downloads = place(Place::Downloads, "download");
    // The jobs still to do, in a neutral badge.
    you = you.item(downloads.count(to_do));
    let mut shop = SidebarSection::titled("Shop");
    if !shops.is_empty() || !wishlists.is_empty() {
        for row in shops.iter().map(|shop| place(*shop, "store")) {
            shop = shop.item(row);
        }
        // The wishlist, with how many of it are on sale.
        for (wishlist, on_sale) in &wishlists {
            let row = place(*wishlist, "heart");
            shop = shop.item(if *on_sale > 0 {
                row.end(
                    Tag::new(format!("{on_sale} on sale"))
                        .tone(TagTone::Accent)
                        .build(theme)
                        .debug_selector(|| "wishlist-count".into()),
                )
            } else {
                row
            });
        }
    }
    let mut places = Sidebar::new("place-rows")
        .label("Places")
        .section(yours)
        .section(libraries)
        .section(you);
    if !shop.is_empty() {
        places = places.section(shop);
    }
    if skiff.place != Place::Downloads {
        places = places.footer(card);
    }
    let places = places.build_with(theme, |id, row| {
        let Some(place) = places_by_row.get(id).copied() else {
            return row;
        };
        let selector = format!(
            "place-{}",
            titles.get(&place).map_or("", SharedString::as_ref)
        );
        // A shop's browser starts under the pointer, ready by the click.
        row.debug_selector(move || selector)
            .track_focus(&skiff.stops.get(super::pages::place_row(place), cx))
            .when_some(place.shop(), |row, source| {
                row.on_hover(cx.listener(move |skiff, hovered: &bool, _, cx| {
                    if *hovered {
                        skiff.ready_shop(source, cx);
                    }
                }))
            })
    });
    // The sidebar's header: as tall as the page's, and like it a surface
    // that moves the window, as Jellyfiche's sidebar and file view share one header
    // bar. The title sits on its middle line.
    // It has the window buttons GNOME puts at the start; the page's header
    // has the end's. Alone, it has both.
    let header = skaera::widgets::HeaderBar::new("sidebar-header")
        .palette(theme)
        .lit(skiff.menu.is_some())
        .end_buttons(collapsed)
        .gap(px(4.))
        // The main menu at its end, as every app of ours has it: Keyboard
        // shortcuts, About and Settings.
        .end(main_menu(skiff, theme, cx))
        // The app's name, as every sidebar's header has it.
        .title(skaera::widgets::navigation::page_title(
            "sidebar-title",
            "Skiff",
            theme,
        ));
    NavigationPage::new("library-sidebar", "Library")
        .header(header)
        .scroll(&skiff.sidebar_scroll)
        .content(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    div()
                        .id("places")
                        .debug_selector(|| "places".into())
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&skiff.sidebar_scroll)
                        .px(px(8.))
                        .pt(px(2.))
                        .pb(px(20.))
                        .flex()
                        .flex_col()
                        .child(places),
                )
                .children(skiff.sidebar_bar.overlay(
                    skiff.sidebar_scroll.clone(),
                    "sidebar-scrollbar",
                    theme,
                )),
        )
}

/// The sidebar's colour and its edge beside the page, as a game page's art
/// comes in (`art`, 0 to 1): the art's colour runs under the sidebar too,
/// and the sidebar is a darker see-through panel over it (docs/design.md),
/// drawn behind it from the art (`game::sidebar_panel`).
pub(super) fn sidebar_colours(theme: &Theme, art: f32) -> (skaera::Hsla, skaera::Hsla) {
    (
        theme.sidebar.opacity(1. - art),
        theme.text.opacity(0.06 * art),
    )
}

/// The job running now, above Settings: its title and percentage, a bar,
/// and its speed and time left (or "Paused"). A click opens Downloads.
fn current_card(
    current: Option<(skiff_core::Job, Option<String>)>,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let Some((job, title)) = current else {
        return div().into_any_element();
    };
    let (progress, paused) = match job.state {
        skiff_core::JobState::Running(progress) => (progress, false),
        skiff_core::JobState::Paused(progress) => (progress, true),
        _ => return div().into_any_element(),
    };
    let title = title.unwrap_or_else(|| match &job.kind {
        skiff_core::JobKind::Runner { name } => name.clone(),
        _ => "Download".to_owned(),
    });
    let fraction = progress.fraction();
    let counting = progress.counting();
    let detail = if paused {
        "Paused".to_owned()
    } else if !counting {
        "Getting ready".to_owned()
    } else {
        format!(
            "{}/s, {} left",
            progress.network_per_second,
            super::downloads::time_left(
                progress.total.saturating_sub(progress.done),
                progress.network_per_second
            )
        )
    };
    let detail = if counting && !paused {
        format!("{}%, {detail}", (fraction * 100.).round())
    } else {
        detail
    };
    // A progress row on the sidebar's inset card, narrow: its title over
    // its detail, the bar under them. A press opens Downloads.
    div()
        .mt(px(16.))
        .child(
            PreferencesGroup::new()
                .inset(true)
                .row(
                    ProgressRow::new("current-download", title)
                        .detail(detail)
                        .state(match (paused, counting) {
                            (true, _) => ProgressState::Paused(fraction),
                            (false, true) => ProgressState::Running(fraction),
                            (false, false) => ProgressState::Indeterminate,
                        })
                        .narrow(true)
                        .on_activate(
                            cx.listener(|skiff, _, _, cx| skiff.choose_place(Place::Downloads, cx)),
                        )
                        .build(theme, cx),
                )
                .build(theme),
        )
        .into_any_element()
}

/// The main menu, the sidebar header's "three lines" button, as every
/// app of ours has it: Keyboard shortcuts, About Skiff and Settings.
fn main_menu(skiff: &Skiff, theme: &Theme, cx: &mut Context<'_, Skiff>) -> AnyElement {
    let item = |id: &'static str,
                label: &'static str,
                shortcut: Option<&'static str>,
                open: fn(&mut Skiff, &mut skaera::Window, &mut Context<'_, Skiff>)| {
        let skiff = cx.entity().downgrade();
        let item = MenuItem::new(id, label).on_activate(move |window, cx| {
            let _ = skiff.update(cx, |skiff, cx| open(skiff, window, cx));
        });
        match shortcut {
            Some(keys) => item.shortcut(keys),
            None => item,
        }
    };
    let menu = Menu::new()
        .item(item(
            "menu-shortcuts",
            "Keyboard shortcuts",
            Some("ctrl-?"),
            |skiff, _, cx| skiff.open_shortcuts(cx),
        ))
        .item(item(
            "menu-about",
            "About Skiff",
            None,
            |skiff, window, cx| skiff.open_about(window, cx),
        ))
        .item(item(
            "menu-settings",
            "Settings",
            Some("ctrl-,"),
            |skiff, _, cx| skiff.open_settings(super::settings_page::SettingsPage::General, cx),
        ));
    MenuButton::new("main-menu")
        .icon("open-menu")
        .label("Menu")
        .menu(menu)
        .min_width(220.)
        .palette(theme)
        .open(skiff.menu_open_from("main-menu"))
        .on_toggle(
            cx.listener(|skiff, open: &bool, _, cx| {
                skiff.toggle_menu_button("main-menu", *open, cx)
            }),
        )
        .into_any_element()
}

/// A service's logo in outline for its library, or a bag with its mark for its
/// shop: drawn as the icons around them are, at their size.
fn service_icon(place: Place) -> Option<&'static str> {
    use skiff_core::Source;
    match place {
        Place::Games(Source::Epic) => Some("epic-outline"),
        Place::Games(Source::Steam) => Some("steam-outline"),
        Place::Shop(Source::Epic) => Some("epic-store"),
        Place::Shop(Source::Steam) => Some("steam-store"),
        _ => None,
    }
}
