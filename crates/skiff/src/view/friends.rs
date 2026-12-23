//! Friends: the people button in every header, the frosted panel it opens
//! (option AT; its Requests side, AW), and a friend's profile as a page of
//! its own (AZ; a private one, BA). Every service with friends is listed
//! together, each friend with their service (decision 0018). A service may
//! say only when a friend was last online, not whether they're online now,
//! so the panel claims it only where the service's chat says.

use super::format::{day, since};
use super::root::Skiff;
use crate::store::FriendsState;
use crate::theme::Theme;
use skaera::Focusable;
use skaera::prelude::*;
use skaera::widgets::navigation::breakpoints::Layout;
use skaera::widgets::{
    ActionRow, Avatar, Button, ButtonSize, Entry, InlineViewSwitcher, NavigationPage,
    NavigationSplitView, Presence, ScrolledWindow, SearchEntry, Tag, ToolbarView, ViewSwitcherItem,
};
use skaera::{AnyElement, Context, FontWeight, Hsla, SharedString, Window, div, px};
use skiff_core::UnixTime;
use skiff_proto::{Friend, Person, Request};

/// The list's three tabs (option DV).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FriendsTab {
    Friends,
    Chats,
    Requests,
}

/// A friend seen this recently counts as recently online, with a dot.
const RECENT_SECONDS: u64 = 15 * 60;
/// A friend's or a chat's row in the list, about.
const ROW_HEIGHT: f32 = 56.;
/// The friends list's width, beside the conversation.
pub(super) const LIST_WIDTH: f32 = 340.;

/// Whether the Friends page, `width` points wide, shows one pane at a time:
/// the list, then a conversation pushed over it with Back (Skaera's
/// breakpoints, on the page's own room).
pub(super) fn collapsed(width: f32) -> bool {
    Layout::of(width).collapsed()
}

impl Skiff {
    /// Asks for the friends list and the user's own pictures, as the
    /// Friends page opens.
    pub(super) fn load_friends_page(&mut self, cx: &mut Context<'_, Skiff>) {
        self.friends_scroll.set_offset(skaera::Point::default());
        self.store.update(cx, |store, cx| {
            store.load_friends(cx);
            store.load_conversations(cx);
        });
        self.sync_chat(cx);
        cx.notify();
    }

    /// Shows `person`'s profile in place of the page.
    pub(super) fn open_profile(&mut self, person: Person, cx: &mut Context<'_, Skiff>) {
        // A new way forward: what Back had closed is forgotten, a game
        // page's too.
        self.profile_forward.clear();
        self.forward.clear();
        self.show_profile(person, cx);
    }

    /// Shows `person`'s profile, keeping the way forward (Forward reopens
    /// through this).
    pub(super) fn show_profile(&mut self, person: Person, cx: &mut Context<'_, Skiff>) {
        self.adding_friend = false;
        self.profile_tab = super::profile::ProfileTab::Both;
        self.profile_game = None;
        self.page_scroll = skaera::ScrollHandle::new();
        self.store
            .update(cx, |store, cx| store.load_profile(person.clone(), cx));
        self.profile = Some(person);
        self.sync_chat(cx);
        cx.notify();
    }

