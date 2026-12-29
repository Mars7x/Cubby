//! A shop place: a service's shop site in the window (option BB, decisions
//! 0017 and 0018), drawn by `cubby-web` and passed its input. What the site
//! is, where it may go and what of it to hide come from the daemon
//! (`cubby_proto::Shop`); nothing here names a service. The header holds
//! Back, Forward and Reload at its left (`library::header`).

use super::root::Cubby;
use crate::theme::Theme;
use crate::web::{Drawn, WebState, WebView};
use cubby_core::Source;
use cubby_proto::Shop;
use cubby_web::keys::Clipboard;
use cubby_web::{Button, Key, KeyKind, Mouse, MouseKind, Site, ToWeb};
use skaera::prelude::*;
use skaera::widgets::{Banner, ButtonSize};
use skaera::{
    AnyElement, Context, Corners, CursorStyle, Entity, FontWeight, Modifiers, MouseButton,
    ScrollDelta, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

/// A wheel notch's glide, as Cubby's own lists scroll (Skaera's
/// `wheel_motion`): a tenth moves at once, the rest eases in over the next
/// frames, at most this far waiting per axis.
const CARRY: f32 = 0.90;
const CAP: f32 = 480.;
/// How fast what's left decays, per second.
const RATE: f32 = 26.;
/// A glide whose next frame comes later than this is dropped.
const STALE_SECONDS: f32 = 0.2;

/// The shop page's wheel glide: what's still to move, when it last moved,
/// what's left of a pixel (Chromium takes whole ones), and where the
/// pointer is.
#[derive(Debug, Default)]
pub(crate) struct WebGlide {
    rest: (f32, f32),
    frame: Option<std::time::Instant>,
    fraction: (f32, f32),
    at: (i32, i32),
}

impl WebGlide {
    fn queue(rest: &mut f32, delta: f32) -> f32 {
        if delta == 0. {
            return 0.;
        }
        // A turn the other way drops what was still gliding.
        if *rest != 0. && rest.signum() != delta.signum() {
            *rest = 0.;
        }
        let queued = *rest + delta * CARRY;
        *rest = queued.clamp(-CAP, CAP);
        delta * (1. - CARRY) + queued - *rest
    }

    /// A notch: what moves now; the rest waits for [`WebGlide::step`].
    fn input(&mut self, (dx, dy): (f32, f32)) -> (f32, f32) {
        self.frame = Some(std::time::Instant::now());
        (
            Self::queue(&mut self.rest.0, dx),
            Self::queue(&mut self.rest.1, dy),
        )
    }

    /// What moves on this frame, if anything is gliding.
    fn step(&mut self) -> Option<(f32, f32)> {
        let last = self.frame?;
        let now = std::time::Instant::now();
        let dt = now.saturating_duration_since(last).as_secs_f32();
        if dt > STALE_SECONDS {
            self.rest = (0., 0.);
            self.frame = None;
            return None;
        }
        self.frame = Some(now);
        let decay = 1. - (-RATE * dt).exp();
        let advance = |rest: &mut f32| {
            let step = if rest.abs() <= 0.25 {
                *rest
            } else {
                *rest * decay
            };
            *rest -= step;
            step
        };
        let step = (advance(&mut self.rest.0), advance(&mut self.rest.1));
        if self.rest == (0., 0.) {
            self.frame = None;
        }
        Some(step)
    }

    /// Whole pixels to send for `delta`, keeping what's left of one; once
    /// the glide has stopped, what's left is rounded off, so a notch moves
    /// its whole distance.
    fn whole(&mut self, (dx, dy): (f32, f32)) -> (i32, i32) {
        let x = self.fraction.0 + dx;
        let y = self.fraction.1 + dy;
        if self.frame.is_none() {
            self.fraction = (0., 0.);
            return (x.round() as i32, y.round() as i32);
        }
        self.fraction = (x - x.trunc(), y - y.trunc());
        (x.trunc() as i32, y.trunc() as i32)
    }

    /// The wheel message for `delta`, or None if it moves less than a pixel.
    fn message(&mut self, delta: (f32, f32)) -> Option<ToWeb> {
        let (dx, dy) = self.whole(delta);
        (dx != 0 || dy != 0).then_some(ToWeb::Wheel {
            x: self.at.0,
            y: self.at.1,
            dx,
            dy,
        })
    }
}

impl Cubby {
    /// Opens a service's shop, starting its browser the first time, and
    /// its site if another shop's was showing.
    pub(super) fn open_shop(&mut self, source: Source, cx: &mut Context<'_, Cubby>) {
        // Chromium is built into Cubby's Flatpak; without it, the page says
        // so.
        if self.web.is_none() && crate::web::chromium().is_none() {
            return;
        }
        // Back before the browser closed: it carries on.
        self.shop_closing = None;
        let other = self.shop_source != Some(source);
        self.shop_source = Some(source);
        // Another shop's site: its page shows once drawn, never the last
        // shop's in between.
        if other
            && let Some(web) = self.web.clone()
            && let Some(shop) = shop(self, source, cx)
        {
            let site = site(&shop);
            web.update(cx, |web, _| web.waiting_for = Some(site));
        }
        match &self.web {
            Some(web) => {
                web.read(cx).send(ToWeb::Visible(true));
                if other {
                    self.shop_sign_in_pending = true;
                    self.sign_in_shop(cx);
                }
            }
            None => {
                let web = cx.new(WebView::new);
                cx.observe(&web, |cubby, web, cx| {
                    cubby.note_shop_sign_in(&web, cx);
                    cx.notify();
                })
                .detach();
                cx.subscribe(
                    &web,
                    |cubby, _, event: &crate::web::WebEvent, cx| match event {
                        crate::web::WebEvent::Launcher(url) => cubby.launcher_link(url, cx),
                        crate::web::WebEvent::SignInAnswer(text) => {
                            cubby.sign_in_answer(text.clone(), cx)
                        }
                    },
                )
                .detach();
                self.web = Some(web);
                self.shop_sign_in_pending = true;
                self.sign_in_shop(cx);
            }
        }
    }

    /// Opens a service's shop at `url` (a game's page there).
    pub(super) fn open_shop_at(
        &mut self,
        source: Source,
        url: String,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.choose_place(super::navigation::Place::Shop(source), cx);
        match (&self.web, shop(self, source, cx)) {
            (Some(web), Some(shop)) if !self.shop_sign_in_pending => {
                let site = site(&shop);
                web.read(cx).send(ToWeb::Open { url, site });
            }
            // Still signing in: the page it opens on is this one.
            _ => self.shop_last = Some(url),
        }
    }

    /// Opens the shop's first page: signed in, through an address from the
    /// daemon (a one-time code, as the service's own launcher signs in its
    /// shop); signed out otherwise. Waits for the daemon, and for it to say
    /// what the shop is: called again once it has.
    pub(super) fn sign_in_shop(&mut self, cx: &mut Context<'_, Cubby>) {
        if !self.shop_sign_in_pending
            || !matches!(self.store.read(cx).status(), crate::store::Status::Ready)
        {
            return;
        }
        let Some(web) = self.web.clone() else { return };
        let Some(source) = self.shop_source else {
            return;
        };
        let Some(shop) = shop(self, source, cx) else {
            return;
        };
        self.shop_sign_in_pending = false;
        let site = site(&shop);
        // Signed out since this browser last showed the shop: its sign-in
        // there goes first (`forget_shop_sign_in`).
        if let Some(file) = forget_file(source)
            && file.exists()
        {
            web.read(cx).send(ToWeb::ForgetCookies(shop.hosts.clone()));
            let _ = std::fs::remove_file(file);
        }
        // Signing in to the service: its sign-in page, here, wins over the
        // shop's own first page; called again once the daemon has said
        // where it is.
        if let Some(page) = self.store_sign_in_page(source) {
            match page {
                Some(url) => web.read(cx).send(ToWeb::Open { url, site }),
                None => self.shop_sign_in_pending = true,
            }
            return;
        }
        // This browser signed in as the account before: its cookies keep it
        // signed in (the service's own "remember me"), so it goes straight
        // to the shop, where it was, without the sign-in page's detour
        // (about a second).
        let account = self
            .store
            .read(cx)
            .account(source)
            .map(|account| account.id.clone());
        if account.is_some() && account == signed_in_as(source, shop.sign_in_hours) {
            let url = self
                .shop_last
                .take()
                .filter(|url| site.allows(url) && !url.is_empty())
                .unwrap_or_else(|| shop.home.clone());
            web.read(cx).send(ToWeb::Open { url, site });
            return;
        }
        self.shop_signing_in = account;
        let reply = self.store.update(cx, |store, cx| {
            store.request(cubby_proto::Request::WebSignIn(source), cx)
        });
        cx.spawn(async move |this, cx| {
            let (url, cookies) = match reply.await {
                Ok(cubby_proto::Response::WebSignIn(Some(sign_in))) => {
                    (sign_in.url, sign_in.cookies)
                }
                _ => {
                    // Not signed in by the service: the page landing on the
                    // shop doesn't mean this browser is (`note_shop_sign_in`).
                    let _ = this.update(cx, |cubby, _| cubby.shop_signing_in = None);
                    (shop.home.clone(), Vec::new())
                }
            };
            let _ = web.update(cx, |web, _| {
                // The service's cookies first, so the page opens signed in.
                if !cookies.is_empty() {
                    web.send(ToWeb::SetCookies(
                        cookies
                            .into_iter()
                            .map(|cookie| cubby_web::Cookie {
                                url: cookie.url,
                                name: cookie.name,
                                value: cookie.value,
                                secure: cookie.secure,
                            })
                            .collect(),
                    ));
                }
                web.send(ToWeb::Open { url, site })
            });
        })
        .detach();
    }

    /// `source` was signed out: so is its shop. The browser forgets its
    /// sign-in there the next time it shows the shop, or at once, reopening
    /// the shop's first page, if it's showing it now.
    pub(super) fn forget_shop_sign_in(&mut self, source: Source, cx: &mut Context<'_, Cubby>) {
        if let Some(file) = signed_in_file(source) {
            let _ = std::fs::remove_file(file);
        }
        if let Some(file) = forget_file(source) {
            let _ = std::fs::write(file, "");
        }
        if self.web.is_some() && self.shop_source == Some(source) {
            self.shop_signing_in = None;
            self.shop_sign_in_pending = true;
            self.sign_in_shop(cx);
        }
    }

    /// Once a sign-in through the service has landed on the shop, notes
    /// the account as this browser's, so it opens straight there next time.
    fn note_shop_sign_in(&mut self, web: &Entity<WebView>, cx: &mut Context<'_, Cubby>) {
        let (Some(account), Some(source)) = (self.shop_signing_in.clone(), self.shop_source) else {
            return;
        };
        let Some(shop) = shop(self, source, cx) else {
            return;
        };
        let page = &web.read(cx).page;
        if !page.loading && page.url.starts_with(&shop.home) {
            self.shop_signing_in = None;
            if let Some(file) = signed_in_file(source) {
                let _ = std::fs::write(file, account);
            }
        }
    }

    /// Signed in to `source` on its sign-in page in the shop: this browser
    /// is signed in as `account` too (Epic's own "remember me"), so it opens
    /// straight on the shop next time; and the shop goes on to its first
    /// page.
    pub(super) fn signed_in_in_shop(
        &mut self,
        source: Source,
        account: Option<String>,
        cx: &mut Context<'_, Cubby>,
    ) {
        if let (Some(account), Some(file)) = (account, signed_in_file(source)) {
            let _ = std::fs::write(file, account);
        }
        if self.shop_source != Some(source) {
            return;
        }
        if let (Some(web), Some(shop)) = (&self.web, shop(self, source, cx)) {
            let site = site(&shop);
            web.read(cx).send(ToWeb::Open {
                url: shop.home.clone(),
                site,
            });
        }
    }

    /// Stops signing in on the shop's page: the shop goes on as it would
    /// have, signed in through the service if it can be.
    pub(super) fn leave_shop_sign_in(&mut self, source: Source, cx: &mut Context<'_, Cubby>) {
        if self.web.is_some() && self.shop_source == Some(source) {
            self.shop_sign_in_pending = true;
            self.sign_in_shop(cx);
        }
    }

    /// The pointer came over a shop's place: its browser starts now, out of
    /// sight, so it's ready by the click (Chromium takes a fifth of a
    /// second to start, the page a few tenths more). Closed again a little
    /// later if the shop isn't opened.
    pub(super) fn ready_shop(&mut self, source: Source, cx: &mut Context<'_, Cubby>) {
        if self.web.is_some() || self.place.shop().is_some() {
            return;
        }
        self.open_shop(source, cx);
        self.hide_shop(cx);
    }

    /// The shop's page asked the service's launcher to install or play a
    /// game: the daemon says which, and Cubby does it. A game just claimed
    /// isn't in the library yet: the service is asked again, and it happens
    /// once the game arrives.
    pub(super) fn launcher_link(&mut self, url: &str, cx: &mut Context<'_, Cubby>) {
        let Some(source) = self.shop_source else {
            return;
        };
        let reply = self.store.update(cx, |store, cx| {
            store.request(
                cubby_proto::Request::ShopLink {
                    source,
                    url: url.to_owned(),
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            if let Ok(cubby_proto::Response::ShopLink(Some(action))) = reply.await {
                let _ = this.update(cx, |cubby, cx| {
                    cubby.launcher_pending = Some((action.game, action.play));
                    cubby.act_on_launcher(cx);
                });
            }
        })
        .detach();
    }

    /// Acts on a launcher link once its game is in the library: opens its
    /// page, and installs it (the install dialog) or plays it.
    pub(super) fn act_on_launcher(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some((id, play)) = self.launcher_pending.clone() else {
            return;
        };
        let Some(game) = self.store.read(cx).game(&id).cloned() else {
            if !self.launcher_refreshed {
                self.launcher_refreshed = true;
                self.store.update(cx, |store, cx| {
                    store.send(cubby_proto::Request::Refresh, cx)
                });
                let service = self
                    .store
                    .read(cx)
                    .service(id.source())
                    .map_or_else(|| "its service".to_owned(), |service| service.name.clone());
                self.show_notice(
                    format!("Adding it to your library from {service}…").into(),
                    cx,
                );
            }
            return;
        };
        self.launcher_pending = None;
        self.launcher_refreshed = false;
        self.open_game(id, cx);
        if game.install.installation().is_some() {
            if play {
                self.play(cx);
            }
        } else {
            self.open_install(&game, cx);
        }
    }

    /// The shop went out of view: its page stops drawing, and a little
    /// later its browser closes, giving back the few hundred megabytes
    /// Chromium holds. Back within that, it carries on as it was.
    pub(super) fn hide_shop(&mut self, cx: &mut Context<'_, Cubby>) {
        if let Some(web) = &self.web {
            web.read(cx).send(ToWeb::Visible(false));
            web.read(cx).send(ToWeb::Focus(false));
        }
        self.shop_closing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_AFTER).await;
            let _ = this.update(cx, |cubby, cx| {
                if cubby.place.shop().is_none() {
                    cubby.close_shop(cx);
                }
            });
        }));
    }

    /// Whether the shop's browser is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn shop_browser_open(&self) -> bool {
        self.web.is_some()
    }

    /// Closes the shop's browser, noting its page to open again there.
    fn close_shop(&mut self, cx: &mut Context<'_, Cubby>) {
        self.shop_closing = None;
        if let Some(web) = self.web.take() {
            let url = web.read(cx).page.url.clone();
            if !url.is_empty() {
                self.shop_last = Some(url);
            }
        }
        self.web_bar = Default::default();
        cx.notify();
    }

    /// Sends `message` to the shop's browser.
    pub(super) fn to_shop(&self, message: ToWeb, cx: &mut Context<'_, Cubby>) {
        if let Some(web) = &self.web {
            web.read(cx).send(message);
        }
    }
}

