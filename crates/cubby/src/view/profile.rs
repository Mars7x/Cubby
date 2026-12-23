//! Profiles: a friend's (AZ, with their games beside yours as BF draws
//! them; private, BA), your own (BE), and one game's achievements compared
//! (BG), opened from a game on either.

use super::format::day;
use super::friends::{avatar, detail, gold, initial_circle, last_online};
use super::parts::{heading, icon, readable};
use super::root::Cubby;
use crate::store::{ComparedState, ProfileState};
use crate::theme::{Theme, size};
use cubby_core::UnixTime;
use cubby_proto::{Friend, FriendGame, Person, Request};
use skaera::prelude::*;
use skaera::widgets::navigation::breakpoints::Layout;
use skaera::widgets::{
    Button, ButtonSize, InlineViewSwitcher, PreferencesGroup, ProgressBar, StatusPage, ToolbarView,
    ViewSwitcherItem,
};
use skaera::{AnyElement, Context, FontWeight, Hsla, SharedString, div, px};

/// A profile's two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileTab {
    /// The games the user has too.
    Both,
    /// Every game they have achievements in.
    All,
}

/// Which of a game's achievements BG shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompareFilter {
    All,
    OnlyThem,
    OnlyYou,
    Neither,
}

/// What Back closed over the page, for Forward to reopen: a profile, or a
/// game opened from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProfileStep {
    Profile(Person),
    Game(ProfileGame),
}

/// A game opened from a profile: whose, which, and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileGame {
    pub(crate) person: Person,
    pub(crate) achievement_set: String,
    pub(crate) title: String,
}

impl Cubby {
    /// Shows a game's achievements compared, from a profile.
    pub(super) fn open_profile_game(&mut self, game: ProfileGame, cx: &mut Context<'_, Cubby>) {
        self.profile_forward.clear();
        self.show_profile_game(game, cx);
    }

    /// Shows a game from a profile, keeping the way forward.
    pub(super) fn show_profile_game(&mut self, game: ProfileGame, cx: &mut Context<'_, Cubby>) {
        self.compare_filter = CompareFilter::All;
        self.page_scroll = skaera::ScrollHandle::new();
        let (person, set) = (game.person.clone(), game.achievement_set.clone());
        self.store
            .update(cx, |store, cx| store.load_compared(person, set, cx));
        self.profile_game = Some(game);
        cx.notify();
    }

    /// Back from a game to the profile it was opened from.
    pub(super) fn close_profile_game(&mut self, cx: &mut Context<'_, Cubby>) {
        self.profile_game = None;
        self.page_scroll = skaera::ScrollHandle::new();
        cx.notify();
    }
}

/// Teal, the user's colour beside a friend's gold: the accent.
fn teal(theme: &Theme) -> Hsla {
    theme.accent
}

/// A progress bar, `got` of `total`, in `colour`.
fn bar(got: u32, total: u32, colour: Hsla, theme: &Theme) -> impl IntoElement {
    let share = if total == 0 {
        0.
    } else {
        got.min(total) as f32 / total as f32
    };
    div()
        .flex_1()
        .child(ProgressBar::new(share).height(5.).fill(colour).build(theme))
}

/// The page's header: Back, the people button, Close. Back takes the
/// keyboard as the page opens while it's the page's first (`first`): until
/// what's under it has come.
fn header(cubby: &Cubby, first: bool, theme: &Theme, cx: &mut Context<'_, Cubby>) -> AnyElement {
    skaera::widgets::HeaderBar::new("profile-header")
        .palette(theme)
        .lit(cubby.menu.is_some())
        .start_buttons(false)
        .gap(px(8.))
        .back(
            Button::new("profile-back")
                .flat()
                .size(ButtonSize::Icon)
                .icon("back")
                .label("Back")
                .shortcut("alt-left")
                .build(theme)
                .debug_selector(|| "profile-back".into())
                .when(first, |back| {
                    back.track_focus(&cubby.stops.get(super::pages::PROFILE_FIRST, cx))
                })
                // As the mouse's back button goes, so Forward returns.
                .on_click(cx.listener(|cubby, _, _, cx| cubby.go_back(cx))),
        )
        .when_some(
            super::account::account_button(cubby, theme, cx),
            |header, people| header.trailing(people),
        )
        .into_any_element()
}