    /// Whose profile is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn profile_open(&self) -> Option<Person> {
        self.profile.clone()
    }

    pub(super) fn close_profile(&mut self, cx: &mut Context<'_, Skiff>) {
        self.profile = None;
        self.page_scroll = skaera::ScrollHandle::new();
        self.sync_chat(cx);
        cx.notify();
    }

    /// Sends a request to the name typed in the panel.
    pub(super) fn send_friend_request(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let name = self.friend_name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.friend_name
            .update(cx, |field, cx| field.set_text("", cx));
        self.adding_friend = false;
        window.focus(&self.stops.get("add-friend", cx));
        // To the service chosen (with several), else the one.
        let source = self.friend_request_source(cx);
        self.store.update(cx, |store, cx| {
            if let Some(source) = source {
                store.send(Request::AddFriend { source, name }, cx);
            }
        });
        cx.notify();
    }

    /// The service a friend request goes to: the one chosen, if it still
    /// has friends, else the first.
    fn friend_request_source(&self, cx: &skaera::App) -> Option<skiff_core::Source> {
        let store = self.store.read(cx);
        let social: Vec<skiff_core::Source> = store.social().collect();
        self.friend_source
            .filter(|source| social.contains(source))
            .or(social.first().copied())
    }

    /// Chooses where friend requests go, and asks for what it takes.
    fn choose_friend_source(&mut self, source: skiff_core::Source, cx: &mut Context<'_, Skiff>) {
        self.friend_source = Some(source);
        self.show_friend_hint(cx);
        cx.notify();
    }

    /// The add-friend field asks for what the chosen service takes.
    pub(super) fn show_friend_hint(&mut self, cx: &mut Context<'_, Skiff>) {
        let hint = self
            .friend_request_source(cx)
            .and_then(|source| self.store.read(cx).service(source).cloned())
            .map(|service| service.add_friend_by)
            .filter(|hint| !hint.is_empty())
            .unwrap_or_else(|| "Their name".to_owned());
        self.friend_name
            .update(cx, |field, cx| field.set_placeholder(hint, cx));
    }

    /// Whether the Friends page shows, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn friends_open(&self) -> bool {
        self.place == super::navigation::Place::Friends && self.profile.is_none()
    }
}

/// Which service a request goes to, when more than one has friends (option
/// CW): a segmented control of their names.
fn friend_source_choice(
    skiff: &Skiff,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<AnyElement> {
    let store = skiff.store.read(cx);
    let social: Vec<(skiff_core::Source, SharedString)> = store
        .social()
        .filter_map(|source| {
            let service = store.service(source)?;
            // The short name: "Epic", "Steam".
            let short = service
                .name
                .split_whitespace()
                .next()
                .unwrap_or(&service.name);
            Some((source, SharedString::from(short.to_owned())))
        })
        .collect();
    if social.len() < 2 {
        return None;
    }
    let chosen = skiff.friend_request_source(cx);
    let sources: Vec<skiff_core::Source> = social.iter().map(|(source, _)| *source).collect();
    let picked = chosen.and_then(|chosen| sources.iter().position(|source| *source == chosen));
    let keys: Vec<String> = sources
        .iter()
        .map(|source| format!("friend-source-{}", source.key()))
        .collect();
    let control = social
        .into_iter()
        .fold(
            skaera::widgets::ToggleGroup::new("friend-source").label("Friends from"),
            |group, (source, name)| {
                group.toggle(skaera::widgets::Toggle::new(
                    format!("friend-source-{}", source.key()),
                    name,
                ))
            },
        )
        .active(picked.unwrap_or(usize::MAX))
        .on_activate(cx.listener(move |skiff, index: &usize, _, cx| {
            skiff.choose_friend_source(sources[*index], cx)
        }));
    Some(
        control
            .build_with(theme, |index, segment| {
                let key = keys.get(index).cloned().unwrap_or_default();
                segment
                    .debug_selector(move || key.clone())
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
            })
            .flex_none()
            .p(px(2.))
            .into_any_element(),
    )
}

/// Each service's mark ("STEAM"), when friends from more than one show
/// together; none with one.
fn service_marks(
    skiff: &Skiff,
    cx: &mut Context<'_, Skiff>,
) -> std::collections::HashMap<skiff_core::Source, SharedString> {
    let store = skiff.store.read(cx);
    let social: Vec<skiff_core::Source> = store.social().collect();
    if social.len() < 2 {
        return std::collections::HashMap::new();
    }
    social
        .into_iter()
        .filter_map(|source| Some((source, store.service(source)?.badge.clone().into())))
        .collect()
}

/// A friend's name, and their service's mark when several show together.
fn name_line(friend: &Friend, mark: Option<SharedString>, theme: &Theme) -> skaera::Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(friend.name.clone()),
        )
        .children(mark.map(|mark| Tag::new(mark).build(theme)))
}