fn modifiers(modifiers: &Modifiers) -> cubby_web::Modifiers {
    cubby_web::Modifiers {
        shift: modifiers.shift,
        control: modifiers.control,
        alt: modifiers.alt,
        meta: modifiers.platform,
    }
}

fn button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

/// A key going down or up, as Chromium takes it: its codes
/// (`cubby_web::keys`), its place on the keyboard (`keycode`, as the
/// compositor sent it), and the text it types going down.
fn key(kind: KeyKind, keys: &skaera::Keystroke, keycode: Option<u32>) -> Key {
    let held = modifiers(&keys.modifiers);
    let codes = cubby_web::keys::codes(&keys.key);
    Key {
        kind,
        code: codes.windows,
        native: keycode.unwrap_or(codes.native),
        text: match kind {
            KeyKind::Down => cubby_web::keys::typed(&keys.key, keys.key_char.as_deref(), held),
            KeyKind::Up => String::new(),
        },
        modifiers: held,
    }
}

/// Draws one of the page's pictures in `bounds`, clipped to `clip`.
fn paint_drawn(
    drawn: Drawn,
    bounds: skaera::Bounds<skaera::Pixels>,
    clip: skaera::Bounds<skaera::Pixels>,
    window: &mut skaera::Window,
) {
    window.with_content_mask(Some(skaera::ContentMask::new(clip)), |window| match drawn {
        Drawn::Gpu(frame) => window.paint_dma_buf(bounds, frame),
        Drawn::Image(image) => {
            let _ = window.paint_image(bounds, Corners::default(), image, 0, false);
        }
    });
}