/// A page: the header, then a scrolling column.
fn page(
    id: &'static str,
    header: impl IntoElement,
    column: f32,
    page_width: f32,
    children: Vec<AnyElement>,
    cubby: &Cubby,
    theme: &Theme,
) -> AnyElement {
    // The scrolling column, with the overlay scrollbar, as every page has.
    let body = div()
        .flex_1()
        .min_h_0()
        .relative()
        .child(
            super::motion::appear(
                // Another profile, or a game on one, comes in rising.
                SharedString::from(format!("{id}-page")),
                (id, cubby.profile.as_ref().map(|person| person.id.clone())),
                div()
                    .id(SharedString::from(format!("{id}-scroll")))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&cubby.page_scroll)
                    .child(
                        div()
                            .w(px(page_width))
                            .pt(px(8.))
                            .pb(px(size::PAGE_BOTTOM))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                skaera::widgets::preferences::column(column)
                                    .gap(px(24.))
                                    .children(children),
                            ),
                    ),
            )
            .rise(),
        )
        .children(
            cubby
                .page_bar
                .overlay(cubby.page_scroll.clone(), "profile-scrollbar", theme),
        );
    // As every page: Skaera's toolbar view, its header on top casting the
    // standard shadow over the column once it has scrolled. Clear, over the
    // window's colour, as the library is.
    ToolbarView::new(id)
        .palette(theme)
        .top_bar(header)
        .content(body)
        .scroll(&cubby.page_scroll)
        .build(theme)
        .flex_1()
        .min_w_0()
        .h_full()
        .into_any_element()
}

fn fact(label: &'static str, value: String, theme: &Theme) -> impl IntoElement {
    readable(format!("fact-{label}"), format!("{label}: {value}"))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(skaera::widgets::text::CAPTION.px())
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(label),
        )
        .child(div().child(value))
}

/// What to call a service: "Epic Games".
fn service_name(store: &crate::store::Store, source: cubby_core::Source) -> String {
    store
        .service(source)
        .map_or_else(|| source.key().to_owned(), |service| service.name.clone())
}

