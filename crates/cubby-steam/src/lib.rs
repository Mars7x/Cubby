//! Steam's network protocol, as Cubby uses it (decision 0021): a session
//! with Steam's servers ([`cm`]), signing in to the account ([`auth`]),
//! signing on with it ([`session`]), the account's games with their
//! store details and pictures ([`library`]), and the Steam client on this
//! computer with the games it has installed ([`local`]).
//!
//! It's Cubby's own client, written from Valve's published protobuf
//! definitions and the behaviour documented by SteamKit2 and
//! node-steam-user. It never replaces the Steam client: games that need
//! Steam's API run beside a real client (decision 0023).
//!
//! Every call blocks; the daemon runs them on its own threads.

pub mod achievements;
pub mod arm_client;
pub mod auth;
pub mod chat;
pub mod cloud;
pub mod cm;
pub mod content;
pub mod depot;
pub mod friends;
mod http;
pub mod kv;
pub mod library;
pub mod licenses;
pub mod local;
pub mod pics;
mod proto;
pub mod runtime;
pub mod session;
pub mod shaders;
pub mod workshop;

pub use auth::{Confirmation, Pending, Tokens};
pub use cm::Connection;
pub use library::{OwnedGame, StoreDetails};
pub use local::{LocalGame, LocalSteam};
pub use session::Session;

/// What went wrong talking to Steam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Steam couldn't be reached, or the connection dropped.
    Network(String),
    /// Steam said no: its result code (`EResult`) and what it said.
    Refused {
        /// The `EResult`; 0 if from a web server.
        result: i32,
        /// Steam's own words, if any.
        message: String,
    },
    /// The saved sign-in no longer works: the user must sign in again.
    SignedOut(String),
    /// Steam sent something Cubby couldn't read.
    Protocol(String),
}

/// The result of talking to Steam.
pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(why) => write!(f, "couldn't reach Steam: {why}"),
            Error::Refused { result, message } => match (describe(*result), message.is_empty()) {
                (Some(text), _) => f.write_str(text),
                (None, false) => write!(f, "Steam refused: {message}"),
                (None, true) => write!(f, "Steam refused (result {result})"),
            },
            Error::SignedOut(why) => write!(f, "signed out of Steam: {why}"),
            Error::Protocol(why) => write!(f, "Steam sent something unexpected: {why}"),
        }
    }
}

impl std::error::Error for Error {}

/// What Steam's common results mean, said for the user (`EResult`).
fn describe(result: i32) -> Option<&'static str> {
    Some(match result {
        5 => "That account name or password is wrong",
        // Too many tries: Steam blocks the address for a while.
        84 | 87 => "Steam has had too many sign-in attempts from here. Wait a while and try again",
        65 | 88 => "That code is wrong, or has expired",
        9 => "That sign-in expired. Start again",
        27 => "That sign-in was cancelled",
        _ => return None,
    })
}