/// How long a shop's browser stays after the shop is left: going to
/// another place and back within it finds the shop as it was.
const CLOSE_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

/// Where the account this browser last signed in to `source`'s shop as is
/// kept, beside its cookies.
fn signed_in_file(source: Source) -> Option<std::path::PathBuf> {
    Some(crate::web::cache()?.join(format!("signed-in-{}", source.key())))
}

/// Marks that this browser is to forget its sign-in to `source`'s shop.
fn forget_file(source: Source) -> Option<std::path::PathBuf> {
    Some(crate::web::cache()?.join(format!("signed-out-{}", source.key())))
}

/// The account this browser signed in to `source`'s shop as, if it has and
/// the sign-in still lasts (`hours` since, for a shop whose sign-in runs
/// out).
fn signed_in_as(source: Source, hours: Option<u32>) -> Option<String> {
    let file = signed_in_file(source)?;
    if let Some(hours) = hours {
        let age = std::fs::metadata(&file)
            .ok()?
            .modified()
            .ok()?
            .elapsed()
            .ok()?;
        if age.as_secs() >= u64::from(hours) * 60 * 60 {
            return None;
        }
    }
    let text = std::fs::read_to_string(file).ok()?;
    Some(text.trim().to_owned()).filter(|id| !id.is_empty())
}

