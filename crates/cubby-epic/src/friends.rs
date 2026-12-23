//! Friends: the account's friends and requests, their names, when each was
//! last online, and their profiles.
//!
//! The friends service lists accounts by identifier; names come from the
//! account service, a hundred at a time, and last-online times from the
//! presence service. Epic gives no live status without its chat
//! connection. A profile (picture, name, achievements in each game) comes
//! from the store site's GraphQL, as Epic's own profile pages do; a
//! private one is refused, which [`ProfileReply::Private`] says.

use serde::Deserialize;
use std::collections::HashMap;

/// The friends service.
pub(crate) const FRIENDS: &str = "https://friends-public-service-prod.ol.epicgames.com";
/// The presence service.
pub(crate) const PRESENCE: &str = "https://presence-public-service-prod.ol.epicgames.com";

/// A profile: picture, name, privacy, and the achievements in each game.
pub(crate) const PROFILE_QUERY: &str = "query playerProfile($epicAccountId: String!, $locale: String!) { PlayerProfile { playerProfile(epicAccountId: $epicAccountId) { epicAccountId displayName avatar { large } achievementsSummaries { ... on PlayerAchievementResponseSuccess { data { sandboxId totalUnlocked totalXP product(locale: $locale) { name } productAchievements(locale: $locale) { totalAchievements } } } ... on ServiceError { status message } } } } }";

/// Someone the account is friends with, or has a request with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friendship {
    /// Their account.
    pub account_id: String,
    /// When the friendship or request began, Unix seconds.
    pub since: Option<u64>,
    /// How many friends the two share.
    pub mutual: u32,
    /// The name the account gave them, if any.
    pub alias: String,
}

/// The account's friends and requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FriendsSummary {
    /// Friends.
    pub friends: Vec<Friendship>,
    /// Requests to the account.
    pub incoming: Vec<Friendship>,
    /// Requests the account sent.
    pub outgoing: Vec<Friendship>,
}

/// A friend's profile, as far as they let others see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileReply {
    /// Readable.
    Readable(Profile),
    /// They keep it private.
    Private,
}

/// What a readable profile shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Their name.
    pub name: String,
    /// Their picture's address.
    pub picture: Option<String>,
    /// Their achievements in each game they have any in.
    pub games: Vec<GameProgress>,
}

/// Achievements in one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameProgress {
    /// The game's namespace.
    pub namespace: String,
    /// Its name.
    pub title: String,
    /// How many they've unlocked.
    pub unlocked: u32,
    /// How many it has.
    pub total: u32,
    /// The XP they've earned in it.
    pub xp: u32,
}

#[derive(Deserialize)]
struct SummaryReply {
    #[serde(default)]
    friends: Vec<Entry>,
    #[serde(default)]
    incoming: Vec<Entry>,
    #[serde(default)]
    outgoing: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "accountId")]
    account_id: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    mutual: u32,
    #[serde(default)]
    alias: String,
}

impl From<Entry> for Friendship {
    fn from(entry: Entry) -> Friendship {
        Friendship {
            since: crate::achievements::iso_seconds(&entry.created),
            account_id: entry.account_id,
            mutual: entry.mutual,
            alias: entry.alias,
        }
    }
}

/// Reads the friends service's summary.
pub fn parse_summary(json: &str) -> Result<FriendsSummary, String> {
    let reply: SummaryReply =
        serde_json::from_str(json).map_err(|err| format!("the friends summary: {err}"))?;
    let list = |entries: Vec<Entry>| entries.into_iter().map(Friendship::from).collect();
    Ok(FriendsSummary {
        friends: list(reply.friends),
        incoming: list(reply.incoming),
        outgoing: list(reply.outgoing),
    })
}

#[derive(Deserialize)]
struct Account {
    id: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
    /// Console accounts linked to it (`xbl`, `psn`), which may have the
    /// only name an account has.
    #[serde(rename = "externalAuths", default)]
    external: HashMap<String, External>,
}

#[derive(Deserialize)]
struct External {
    #[serde(rename = "externalDisplayName", default)]
    display_name: String,
}

impl Account {
    /// Its Epic name, else a linked console account's.
    fn name(&self) -> Option<String> {
        if !self.display_name.is_empty() {
            return Some(self.display_name.clone());
        }
        let mut linked: Vec<(&String, &External)> = self.external.iter().collect();
        linked.sort_by_key(|(kind, _)| *kind);
        linked
            .into_iter()
            .map(|(_, external)| external.display_name.trim())
            .find(|name| !name.is_empty())
            .map(str::to_owned)
    }
}

/// Reads the account service's answer: each account's display name, or
/// for an account without one (made on a console), its console name.
pub fn parse_names(json: &str) -> Result<HashMap<String, String>, String> {
    let accounts: Vec<Account> =
        serde_json::from_str(json).map_err(|err| format!("the account names: {err}"))?;
    Ok(accounts
        .into_iter()
        .filter_map(|account| Some((account.id.clone(), account.name()?)))
        .collect())
}

/// Reads one account's identifier from a lookup by display name.
pub fn parse_account_id(json: &str) -> Result<String, String> {
    let account: Account =
        serde_json::from_str(json).map_err(|err| format!("the account: {err}"))?;
    Ok(account.id)
}

