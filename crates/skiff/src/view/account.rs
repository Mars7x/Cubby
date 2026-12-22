//! The user's own profile at the header's end (option DU), where the
//! people button was: their main account's picture, with their status's
//! dot, as Skaera's `MenuButton`. Pressed, it opens a card (Skaera's
//! `Popover`), on a solid surface so it never blurs cover art: the picture
//! larger with their name and status, the status as a switch, and a row for
//! each account that opens its profile. A press outside, the wheel or
//! Escape closes it, and Escape gives the button back the focus.

use super::friends::portrait;
use super::root::Skiff;
use super::status::colour;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{ActionRow, MenuButton, Popover};
use skaera::{AnyElement, Context, FontWeight, Window, div, px};
use skiff_core::Source;
use skiff_proto::{Account, Person, Status};

/// The card's width.
const WIDTH: f32 = 272.;

/// The statuses on the card's switch, with the switch's short words.
const STATUSES: [(Status, &str); 4] = [
    (Status::Online, "Online"),
    (Status::Away, "Away"),
    (Status::DoNotDisturb, "Busy"),
    (Status::Offline, "Offline"),
];

impl Skiff {
    /// Opens the profile card (`open`), or closes it.
    pub(super) fn toggle_account(&mut self, open: bool, cx: &mut Context<'_, Skiff>) {
        self.account_open = open;
        if self.account_open {
            self.load_own_pictures(cx);
        }
        cx.notify();
    }

    pub(super) fn close_account(&mut self, _window: &mut Window, cx: &mut Context<'_, Skiff>) {
        if self.account_open {
            self.account_open = false;
            cx.notify();
        }
    }

    /// Asks for the user's own pictures, for their button and card: those
    /// not had yet.
    pub(super) fn load_own_pictures(&mut self, cx: &mut Context<'_, Skiff>) {
        self.store.update(cx, |store, cx| {
            for (source, account) in store.social_accounts() {
                let person = Person {
                    source,
                    id: account.id,
                };
                // Asked again if it came without a picture: right after
                // the service starts it may not have had it yet.
                let has_picture = matches!(
                    store.profile(&person),
                    Some(crate::store::ProfileState::Known(profile)) if profile.picture.is_some()
                );
                let asking = matches!(
                    store.profile(&person),
                    Some(crate::store::ProfileState::Checking)
                );
                if !has_picture && !asking {
                    store.load_profile(person, cx);
                }
            }
        });
    }

    /// Whether the profile card is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn account_open(&self) -> bool {
        self.account_open
    }
}

/// The user's status and whether any service's chat is connected.
fn status_now(skiff: &Skiff, cx: &Context<'_, Skiff>) -> (Status, bool) {
    let own = skiff.store.read(cx).own_status();
    (
        own.map_or(Status::Online, |own| own.status),
        own.is_some_and(|own| own.connected),
    )
}

/// The account the user is shown by: Steam's when signed in to it, else the
/// first service's.
fn main_account(accounts: &[(Source, Account)]) -> Option<&(Source, Account)> {
    accounts
        .iter()
        .find(|(source, _)| *source == Source::Steam)
        .or_else(|| accounts.first())
}

/// The user's picture: their main account's ([`main_account`]), with
/// the status's dot. Each account's own shows on the card's rows.
fn pictures(
    skiff: &Skiff,
    accounts: &[(Source, Account)],
    size: f32,
    dot: Option<skaera::widgets::Presence>,
    theme: &Theme,
    cx: &Context<'_, Skiff>,
) -> AnyElement {
    let Some((source, me)) = main_account(accounts) else {
        return div().into_any_element();
    };
    let person = Person {
        source: *source,
        id: me.id.clone(),
    };
    let picture = match skiff.store.read(cx).profile(&person) {
        Some(crate::store::ProfileState::Known(profile)) => profile.picture.clone(),
        _ => None,
    };
    portrait(&me.id, &me.name, picture, size, dot, theme).into_any_element()
}

