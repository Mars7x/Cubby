//! The Epic Games Store's web API, as Skiff uses it: signing in, keeping the
//! session's tokens fresh, the games an account owns, their artwork, and
//! their cloud saves.
//!
//! Signing in happens in the user's browser (docs/decisions/0006): Epic's
//! page ([`sign_in_url`]) ends on a small JSON page holding an authorisation
//! code, which [`authorization_code`] finds in whatever the user pasted, and
//! [`Client::sign_in`] exchanges for a [`Session`].
//!
//! Skiff signs in as Epic's own launcher, with its public client identifier,
//! as every third-party Epic client does (legendary, Heroic): Epic offers no
//! registration for others.
//!
//! The parsing is separate from the requests, and tested with Epic's replies
//! as plain text; [`Client`] does the HTTPS.

mod achievements;
mod auth;
mod catalog;
mod client;
mod friends;
mod manifest;
mod saves;
mod selective;

pub use achievements::{AchievementInfo, Unlocked, parse_profile_progress, product_id_from};
pub use auth::{SIGN_IN_ANSWER, SIGN_IN_HOSTS, Session, authorization_code, sign_in_url};
pub use catalog::{Details, Images, LibraryItem};
pub use client::{Build, Client, Error};
pub use friends::{
    FriendsSummary, Friendship, GameProgress, Profile, ProfileReply, parse_account_id,
    parse_last_online, parse_names, parse_profile, parse_summary,
};
pub use manifest::{Chunk, File, FormatError, Manifest, Part, decode_chunk};
pub use saves::{CloudFiles, CloudSave, pack, save_name};
pub use selective::{OptionalPart, chosen_tags, is_included, parse_selective};