#[derive(Deserialize)]
struct LastOnline {
    last_online: String,
}

/// Reads the presence service's last-online times, Unix seconds by
/// account.
pub fn parse_last_online(json: &str) -> Result<HashMap<String, u64>, String> {
    let reply: HashMap<String, Vec<LastOnline>> =
        serde_json::from_str(json).map_err(|err| format!("the last-online times: {err}"))?;
    Ok(reply
        .into_iter()
        .filter_map(|(account, times)| {
            let newest = times
                .iter()
                .filter_map(|time| crate::achievements::iso_seconds(&time.last_online))
                .max()?;
            Some((account, newest))
        })
        .collect())
}

/// Reads a profile: `Private` when Epic refuses it (a 403 inside the
/// GraphQL answer).
pub fn parse_profile(json: &str) -> Result<ProfileReply, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|err| format!("the profile: {err}"))?;
    let profile = &value["data"]["PlayerProfile"]["playerProfile"];
    if profile.is_null() {
        let refused = value["errors"].as_array().is_some_and(|errors| {
            errors.iter().any(|error| {
                error["status"].as_u64() == Some(403)
                    || error["message"]
                        .as_str()
                        .is_some_and(|message| message.contains("403"))
            })
        });
        return if refused {
            Ok(ProfileReply::Private)
        } else {
            Err("Epic sent no profile".into())
        };
    }
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let number =
        |value: &serde_json::Value| u32::try_from(value.as_u64().unwrap_or(0)).unwrap_or(0);
    let games = profile["achievementsSummaries"]["data"]
        .as_array()
        .map(|games| {
            games
                .iter()
                .filter_map(|game| {
                    let title = text(&game["product"]["name"]);
                    (!title.is_empty()).then(|| GameProgress {
                        namespace: text(&game["sandboxId"]),
                        title,
                        unlocked: number(&game["totalUnlocked"]),
                        total: number(&game["productAchievements"]["totalAchievements"]),
                        xp: number(&game["totalXP"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let picture = profile["avatar"]["large"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(str::to_owned);
    Ok(ProfileReply::Readable(Profile {
        name: text(&profile["displayName"]),
        picture,
        games,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_lists_friends_and_requests() {
        let json = r#"{"friends":[{"accountId":"a","groups":[],"mutual":2,"alias":"","note":"","favorite":false,"created":"2021-06-04T10:00:00.000Z"}],
            "incoming":[{"accountId":"b","mutual":0,"favorite":false,"created":"2026-11-28T09:00:00.000Z"}],
            "outgoing":[],"suggested":[],"blocklist":[],"settings":{"acceptInvites":"public"}}"#;
        let summary = parse_summary(json).unwrap();
        assert_eq!(summary.friends.len(), 1);
        assert_eq!(summary.friends[0].mutual, 2);
        assert_eq!(summary.friends[0].since, Some(1_622_800_800));
        assert_eq!(summary.incoming[0].account_id, "b");
        assert!(summary.outgoing.is_empty());
    }

    #[test]
    fn names_and_last_online_times_read() {
        let names = parse_names(
            r#"[{"id":"a","displayName":"Wren","externalAuths":{}},{"id":"b","displayName":""}]"#,
        )
        .unwrap();
        assert_eq!(names.get("a").map(String::as_str), Some("Wren"));
        assert!(
            !names.contains_key("b"),
            "an account without a name is left out"
        );
        let times =
            parse_last_online(r#"{"a":[{"last_online":"2026-11-29T10:00:00.000Z"}],"b":[]}"#)
                .unwrap();
        assert_eq!(times.get("a"), Some(&1_795_946_400));
        assert!(!times.contains_key("b"));
        assert_eq!(
            parse_account_id(r#"{"id":"c","displayName":"Fen"}"#).unwrap(),
            "c"
        );
    }

    #[test]
    fn a_profile_reads_or_is_private() {
        let readable = r#"{"data":{"PlayerProfile":{"playerProfile":{"epicAccountId":"a","displayName":"Wren","avatar":{"large":"https://x/icon.png"},
            "achievementsSummaries":{"data":[{"sandboxId":"ns","totalUnlocked":31,"totalXP":1200,"product":{"name":"Hollow Meridian"},"productAchievements":{"totalAchievements":50}},
            {"sandboxId":"gone","totalUnlocked":1,"totalXP":5,"product":null,"productAchievements":null}]}}}}}"#;
        let ProfileReply::Readable(profile) = parse_profile(readable).unwrap() else {
            panic!("readable");
        };
        assert_eq!(profile.name, "Wren");
        assert_eq!(profile.picture.as_deref(), Some("https://x/icon.png"));
        assert_eq!(
            profile.games,
            vec![GameProgress {
                namespace: "ns".into(),
                title: "Hollow Meridian".into(),
                unlocked: 31,
                total: 50,
                xp: 1200,
            }]
        );
        let private = r#"{"errors":[{"message":"ProfileQuery/playerProfile: Request failed with status code 403","status":403}],"data":{"PlayerProfile":{"playerProfile":null}}}"#;
        assert_eq!(parse_profile(private).unwrap(), ProfileReply::Private);
        assert!(parse_profile(r#"{"data":{"PlayerProfile":{"playerProfile":null}}}"#).is_err());
    }
}
