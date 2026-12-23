//! Conversations, on the Friends page (option DV): the Chats tab lists them,
//! friends and group chats, the latest first, each with its last line and
//! what's unread; the chosen one shows beside the list. A friend from the
//! Friends tab opens theirs. Escape in the field leaves it; a friend's
//! name at its top opens their profile. Steam keeps conversations and
//! group chats; Epic's chat keeps nothing, so there it's what came while
//! Skiff ran.
//!
//! Each conversation's unseen messages show as a count on its row, and the
//! sidebar's Friends shows them all.

use super::friends::{detail, portrait};
use super::root::Skiff;
use crate::store::ChatState;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{ActionRow, Avatar, Button, ButtonSize, Entry, ScrolledWindow, ToolbarView};
use skaera::{AnyElement, Context, Focusable, FontWeight, SharedString, Window, div, px};
use skiff_core::UnixTime;
use skiff_proto::{Chat, ChatMessage, Conversation, Person};

/// Messages further apart than this have their time between them.
const TIME_GAP: u64 = 10 * 60;

impl Skiff {
    /// Opens `chat` beside the list.
    pub(super) fn open_chat(
        &mut self,
        chat: Chat,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        self.adding_friend = false;
        let name = chat_name(self, &chat, cx);
        self.chat = Some(chat);
        self.chat_input.update(cx, |input, cx| {
            input.set_text("", cx);
            input.set_placeholder(format!("Message {name}"), cx);
        });
        let handle = self.chat_input.read(cx).focus_handle(cx);
        window.focus(&handle);
        self.chat_scroll.scroll_to_bottom();
        self.sync_chat(cx);
        cx.notify();
    }

    /// Leaves the conversation: none is chosen.
    pub(super) fn close_chat(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        // Back to its row in the list.
        if let Some(chat) = self.chat.take() {
            window.focus(&self.stops.get(chat_key(&chat), cx));
        }
        self.sync_chat(cx);
        cx.notify();
    }

    /// Tells the store which conversation shows, if any: the chosen one
    /// while the Friends page is in view. Its messages count as seen; any
    /// other's wait as unread.
    pub(super) fn sync_chat(&mut self, cx: &mut Context<'_, Skiff>) {
        let shown = (self.place == super::navigation::Place::Friends
            && self.profile.is_none()
            && self.game.is_none())
        .then(|| self.chat.clone())
        .flatten();
        if self.store.read(cx).open_chat_now() != shown.as_ref() {
            self.store
                .update(cx, |store, cx| store.open_chat(shown, cx));
        }
    }

    /// Sends what's typed to the open conversation.
    pub(super) fn send_chat(&mut self, cx: &mut Context<'_, Skiff>) {
        let text = self.chat_input.read(cx).text().trim().to_owned();
        let Some(chat) = self.chat.clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.chat_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.chat_scroll.scroll_to_bottom();
        self.store
            .update(cx, |store, cx| store.send_message(chat, text, cx));
    }

    /// Which conversation is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn chat_open(&self) -> Option<Chat> {
        self.chat.clone()
    }
}

/// What a conversation is called: the friend's name (from the friends
/// list, else what the service said), or the group's.
fn chat_name(skiff: &Skiff, chat: &Chat, cx: &Context<'_, Skiff>) -> String {
    let store = skiff.store.read(cx);
    if let Chat::Friend(person) = chat
        && let Some(friend) = store.friend(person)
    {
        return friend.name.clone();
    }
    store
        .conversations()
        .into_iter()
        .flatten()
        .find(|conversation| &conversation.chat == chat)
        .map(|conversation| conversation.name.clone())
        .unwrap_or_else(|| match chat {
            Chat::Friend(person) => person.id.clone(),
            Chat::Group { .. } => "Group chat".to_owned(),
        })
}

/// A conversation's selector in tests: "chat-steam-123" for a friend,
/// "chat-steam-group-1/2" for a group.
pub(super) fn chat_key(chat: &Chat) -> String {
    match chat {
        Chat::Friend(person) => format!("chat-{}-{}", person.source.key(), person.id),
        Chat::Group { source, id } => format!("chat-{}-group-{id}", source.key()),
    }
}

/// A count of unseen messages, for a row: a neutral badge, heard with
/// the row (as its name says who it's from).
pub(super) fn unread_badge(count: u32, theme: &Theme) -> Option<impl IntoElement> {
    (count > 0).then(|| skaera::widgets::Badge::new(count as usize).build(theme))
}