/// The button at the header's end, with its card; `None` while no service
/// with friends is signed in.
pub(super) fn account_button(
    skiff: &Skiff,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<MenuButton> {
    let accounts = skiff.store.read(cx).social_accounts();
    if accounts.is_empty() {
        return None;
    }
    let (status, connected) = status_now(skiff, cx);
    // The card floats, so what's in it is in the palette for that; over a
    // game's blurred art the card is glass, and keeps the page's.
    let floating = if theme.blurred {
        theme.clone()
    } else {
        theme.raised()
    };
    let dot = connected.then(|| super::status::presence(status));
    Some(
        MenuButton::new("account")
            .label("Your profile")
            .child(pictures(skiff, &accounts, 28., dot, theme, cx))
            .palette(theme)
            .open(skiff.account_open)
            .on_toggle(cx.listener(|skiff, open: &bool, _, cx| skiff.toggle_account(*open, cx)))
            .popover(card(skiff, &accounts, &floating, cx)),
    )
}

/// The card: the user's picture, name and status, the status to change,
/// and a row for each account's profile.
fn card(
    skiff: &Skiff,
    accounts: &[(Source, Account)],
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Popover {
    let me = main_account(accounts).map(|(_, me)| me.clone());
    let (status, connected) = status_now(skiff, cx);
    let shown = if connected || status == Status::Offline {
        super::status::label(status).to_owned()
    } else {
        format!("{}, connecting", super::status::label(status))
    };
    let top = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(pictures(
            skiff,
            accounts,
            44.,
            connected.then(|| super::status::presence(status)),
            theme,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(skaera::widgets::text::BODY.px())
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .children(me.map(|me| me.name)),
                )
                .child(
                    div()
                        .text_size(skaera::widgets::text::SECONDARY.px())
                        .text_color(if connected {
                            colour(status, theme)
                        } else {
                            theme.muted
                        })
                        .child(shown),
                ),
        );
    // The four statuses, the one set filled where it is.
    let choices = STATUSES
        .into_iter()
        .fold(
            skaera::widgets::ToggleGroup::new("account-status")
                .label("Status")
                .round(),
            |group, (_, word)| {
                group.toggle(skaera::widgets::Toggle::new(
                    format!("account-status-{}", word.to_lowercase()),
                    word,
                ))
            },
        )
        .active(
            STATUSES
                .iter()
                .position(|(choice, _)| *choice == status)
                .unwrap_or(usize::MAX),
        )
        .on_activate(cx.listener(|skiff, index: &usize, _, cx| {
            let choice = STATUSES[*index].0;
            skiff
                .store
                .update(cx, |store, cx| store.set_status(choice, cx));
        }));
    let switch = choices.build_with(theme, |index, segment| {
        let (choice, word) = STATUSES[index];
        let key = format!("account-status-{}", word.to_lowercase());
        segment
            .debug_selector(move || key.clone())
            .aria_label(super::status::label(choice))
    });
    let rows: Vec<AnyElement> = accounts
        .iter()
        .map(|(source, account)| {
            let person = Person {
                source: *source,
                id: account.id.clone(),
            };
            let name = skiff.store.read(cx).service_name(*source);
            let short = name.split_whitespace().next().unwrap_or(&name).to_owned();
            let key = format!("account-profile-{}", source.key());
            let picture = match skiff.store.read(cx).profile(&person) {
                Some(crate::store::ProfileState::Known(profile)) => profile.picture.clone(),
                _ => None,
            };
            // A row of the card's own, lit as a pill under the pointer.
            ActionRow::new(format!("Your {short} profile"))
                .id(key)
                .inset(true)
                .prefix(portrait(
                    &account.id,
                    &account.name,
                    picture,
                    24.,
                    None,
                    theme,
                ))
                .on_click(cx.listener(move |skiff, _, window, cx| {
                    skiff.close_account(window, cx);
                    skiff.open_profile(person.clone(), cx);
                }))
                .build(theme)
                .into_any_element()
        })
        .collect();
    Popover::new("account-card")
        .label("Your profile")
        .width(WIDTH)
        .palette(theme)
        .child(top)
        .child(switch)
        .child(div().flex().flex_col().gap(px(6.)).children(rows))
}
