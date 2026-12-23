//! What the daemon says about each game service (decision 0018), so a
//! client shows a service without knowing it: its name and badge, what its
//! games can do, its shop, and its people.

use cubby_core::{GameId, Source};
use serde::{Deserialize, Serialize};

/// A game service the daemon has: Epic, Steam. Imported games belong
/// to none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceInfo {
    /// Its games' source.
    pub source: Source,
    /// What to call it: "Epic Games".
    pub name: String,
    /// The short mark on its games' covers: "EPIC".
    pub badge: String,
    /// The icon that stands for it, by name in the window's icon set.
    pub icon: String,
    /// What its games and account can do.
    pub features: Features,
    /// Its shop, shown as its own web site, if it has one.
    pub shop: Option<Shop>,
    /// How its account is signed in to.
    pub sign_in: SignInWay,
    /// What adding a friend asks for, as the field's placeholder, short
    /// enough for its narrow field: "Name", "Friend code".
    pub add_friend_by: String,
}

/// How a service's account is signed in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignInWay {
    /// On the service's page, in its shop's browser, which ends on a page
    /// holding a code ([`crate::Request::SignInUrl`], then
    /// [`crate::Request::SignIn`] with that page's text; [`Shop::sign_in_answer`]).
    BrowserCode,
    /// With the account's name and password, or a QR code its phone app
    /// scans, in the window ([`crate::Request::BeginSignIn`]); progress
    /// comes as [`crate::Event::SignIn`].
    PasswordOrQr,
}

/// What a service's games and account can do. A client offers only these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Features {
    /// Cubby installs its games (downloads them from the service).
    pub install: bool,
    /// Its games' files can be checked against the service's.
    pub verify: bool,
    /// Its games can be uninstalled by Cubby (they were installed by it).
    pub uninstall: bool,
    /// Its games have add-ons: optional parts and DLC.
    pub add_ons: bool,
    /// It keeps its games' saves in the cloud.
    pub cloud_saves: bool,
    /// Its games have achievements.
    pub achievements: bool,
    /// Its account has friends, profiles and a status.
    pub friends: bool,
    /// Its friends can be messaged.
    pub chat: bool,
}

/// A service's shop: its own web site, kept to the service's hosts, trimmed
/// of what the window already shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shop {
    /// What to call it: "Epic Games Store".
    pub name: String,
    /// Its front page.
    pub home: String,
    /// The hosts that open in it; links to any other open in the user's
    /// browser. A host here covers its subdomains.
    pub hosts: Vec<String>,
    /// The URL scheme its pages ask the service's own launcher by
    /// (`com.epicgames.launcher:`): Cubby answers those itself
    /// ([`crate::Request::ShopLink`]).
    pub launcher_scheme: Option<String>,
    /// CSS selectors for parts of its pages to hide (its own header and
    /// footer: Cubby's are there).
    pub hidden: Vec<String>,
    /// A script run on a page after Cubby took over one of its launcher
    /// links, so the page doesn't wait for a launcher that never comes.
    pub handed_off: Option<String>,
    /// How a product page's address names it: the path part before the
    /// product's own name (`/p/`), to tell which game a page is about.
    pub product_path: Option<String>,
    /// Its pages' own background, as `0xRRGGBB`: the window's header takes
    /// it while the shop shows.
    pub page_colour: u32,
    /// The window's sidebar's colour beside the shop (`0xRRGGBB`), where
    /// the site has one to give it; a lighter shade of `page_colour` if not.
    pub sidebar_colour: Option<u32>,
    /// How long the browser's sign-in lasts, in hours, before the window
    /// asks for a fresh one ([`crate::Request::WebSignIn`]); `None` if it
    /// lasts (the shop's own "remember me").
    pub sign_in_hours: Option<u32>,
    /// For a service signed in to on its own site ([`SignInWay::BrowserCode`]):
    /// the address its sign-in ends on. Signing in opens the sign-in page in
    /// the shop, and the page found here, read, goes back as
    /// [`crate::Request::SignIn`]'s code.
    pub sign_in_answer: Option<String>,
    /// Other sites that sign-in goes through (a "Sign in with Google"):
    /// they open in the shop too, rather than in the user's browser.
    #[serde(default)]
    pub sign_in_hosts: Vec<String>,
}

/// How to open a service's shop signed in: cookies to keep, then an
/// address to open (Epic's is a one-time sign-in link, Steam's needs its
/// session cookie).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopSignIn {
    /// The address to open.
    pub url: String,
    /// Cookies to keep first.
    pub cookies: Vec<ShopCookie>,
}

/// A cookie a shop's sign-in needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopCookie {
    /// The site it's for (`https://store.steampowered.com`).
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: String,
    /// Sent over HTTPS only, and hidden from the page's scripts.
    pub secure: bool,
}

/// Someone's account on a service: a friend, or the user.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Person {
    /// The service.
    pub source: Source,
    /// Their account, by the service's identifier.
    pub id: String,
}

/// What a shop's launcher link asks of Cubby.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopAction {
    /// The game it's about.
    pub game: GameId,
    /// Start it (else install it).
    pub play: bool,
}
