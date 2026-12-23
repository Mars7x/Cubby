//! The Settings page's accounts: a row for each game service (decision
//! 0018), and signing in to one (decision 0006). A service signed in to on
//! its own site (Epic) signs in in its store's place (decision 0017): Sign
//! in opens the service's sign-in page there, and the page it ends on,
//! read by the store's browser, goes to the daemon, which exchanges the
//! code in it for the account's tokens. The window never sees a token, and
//! the store is signed in by the same sign-in.

use super::parts::icon;
use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{ActionRow, Banner, BannerKind, Button, ButtonSize, SwitchRow};
use skaera::{AnyElement, Context, FontWeight, SharedString, Window, div, px};
use skiff_core::{ServiceParts, Source};
use skiff_proto::{Request, Response, ServiceInfo, SignInWay};

/// A sign-in under way in the store's place: waiting for the service's
/// page to end, or for the service to take what it ended on.
#[derive(Debug)]
pub(crate) struct SignIn {
    /// The service being signed in to.
    source: Source,
    /// The service's sign-in page, once the daemon has said it.
    url: Option<String>,
    /// Sent, and waiting for the service.
    busy: bool,
    /// Why the last answer didn't sign in.
    error: Option<SharedString>,
    /// Where it was started from, to go back to once signed in.
    from: Option<super::navigation::Place>,
}

impl SignIn {
    fn waiting(source: Source) -> SignIn {
        SignIn {
            source,
            url: None,
            busy: false,
            error: None,
            from: None,
        }
    }
}

