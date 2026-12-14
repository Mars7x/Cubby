//! Signing in: the page to open, the code to find, and the session it buys.

use crate::Error;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The Epic Games Launcher's public client identifier.
pub(crate) const CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
/// `CLIENT_ID` and the launcher's public secret, as an HTTP Basic credential.
pub(crate) const CLIENT_AUTH: &str = "basic MzRhMDJjZjhmNDQxNGUyOWIxNTkyMTg3NmRhMzZmOWE6ZGFhZmJjY2M3Mzc3NDUwMzlkZmZlNTNkOTRmYzc2Y2Y=";

/// A session is refreshed this long before its access token runs out.
const REFRESH_MARGIN: u64 = 10 * 60;

/// The page the sign-in ends on, a JSON answer holding the
/// `authorizationCode` ([`sign_in_url`]'s redirect, before its query).
pub const SIGN_IN_ANSWER: &str = "https://www.epicgames.com/id/api/redirect";

/// The other sites Epic's sign-in page signs in through ("Sign in with
/// Google", Apple, Xbox, PlayStation, Nintendo, Steam, Facebook): they open
/// in the store's browser too, so such a sign-in comes back to Epic there.
pub const SIGN_IN_HOSTS: [&str; 9] = [
    "accounts.google.com",
    "appleid.apple.com",
    "login.live.com",
    "login.microsoftonline.com",
    "facebook.com",
    "account.sony.com",
    "sonyentertainmentnetwork.com",
    "accounts.nintendo.com",
    "steamcommunity.com",
];

/// The page that signs the user in, in the store's browser (decision
/// 0017). It ends on [`SIGN_IN_ANSWER`], whose text the store reads.
pub fn sign_in_url() -> String {
    format!(
        "https://www.epicgames.com/id/login?redirectUrl=\
         https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D{CLIENT_ID}\
         %26responseType%3Dcode"
    )
}

/// The authorisation code in what the user pasted: the code alone, the
/// whole JSON page Epic ends on, or any text holding its
/// `"authorizationCode":"…"`. `None` if there's none there.
pub fn authorization_code(pasted: &str) -> Option<String> {
    let text = pasted.trim();
    if let Some(at) = text.find("\"authorizationCode\"") {
        let rest = text[at + "\"authorizationCode\"".len()..].trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        let rest = rest.strip_prefix('"')?;
        let code = &rest[..rest.find('"')?];
        return is_code(code).then(|| code.to_owned());
    }
    let code = text.trim_matches('"');
    is_code(code).then(|| code.to_owned())
}

/// Epic's codes are 32 hexadecimal digits.
fn is_code(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A signed-in account's tokens, kept by the service between runs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Epic's identifier for the account.
    pub account_id: String,
    /// The name the account shows.
    pub display_name: String,
    /// Sent with every request.
    pub access_token: String,
    /// When `access_token` stops working, in Unix seconds.
    pub access_expires: u64,
    /// Buys a new access token.
    pub refresh_token: String,
    /// When `refresh_token` stops working, in Unix seconds; after that, the
    /// user signs in again.
    pub refresh_expires: u64,
}

impl Session {
    /// Whether the access token runs out within ten minutes of `now`.
    pub fn needs_refresh(&self, now: u64) -> bool {
        now + REFRESH_MARGIN >= self.access_expires
    }

    /// Whether the refresh token still works at `now`.
    pub fn can_refresh(&self, now: u64) -> bool {
        now < self.refresh_expires
    }
}

/// The tokens are left out, so a session never lands in a log.
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("account_id", &self.account_id)
            .field("display_name", &self.display_name)
            .field("access_expires", &self.access_expires)
            .field("refresh_expires", &self.refresh_expires)
            .finish_non_exhaustive()
    }
}

/// Epic's answer to a token request.
#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    expires_in: u64,
    refresh_token: String,
    refresh_expires: u64,
    account_id: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

/// The session in a token reply received at `now`.
pub(crate) fn session_from(reply: &str, now: u64) -> Result<Session, Error> {
    let reply: TokenReply = serde_json::from_str(reply)
        .map_err(|err| Error::Unexpected(format!("Epic's sign-in reply: {err}")))?;
    Ok(Session {
        display_name: reply
            .display_name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Epic account".to_owned()),
        account_id: reply.account_id,
        access_token: reply.access_token,
        access_expires: now + reply.expires_in,
        refresh_token: reply.refresh_token,
        refresh_expires: now + reply.refresh_expires,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "0123456789abcdef0123456789ABCDEF";

    #[test]
    fn finds_the_code_in_what_was_pasted() {
        assert_eq!(authorization_code(CODE).as_deref(), Some(CODE));
        assert_eq!(
            authorization_code(&format!("  \"{CODE}\"\n")).as_deref(),
            Some(CODE)
        );
        let page = format!(
            r#"{{"warning":"Do not share this code with any 3rd party service.","redirectUrl":"https://localhost/launcher/authorized?code={CODE}","authorizationCode":"{CODE}","exchangeCode":null,"sid":null}}"#
        );
        assert_eq!(authorization_code(&page).as_deref(), Some(CODE));
        let partial = format!(r#""authorizationCode": "{CODE}","#);
        assert_eq!(authorization_code(&partial).as_deref(), Some(CODE));
    }

    #[test]
    fn refuses_what_isnt_a_code() {
        assert_eq!(authorization_code(""), None);
        assert_eq!(authorization_code("hello"), None);
        assert_eq!(authorization_code(&CODE[1..]), None);
        assert_eq!(authorization_code(r#"{"authorizationCode":null}"#), None);
    }

    #[test]
    fn the_sign_in_page_asks_for_a_code_for_the_launcher() {
        let url = sign_in_url();
        assert!(url.starts_with("https://www.epicgames.com/id/login?redirectUrl="));
        assert!(url.contains(CLIENT_ID));
        assert!(url.ends_with("responseType%3Dcode"));
    }

    #[test]
    fn a_token_reply_becomes_a_session() {
        let reply = r#"{"access_token":"a","expires_in":7200,"expires_at":"2026-11-29T12:00:00.000Z","token_type":"bearer","refresh_token":"r","refresh_expires":28800,"refresh_expires_at":"2026-11-29T18:00:00.000Z","account_id":"id","client_id":"c","internal_client":true,"client_service":"launcher","displayName":"Skipper","app":"launcher","in_app_id":"id"}"#;
        let session = session_from(reply, 1000).unwrap();
        assert_eq!(session.display_name, "Skipper");
        assert_eq!(session.access_expires, 8200);
        assert_eq!(session.refresh_expires, 29800);
        assert!(!session.needs_refresh(1000));
        assert!(session.needs_refresh(8200 - 599));
        assert!(session.can_refresh(29799));
        assert!(!session.can_refresh(29800));
        // Its tokens stay out of debug output.
        let shown = format!("{session:?}");
        assert!(!shown.contains("access_token") && !shown.contains("\"r\""));
    }
}