/// What the window knows of a service's shop.
fn shop(cubby: &Cubby, source: Source, cx: &Context<'_, Cubby>) -> Option<Shop> {
    cubby.store.read(cx).service(source)?.shop.clone()
}

/// The helper's rules for a shop's site.
fn site(shop: &Shop) -> Site {
    Site {
        hosts: shop.hosts.clone(),
        launcher_scheme: shop.launcher_scheme.clone(),
        hidden: shop.hidden.clone(),
        handed_off: shop.handed_off.clone(),
        bar_colour: Some(shop.page_colour),
        sign_in_answer: shop.sign_in_answer.clone(),
        sign_in_hosts: shop.sign_in_hosts.clone(),
    }
}

/// The product a shop page is for, from its address: the part after the
/// shop's product path (`/p/` in `…/en-US/p/fortnite`), whatever comes
/// before it.
fn product<'a>(url: &'a str, product_path: &str) -> Option<&'a str> {
    let path = url.split(['?', '#']).next()?;
    let (_, rest) = path.split_once(product_path)?;
    rest.split('/').next().filter(|name| !name.is_empty())
}

/// The game in the library a shop page is for: the source's game whose
/// own shop page names the same product.
fn owned<'a>(
    games: Vec<&'a cubby_core::Game>,
    source: Source,
    product_path: &str,
    url: &str,
) -> Option<&'a cubby_core::Game> {
    let wanted = product(url, product_path)?;
    games.into_iter().find(|game| {
        game.id.source() == source
            && game
                .store_page
                .as_deref()
                .and_then(|page| product(page, product_path))
                .is_some_and(|own| own == wanted)
    })
}