/// A conversation's picture: the friend's, with their status's dot, or
/// the group's initial on a colour of its own.
fn chat_picture(
    skiff: &Skiff,
    chat: &Chat,
    name: &str,
    size: f32,
    theme: &Theme,
    cx: &Context<'_, Skiff>,
) -> AnyElement {
    match chat {
        Chat::Friend(person) => {
            let store = skiff.store.read(cx);
            let picture = match store.profile(person) {
                Some(crate::store::ProfileState::Known(profile)) => profile.picture.clone(),
                _ => None,
            };
            let dot = store
                .friend(person)
                .and_then(super::status::friend_presence);
            portrait(&person.id, name, picture, size, dot, theme).into_any_element()
        }
        // A group's initial on a colour of its own, as a friend without a
        // picture has theirs.
        Chat::Group { id, .. } => Avatar::new(
            SharedString::from(format!("group-{id}")),
            name.to_owned(),
            size,
        )
        .colour_key(id.clone())
        .decorative()
        .build(theme)
        .into_any_element(),
    }
}

/// What a group's header says under its name: who's in it and how many
/// are on ("Fen, Wren and you, 2 on").
fn group_line(conversation: &Conversation) -> String {
    let who = match conversation.members.as_slice() {
        [] => String::new(),
        [one] => format!("{one} and you"),
        [first, second] => format!("{first}, {second} and you"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len() + 1),
    };
    let on = conversation.members_on.map(|on| format!("{on} on"));
    match (who.is_empty(), on) {
        (false, Some(on)) => format!("{who}, {on}"),
        (false, None) => who,
        (true, Some(on)) => format!("Group chat, {on}"),
        (true, None) => "Group chat".to_owned(),
    }
}

/// A conversation's last line as the list says it: "You: …", "Fen: …"
/// in a group, else the line.
fn preview(message: &ChatMessage) -> String {
    let text = message.text.lines().next().unwrap_or_default();
    if message.mine {
        format!("You: {text}")
    } else if let Some(from) = &message.from {
        format!("{from}: {text}")
    } else {
        text.to_owned()
    }
}

/// The Chats tab's conversations, the latest first, narrowed by the
/// search, each with its name; or what the tab says instead (loading, or
/// none). Each is made a row by [`conversation_row`], only near the screen.
pub(super) fn conversations(
    skiff: &Skiff,
    query: &str,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Result<Vec<(Conversation, String)>, AnyElement> {
    let store = skiff.store.read(cx);
    let Some(conversations) = store.conversations() else {
        return Err(super::friends::message("Loading chats…", theme).into_any_element());
    };
    let conversations: Vec<Conversation> = conversations.into_iter().cloned().collect();
    let shown: Vec<(Conversation, String)> = conversations
        .into_iter()
        .map(|conversation| {
            let name = match &conversation.chat {
                Chat::Friend(person) => store
                    .friend(person)
                    .map_or_else(|| conversation.name.clone(), |friend| friend.name.clone()),
                Chat::Group { .. } => conversation.name.clone(),
            };
            (conversation, name)
        })
        .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(query))
        .collect();
    if shown.is_empty() {
        let text = if query.is_empty() {
            "No chats yet. Choose a friend to start one."
        } else {
            "No chat has that name."
        };
        return Err(super::friends::message(text, theme).into_any_element());
    }
    Ok(shown)
}

/// One conversation's row in the Chats tab, as of `now`.
pub(super) fn conversation_row(
    skiff: &Skiff,
    conversation: Conversation,
    name: String,
    now: UnixTime,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let chat = conversation.chat.clone();
    let chosen = skiff.chat.as_ref() == Some(&chat);
    let unread = skiff.store.read(cx).unread(&chat);
    let key = chat_key(&chat);
    let stop = skiff.stops.get(key.clone(), cx);
    let picture = chat_picture(skiff, &chat, &name, 36., theme, cx);
    // The conversation open beside the list is filled, fading in where it
    // is; each lights under the pointer.
    ActionRow::new(name.clone())
        .id(key)
        .inset(true)
        .selected(chosen)
        .subtitle(conversation.last.as_ref().map(preview).unwrap_or_default())
        .prefix(picture)
        .when(conversation.at.0 > 0, |row| {
            row.value(super::format::short_time(conversation.at, now))
        })
        .suffixes(unread_badge(unread, theme))
        .on_click(
            cx.listener(move |skiff, _, window, cx| skiff.open_chat(chat.clone(), window, cx)),
        )
        .build(theme)
        .track_focus(&stop)
        .into_any_element()
}