/// Who a friend is, as requests name them.
pub(super) fn person(friend: &Friend) -> Person {
    Person {
        source: friend.source,
        id: friend.id.clone(),
    }
}

/// Their picture (or initials) in a circle, with a dot when recently
/// online.
pub(super) fn avatar(friend: &Friend, diameter: f32, theme: &Theme) -> impl IntoElement {
    // How they are while on their service's chat; without it, online if
    // they were on in the last quarter of an hour.
    let recent = friend
        .last_online
        .is_some_and(|at| UnixTime::now().since(at).as_secs() < RECENT_SECONDS);
    let presence = super::status::friend_presence(friend).or(recent.then_some(Presence::Online));
    // Their picture, as the service sends it with the list; their
    // initials until it's fetched.
    portrait(
        &friend.id,
        &friend.name,
        friend.picture.clone(),
        diameter,
        presence,
        theme,
    )
}

/// An account's initials in a circle of its own colour, with a status dot
/// if given.
pub(super) fn initial_circle(
    id: &str,
    name: &str,
    diameter: f32,
    presence: Option<Presence>,
    theme: &Theme,
) -> skaera::Stateful<skaera::Div> {
    portrait(id, name, None, diameter, presence, theme)
}

/// An account's picture in a circle ([`Avatar`]), or its initials in a
/// circle of its own colour (picked from its id) while it has none, with a
/// dot for how they are if given.
pub(super) fn portrait(
    id: &str,
    name: &str,
    picture: Option<std::path::PathBuf>,
    diameter: f32,
    presence: Option<Presence>,
    theme: &Theme,
) -> skaera::Stateful<skaera::Div> {
    Avatar::new(
        SharedString::from(format!("avatar-{id}")),
        name.to_owned(),
        diameter,
    )
    .colour_key(id.to_owned())
    .picture_opt(picture.map(|path| super::key_art::sharp(path, diameter)))
    .presence(presence)
    .build(theme)
}

/// "Online 4 minutes ago", "Online yesterday", or that it isn't known.
pub(super) fn last_online(friend: &Friend) -> String {
    match friend.last_online {
        Some(at) => {
            let when = since(at, UnixTime::now());
            let mut chars = when.chars();
            let when: String = chars
                .next()
                .map(|first| first.to_lowercase().chain(chars).collect())
                .unwrap_or_default();
            format!("Online {when}")
        }
        None => "Not seen online".to_owned(),
    }
}

/// Which group a friend goes in: playing, online, or by when they were
/// last online.
fn band(friend: &Friend) -> &'static str {
    if let Some(presence) = &friend.presence {
        return if presence.activity.is_some() {
            "Playing"
        } else {
            "Online now"
        };
    }
    let Some(at) = friend.last_online else {
        return "Earlier";
    };
    match UnixTime::now().since(at).as_secs() {
        0..3600 => "Recently online",
        3600..86_400 => "Today",
        86_400..604_800 => "This week",
        _ => "Earlier",
    }
}

/// Where a group comes in the list: those on first.
fn band_order(band: &str) -> u8 {
    match band {
        "Playing" => 0,
        "Online now" => 1,
        "Recently online" => 2,
        "Today" => 3,
        "This week" => 4,
        _ => 5,
    }
}

fn group_heading(text: impl Into<SharedString>, theme: &Theme) -> impl IntoElement {
    let text = text.into();
    super::parts::heading(format!("group-{text}"), 2, text.clone())
        .px(px(8.))
        .pt(px(12.))
        .pb(px(2.))
        .text_size(skaera::widgets::text::CAPTION.px())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(text)
}

/// A line in place of the list: loading, empty, or why it failed.
pub(super) fn message(text: impl Into<SharedString>, theme: &Theme) -> impl IntoElement {
    let text = text.into();
    super::parts::spoken("list-message", text.clone())
        .px(px(8.))
        .py(px(10.))
        .child(detail(text, theme))
}