/// Over a page for a game the user owns (option BC): that it's in the
/// library, with Play (or Install) and its page in Cubby.
fn owned_bar(
    cubby: &Cubby,
    url: &str,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<AnyElement> {
    let source = cubby.shop_source?;
    let product_path = shop(cubby, source, cx)?.product_path?;
    let game = owned(cubby.store.read(cx).games(), source, &product_path, url)?.clone();
    let installed = game.install.installation().is_some();
    let (open_id, play_id) = (game.id.clone(), game.id.clone());
    // A banner floating over the page's foot (option BC), on the solid
    // surface: the site under it isn't blurred.
    let banner = Banner::new("store-owned", format!("{} is in your library", game.title))
        .icon("check")
        .narrow(cubby.phone())
        .palette(theme)
        .focus_ring(&cubby.ring)
        .primary_button(
            if installed { "Play" } else { "Install" },
            cx.listener(move |cubby, _, _, cx| {
                cubby.open_game(play_id.clone(), cx);
                cubby.play(cx);
            }),
        )
        .button(
            "Open its page",
            cx.listener(move |cubby, _, _, cx| cubby.open_game(open_id.clone(), cx)),
        );
    Some(
        div()
            .absolute()
            .bottom(px(12.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(div().occlude().w_full().max_w(px(720.)).child(banner))
            .into_any_element(),
    )
}

/// The shop's page: the service's site, filling the page beneath the
/// header.
pub(super) fn body(cubby: &Cubby, theme: &Theme, cx: &mut Context<'_, Cubby>) -> AnyElement {
    // Behind the page until it draws: the open shop's own colour.
    let page_colour = cubby
        .shop_source
        .and_then(|source| shop(cubby, source, cx))
        .map_or(0x101014, |shop| shop.page_colour);
    let Some(web) = cubby.web.clone() else {
        if crate::web::chromium().is_none() {
            return message(
                "The shop can’t open: Chromium is missing from Cubby’s Flatpak. Reinstall Cubby.",
                theme,
            );
        }
        return message("Opening the shop…", theme);
    };
    let (state, cursor) = {
        let view = web.read(cx);
        (view.state.clone(), view.cursor)
    };
    if let WebState::Failed(why) = state {
        return message(&format!("The shop can’t open: {why}."), theme);
    }
    // The page a sign-in ends on is raw text for Cubby to read: never shown.
    let answer = cubby
        .shop_source
        .and_then(|source| shop(cubby, source, cx))
        .and_then(|shop| shop.sign_in_answer);
    if cubby.shows_sign_in_answer(&web.read(cx).page.url, answer.as_deref()) {
        return message("Signing in…", theme);
    }
    // Where the page was drawn, for turning the pointer's place in the
    // window into the page's.
    let origin: Rc<Cell<skaera::Point<skaera::Pixels>>> = cubby.web_origin.clone();
    let at = {
        let origin = origin.clone();
        move |position: skaera::Point<skaera::Pixels>| {
            let at = position - origin.get();
            (f32::from(at.x) as i32, f32::from(at.y) as i32)
        }
    };
    let painter = web.clone();
    let focus = cubby.web_focus.clone();
    let glide = cubby.web_glide.clone();
    // nothing-custom: web-view, the page the browser engine drew, placed
    // and sized where it's laid out.
    let canvas = skaera::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            origin.set(bounds.origin);
            // The wheel's glide moves on with each frame.
            let (message, gliding) = {
                let mut glide = glide.borrow_mut();
                let message = glide.step().and_then(|step| glide.message(step));
                (message, glide.frame.is_some())
            };
            if let Some(message) = message {
                painter.read(cx).send(message);
            }
            if gliding {
                window.request_animation_frame();
            }
            let scale = window.scale_factor();
            let refresh = window.refresh_rate();
            let (drawn, popup, spent, (width, height)) = painter.update(cx, |view, _| {
                view.follow_refresh(refresh);
                view.resize(
                    f32::from(bounds.size.width) as u32,
                    f32::from(bounds.size.height) as u32,
                    scale,
                );
                let drawn = view.drawn();
                let popup = view.popup_drawn();
                (
                    drawn,
                    popup,
                    std::mem::take(&mut view.spent),
                    view.picture_size(),
                )
            });
            // The input method's text goes to the page while it has the
            // keyboard.
            window.handle_input(
                &focus,
                skaera::ElementInputHandler::new(bounds, painter.clone()),
                cx,
            );
            let own = skaera::Bounds::new(
                bounds.origin,
                skaera::size(px(width as f32 / scale), px(height as f32 / scale)),
            );
            // At the picture's own size, from the top left, clipped to the
            // view: while the window is being resized, the last frame isn't
            // stretched (squashing its corners) before Chromium draws the
            // new size. Drawn on the GPU, it's shown as it is, no copies.
            if let Some(drawn) = drawn {
                paint_drawn(drawn, own, bounds, window);
            }
            // A popup over the page (a `<select>`'s list), where Chromium
            // says, which Chromium off screen leaves to the window to draw.
            if let Some((at, drawn)) = popup {
                let place = skaera::Bounds::new(
                    bounds.origin + skaera::point(px(at.x as f32), px(at.y as f32)),
                    skaera::size(px(at.width as f32), px(at.height as f32)),
                );
                paint_drawn(drawn, place, bounds, window);
            }
            for old in spent {
                let _ = window.drop_image(old);
            }
        },
    )
    .size_full();
    let mouse =
        move |kind: MouseKind, at: (i32, i32), which: Button, clicks: usize, held: &Modifiers| {
            ToWeb::Mouse(Mouse {
                kind,
                x: at.0,
                y: at.1,
                button: which,
                clicks: clicks.min(3) as u8,
                modifiers: modifiers(held),
            })
        };
    let (down_at, up_at, move_at, leave_at, wheel_at) =
        (at.clone(), at.clone(), at.clone(), at.clone(), at);
    div()
        .id("store-web")
        .debug_selector(|| "store-web".into())
        .track_focus(&cubby.web_focus)
        .role(skaera::Role::WebView)
        .aria_label(format!("{} page", cubby.place.title(cubby.store.read(cx))))
        .size_full()
        .bg(skaera::rgb(page_colour))
        .cursor(match cursor {
            cubby_web::Cursor::Hand => CursorStyle::PointingHand,
            cubby_web::Cursor::Text => CursorStyle::IBeam,
            cubby_web::Cursor::Arrow => CursorStyle::Arrow,
        })
        .on_any_mouse_down(
            cx.listener(move |cubby, event: &skaera::MouseDownEvent, window, cx| {
                let Some(which) = button(event.button) else {
                    return;
                };
                window.focus(&cubby.web_focus);
                cubby.to_shop(ToWeb::Focus(true), cx);
                let message = mouse(
                    MouseKind::Down,
                    down_at(event.position),
                    which,
                    event.click_count,
                    &event.modifiers,
                );
                cubby.to_shop(message, cx);
            }),
        )
        .capture_any_mouse_up(
            cx.listener(move |cubby, event: &skaera::MouseUpEvent, _, cx| {
                let Some(which) = button(event.button) else {
                    return;
                };
                let message = mouse(
                    MouseKind::Up,
                    up_at(event.position),
                    which,
                    event.click_count,
                    &event.modifiers,
                );
                cubby.to_shop(message, cx);
            }),
        )
        .on_mouse_move(
            cx.listener(move |cubby, event: &skaera::MouseMoveEvent, _, cx| {
                let message = mouse(
                    MouseKind::Move,
                    move_at(event.position),
                    Button::Left,
                    0,
                    &event.modifiers,
                );
                cubby.to_shop(message, cx);
            }),
        )
        // The pointer gone from the page (off the view, or out of the
        // window): what it was over (a link) unlights.
        .on_hover(cx.listener(move |cubby, hovered: &bool, window, cx| {
            if !hovered {
                let message = mouse(
                    MouseKind::Leave,
                    leave_at(window.mouse_position()),
                    Button::Left,
                    0,
                    &window.modifiers(),
                );
                cubby.to_shop(message, cx);
            }
        }))
        .on_scroll_wheel(
            cx.listener(move |cubby, event: &skaera::ScrollWheelEvent, window, cx| {
                let at = wheel_at(event.position);
                let message = {
                    let mut glide = cubby.web_glide.borrow_mut();
                    glide.at = at;
                    match event.delta {
                        // A touchpad moves at once, and stops a glide.
                        ScrollDelta::Pixels(delta) => {
                            glide.rest = (0., 0.);
                            glide.frame = None;
                            glide.message((f32::from(delta.x), f32::from(delta.y)))
                        }
                        ScrollDelta::Lines(_) => {
                            let delta = event.delta.pixel_delta(window.line_height());
                            let now = glide.input((f32::from(delta.x), f32::from(delta.y)));
                            glide.message(now)
                        }
                    }
                };
                if let Some(message) = message {
                    cubby.to_shop(message, cx);
                }
                window.refresh();
            }),
        )
        .on_key_down(
            cx.listener(|cubby, event: &skaera::KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                let held = keys.modifiers;
                // Cubby's own: back and forward go on to the window, and Ctrl+L
                // to its header. The rest are the site's, Tab and Escape too.
                if held.alt
                    && !(held.control || held.shift || held.platform)
                    && matches!(keys.key.as_str(), "left" | "right")
                {
                    return;
                }
                if keys.key == "l" && held.control && !(held.alt || held.shift || held.platform) {
                    window.focus(&cubby.stops.get(HEADER, cx));
                    cx.stop_propagation();
                    return;
                }
                // Chromium off screen has no clipboard of the desktop's: copying
                // and cutting ask the page for its selection, and pasting
                // passes the desktop's text (text only) to the page.
                let message =
                    match cubby_web::keys::clipboard(&keys.key, modifiers(&keys.modifiers)) {
                        Some(Clipboard::Copy) => Some(ToWeb::Copy { cut: false }),
                        Some(Clipboard::Cut) => Some(ToWeb::Copy { cut: true }),
                        Some(Clipboard::Paste) => cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .and_then(|text| cubby_web::clipboard_text(&text))
                            .map(ToWeb::Paste),
                        None => Some(ToWeb::Key(key(KeyKind::Down, keys, event.keycode))),
                    };
                if let Some(message) = message {
                    cubby.to_shop(message, cx);
                }
                cx.stop_propagation();
            }),
        )
        .on_key_up(cx.listener(|cubby, event: &skaera::KeyUpEvent, _, cx| {
            cubby.to_shop(
                ToWeb::Key(key(KeyKind::Up, &event.keystroke, event.keycode)),
                cx,
            );
            cx.stop_propagation();
        }))
        .child(canvas)
        .children(owned_bar(cubby, &web.read(cx).page.url.clone(), theme, cx))
        // Cubby's own scrollbar over the page (Chromium's is hidden),
        // following what the page reports.
        .children(
            web.read(cx)
                .scrolled(f32::from(cubby.web_origin.get().y))
                .and_then(|scrolled| cubby.web_bar.overlay(scrolled, "shop-scrollbar", theme)),
        )
        .relative()
        .into_any_element()
}