/// A profile: a friend's, or the user's own (`person` is theirs).
pub(super) fn profile_page(
    cubby: &Cubby,
    person: &Person,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    if let Some(game) = cubby.profile_game.clone() {
        return game_page(cubby, &game, page_width, theme, cx);
    }
    let store = cubby.store.read(cx);
    let me = store.account(person.source).cloned();
    let own = me.as_ref().is_some_and(|me| me.id == person.id);
    let service = service_name(store, person.source);
    let friend = store.friend(person).cloned().unwrap_or_else(|| Friend {
        source: person.source,
        id: person.id.clone(),
        name: me
            .as_ref()
            .filter(|_| own)
            .map_or_else(|| format!("{service} player"), |me| me.name.clone()),
        since: None,
        last_online: None,
        mutual: 0,
        presence: None,
        picture: None,
    });
    let friend_count = match store.friends() {
        // This service's friends only: a Steam profile counts Steam's.
        Some(crate::store::FriendsState::Known(Some(friends))) => Some(
            friends
                .friends
                .iter()
                .filter(|friend| friend.source == person.source)
                .count(),
        ),
        _ => None,
    };
    let profile = store.profile(person).cloned();
    let is_friend = store.friend(person).is_some();
    let column = skaera::widgets::preferences::column_width(page_width);

    // Their picture from their profile, or from the friends list, or
    // their initials; with how they are.
    let picture: AnyElement = match &profile {
        Some(ProfileState::Known(known)) if known.picture.is_some() => {
            let presence = super::status::friend_presence(&friend);
            super::friends::portrait(
                &friend.id,
                &friend.name,
                known.picture.clone(),
                104.,
                presence,
                theme,
            )
            .into_any_element()
        }
        _ => avatar(&friend, 104., theme).into_any_element(),
    };
    let them = person.clone();
    let under_name: AnyElement = if own {
        // The status to change, and beside it what's being played (EC), in
        // the online colour.
        let playing = super::status::own_playing(cubby, person.source, cx);
        div()
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(super::status::status_pill(
                cubby,
                "profile-status",
                theme,
                cx,
            ))
            .children(playing.map(|playing| {
                div()
                    .debug_selector(|| "profile-playing".into())
                    .min_w_0()
                    .truncate()
                    .text_color(super::status::colour(cubby_proto::Status::Online, theme))
                    .font_weight(FontWeight::NORMAL)
                    .child(playing)
            }))
            .into_any_element()
    } else {
        div()
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child(super::status::friend_line(cubby, &friend, cx))
            .into_any_element()
    };
    let identity = div()
        .flex()
        .items_center()
        .gap(px(22.))
        .child(picture)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.))
                .child(
                    heading("profile-name", 1, friend.name.clone())
                        .text_size(skaera::widgets::text::TITLE_1.px())
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(friend.name.clone()),
                )
                .child(under_name),
        )
        // A name only the user sees, and blocking: Steam's (Epic's aren't
        // reachable from Cubby).
        .when(
            is_friend && !own && person.source == cubby_core::Source::Steam,
            |row| {
                let named = person.clone();
                let blocked = person.clone();
                let name = friend.name.clone();
                row.child(
                    Button::new("nickname")
                        .size(ButtonSize::Small)
                        .label("Nickname")
                        .build(theme)
                        .debug_selector(|| "nickname".into())
                        .on_click(cx.listener(move |cubby, _, window, cx| {
                            cubby.open_nickname(named.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new("block")
                        .size(ButtonSize::Small)
                        .label("Block")
                        .build(theme)
                        .debug_selector(|| "block".into())
                        .on_click(cx.listener(move |cubby, _, _, cx| {
                            cubby.ask(
                                super::confirm::Confirming {
                                    title: format!("Block {name}?").into(),
                                    body: "They can't message you, invite you or see you \
                                           online, and they're no longer your friend."
                                        .into(),
                                    label: "Block",
                                    action: super::confirm::ConfirmAction::Block(blocked.clone()),
                                    choice: None,
                                    second: None,
                                },
                                cx,
                            )
                        })),
                )
            },
        )
        .when(is_friend && !own, |row| {
            row.child(
                Button::new("remove-friend")
                    .size(ButtonSize::Small)
                    .label("Remove friend")
                    .build(theme)
                    .debug_selector(|| "remove-friend".into())
                    .on_click(cx.listener(move |cubby, _, _, cx| {
                        let them = them.clone();
                        cubby
                            .store
                            .update(cx, |store, cx| store.send(Request::Unfriend(them), cx));
                        cubby.close_profile(cx);
                    })),
            )
        });

    let games = match &profile {
        Some(ProfileState::Known(known)) => known.games.clone(),
        _ => None,
    };
    let both: Vec<FriendGame> = games
        .iter()
        .flatten()
        .filter(|game| game.game.is_some())
        .cloned()
        .collect();
    let mut facts = div().flex().flex_wrap().gap_x(px(48.)).gap_y(px(16.));
    if let Some(games) = &games {
        let unlocked: u32 = games.iter().map(|game| game.unlocked).sum();
        facts = facts.child(fact("Achievements", format!("{unlocked} unlocked"), theme));
    }
    if own {
        if let Some(games) = &games {
            facts = facts.child(fact(
                "Games with achievements",
                games.len().to_string(),
                theme,
            ));
        }
        if let Some(count) = friend_count {
            facts = facts.child(fact("Friends", count.to_string(), theme));
        }
    } else {
        if let Some(at) = friend.since {
            facts = facts.child(fact("Friends since", day(at, UnixTime::now()), theme));
        }
        facts = facts.child(fact("Mutual friends", friend.mutual.to_string(), theme));
        if games.is_some() {
            facts = facts.child(fact("Games you both have", both.len().to_string(), theme));
        }
    }

    let mut games_listed = false;
    let content: AnyElement = match &profile {
        None | Some(ProfileState::Checking) => {
            detail(format!("Asking {service}…"), theme).into_any_element()
        }
        Some(ProfileState::Failed(why)) => {
            detail(format!("Couldn't load the profile: {why}"), theme).into_any_element()
        }
        Some(ProfileState::Known(known)) if known.games.is_none() => {
            private_card(&friend, &service, theme).into_any_element()
        }
        Some(ProfileState::Known(_)) => {
            let all = games.clone().unwrap_or_default();
            // Your own: every game, one bar each. A friend's: the games you
            // both have, or all theirs.
            let (list, tabs): (Vec<FriendGame>, Option<AnyElement>) = if own {
                (all, None)
            } else {
                let which = [ProfileTab::Both, ProfileTab::All];
                let names = ["Games you both have", "All their games"];
                let tabs = InlineViewSwitcher::new("profile-tabs")
                    .label("Games")
                    .item(ViewSwitcherItem::new("profile-tab-both", names[0]))
                    .item(ViewSwitcherItem::new("profile-tab-all", names[1]))
                    .active(
                        which
                            .iter()
                            .position(|tab| *tab == cubby.profile_tab)
                            .unwrap_or(0),
                    )
                    .on_activate(cx.listener(move |cubby, index: &usize, _, cx| {
                        cubby.profile_tab = which[*index];
                        cx.notify();
                    }))
                    .build_with(theme, |index, tab| {
                        let name = names[index];
                        tab.debug_selector(move || format!("profile-tab-{name}"))
                    })
                    .into_any_element();
                let list = match cubby.profile_tab {
                    ProfileTab::Both => both.clone(),
                    ProfileTab::All => all,
                };
                (list, Some(tabs))
            };
            let you = me.clone();
            let rows: Vec<AnyElement> = if list.is_empty() {
                vec![
                    div()
                        .py(px(16.))
                        .child(detail(
                            if own || cubby.profile_tab == ProfileTab::All {
                                "No achievements yet."
                            } else {
                                "No games with achievements you both have."
                            },
                            theme,
                        ))
                        .into_any_element(),
                ]
            } else {
                games_listed = true;
                list.iter()
                    .enumerate()
                    .map(|(index, game)| {
                        // The page's first takes the keyboard as it opens.
                        let stop = match index {
                            0 => super::pages::PROFILE_FIRST.into(),
                            _ => {
                                SharedString::from(format!("profile-game-{}", game.achievement_set))
                            }
                        };
                        let stop = cubby.stops.get(stop, cx);
                        game_row(cubby, &friend, you.as_ref(), own, game, &stop, theme, cx)
                    })
                    .collect()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .children(tabs)
                .child(
                    PreferencesGroup::new()
                        .parted(rows)
                        .build(theme)
                        .debug_selector(|| "profile-games".into()),
                )
                .into_any_element()
        }
    };
    let header = header(cubby, !games_listed, theme, cx);
    page(
        "profile-page",
        header,
        column,
        page_width,
        vec![
            identity.into_any_element(),
            facts.into_any_element(),
            // Their games fade in as they come, after "Asking…".
            super::motion::arrive(
                "profile-ready",
                !matches!(profile, None | Some(ProfileState::Checking)),
                content,
            )
            .into_any_element(),
        ],
        cubby,
        theme,
    )
}

/// One game on a profile (BF): its cover, then each person's progress on
/// its own line, named, theirs in gold and yours in teal; on your own
/// profile, just yours. Opens the game's achievements compared (BG).
#[allow(clippy::too_many_arguments)]
fn game_row(
    cubby: &Cubby,
    friend: &Friend,
    me: Option<&cubby_proto::Account>,
    own: bool,
    game: &FriendGame,
    stop: &skaera::FocusHandle,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let cover = game
        .game
        .as_ref()
        .and_then(|id| cubby.store.read(cx).game(id))
        .and_then(|game| game.art.cover.clone());
    let picture: AnyElement = match cover {
        Some(path) => super::motion::picture(
            SharedString::from(format!("cover-{}", path.display())),
            path,
            44.,
        )
        .w(px(44.))
        .h(px(58.))
        .rounded(px(8.))
        .flex_none()
        .object_fit(skaera::ObjectFit::Cover)
        .into_any_element(),
        // Without its cover, a mark in its place.
        None => div()
            .w(px(44.))
            .h(px(58.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(icon("trophy", 20., theme.muted))
            .into_any_element(),
    };
    // Whose it is, by picture and name, when there are two to tell apart;
    // on your own profile it's only yours, so just the bar.
    let line = |who: Option<(&str, &str, &str)>, got: Option<u32>, colour: Hsla| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when_some(who, |row, (id, name, label)| {
                row.child(initial_circle(id, name, 20., None, theme)).child(
                    div()
                        .w(px(64.))
                        .truncate()
                        .text_size(skaera::widgets::text::CAPTION.px())
                        .text_color(theme.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(label.to_owned()),
                )
            })
            .child(bar(got.unwrap_or(0), game.total, colour, theme))
            .child(
                div()
                    .w(px(76.))
                    .flex()
                    .justify_end()
                    .text_size(skaera::widgets::text::CAPTION.px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(match got {
                        Some(got) => format!("{got} of {}", game.total),
                        None => "Not owned".to_owned(),
                    }),
            )
    };
    let (my_id, my_name) = me.map_or(("you", "You"), |me| (me.id.as_str(), me.name.as_str()));
    let mut lines = div().flex().flex_col().gap(px(8.));
    if own {
        lines = lines.child(line(None, Some(game.unlocked), teal(theme)));
    } else {
        lines = lines
            .child(line(
                Some((&friend.id, &friend.name, &friend.name)),
                Some(game.unlocked),
                gold(theme),
            ))
            .child(line(Some((my_id, my_name, "You")), game.yours, teal(theme)));
    }
    // What its bars show, in words.
    let of = |got: Option<u32>| match got {
        Some(got) => format!("{got} of {} achievements", game.total),
        None => "Not owned".to_owned(),
    };
    let described = if own {
        of(Some(game.unlocked))
    } else {
        let theirs = of(Some(game.unlocked));
        format!("{}: {theirs}. You: {}", friend.name, of(game.yours))
    };
    let opened = ProfileGame {
        person: Person {
            source: friend.source,
            id: friend.id.clone(),
        },
        achievement_set: game.achievement_set.clone(),
        title: game.title.clone(),
    };
    div()
        .id(SharedString::from(format!(
            "profile-game-{}",
            game.achievement_set
        )))
        .debug_selector({
            let set = game.achievement_set.clone();
            move || format!("profile-game-{set}")
        })
        .tab_index(0)
        .track_focus(stop)
        .role(skaera::Role::Button)
        .aria_label(game.title.clone())
        .aria_description(described)
        .relative()
        .child(skaera::widgets::preferences::row_fill(
            format!("profile-game-{}-fill", game.achievement_set),
            theme,
        ))
        .py(px(14.))
        .flex()
        .items_center()
        .gap(px(16.))
        .child(picture)
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(game.title.clone()),
                        )
                        .child(detail("Achievements", theme))
                        .child(icon("forward", 14., theme.muted)),
                )
                .child(lines),
        )
        .on_click(cx.listener(move |cubby, _, _, cx| cubby.open_profile_game(opened.clone(), cx)))
        .into_any_element()
}

/// One game's achievements (BG): theirs beside yours, filtered.
fn game_page(
    cubby: &Cubby,
    game: &ProfileGame,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let store = cubby.store.read(cx);
    let me = store.account(game.person.source).cloned();
    let own = me.as_ref().is_some_and(|me| me.id == game.person.id);
    let service = service_name(store, game.person.source);
    let them = store
        .friend(&game.person)
        .map(|friend| friend.name.clone())
        .unwrap_or_else(|| "Them".to_owned());
    let compared = store.compared(&game.person, &game.achievement_set).cloned();
    let column = skaera::widgets::preferences::column_width(page_width);
    let filtered = !own && matches!(compared, Some(ComparedState::Known(_)));
    let header = header(cubby, !filtered, theme, cx);
    let (gold, teal) = (gold(theme), teal(theme));

    let title = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(detail(
            if own {
                "Your achievements".to_owned()
            } else {
                format!("{them} and you")
            },
            theme,
        ))
        .child(
            heading("profile-game-title", 1, game.title.clone())
                .text_size(skaera::widgets::text::TITLE_1.px())
                .font_weight(FontWeight::SEMIBOLD)
                .child(game.title.clone()),
        );
    let Some(ComparedState::Known(compared)) = compared else {
        let text = match compared {
            Some(ComparedState::Failed(why)) => format!("Couldn't load the achievements: {why}"),
            _ => format!("Asking {service}…"),
        };
        return page(
            "profile-game",
            header,
            column,
            page_width,
            vec![
                title.into_any_element(),
                detail(text, theme).into_any_element(),
            ],
            cubby,
            theme,
        );
    };
    let total = compared.list.len() as u32;
    let theirs = compared
        .list
        .iter()
        .filter(|item| item.theirs.is_some())
        .count() as u32;
    let yours = compared
        .list
        .iter()
        .filter(|item| item.yours.is_some())
        .count() as u32;
    let summary = |label: String, got: u32, known: bool, colour: Hsla| {
        let content = div()
            .py(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(if known {
                        format!("{got} of {total}")
                    } else {
                        "Private".to_owned()
                    }),
            )
            .child(div().flex().child(bar(got, total, colour, theme)));
        // On a card of its own.
        div().flex_1().min_w_0().child(
            PreferencesGroup::new()
                .parted([content.into_any_element()])
                .build(theme),
        )
    };
    let summaries = if own {
        div()
            .flex()
            .child(summary("You".to_owned(), yours, compared.yours_known, teal))
    } else {
        div()
            .flex()
            .gap(px(16.))
            .child(summary(them.clone(), theirs, compared.theirs_known, gold))
            .child(summary("You".to_owned(), yours, compared.yours_known, teal))
    };
    let filters: Vec<(CompareFilter, String)> = vec![
        (CompareFilter::All, "All".to_owned()),
        (CompareFilter::OnlyThem, format!("Only {them}")),
        (CompareFilter::OnlyYou, "Only you".to_owned()),
        (CompareFilter::Neither, "Neither".to_owned()),
    ];
    let filter_row = div()
        .flex()
        .gap(px(6.))
        .children(filters.into_iter().filter(|_| !own).map(|(which, label)| {
            Button::new(format!("compare-{which:?}"))
                .flat()
                .size(ButtonSize::Medium)
                .label(label)
                .chosen(cubby.compare_filter == which)
                .build(theme)
                .when(which == CompareFilter::All, |all| {
                    all.track_focus(&cubby.stops.get(super::pages::PROFILE_FIRST, cx))
                })
                .debug_selector(move || format!("compare-{which:?}"))
                .on_click(cx.listener(move |cubby, _, _, cx| {
                    cubby.compare_filter = which;
                    cx.notify();
                }))
        }));
    // Each person's column: narrower on a phone, where the day goes under
    // the tick.
    let phone = Layout::of(page_width) == Layout::Phone;
    let mark_width = if phone { 72. } else { 150. };
    let mark = |when: Option<UnixTime>, colour: Hsla| {
        div()
            .w(px(mark_width))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .when(phone, |cell| cell.flex_col().gap(px(2.)))
            .text_size(skaera::widgets::text::CAPTION.px())
            .map(|cell| match when {
                Some(at) => cell
                    .text_color(colour)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon_tinted("check", colour))
                    .child(if at.0 == 0 {
                        "Unlocked".to_owned()
                    } else {
                        day(at, UnixTime::now())
                    }),
                None => cell.text_color(theme.muted).child("–"),
            })
    };
    let shown: Vec<&cubby_proto::ComparedAchievement> = compared
        .list
        .iter()
        .filter(|item| match cubby.compare_filter {
            CompareFilter::All => true,
            CompareFilter::OnlyThem => item.theirs.is_some() && item.yours.is_none(),
            CompareFilter::OnlyYou => item.yours.is_some() && item.theirs.is_none(),
            CompareFilter::Neither => item.yours.is_none() && item.theirs.is_none(),
        })
        .collect();
    let row = |item: &cubby_proto::ComparedAchievement| {
        let achievement = &item.achievement;
        let either = item.theirs.is_some() || item.yours.is_some();
        let rare = achievement.rarity.is_some_and(|rarity| rarity < 5.);
        let picture: AnyElement = match &achievement.icon {
            Some(path) => super::motion::picture(
                SharedString::from(format!("icon-{}", achievement.id)),
                path,
                44.,
            )
            .size(px(44.))
            .rounded(px(9.))
            .flex_none()
            .when(!either, |picture| picture.opacity(0.45))
            .into_any_element(),
            // Without its picture, a mark in its place.
            None => div()
                .size(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icon("trophy", 20., theme.muted))
                .into_any_element(),
        };
        let (title, description) = if achievement.hidden && !either {
            (
                "Hidden achievement".to_owned(),
                "Neither of you has found it yet".to_owned(),
            )
        } else {
            (achievement.title.clone(), achievement.description.clone())
        };
        let on = |who: &str, when: Option<UnixTime>| match when {
            Some(at) if at.0 == 0 => format!("{who}: unlocked"),
            Some(at) => format!("{who}: {}", day(at, UnixTime::now())),
            None => format!("{who}: not unlocked"),
        };
        let mut words = vec![title.clone(), description.clone()];
        words.extend((!own).then(|| on(&them, item.theirs)));
        words.push(on("You", item.yours));
        readable(format!("compared-{}", achievement.id), words.join(". "))
            .role(skaera::Role::ListItem)
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .text_size(skaera::widgets::text::CAPTION.px())
                            .text_color(theme.muted)
                            .font_weight(FontWeight::NORMAL)
                            .child(description),
                    ),
            )
            .children(achievement.rarity.map(|rarity| {
                div()
                    .w(px(96.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(skaera::widgets::text::CAPTION.px())
                    .text_color(if rare { gold } else { theme.muted })
                    .font_weight(if rare {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(format!("{rarity:.1}% of players"))
            }))
            .when(!own, |row| row.child(mark(item.theirs, gold)))
            .child(mark(item.yours, teal))
            .into_any_element()
    };
    // Only the rows near the screen are built: a game may have hundreds.
    let rows = cubby.lazy.rows(
        format!(
            "compared-{:?}-{}-{}-{:?}",
            game.person.source, game.person.id, game.achievement_set, cubby.compare_filter
        ),
        shown.len(),
        skaera::widgets::LazyLayout::rows(64.),
        &cubby.page_scroll,
        |index| row(shown[index]),
    );
    let columns = div()
        .flex()
        .gap(px(14.))
        .pt(px(10.))
        .pb(px(2.))
        .text_size(skaera::widgets::text::CAPTION.px())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(div().flex_1())
        .when(!own, |row| {
            row.child(
                div()
                    .w(px(mark_width))
                    .flex()
                    .justify_center()
                    .child(them.clone()),
            )
        })
        .child(div().w(px(mark_width)).flex().justify_center().child("You"));
    let list = PreferencesGroup::new()
        .parted(
            std::iter::once(columns.into_any_element()).chain(if rows.is_empty() {
                vec![
                    div()
                        .py(px(14.))
                        .child(detail("None here.", theme))
                        .into_any_element(),
                ]
            } else {
                rows
            }),
        )
        .build(theme)
        .debug_selector(|| "compared-list".into());
    page(
        "profile-game",
        header,
        column,
        page_width,
        vec![
            title.into_any_element(),
            summaries.into_any_element(),
            filter_row.into_any_element(),
            list.into_any_element(),
        ],
        cubby,
        theme,
    )
}

fn icon_tinted(name: &'static str, colour: Hsla) -> impl IntoElement {
    icon(name, 14., colour)
}

/// What a private profile still shows (BA).
fn private_card(friend: &Friend, service: &str, theme: &Theme) -> impl IntoElement {
    let mut known = Vec::new();
    if let Some(at) = friend.since {
        known.push(format!(
            "You've been friends since {}",
            day(at, UnixTime::now())
        ));
    }
    if friend.mutual > 0 {
        known.push(match friend.mutual {
            1 => "you share a friend".to_owned(),
            n => format!("you share {n} friends"),
        });
    }
    let mut text = format!("{service} shows only their name.");
    if !known.is_empty() {
        text.push(' ');
        text.push_str(&known.join(", and "));
        text.push('.');
    }
    let _ = last_online;
    StatusPage::new(
        "private-profile",
        format!("{} keeps their profile private", friend.name),
    )
    .icon("lock")
    .description(text)
    .compact(true)
    .build(theme)
}
