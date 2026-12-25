//! Friends, their status and games, and the account's own status, over the
//! session's CM connection.
//!
//! - **The list:** Steam sends it after signing on (`ClientFriendsList`),
//!   then each change to it. Each entry is a relationship: a friend, a
//!   request either way, someone blocked.
//! - **Who they are:** names, avatars, status and the game they're in come
//!   as `ClientPersonaState`, asked for with `ClientRequestFriendData` and
//!   then sent as they change.
//! - **The account's own status:** set with `ClientChangeStatus`. Until it
//!   is, the session shows as offline.
//!
//! These are messages nobody waits for: the daemon reads them from
//! [`crate::Connection::next_event`] and hands each to [`read_event`].

use crate::cm::Packet;
use crate::proto::{self, emsg};
use crate::session::Session;
use crate::{Error, Result};

/// What someone is to the account (`EFriendRelationship`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relationship {
    /// Nothing: removed.
    None,
    /// Blocked.
    Blocked,
    /// They asked to be friends.
    RequestReceived,
    /// A friend.
    Friend,
    /// The account asked them.
    RequestSent,
    /// Ignored, or another state Cubby doesn't show.
    Other,
}

impl Relationship {
    fn of(code: u32) -> Relationship {
        match code {
            0 => Relationship::None,
            1 => Relationship::Blocked,
            2 => Relationship::RequestReceived,
            3 => Relationship::Friend,
            4 => Relationship::RequestSent,
            _ => Relationship::Other,
        }
    }
}

/// A status (`EPersonaState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonaState {
    /// Offline, or hidden.
    Offline,
    /// Online.
    Online,
    /// Busy: do not disturb.
    Busy,
    /// Away, or snoozing.
    Away,
    /// Shown as offline to others, though signed on (the account's own).
    Invisible,
}

impl PersonaState {
    fn of(code: u32) -> PersonaState {
        match code {
            1 | 5 | 6 => PersonaState::Online,
            2 => PersonaState::Busy,
            3 | 4 => PersonaState::Away,
            7 => PersonaState::Invisible,
            _ => PersonaState::Offline,
        }
    }

    fn code(self) -> u32 {
        match self {
            PersonaState::Offline => 0,
            PersonaState::Online => 1,
            PersonaState::Busy => 2,
            PersonaState::Away => 3,
            PersonaState::Invisible => 7,
        }
    }
}

/// What Steam said of someone: only what it sent this time is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Persona {
    /// Their SteamID64.
    pub steamid: u64,
    /// Their status, if sent.
    pub state: Option<PersonaState>,
    /// Their public name, if sent.
    pub name: Option<String>,
    /// Their avatar (full size), if sent; `Some(None)` for the default one.
    pub avatar_url: Option<Option<String>>,
    /// The game they're in, by app id, if sent (0: none).
    pub game_appid: Option<u32>,
    /// The game's name, for a game not on Steam ("Non-Steam game").
    pub game_name: Option<String>,
    /// When they last went offline, in Unix seconds, if sent.
    pub last_logoff: Option<u32>,
    /// What their game says they're doing (its rich presence: keys such
    /// as `steam_display`, `status`, `connect`), if sent; empty when they
    /// say nothing.
    pub rich: Option<Vec<(String, String)>>,
}

/// A message about friends, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The friends list, whole or (`incremental`) as changed.
    List {
        /// Only changes.
        incremental: bool,
        /// Each person and what they now are to the account.
        entries: Vec<(u64, Relationship)>,
    },
    /// Who some people are, as changed.
    Personas(Vec<Persona>),
    /// The names the account gave people (nicknames): all of them, or
    /// (`incremental`) as changed; an empty name is one taken away.
    Nicknames {
        /// Only changes.
        incremental: bool,
        /// Each person and the name given them.
        names: Vec<(u64, String)>,
    },
}

/// What details to ask for (`EClientPersonaStateFlag`): status, name,
/// presence (avatar, game), last seen, the game's extra info.
const DETAILS: u32 = 1 | 2 | 16 | 64 | 512 | RICH_PRESENCE;