/// The open conversation: who or what it's with at the top, the
/// messages, and the field to write in.
/// A one-line message's height, with the gap after it.
const BUBBLE_HEIGHT: f32 = 37.;

pub(super) fn conversation(
    skiff: &Skiff,
    chat: &Chat,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let name: SharedString = chat_name(skiff, chat, cx).into();
    let store = skiff.store.read(cx);
    let line = match chat {
        Chat::Friend(person) => store
            .friend(person)
            .map(super::status::describe)
            .unwrap_or_default(),
        // Who's in it, and how many are on.
        Chat::Group { .. } => store
            .conversations()
            .into_iter()
            .flatten()
            .find(|conversation| &conversation.chat == chat)
            .map(group_line)
            .unwrap_or_else(|| "Group chat".to_owned()),
    };
    let state = store.chat(chat).cloned();
    let picture = chat_picture(skiff, chat, &name, 36., theme, cx);
    let who = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(picture)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name.clone()),
                )
                .when(!line.is_empty(), |text| text.child(detail(line, theme))),
        );
    let header = div()
        .flex_none()
        .px(px(20.))
        .pt(px(4.))
        .pb(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(who)
        .when(matches!(chat, Chat::Group { .. }), |header| {
            let chat = chat.clone();
            let name = name.clone();
            header.child(
                Button::new("leave-chat")
                    .size(ButtonSize::Small)
                    .label("Leave")
                    .build(theme)
                    .debug_selector(|| "leave-chat".into())
                    .on_click(cx.listener(move |skiff, _, _, cx| {
                        skiff.ask(
                            super::confirm::Confirming {
                                title: format!("Leave {name}?").into(),
                                body: "You'll no longer see its messages, and you'd need \
                                       an invite to join it again."
                                    .into(),
                                label: "Leave",
                                action: super::confirm::ConfirmAction::LeaveChat(chat.clone()),
                                choice: None,
                                second: None,
                            },
                            cx,
                        )
                    })),
            )
        })
        // Join them, where their game says it can be joined.
        .when_some(
            match chat {
                Chat::Friend(person) => store
                    .friend(person)
                    .and_then(|friend| friend.presence.as_ref())
                    .filter(|presence| presence.join)
                    .map(|_| person.clone()),
                Chat::Group { .. } => None,
            },
            |header, person: Person| {
                header.child(
                    Button::new("join-game")
                        .primary()
                        .label("Join")
                        .build(theme)
                        .debug_selector(|| "join-game".into())
                        .on_click(cx.listener(move |skiff, _, _, cx| {
                            let person = person.clone();
                            skiff
                                .store
                                .update(cx, |store, cx| store.join_game(person, cx));
                        })),
                )
            },
        )
        .when_some(
            match chat {
                Chat::Friend(person) => Some(person.clone()),
                Chat::Group { .. } => None,
            },
            |header, person: Person| {
                header.child(
                    Button::new("chat-profile")
                        .size(ButtonSize::Small)
                        .label("Profile")
                        .build(theme)
                        .debug_selector(|| "chat-profile".into())
                        .on_click(cx.listener(move |skiff, _, _, cx| {
                            skiff.open_profile(person.clone(), cx)
                        })),
                )
            },
        );

    let body: Vec<AnyElement> = match state {
        None | Some(ChatState::Checking) => vec![quiet("Loading messages…", theme)],
        Some(ChatState::Failed(why)) => {
            vec![quiet(format!("Couldn't load messages: {why}"), theme)]
        }
        Some(ChatState::Known(messages)) if messages.is_empty() => {
            vec![quiet(format!("No messages with {name} yet."), theme)]
        }
        // Only those near the screen are laid out: a chat may be long.
        Some(ChatState::Known(messages)) => {
            let lines = lines(&messages);
            let last = messages.len() - 1;
            skiff.lazy.rows(
                format!("chat-{chat:?}"),
                lines.len(),
                skaera::widgets::LazyLayout {
                    estimate: BUBBLE_HEIGHT,
                    gap: 4.,
                    from_end: true,
                },
                &skiff.chat_scroll,
                |index| drawn(&lines[index], &name, last, theme),
            )
        }
    };
    // The toolbar view casts the edge shadows.
    let list = ScrolledWindow::new("chat-messages", &skiff.chat_scroll, &skiff.chat_bar)
        .shadows(false, false)
        .child(
            div()
                .px(px(20.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(body),
        )
        .build(theme);
    let field = div()
        .flex_none()
        .px(px(20.))
        .pt(px(8.))
        .pb(px(20.))
        .child(Entry::new("chat-field", skiff.chat_input.clone()).build(theme, cx));
    // As every page: Skaera's toolbar view, the header on top and the
    // field along the foot, each casting the standard shadow over the
    // messages scrolled under it.
    ToolbarView::new("chat-view")
        .palette(theme)
        .top_bar(header)
        .content(list)
        .bottom_bar(field)
        .scroll(&skiff.chat_scroll)
        .build(theme)
        .into_any_element()
}

fn quiet(text: impl Into<SharedString>, theme: &Theme) -> AnyElement {
    let text = text.into();
    super::parts::spoken("chat-quiet", text.clone())
        .py(px(24.))
        .text_color(theme.muted)
        .font_weight(FontWeight::NORMAL)
        .text_center()
        .child(text)
        .into_any_element()
}

/// The messages as bubbles, the user's on the right in the accent, others'
/// on the left; in a group, who's speaking above their first bubble; the
/// time where a gap opens between them.
/// One row of a conversation: a time, who spoke, or a message.
enum Line<'a> {
    /// When the messages after it were sent, after a pause.
    Time(UnixTime),
    /// Who sent the messages after it, in a group.
    From(&'a str),
    /// A message, by its place in the conversation.
    Said(usize, &'a ChatMessage),
}

/// A conversation's rows in order: a message's time after a pause, and in a
/// group who sent it when they start speaking, before it.
fn lines(messages: &[ChatMessage]) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut last: Option<u64> = None;
    let mut speaker: Option<Option<&str>> = None;
    for (index, message) in messages.iter().enumerate() {
        let gap = last.is_none_or(|last| message.at.0.saturating_sub(last) > TIME_GAP);
        if gap && message.at.0 > 0 {
            lines.push(Line::Time(message.at));
        }
        last = Some(message.at.0);
        let who = (!message.mine).then_some(message.from.as_deref()).flatten();
        if let Some(from) = who
            && (gap || speaker != Some(who))
        {
            lines.push(Line::From(from));
        }
        speaker = Some(who);
        lines.push(Line::Said(index, message));
    }
    lines
}

/// A conversation row, as drawn, in the chat called `name`. The message at
/// `last`, if it's someone else's, is read out as it comes.
fn drawn(line: &Line<'_>, name: &SharedString, last: usize, theme: &Theme) -> AnyElement {
    match *line {
        Line::Time(at) => div()
            .pt(px(8.))
            .pb(px(2.))
            .text_center()
            .text_size(skaera::widgets::text::CAPTION.px())
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child(super::format::clock(at, UnixTime::now()))
            .into_any_element(),
        Line::From(from) => div()
            .pt(px(6.))
            .pl(px(12.))
            .text_size(skaera::widgets::text::CAPTION.px())
            .text_color(theme.muted)
            .child(from.to_owned())
            .into_any_element(),
        Line::Said(index, message) => {
            let who = match &message.from {
                _ if message.mine => "You",
                Some(from) => from,
                None => name,
            };
            let words = format!("{who}: {}", message.text);
            let bubble = if index == last && !message.mine {
                super::parts::spoken("chat-latest", words)
            } else {
                super::parts::readable(format!("chat-message-{index}"), words)
            };
            // nothing-custom: message, the bubble of what was said, yours
            // in the accent at the end, theirs in a fill at the start.
            let bubble = bubble
                .debug_selector(move || format!("chat-message-{index}"))
                .max_w(skaera::relative(0.8))
                .px(px(12.))
                .py(px(7.))
                .rounded(px(16.))
                .line_height(skaera::relative(1.35))
                .child(message.text.clone());
            let bubble = if message.mine {
                bubble.bg(theme.accent).text_color(theme.on_accent)
            } else {
                bubble
                    .bg(theme.fill)
                    .map(|bubble| skaera::widgets::button::rim(bubble, theme))
            };
            div()
                .flex()
                .when(message.mine, |row| row.justify_end())
                .child(bubble)
                .into_any_element()
        }
    }
}