impl Skiff {
    /// Opens a service's sign-in page in its store's place, and waits for
    /// the page it ends on.
    pub(super) fn start_sign_in(&mut self, source: Source, cx: &mut Context<'_, Skiff>) {
        let has_shop = self
            .store
            .read(cx)
            .service(source)
            .is_some_and(|service| service.shop.is_some());
        if !has_shop {
            self.show_notice("This service has no store to sign in in".into(), cx);
            return;
        }
        let url = self.store.update(cx, |store, cx| {
            store.request(Request::SignInUrl(source), cx)
        });
        self.sign_in = Some(SignIn {
            from: Some(self.place),
            ..SignIn::waiting(source)
        });
        // The store's place, as if chosen in the sidebar: its browser opens
        // the sign-in page once the daemon says where it is. Settings, where
        // signing in starts, goes, so the store shows.
        self.settings = None;
        self.choose_place(super::navigation::Place::Shop(source), cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let url = url.await;
            let _ = this.update(cx, |skiff, cx| {
                match url {
                    Ok(Response::SignInUrl(url)) => {
                        if let Some(sign_in) = skiff
                            .sign_in
                            .as_mut()
                            .filter(|sign_in| sign_in.source == source)
                        {
                            sign_in.url = Some(url);
                            skiff.shop_sign_in_pending = true;
                            skiff.sign_in_shop(cx);
                        }
                    }
                    Ok(other) => {
                        skiff.sign_in = None;
                        skiff.show_notice(format!("skiffd answered with {other:?}").into(), cx);
                    }
                    Err(err) => {
                        skiff.sign_in = None;
                        skiff.show_notice(err.to_string().into(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// While signing in to `source` in its store: the sign-in page to open
    /// there (`None` until the daemon has said where it is). `None` when
    /// not signing in to it.
    pub(super) fn store_sign_in_page(&self, source: Source) -> Option<Option<String>> {
        self.sign_in
            .as_ref()
            .filter(|sign_in| sign_in.source == source)
            .map(|sign_in| sign_in.url.clone())
    }

    /// The store's page that the sign-in ended on: its text goes to the
    /// daemon, which finds the code in it. Signed in, the store goes on to
    /// its first page and the window back to where the sign-in began; if
    /// not, the sign-in page opens again, and the row and a notice say why.
    pub(crate) fn sign_in_answer(&mut self, text: String, cx: &mut Context<'_, Skiff>) {
        let Some(sign_in) = self
            .sign_in
            .as_mut()
            .filter(|sign_in| Some(sign_in.source) == self.shop_source)
        else {
            return;
        };
        if sign_in.busy {
            return;
        }
        sign_in.busy = true;
        sign_in.error = None;
        let source = sign_in.source;
        cx.notify();
        let reply = self.store.update(cx, |store, cx| {
            store.request(Request::SignIn { source, code: text }, cx)
        });
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |skiff, cx| {
                match reply {
                    // The account arrives as an event; the games follow as
                    // the service syncs them.
                    // The store goes on to its first page, signed in, and
                    // the window back to where the sign-in began.
                    Ok(reply) => {
                        let from = skiff.sign_in.take().and_then(|sign_in| sign_in.from);
                        let account = match reply {
                            Response::Account(state) => state.account.map(|account| account.id),
                            _ => None,
                        };
                        skiff.signed_in_in_shop(source, account, cx);
                        if let Some(from) = from.filter(|from| *from != skiff.place) {
                            skiff.choose_place(from, cx);
                        }
                    }
                    // The sign-in page again, to try once more: never the
                    // answer page's text.
                    Err(err) => {
                        let why: SharedString = err.to_string().into();
                        if let Some(sign_in) = skiff.sign_in.as_mut() {
                            sign_in.busy = false;
                            sign_in.error = Some(why.clone());
                        }
                        skiff.shop_sign_in_pending = true;
                        skiff.sign_in_shop(cx);
                        skiff.show_notice(why, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Signs in to `source` again, from the bar over the library: in its
    /// store for a service signed in to on its own site, on the Accounts
    /// page otherwise.
    pub(super) fn sign_in_again(
        &mut self,
        source: Source,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        let Some(way) = self
            .store
            .read(cx)
            .service(source)
            .map(|service| service.sign_in)
        else {
            return;
        };
        match way {
            SignInWay::BrowserCode => self.start_sign_in(source, cx),
            SignInWay::PasswordOrQr => self.open_password_sign_in(source, window, cx),
        }
    }

    /// Asks before signing out of `source`, saying all it signs out of
    /// (option CA).
    pub(super) fn ask_to_sign_out(&mut self, source: Source, cx: &mut Context<'_, Skiff>) {
        let store = self.store.read(cx);
        let Some(service) = store.service(source) else {
            return;
        };
        let name = service.name.clone();
        let mut places = vec!["Skiff".to_owned()];
        if service.shop.is_some() {
            places.push(format!("the {name} store page"));
        }
        let client = store.client_account(source).is_some();
        let signs_out_of = match places.as_slice() {
            [only] if !client => only.clone(),
            [first, second] if !client => format!("{first} and {second}"),
            _ => format!("{} and {name}'s client, which quits", places.join(", ")),
        };
        self.ask(
            super::confirm::Confirming {
                title: format!("Sign out of {name}?").into(),
                body: format!(
                    "This signs you out of {signs_out_of}. Your games stay installed: \
                     sign in again to play them."
                )
                .into(),
                label: "Sign out",
                action: super::confirm::ConfirmAction::SignOut(source),
                choice: None,
                second: None,
            },
            cx,
        );
    }

    /// Stops signing in: the store goes on as it would have.
    pub(super) fn cancel_sign_in(&mut self, cx: &mut Context<'_, Skiff>) {
        if let Some(sign_in) = self.sign_in.take() {
            self.leave_shop_sign_in(sign_in.source, cx);
        }
        cx.notify();
    }

    /// Waits for the sign-in page's answer as if the service had given its
    /// page, for tests: with no daemon behind the test window, Sign in
    /// itself can't get it.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn await_store_sign_in(&mut self, source: Source, cx: &mut Context<'_, Skiff>) {
        self.sign_in = Some(SignIn {
            url: Some("https://store.example/sign-in".into()),
            ..SignIn::waiting(source)
        });
        self.shop_source = Some(source);
        cx.notify();
    }

    /// Whether `source`'s store is the place shown, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn shows_store_of(&self, source: Source) -> bool {
        self.place.shop() == Some(source)
    }
}

/// The Settings page's account rows: each service's, signed in, signing
/// in, or not.
pub(super) fn account_rows(
    skiff: &Skiff,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Vec<AnyElement> {
    let services: Vec<ServiceInfo> = skiff.store.read(cx).services().to_vec();
    services
        .iter()
        .flat_map(|service| service_rows(skiff, service, theme, cx))
        .collect()
}

/// One service's rows.
fn service_rows(
    skiff: &Skiff,
    service: &ServiceInfo,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Vec<AnyElement> {
    let source = service.source;
    let way = service.sign_in;
    let key = source.key();
    let name = service.name.clone();
    // The service's own mark, in the text colour, as a row's icon.
    let mark = || icon(service.icon.clone(), 28., theme.text);
    // Its button, whichever it is now, keeps the keyboard.
    let button_focus = skiff.stops.get(format!("account-{key}"), cx);
    // The service's row starts with its mark.
    let with_mark = |row: ActionRow| row.prefix(mark()).build(theme).into_any_element();

    if let Some(account) = skiff.store.read(cx).account(source) {
        let row = ActionRow::new(name)
            .subtitle(format!("Signed in as {}", account.name))
            .suffix(
                Button::new(SharedString::from(format!("sign-out-{key}")))
                    .size(ButtonSize::Small)
                    .label("Sign out")
                    .build(theme)
                    .track_focus(&button_focus)
                    .debug_selector(move || format!("sign-out-{key}"))
                    .on_click(
                        cx.listener(move |skiff, _, _, cx| skiff.ask_to_sign_out(source, cx)),
                    ),
            );
        let mut rows = vec![with_mark(row)];
        rows.extend(client_row(skiff, source, theme, cx));
        rows.extend(part_rows(skiff, service, theme, cx));
        if source == Source::Steam {
            rows.extend(steam_folder_row(skiff, theme, cx));
        }
        return rows;
    }

    let Some(sign_in) = skiff
        .sign_in
        .as_ref()
        .filter(|sign_in| sign_in.source == source)
    else {
        // Signed out without asking: why, in the error colour (option OA).
        let signed_out = skiff.store.read(cx).signed_out(source).map(str::to_owned);
        let row = match &signed_out {
            Some(why) => ActionRow::new(name)
                .subtitle(format!("Signed out: {why}. Your games stay installed"))
                .subtitle_colour(theme.error),
            None => ActionRow::new(name).subtitle("Sign in to see the games you own"),
        };
        let row = row.suffix(
            Button::new(SharedString::from(format!("sign-in-{key}")))
                .primary()
                .label(if signed_out.is_some() {
                    "Sign in again"
                } else {
                    "Sign in"
                })
                .build(theme)
                .track_focus(&button_focus)
                .debug_selector(move || format!("sign-in-{key}"))
                .on_click(cx.listener(move |skiff, _, window, cx| match way {
                    SignInWay::BrowserCode => skiff.start_sign_in(source, cx),
                    SignInWay::PasswordOrQr => skiff.open_password_sign_in(source, window, cx),
                })),
        );
        return vec![with_mark(row)];
    };

    let waiting = ActionRow::new(name.clone())
        .subtitle(if sign_in.busy {
            format!("Signing in to {name}…")
        } else {
            format!("Sign in on {name}'s page in the store")
        })
        .suffix(
            Button::new("cancel-sign-in")
                .size(ButtonSize::Small)
                .label("Cancel")
                .build(theme)
                .track_focus(&button_focus)
                .debug_selector(|| "cancel-sign-in".into())
                .on_click(cx.listener(|skiff, _, _, cx| skiff.cancel_sign_in(cx))),
        );
    let mut rows = vec![with_mark(waiting)];
    // Why the page's answer didn't sign in: the page stays in the store, to
    // try again.
    rows.extend(sign_in.error.clone().map(|error| {
        super::parts::spoken_error("sign-in-error", &error)
            .debug_selector(|| "sign-in-error".into())
            .pb(px(12.))
            .text_size(skaera::widgets::text::CAPTION.px())
            .font_weight(FontWeight::NORMAL)
            .text_color(theme.error)
            .child(error)
            .into_any_element()
    }));
    rows
}

/// The service that signed out without being asked, and why, for the bar
/// over the library (option OA): the first such service only; the rest show
/// once it's dealt with.
pub(super) fn signed_out(skiff: &Skiff, cx: &skaera::App) -> Option<(Source, String)> {
    skiff
        .store
        .read(cx)
        .signed_out_all()
        .find(|(source, why)| {
            !skiff
                .dismissed_sign_outs
                .contains(&(*source, (*why).to_owned()))
        })
        .map(|(source, why)| (source, why.to_owned()))
}

/// The bar saying the service `source` signed the user out, and `why`: the
/// way to sign in again, and a close button.
pub(super) fn signed_out_bar(
    skiff: &Skiff,
    (source, why): &(Source, String),
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<AnyElement> {
    let (source, why) = (*source, why.clone());
    let name = skiff.store.read(cx).service(source)?.name.clone();
    let dismissed = (source, why.clone());
    Some(
        Banner::new("signed-out-bar", format!("Signed out of {name}: {why}"))
            .kind(BannerKind::Error)
            .inset(24.)
            .palette(theme)
            .focus_ring(&skiff.ring)
            .primary_button(
                "Sign in again",
                cx.listener(move |skiff, _, window, cx| skiff.sign_in_again(source, window, cx)),
            )
            .on_dismiss(cx.listener(move |skiff, _, _, cx| {
                skiff.dismissed_sign_outs.insert(dismissed.clone());
                cx.notify();
            }))
            .into_any_element(),
    )
}

/// Who the service's own client (Steam's, hidden: decision 0023) is
/// signed in as, under its account (option SA): with the one thing to do
/// about it, if any.
fn client_row(
    skiff: &Skiff,
    source: Source,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<AnyElement> {
    use skiff_proto::ClientAccount;
    let client = skiff.store.read(cx).client_account(source)?.clone();
    let name = skiff.store.read(cx).service(source)?.name.clone();
    let title = format!("{name}'s client");
    let (detail, colour, action) = match &client {
        ClientAccount::Same => (
            format!("Signed in. {name} games run beside it"),
            theme.muted,
            None,
        ),
        ClientAccount::NotSignedIn => (
            "Not signed in yet. It asks once, then remembers you".to_owned(),
            theme.muted,
            Some("Sign in"),
        ),
        ClientAccount::Other(other) => (
            format!("Signed in as {other}, another account. Your games may not start"),
            theme.error,
            Some("Switch account"),
        ),
        ClientAccount::Starting => (
            format!("Starting {name}. Its first start downloads it, which takes a few minutes"),
            theme.muted,
            None,
        ),
        ClientAccount::SigningIn => (format!("Sign in in {name}'s window"), theme.muted, None),
    };
    let key = source.key();
    // Under way: a spinner where the button was, saying what it waits on.
    let waiting = match &client {
        ClientAccount::Starting => Some("Starting…"),
        ClientAccount::SigningIn => Some("Waiting for you…"),
        _ => None,
    };
    // Ready: a check mark says so (option RB), with nothing to press.
    let ready = matches!(client, ClientAccount::Same).then(|| {
        div()
            .debug_selector(|| "client-ready".into())
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(skaera::widgets::text::SECONDARY.px())
            .text_color(theme.accent)
            .child(icon("check", 16., theme.accent))
            .child("Ready")
    });
    let row = ActionRow::new(title)
        .subtitle(detail)
        .subtitle_colour(colour)
        .suffixes(ready)
        .suffixes(waiting.map(|label| {
            Button::new("client-waiting")
                .busy(true)
                .label(label)
                .build(theme)
                .debug_selector(|| "client-waiting".into())
        }))
        .suffixes(action.map(|label| {
            Button::new(SharedString::from(format!("sign-in-client-{key}")))
                .primary()
                .label(label)
                .build(theme)
                .debug_selector(move || format!("sign-in-client-{key}"))
                .on_click(cx.listener(move |skiff, _, _, cx| {
                    skiff
                        .store
                        .update(cx, |store, cx| store.sign_in_client(source, cx));
                }))
        }));
    // Under the account's row, past its mark.
    Some(div().pl(px(52.)).child(row.build(theme)).into_any_element())
}

/// Where the Steam client keeps its games (option FA): the folder the user
/// chose, and the way to choose or forget it. In Skiff's Flatpak, its games
/// show only once the folder is chosen (decision 0022).
fn steam_folder_row(
    skiff: &Skiff,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<AnyElement> {
    let preferences = skiff.store.read(cx).preferences().cloned()?;
    let chosen = preferences.steam_client_folder.clone();
    let detail = match &chosen {
        Some(folder) => format!("From {}", folder.host.display()),
        None => "Let Skiff see your Steam folder to show them".to_owned(),
    };
    let row = ActionRow::new("Games the Steam client installed")
        .subtitle(detail)
        .suffix(
            Button::new("choose-steam-folder")
                .size(ButtonSize::Small)
                .label(if chosen.is_some() {
                    "Change"
                } else {
                    "Choose Steam folder"
                })
                .build(theme)
                .debug_selector(|| "choose-steam-folder".into())
                .on_click(
                    cx.listener(|skiff, _, window, cx| skiff.choose_steam_folder(window, cx)),
                ),
        )
        .suffixes(chosen.is_some().then(|| {
            let store = skiff.store.clone();
            let mut forgotten = preferences.clone();
            forgotten.steam_client_folder = None;
            Button::new("forget-steam-folder")
                .size(ButtonSize::Small)
                .label("Stop")
                .build(theme)
                .debug_selector(|| "forget-steam-folder".into())
                .on_click(move |_, _, cx| {
                    let forgotten = forgotten.clone();
                    store.update(cx, |store, cx| store.set_preferences(forgotten, cx));
                })
        }));
    Some(
        div()
            .id("steam-folder")
            .pl(px(52.))
            .debug_selector(|| "steam-folder".into())
            .child(row.build(theme))
            .into_any_element(),
    )
}

/// A part's key, label, whether it's on, and how to flip it.
type Part = (&'static str, &'static str, bool, fn(&mut ServiceParts));

/// A signed-in service's parts, each with a switch (option BJ): its games
/// in the library, its shop in the sidebar, and friends and status, as far
/// as it has them. Indented under its row; the change shows when the
/// daemon confirms it.
fn part_rows(
    skiff: &Skiff,
    service: &ServiceInfo,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Vec<AnyElement> {
    let source = service.source;
    let Some(preferences) = skiff.store.read(cx).preferences().cloned() else {
        return Vec::new();
    };
    let parts = preferences.parts(source);
    let mut shown: Vec<Part> = vec![("games", "Games in your library", parts.games, |parts| {
        parts.games = !parts.games
    })];
    if service.shop.is_some() {
        shown.push(("shop", "Shop in the sidebar", parts.shop, |parts| {
            parts.shop = !parts.shop
        }));
    }
    if service.features.friends {
        shown.push(("friends", "Friends and status", parts.friends, |parts| {
            parts.friends = !parts.friends
        }));
    }
    shown
        .into_iter()
        .map(|(part, label, on, flip)| {
            let key = format!("part-{}-{part}", source.key());
            let mut changed = preferences.clone();
            flip(changed.services.entry(source).or_default());
            let store = skiff.store.clone();
            // Indented under its service's row, past its mark.
            SwitchRow::new(key, label, on)
                .on_toggle(move |_, _, cx| {
                    let changed = changed.clone();
                    store.update(cx, |store, cx| store.set_preferences(changed, cx));
                })
                .build(theme)
                .pl(px(52.))
                .into_any_element()
        })
        .collect()
}

impl Skiff {
    /// Whether the store's page is the end of a sign-in, which shows as
    /// "Signing in" rather than its raw answer: being read, or the page
    /// loaded at the answer's address.
    pub(super) fn shows_sign_in_answer(&self, page_url: &str, answer: Option<&str>) -> bool {
        self.sign_in
            .as_ref()
            .filter(|sign_in| Some(sign_in.source) == self.shop_source)
            .is_some_and(|sign_in| {
                sign_in.busy
                    || answer
                        .is_some_and(|answer| !answer.is_empty() && page_url.starts_with(answer))
            })
    }
}