pub(super) fn detail(text: impl Into<SharedString>, theme: &Theme) -> skaera::Div {
    div()
        .text_size(skaera::widgets::text::CAPTION.px())
        .text_color(theme.muted)
        .font_weight(FontWeight::NORMAL)
        .truncate()
        .child(text.into())
}

/// The Friends page (option DP): your friends down the left, as a
/// messaging app has them, and the conversation with the one chosen on the
/// right. Their name there opens their profile.
pub(super) fn page(
    skiff: &Skiff,
    width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let collapsed = collapsed(width);
    skiff.friends_collapsed.set(collapsed);
    let store = skiff.store.read(cx);
    let friends = store.friends();
    let friends_ready = !matches!(friends, None | Some(FriendsState::Checking));
    let requests = match &friends {
        Some(FriendsState::Known(Some(friends))) => friends.incoming.len(),
        _ => 0,
    };
    // Friends, Chats and Requests (with how many wait), filling in place
    // as they're chosen.
    let which = [FriendsTab::Friends, FriendsTab::Chats, FriendsTab::Requests];
    let names = ["Friends", "Chats", "Requests"];
    let tabs = InlineViewSwitcher::new("friends-tabs")
        .label("Friends")
        .item(ViewSwitcherItem::new("friends-tab-Friends", "Friends"))
        .item(ViewSwitcherItem::new("friends-tab-Chats", "Chats"))
        .item(ViewSwitcherItem::new("friends-tab-Requests", "Requests").badge(requests))
        .active(
            which
                .iter()
                .position(|tab| *tab == skiff.friends_tab)
                .unwrap_or(0),
        )
        .on_activate(cx.listener(move |skiff, index: &usize, _, cx| {
            skiff.friends_tab = which[*index];
            cx.notify();
        }))
        .build_with(theme, |index, tab| {
            let name = names[index];
            tab.flex_1()
                .debug_selector(move || format!("friends-tab-{name}"))
        });
    let body: Vec<AnyElement> = match friends {
        None | Some(FriendsState::Checking) => {
            vec![message("Asking for your friends…", theme).into_any_element()]
        }
        Some(FriendsState::Failed(why)) => {
            vec![message(format!("Couldn't load your friends: {why}"), theme).into_any_element()]
        }
        Some(FriendsState::Known(None)) => {
            vec![message("Sign in in Settings to see your friends.", theme).into_any_element()]
        }
        // Only the rows near the screen are laid out: a list may be long.
        Some(FriendsState::Known(Some(_))) if skiff.friends_tab == FriendsTab::Chats => {
            let query = skiff.friend_query.to_lowercase();
            match super::chat::conversations(skiff, &query, theme, cx) {
                Err(instead) => vec![instead],
                Ok(shown) => {
                    let now = skiff_core::UnixTime::now();
                    skiff.lazy.made(
                        format!("chats-{query}"),
                        shown,
                        skaera::widgets::LazyLayout::rows(ROW_HEIGHT),
                        &skiff.friends_scroll,
                        |(conversation, name)| {
                            super::chat::conversation_row(skiff, conversation, name, now, theme, cx)
                        },
                    )
                }
            }
        }
        Some(FriendsState::Known(Some(friends))) => match skiff.friends_tab {
            FriendsTab::Chats => Vec::new(),
            FriendsTab::Friends => friend_rows(skiff, &friends.friends, theme, cx),
            FriendsTab::Requests => request_rows(
                skiff,
                &friends.incoming,
                &friends.outgoing,
                &friends.blocked,
                theme,
                cx,
            ),
        },
    };
    let adding =
        skiff.adding_friend.then(|| {
            div()
                .flex_none()
                .flex()
                .items_center()
                // Tight, so the field between the choice and Send has room for
                // its hint ("Friend code") whole.
                .gap(px(6.))
                .children(friend_source_choice(skiff, theme, cx))
                .child(div().flex_1().min_w_0().child(
                    Entry::new("add-friend-field", skiff.friend_name.clone()).build(theme, cx),
                ))
                .child(
                    Button::new("send-request")
                        .size(ButtonSize::Small)
                        .label("Send")
                        .build(theme)
                        .px(px(16.))
                        .debug_selector(|| "send-request".into())
                        .on_click(cx.listener(|skiff, _, window, cx| {
                            skiff.send_friend_request(window, cx)
                        })),
                )
        });
    let add = Button::new("add-friend")
        .flat()
        .size(ButtonSize::Icon)
        .icon("plus")
        .label("Add friend")
        .chosen(skiff.adding_friend)
        .build(theme)
        .track_focus(&skiff.stops.get("add-friend", cx))
        .debug_selector(|| "add-friend".into())
        .on_click(cx.listener(|skiff, _, window, cx| {
            skiff.adding_friend = !skiff.adding_friend;
            if skiff.adding_friend {
                skiff.show_friend_hint(cx);
                let handle = skiff.friend_name.read(cx).focus_handle(cx);
                window.focus(&handle);
            }
            cx.notify();
        }));
    let top = div()
        .flex_none()
        .px(px(16.))
        .pt(px(4.))
        .pb(px(6.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(tabs.flex_1())
                .child(add),
        )
        .children(adding)
        .when(skiff.friends_tab != FriendsTab::Requests, |top| {
            top.child(
                SearchEntry::new("friend-search", skiff.friend_search.clone()).build(theme, cx),
            )
        });
    // As every page: Skaera's toolbar view, the tabs and search on top
    // casting the standard shadow over the list once it has scrolled.
    let list = ToolbarView::new("friends-pane")
        .palette(theme)
        .top_bar(top)
        .content(
            div().flex_1().min_h_0().relative().child(
                super::motion::appear(
                    // Another tab of the list comes in rising.
                    "friends-body",
                    skiff.friends_tab,
                    super::motion::arrive(
                        // The list fades in as it comes, after "Asking for your friends…".
                        "friends-ready",
                        friends_ready,
                        // The toolbar view casts the edge shadows.
                        ScrolledWindow::new(
                            "friends-list",
                            &skiff.friends_scroll,
                            &skiff.friends_bar,
                        )
                        .shadows(false, false)
                        .child(
                            div()
                                .px(px(8.))
                                .pb(px(12.))
                                .flex()
                                .flex_col()
                                .children(body),
                        )
                        .build(theme),
                    ),
                )
                .rise()
                .changes_only(),
            ),
        )
        .scroll(&skiff.friends_scroll)
        .build(theme);
    let conversation: AnyElement = match &skiff.chat {
        // Another conversation comes in rising.
        Some(person) => super::motion::appear(
            "conversation",
            person,
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(super::chat::conversation(skiff, person, theme, cx)),
        )
        .rise()
        .into_any_element(),
        None => div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child("Choose a friend to message them.")
            .into_any_element(),
    };
    // Your friends beside the conversation, a hairline between them, as a
    // split view's sidebar and content.
    div()
        .id("friends-page")
        .debug_selector(|| "friends-page".into())
        .size_full()
        .child(
            NavigationSplitView::new("friends-split")
                .sidebar(
                    NavigationPage::new("friends-list", "Friends")
                        .no_header()
                        .content(list),
                )
                .content(
                    NavigationPage::new("conversation", "Conversation")
                        .no_header()
                        .content(conversation),
                )
                .sidebar_width(LIST_WIDTH)
                .sidebar_background(skaera::transparent_black())
                // Narrow, the list is a page, and a conversation is pushed
                // over it: Back in the page's header goes back to the list
                // (`Skiff::page_back`).
                .collapsed(collapsed)
                .show_content(skiff.chat.is_some())
                .on_show_sidebar({
                    let skiff = cx.entity().downgrade();
                    move |window, cx| {
                        skiff
                            .update(cx, |skiff, cx| skiff.close_chat(window, cx))
                            .ok();
                    }
                })
                .palette(theme),
        )
        .into_any_element()
}

/// The friends, grouped by when each was last online, filtered by the
/// search.
fn friend_rows(
    skiff: &Skiff,
    friends: &[Friend],
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Vec<AnyElement> {
    let query = skiff.friend_query.to_lowercase();
    let mut shown: Vec<&Friend> = friends
        .iter()
        .filter(|friend| query.is_empty() || friend.name.to_lowercase().contains(&query))
        .collect();
    // Playing, then online, then by when last seen; by name within each.
    shown.sort_by_cached_key(|friend| {
        let band = band(friend);
        let seen = if band_order(band) < 2 {
            0
        } else {
            u64::MAX - friend.last_online.map_or(0, |at| at.0)
        };
        (band_order(band), seen, friend.name.to_lowercase())
    });
    if friends.is_empty() {
        return vec![message("No friends yet. Add one with +.", theme).into_any_element()];
    }
    if shown.is_empty() {
        return vec![message("No friend has that name.", theme).into_any_element()];
    }
    let marks = service_marks(skiff, cx);
    // Each band's heading, then its friends: the rows in order, built only
    // near the screen (a list may hold hundreds).
    let mut items: Vec<Result<&Friend, &'static str>> = Vec::new();
    let mut last_band = "";
    for friend in shown {
        let band = band(friend);
        if band != last_band {
            items.push(Err(band));
            last_band = band;
        }
        items.push(Ok(friend));
    }
    skiff.lazy.rows(
        format!("friends-{query}"),
        items.len(),
        skaera::widgets::LazyLayout::rows(ROW_HEIGHT),
        &skiff.friends_scroll,
        |index| match items[index] {
            Err(band) => group_heading(band, theme).into_any_element(),
            Ok(friend) => friend_row(skiff, friend, &marks, theme, cx),
        },
    )
}

/// A friend's row: their picture, name and what they're doing; pressed, it
/// opens your conversation where their service has chat (option DJ), else
/// their profile.
fn friend_row(
    skiff: &Skiff,
    friend: &Friend,
    marks: &std::collections::HashMap<skiff_core::Source, SharedString>,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let id = person(friend);
    let chat = skiff_proto::Chat::Friend(id.clone());
    let unread = skiff.store.read(cx).unread(&chat);
    let chats = skiff.store.read(cx).features(friend.source).chat;
    let mark = marks.get(&friend.source).cloned();
    let stop = super::chat::chat_key(&chat);
    ActionRow::new(friend.name.clone())
        .id(format!("friend-{}", friend.id))
        .inset(true)
        .subtitle(super::status::describe(friend))
        .prefix(avatar(friend, 34., theme))
        // Their service's mark when several show together.
        .suffixes(mark.map(|mark| Tag::new(mark).build(theme)))
        .suffixes(super::chat::unread_badge(unread, theme))
        .on_click(cx.listener(move |skiff, _, window, cx| {
            if chats {
                skiff.open_chat(chat.clone(), window, cx)
            } else {
                skiff.open_profile(id.clone(), cx)
            }
        }))
        .build(theme)
        .track_focus(&skiff.stops.get(stop, cx))
        .into_any_element()
}

/// Requests to the user, then those they sent, then those blocked.
fn request_rows(
    skiff: &Skiff,
    incoming: &[Friend],
    outgoing: &[Friend],
    blocked: &[Friend],
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Vec<AnyElement> {
    let marks = service_marks(skiff, cx);
    if incoming.is_empty() && outgoing.is_empty() && blocked.is_empty() {
        return vec![message("No requests.", theme).into_any_element()];
    }
    let mut rows = Vec::new();
    let row = |friend: &Friend, actions: Vec<AnyElement>| {
        let sent = friend
            .since
            .map(|at| format!("Sent {}", sent_on(&day(at, UnixTime::now()))))
            .unwrap_or_default();
        super::parts::readable(format!("request-{}", friend.id), friend.name.clone())
            .role(skaera::Role::ListItem)
            .aria_description(sent.clone())
            .py(px(8.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(avatar(friend, 34., theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(name_line(friend, marks.get(&friend.source).cloned(), theme))
                    .child(detail(sent, theme)),
            )
            .children(actions)
            .into_any_element()
    };
    let send = |request: Request| {
        move |skiff: &mut Skiff,
              _: &skaera::ClickEvent,
              _: &mut Window,
              cx: &mut Context<'_, Skiff>| {
            let request = request.clone();
            skiff.store.update(cx, |store, cx| store.send(request, cx));
        }
    };
    if !incoming.is_empty() {
        rows.push(
            group_heading(format!("Want to be friends, {}", incoming.len()), theme)
                .into_any_element(),
        );
        for friend in incoming {
            let decline = Button::new("decline")
                .flat()
                .size(ButtonSize::Icon)
                .icon("close")
                .label("Decline")
                .chosen(false)
                .build(theme)
                .id(SharedString::from(format!("decline-{}", friend.id)))
                .aria_label(format!("Decline {}", friend.name))
                .on_click(cx.listener(send(Request::Unfriend(person(friend)))))
                .into_any_element();
            let accept = Button::new("accept")
                .primary()
                .label("Accept")
                .build(theme)
                .id(SharedString::from(format!("accept-{}", friend.id)))
                .aria_label(format!("Accept {}", friend.name))
                .debug_selector({
                    let id = friend.id.clone();
                    move || format!("accept-{id}")
                })
                .on_click(cx.listener(send(Request::Befriend(person(friend)))))
                .into_any_element();
            rows.push(row(friend, vec![decline, accept]));
        }
    }
    if !outgoing.is_empty() {
        rows.push(
            group_heading(format!("Sent by you, {}", outgoing.len()), theme).into_any_element(),
        );
        for friend in outgoing {
            let cancel = Button::new("cancel-request")
                .size(ButtonSize::Small)
                .label("Cancel")
                .build(theme)
                .id(SharedString::from(format!("cancel-{}", friend.id)))
                .aria_label(format!("Cancel the request to {}", friend.name))
                .on_click(cx.listener(send(Request::Unfriend(person(friend)))))
                .into_any_element();
            rows.push(row(friend, vec![cancel]));
        }
    }
    if !blocked.is_empty() {
        rows.push(group_heading(format!("Blocked, {}", blocked.len()), theme).into_any_element());
        for friend in blocked {
            let unblock = Button::new("unblock")
                .size(ButtonSize::Small)
                .label("Unblock")
                .build(theme)
                .id(SharedString::from(format!("unblock-{}", friend.id)))
                .aria_label(format!("Unblock {}", friend.name))
                .debug_selector({
                    let id = friend.id.clone();
                    move || format!("unblock-{id}")
                })
                .on_click(cx.listener(send(Request::SetBlocked {
                    person: person(friend),
                    block: false,
                })))
                .into_any_element();
            rows.push(row(friend, vec![unblock]));
        }
    }
    rows
}

/// Gold, as the achievements tab has it: readable on the dark palette and
/// over art, deeper on the light one.
pub(super) fn gold(theme: &Theme) -> Hsla {
    if theme.text.l > 0.5 {
        skaera::rgb(0xe8c07a).into()
    } else {
        skaera::rgb(0x9a6a1a).into()
    }
}

/// A day as it reads after "Sent": "today" and "yesterday" are lowercase;
/// weekdays and months keep their capitals ("Sent 26 June 2023").
fn sent_on(day: &str) -> String {
    match day {
        "Today" | "Yesterday" => day.to_lowercase(),
        _ => day.to_owned(),
    }
}

#[cfg(test)]
mod sent_tests {
    #[test]
    fn months_and_weekdays_keep_their_capitals() {
        assert_eq!(super::sent_on("Today"), "today");
        assert_eq!(super::sent_on("26 June 2023"), "26 June 2023");
        assert_eq!(super::sent_on("Tuesday"), "Tuesday");
    }
}