fn message(text: &str, theme: &Theme) -> AnyElement {
    super::parts::spoken("shop-message", text.to_owned())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted)
        .font_weight(FontWeight::NORMAL)
        .child(text.to_owned())
        .into_any_element()
}

/// Where Ctrl+L goes from the page: Reload, always there in the header.
const HEADER: &str = "store-header";

/// Back, Forward and Reload for the store's header, and whether each can.
///
/// `collapsed`, the page's own Back (`Cubby::page_back`) goes back through
/// the store's pages first, so there's no second Back here.
pub(super) fn navigation(
    cubby: &Cubby,
    web: Option<&Entity<WebView>>,
    collapsed: bool,
    phone: bool,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let palette = super::parts::header_palette(phone, theme);
    let page = web.map(|web| web.read(cx).page.clone()).unwrap_or_default();
    let button = |id: &'static str,
                  icon: &'static str,
                  label: &'static str,
                  keys: Option<&'static str>,
                  can: bool| {
        let button = skaera::widgets::Button::new(id);
        if phone {
            button.in_pill()
        } else {
            button.flat()
        }
        .size(ButtonSize::Icon)
        .icon(icon)
        .label(label)
        .when_some(keys, skaera::widgets::Button::shortcut)
        .disabled(!can)
        .build(&palette)
        .debug_selector(move || id.into())
    };
    let header_stop = cubby.stops.get(HEADER, cx);
    let back = (!collapsed).then(|| {
        button(
            "store-back",
            "back",
            "Back",
            Some("alt-left"),
            page.can_back,
        )
        .when(page.can_back, |button| {
            button.on_click(cx.listener(|cubby, _, _, cx| cubby.to_shop(ToWeb::Back, cx)))
        })
    });
    let forward = button(
        "store-forward",
        "forward",
        "Forward",
        Some("alt-right"),
        page.can_forward,
    )
    .when(page.can_forward, |button| {
        button.on_click(cx.listener(|cubby, _, _, cx| cubby.to_shop(ToWeb::Forward, cx)))
    });
    let reload = button("store-reload", "refresh-cw", "Reload", None, true)
        .track_focus(&header_stop)
        .on_click(cx.listener(|cubby, _, _, cx| cubby.to_shop(ToWeb::Reload, cx)));
    let buttons = back
        .into_iter()
        .chain([forward, reload])
        .map(IntoElement::into_any_element);
    super::parts::side_by_side("store-buttons", phone, theme, buttons)
}

