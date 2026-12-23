//! Status on the services' chat (decisions 0016, 0018): the user's own, chosen from a
//! menu (option BD), and what friends show, live while Cubby is connected,
//! else when each was last online.

use super::friends::last_online;
use super::menu::{MenuAction, MenuRow};
use super::root::Cubby;
use crate::theme::Theme;
use cubby_core::Source;
use cubby_proto::{Friend, Status};
use skaera::widgets::{MenuButton, Presence};
use skaera::{Context, Hsla};

/// Every status, in the menu's order.
const ALL: [Status; 4] = [
    Status::Online,
    Status::Away,
    Status::DoNotDisturb,
    Status::Offline,
];

pub(super) fn label(status: Status) -> &'static str {
    match status {
        Status::Online => "Online",
        Status::Away => "Away",
        Status::DoNotDisturb => "Do not disturb",
        Status::Offline => "Appear offline",
    }
}

/// A status as an avatar's dot shows it ([`Presence`]).
pub(super) fn presence(status: Status) -> Presence {
    match status {
        Status::Online => Presence::Online,
        Status::Away => Presence::Away,
        Status::DoNotDisturb => Presence::Busy,
        Status::Offline => Presence::Offline,
    }
}

/// A status's colour, as an avatar's dot has it: green online, yellow
/// away, red busy, grey offline.
pub(super) fn colour(status: Status, theme: &Theme) -> Hsla {
    presence(status).colour(theme).unwrap_or(theme.muted)
}

/// The user's status on a menu button that opens the menu to change it
/// (the choices as radio items), its colour as a dot before its words;
/// "Not connected" while Cubby isn't on any service's chat.
pub(super) fn status_pill(
    cubby: &Cubby,
    id: &'static str,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> MenuButton {
    let own = cubby.store.read(cx).own_status();
    let status = own.map_or(Status::Online, |own| own.status);
    let connected = own.is_some_and(|own| own.connected);
    let shown = if connected || status == Status::Offline {
        label(status).to_owned()
    } else {
        format!("{}, connecting", label(status))
    };
    let rows: Vec<MenuRow> = ALL
        .into_iter()
        .map(|choice| {
            MenuRow::new(label(choice), MenuAction::Status(choice)).checked(choice == status)
        })
        .collect();
    // The status's colour as a dot before its words, which say it too.
    MenuButton::new(id)
        .indicator(colour(status, theme))
        .label(shown)
        .menu_label("Status")
        .menu(super::menu::menu_of(&rows, cx.entity().downgrade()))
        .min_width(220.)
        .palette(theme)
        .open(cubby.menu_open_from(id))
        .on_toggle(
            cx.listener(move |cubby, open: &bool, _, cx| cubby.toggle_menu_button(id, *open, cx)),
        )
}

/// What a friend shows: what they're doing, their status, or when they
/// were last on.
pub(super) fn friend_line(_cubby: &Cubby, friend: &Friend, _cx: &mut Context<'_, Cubby>) -> String {
    describe(friend)
}

/// As [`friend_line`], without the window.
pub(super) fn describe(friend: &Friend) -> String {
    match &friend.presence {
        Some(presence) => {
            let doing = presence
                .activity
                .clone()
                .unwrap_or_else(|| label(presence.status).to_owned());
            // What their game says they're doing in it, after the game.
            match &presence.detail {
                Some(detail) if presence.activity.is_some() => format!("{doing}, {detail}"),
                _ => doing,
            }
        }
        None => last_online(friend),
    }
}

/// What the user is playing on `source`'s service, for their own profile:
/// "Playing Hades, 12 minutes", the game started last if several are; as
/// Cubby knows it, from the games it started.
pub(super) fn own_playing(
    cubby: &Cubby,
    source: Source,
    cx: &mut Context<'_, Cubby>,
) -> Option<String> {
    let store = cubby.store.read(cx);
    let (game, since) = store
        .running_games()
        .filter(|(game, _)| game.source() == source)
        .max_by_key(|(_, since)| *since)?;
    let title = store.game(game)?.title.clone();
    let lasted = since.elapsed();
    let lasted = if lasted.as_secs() < 60 {
        "just started".to_owned()
    } else {
        super::format::played(lasted)
    };
    Some(format!("Playing {title}, {lasted}"))
}

/// How a friend is, for the dot on their picture, while they're on: in
/// game while they're playing, else their status.
pub(super) fn friend_presence(friend: &Friend) -> Option<Presence> {
    friend.presence.as_ref().map(|presence| {
        if presence.activity.is_some() && presence.status != Status::Offline {
            Presence::InGame
        } else {
            self::presence(presence.status)
        }
    })
}