/// The flag for what games say a player is doing.
const RICH_PRESENCE: u32 = 4096;

/// A message about friends, if `packet` is one.
pub fn read_event(packet: &Packet) -> Option<Event> {
    match packet.emsg {
        emsg::CLIENT_FRIENDS_LIST => {
            let list: proto::FriendsList = packet.read().ok()?;
            Some(Event::List {
                incremental: list.bincremental.unwrap_or(false),
                entries: list
                    .friends
                    .into_iter()
                    .filter_map(|friend| {
                        let id = friend.ulfriendid?;
                        // Only people (individual accounts), not groups.
                        (id >> 52 & 0xf == 1).then(|| {
                            (
                                id,
                                Relationship::of(friend.efriendrelationship.unwrap_or(0)),
                            )
                        })
                    })
                    .collect(),
            })
        }
        emsg::CLIENT_PLAYER_NICKNAME_LIST => {
            let list: proto::PlayerNicknameList = packet.read().ok()?;
            let removal = list.removal.unwrap_or(false);
            Some(Event::Nicknames {
                incremental: list.incremental.unwrap_or(false) || removal,
                names: list
                    .nicknames
                    .into_iter()
                    .filter_map(|name| {
                        let steamid = name.steamid?;
                        let nickname = if removal {
                            String::new()
                        } else {
                            name.nickname.unwrap_or_default()
                        };
                        Some((steamid, nickname))
                    })
                    .collect(),
            })
        }
        emsg::CLIENT_PERSONA_STATE => {
            let state: proto::PersonaState = packet.read().ok()?;
            let rich_sent = state.status_flags.unwrap_or(0) & RICH_PRESENCE != 0;
            Some(Event::Personas(
                state
                    .friends
                    .into_iter()
                    .filter_map(|friend| {
                        Some(Persona {
                            steamid: friend.friendid?,
                            state: friend.persona_state.map(PersonaState::of),
                            name: friend.player_name,
                            avatar_url: friend.avatar_hash.map(|hash| avatar_url(&hash)),
                            game_appid: friend.game_played_app_id,
                            game_name: friend.game_name.filter(|name| !name.is_empty()),
                            last_logoff: friend.last_logoff.filter(|at| *at > 0),
                            rich: rich_sent.then(|| {
                                friend
                                    .rich_presence
                                    .into_iter()
                                    .filter_map(|kv| Some((kv.key?, kv.value.unwrap_or_default())))
                                    .collect()
                            }),
                        })
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// The full-size avatar for `hash`; `None` for the default one (all zeros).
fn avatar_url(hash: &[u8]) -> Option<String> {
    if hash.iter().all(|byte| *byte == 0) {
        return None;
    }
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(format!("https://avatars.steamstatic.com/{hex}_full.jpg"))
}

/// Asks who `people` are; the answers come as [`Event::Personas`].
pub fn request_personas(session: &Session, people: &[u64]) -> Result<()> {
    for batch in people.chunks(100) {
        session.connection.send(
            emsg::CLIENT_REQUEST_FRIEND_DATA,
            &proto::RequestFriendData {
                persona_state_requested: Some(DETAILS),
                friends: batch.to_vec(),
            },
        )?;
    }
    Ok(())
}

/// Shows the account as `state` to its friends.
pub fn set_status(session: &Session, state: PersonaState) -> Result<()> {
    session.connection.send(
        emsg::CLIENT_CHANGE_STATUS,
        &proto::ChangeStatus {
            persona_state: Some(state.code()),
            persona_set_by_user: Some(true),
            need_persona_response: Some(true),
        },
    )
}

/// Sends a friend request to `steamid`, or accepts theirs.
pub fn add_friend(session: &Session, steamid: u64) -> Result<()> {
    session.connection.send(
        emsg::CLIENT_ADD_FRIEND,
        &proto::AddFriend {
            steamid_to_add: Some(steamid),
        },
    )
}

/// Gives someone a name only the account sees (a nickname); an empty one
/// takes it away.
pub fn set_nickname(session: &Session, steamid: u64, nickname: &str) -> Result<()> {
    let answers: Vec<proto::SetPlayerNicknameResponse> = session.connection.request(
        emsg::AM_CLIENT_SET_PLAYER_NICKNAME,
        &proto::SetPlayerNickname {
            steamid: Some(steamid),
            nickname: Some(nickname.to_owned()),
        },
        |_| false,
    )?;
    match answers
        .first()
        .and_then(|answer| answer.eresult)
        .unwrap_or(1)
    {
        1 => Ok(()),
        result => Err(Error::Refused {
            result: result as i32,
            message: "Steam didn't take the nickname".into(),
        }),
    }
}

/// Blocks someone (`block`), or unblocks them, as SteamKit's
/// `IgnoreFriend` does: `ClientSetIgnoreFriend`, an old message with no
/// protobuf form (`MsgClientSetIgnoreFriend` in SteamKit's
/// `steammsg.steamd`). Steam sends the changed list after.
pub fn set_blocked(session: &Session, steamid: u64, block: bool) -> Result<()> {
    let answer = session.connection.request_extended(
        emsg::CLIENT_SET_IGNORE_FRIEND,
        &ignore_friend(session.steamid, steamid, block),
    )?;
    if answer.emsg != emsg::CLIENT_SET_IGNORE_FRIEND_RESPONSE {
        return Err(Error::Protocol(format!(
            "message {} came for blocking",
            answer.emsg
        )));
    }
    match ignore_friend_result(&answer.body)? {
        1 => Ok(()),
        result => Err(Error::Refused {
            result,
            message: String::new(),
        }),
    }
}

/// `MsgClientSetIgnoreFriend`'s fields: `u64` own SteamID, `u64` theirs,
/// `u8` whether to block.
fn ignore_friend(own: u64, steamid: u64, block: bool) -> Vec<u8> {
    let mut body = Vec::with_capacity(17);
    body.extend_from_slice(&own.to_le_bytes());
    body.extend_from_slice(&steamid.to_le_bytes());
    body.push(u8::from(block));
    body
}

/// The result in `MsgClientSetIgnoreFriendResponse`'s fields: `u64` their
/// SteamID, `u32` `EResult`.
fn ignore_friend_result(body: &[u8]) -> Result<i32> {
    body.get(8..12)
        .and_then(|bytes| bytes.try_into().ok())
        .map(|bytes| u32::from_le_bytes(bytes) as i32)
        .ok_or_else(|| Error::Protocol("a short answer to blocking".into()))
}

/// Removes a friend, or declines or cancels a request.
pub fn remove_friend(session: &Session, steamid: u64) -> Result<()> {
    session.connection.send(
        emsg::CLIENT_REMOVE_FRIEND,
        &proto::RemoveFriend {
            friendid: Some(steamid),
        },
    )
}

/// The account someone means: a friend code (their account number, as
/// Steam's "Add a friend" shows it), a SteamID64, or a profile link
/// (`steamcommunity.com/profiles/ID`).
pub fn account_from(text: &str) -> Result<u64> {
    let text = text.trim().trim_end_matches('/');
    let number = text
        .rsplit_once("/profiles/")
        .map_or(text, |(_, id)| id)
        .trim();
    let unknown = || {
        Error::Protocol(
            "that isn't a friend code: it's the number under Add a Friend in Steam".into(),
        )
    };
    let value: u64 = number.parse().map_err(|_| unknown())?;
    if value >> 32 == 0 {
        // A friend code is the account number: an individual account in
        // the public universe.
        Ok(value | (1 << 56) | (1 << 52) | (1 << 32))
    } else if value >> 52 & 0xf == 1 {
        Ok(value)
    } else {
        Err(unknown())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_is_sent_and_answered_as_steamkit_lays_it_out() {
        let body = ignore_friend(1, 2, true);
        assert_eq!(body.len(), 17);
        assert_eq!(&body[..8], &1u64.to_le_bytes());
        assert_eq!(&body[8..16], &2u64.to_le_bytes());
        assert_eq!(body[16], 1);
        assert_eq!(ignore_friend(1, 2, false)[16], 0);
        let mut answer = 2u64.to_le_bytes().to_vec();
        answer.extend_from_slice(&15u32.to_le_bytes());
        assert_eq!(ignore_friend_result(&answer), Ok(15));
        assert!(ignore_friend_result(&answer[..10]).is_err());
    }

    #[test]
    fn friend_codes_and_links_name_accounts() {
        assert_eq!(account_from("22202").unwrap(), 76561197960287930);
        assert_eq!(
            account_from("https://steamcommunity.com/profiles/76561197960287930/").unwrap(),
            76561197960287930
        );
        assert_eq!(
            account_from(" 76561197960287930 ").unwrap(),
            76561197960287930
        );
        assert!(account_from("gabelogannewell").is_err());
    }

    #[test]
    fn avatars_and_states_are_read() {
        assert_eq!(avatar_url(&[0; 20]), None);
        assert_eq!(
            avatar_url(&[0xab; 20]).as_deref(),
            Some(
                "https://avatars.steamstatic.com/abababababababababababababababababababab_full.jpg"
            )
        );
        assert_eq!(PersonaState::of(4), PersonaState::Away);
        assert_eq!(PersonaState::of(7), PersonaState::Invisible);
        assert_eq!(Relationship::of(2), Relationship::RequestReceived);
    }
}

/// A game's words for what its players are doing (rich presence tokens,
/// "#Status_InMatch"), in `language`, falling back to English.
pub fn rich_presence_words(
    session: &Session,
    appid: u32,
    language: &str,
) -> Result<std::collections::HashMap<String, String>> {
    let answer: proto::RichPresenceLocalizationResponse = session.connection.call(
        "Community.GetAppRichPresenceLocalization#1",
        &proto::RichPresenceLocalizationRequest {
            appid: i32::try_from(appid).ok(),
            language: Some(language.to_owned()),
        },
        true,
    )?;
    let mut words = std::collections::HashMap::new();
    // English first, so the wanted language's own words win.
    let mut lists = answer.token_lists;
    lists.sort_by_key(|list| list.language.as_deref() != Some("english"));
    for list in lists {
        for token in list.tokens {
            if let (Some(name), Some(value)) = (token.name, token.value) {
                words.insert(name.to_lowercase(), value);
            }
        }
    }
    Ok(words)
}

/// How many `%key%` parts are filled in one text. A friend picks the values, so
/// they can be made to name each other without end.
const MOST_FILLED: usize = 64;

/// How many characters of what a friend is doing are kept. What's past them is
/// cut off: filled parts can add up to far more than anyone would read.
const MOST_SAID: usize = 512;

/// What a player is doing, in words: their game's `steam_display` token in
/// its words, its `%key%` parts filled from their other keys (themselves
/// tokens, or not), else their `status`. `None` when they say nothing.
pub fn rich_presence_text(
    rich: &[(String, String)],
    words: &std::collections::HashMap<String, String>,
) -> Option<String> {
    let said = |text: String| {
        let text: String = text.trim().chars().take(MOST_SAID).collect();
        Some(text).filter(|text| !text.is_empty())
    };
    let mut left = MOST_FILLED;
    let display = rich_value(rich, "steam_display").and_then(|display| {
        let template = match display.starts_with('#') {
            true => words.get(&display.to_lowercase())?.as_str(),
            false => display,
        };
        said(fill(template, rich, words, &mut left))
    });
    display.or_else(|| {
        let status = rich_value(rich, "status")?;
        said(match status.starts_with('#') {
            true => words.get(&status.to_lowercase())?.clone(),
            false => status.to_owned(),
        })
    })
}

fn rich_value<'a>(rich: &'a [(String, String)], key: &str) -> Option<&'a str> {
    rich.iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

/// `template` with its `%key%` parts filled. A token's words can have parts of
/// their own, but a plain value is only text: its `%` is a percent sign. Once
/// `left` runs out, the parts still to fill are left out.
fn fill(
    template: &str,
    rich: &[(String, String)],
    words: &std::collections::HashMap<String, String>,
    left: &mut usize,
) -> String {
    let mut text = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('%') {
        let Some((key, after)) = after.split_once('%') else {
            break;
        };
        text.push_str(before);
        rest = after;
        if *left == 0 {
            continue;
        }
        *left -= 1;
        match rich_value(rich, key) {
            Some(value) if value.starts_with('#') => {
                if let Some(template) = words.get(&value.to_lowercase()) {
                    text.push_str(&fill(template, rich, words, left));
                }
            }
            Some(value) => text.push_str(value),
            None => {}
        }
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod rich_tests {
    use super::*;

    #[test]
    fn a_games_tokens_fill_in_what_a_player_is_doing() {
        let words: std::collections::HashMap<String, String> = [
            ("#status_inmatch", "In a match, %players% of %max%, %map%"),
            ("#map_dust", "Dust"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let rich: Vec<(String, String)> = [
            ("steam_display", "#Status_InMatch"),
            ("players", "3"),
            ("max", "4"),
            ("map", "#Map_Dust"),
            ("connect", "+connect 10.0.0.1"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        assert_eq!(
            rich_presence_text(&rich, &words).as_deref(),
            Some("In a match, 3 of 4, Dust")
        );
        let plain = vec![("status".to_owned(), "Exploring".to_owned())];
        assert_eq!(
            rich_presence_text(&plain, &words).as_deref(),
            Some("Exploring")
        );
        assert_eq!(rich_presence_text(&[], &words), None);
    }

    /// What's shown for these keys, in a game with these words.
    fn shown(rich: &[(&str, &str)], words: &[(&str, &str)]) -> Option<String> {
        let own = |(key, value): &(&str, &str)| (key.to_string(), value.to_string());
        let rich: Vec<_> = rich.iter().map(own).collect();
        rich_presence_text(&rich, &words.iter().map(own).collect())
    }

    #[test]
    fn a_value_that_names_its_own_key_comes_to_an_end() {
        let plain = [("steam_display", "%a%"), ("a", "%a%x")];
        assert_eq!(shown(&plain, &[]).as_deref(), Some("%a%x"));

        // The same through a game's words, which do have parts to fill.
        let rich = [("steam_display", "#Status"), ("map", "#Map")];
        let words = [("#status", "On %map%"), ("#map", "x%map%%map%")];
        let text = shown(&rich, &words).unwrap();
        assert!(text.starts_with("On x"));
        assert!(text.len() < 200, "{} bytes", text.len());
    }

    #[test]
    fn what_a_friend_is_doing_is_cut_off_when_its_too_long() {
        let (parts, long) = ("%a%".repeat(60), "\u{e9}".repeat(250));
        let filled = shown(&[("steam_display", &parts), ("a", &long)], &[]).unwrap();
        assert_eq!(filled.chars().count(), MOST_SAID);
        let status = shown(&[("status", &long.repeat(3))], &[]).unwrap();
        assert_eq!(status.chars().count(), MOST_SAID);
        assert_eq!(shown(&[("status", &long)], &[]), Some(long));
    }

    #[test]
    fn a_percent_sign_in_a_value_is_kept() {
        let rich = [("steam_display", "#Hp"), ("hp", "50%"), ("mp", "30%")];
        let words = [("#hp", "HP %hp% MP %mp%")];
        assert_eq!(shown(&rich, &words).as_deref(), Some("HP 50% MP 30%"));
        let rich = [("steam_display", "Loaded 80%")];
        assert_eq!(shown(&rich, &[]).as_deref(), Some("Loaded 80%"));
    }
}