#[cfg(test)]
mod tests {
    use super::product;

    #[test]
    fn a_key_goes_to_the_page_from_where_the_keyboard_has_it() {
        use cubby_web::KeyKind;
        let a = skaera::Keystroke::parse("a").unwrap();
        // On a French keyboard, A is where a US keyboard has Q (keycode 24).
        let french = super::key(KeyKind::Down, &a, Some(24));
        assert_eq!((french.code, french.native), (b'A'.into(), 24));
        // With no keycode (an input method's), the US keyboard's place.
        assert_eq!(super::key(KeyKind::Up, &a, None).native, 38);
    }

    #[test]
    fn a_notch_glides_its_whole_distance_in_whole_pixels() {
        let mut glide = super::WebGlide::default();
        let mut sent = 0;
        let mut add = |message: Option<cubby_web::ToWeb>| {
            if let Some(cubby_web::ToWeb::Wheel { dy, .. }) = message {
                sent += dy;
            }
        };
        let now = glide.input((0., -60.));
        assert!(now.1.abs() < 60., "only part moves at once");
        add(glide.message(now));
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            match glide.step() {
                Some(step) => add(glide.message(step)),
                None => break,
            }
        }
        assert_eq!(sent, -60);
    }

    #[test]
    fn a_shop_address_names_its_product() {
        let product = |url| product(url, "/p/");
        assert_eq!(
            product("https://store.epicgames.com/en-US/p/fortnite"),
            Some("fortnite")
        );
        assert_eq!(
            product("https://store.epicgames.com/p/rocket-league?lang=en"),
            Some("rocket-league")
        );
        assert_eq!(product("https://store.epicgames.com/en-US/"), None);
        assert_eq!(product("https://store.epicgames.com/en-US/browse"), None);
        assert_eq!(product("https://store.epicgames.com/en-US/p/"), None);
    }
}
