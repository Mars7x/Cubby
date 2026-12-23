//! Steam friends, their status and games, and the user's own status, kept
//! from the session's messages (`cubby_steam::friends`).
//!
//! When a session signs on, a thread of its own listens to it: the friends
//! list, then each friend's name, avatar, status and game as they change.
//! The window hears `FriendsChanged` when the list changes and
//! `PresenceChanged` when a friend's status or game does. The user's status
//! is shown to friends only while the service's friends part is on;
//! otherwise Steam shows the session as offline.

use super::{steam_error, steam_id};
use crate::Service;
use cubby_core::{Source, UnixTime};
use cubby_proto::{
    Chat, Error, ErrorKind, Event, Friend, FriendProfile, Friends, OwnStatus, Person, Presence,
    Response, Status,
};
use cubby_steam::friends::{self as steam_friends, PersonaState, Relationship};
use std::collections::BTreeMap;
use std::time::Duration;

/// Someone the account knows.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    relationship: Relationship,
    name: Option<String>,
    avatar_url: Option<String>,
    state: PersonaState,
    game_appid: u32,
    game_name: Option<String>,
    last_logoff: Option<u32>,
    /// What their game says they're doing (rich presence).
    rich: Vec<(String, String)>,
    /// The name the account gave them, if it gave one.
    nickname: Option<String>,
}

impl Default for Known {
    fn default() -> Self {
        Known {
            relationship: Relationship::None,
            name: None,
            avatar_url: None,
            state: PersonaState::Offline,
            game_appid: 0,
            game_name: None,
            last_logoff: None,
            rich: Vec::new(),
            nickname: None,
        }
    }
}

/// Everyone the account knows, by SteamID64.
#[derive(Debug, Default)]
pub(crate) struct People {
    known: BTreeMap<u64, Known>,
    /// Names of people who aren't friends (group chats' members), as Steam
    /// says them.
    others: BTreeMap<u64, String>,
    /// The account's own avatar, as Steam says.
    own_avatar: Option<String>,
    /// Friends' pictures are being fetched.
    fetching_pictures: bool,
    /// Each game's words for what its players are doing, once asked.
    words: std::collections::HashMap<u32, std::collections::HashMap<String, String>>,
    /// When the chosen status was last sent again over another session's
    /// ([`Service::steam_keep_status`]).
    status_kept_at: Option<std::time::Instant>,
}

impl Service {
    fn steam_people(&self) -> std::sync::MutexGuard<'_, People> {
        crate::util::lock(&self.services.steam.people)
    }

    fn steam_friends_wanted(&self) -> bool {
        self.preferences().get().parts(Source::Steam).friends
    }

    /// A new session signed on: listen to it, and show the user's status if
    /// friends are wanted.
    pub(crate) fn steam_session_started(&self, session: &cubby_steam::Session) {
        self.steam_people().known.clear();
        if self.steam_friends_wanted() {
            let _ = steam_friends::set_status(session, persona(self.steam_chosen_status()));
        }
        self.publish(Event::OwnStatusChanged(
            Source::Steam,
            self.steam_own_status(),
        ));
        let service = self.this();
        let session = session.clone();
        let _ = std::thread::Builder::new()
            .name("steam-friends".into())
            .spawn(move || listen(&service, &session));
    }

    /// The status the user chose for Steam; Online until they choose.
    fn steam_chosen_status(&self) -> Status {
        self.steam().saved.status.unwrap_or(Status::Online)
    }

    pub(crate) fn steam_own_status_now(&self) -> OwnStatus {
        self.steam_own_status()
    }

    fn steam_own_status(&self) -> OwnStatus {
        let connected = self
            .services
            .steam
            .session
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|session| session.connection.is_open()))
            .unwrap_or(false);
        OwnStatus {
            status: self.steam_chosen_status(),
            connected: connected && self.steam_friends_wanted(),
        }
    }

    /// The preferences changed: show or hide the user's status with the
    /// friends part.
    pub(crate) fn steam_preferences_changed(&self) {
        let session = self
            .services
            .steam
            .session
            .lock()
            .ok()
            .and_then(|slot| slot.clone());
        if let Some(session) = session.filter(|session| session.connection.is_open()) {
            let state = if self.steam_friends_wanted() {
                persona(self.steam_chosen_status())
            } else {
                PersonaState::Offline
            };
            let _ = steam_friends::set_status(&session, state);
        }
        self.publish(Event::OwnStatusChanged(
            Source::Steam,
            self.steam_own_status(),
        ));
    }

    pub(crate) fn steam_friends(&self) -> Response {
        let known_friends = self.steam_people().known.clone();
        let mut friends = Friends {
            friends: Vec::new(),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            blocked: Vec::new(),
        };
        let mut missing: Vec<(u64, String)> = Vec::new();
        for (steamid, known) in &known_friends {
            let mut friend = self.steam_friend(*steamid, known);
            if let Some(url) = known.avatar_url.as_deref() {
                let (path, small) = self.steam_small_picture(*steamid, url);
                match path {
                    Some(path) => friend.picture = Some(path),
                    None => missing.push((*steamid, small)),
                }
            }
            match known.relationship {
                Relationship::Friend => friends.friends.push(friend),
                Relationship::RequestReceived => friends.incoming.push(friend),
                Relationship::RequestSent => friends.outgoing.push(friend),
                Relationship::Blocked => friends.blocked.push(friend),
                _ => {}
            }
        }
        self.fetch_steam_pictures(missing);
        Response::Friends(Some(friends))
    }

    /// Where a friend's small picture is kept, if it's there and current,
    /// and the address to fetch it from (Steam's 64-point size).
    fn steam_small_picture(&self, steamid: u64, url: &str) -> (Option<std::path::PathBuf>, String) {
        let small = url.replace("_full.jpg", "_medium.jpg");
        let Some(data) = self.cache() else {
            return (None, small);
        };
        let path = data
            .join("art")
            .join("steam-people")
            .join(format!("{steamid}-small.jpg"));
        // The address names the picture: a new one is a new address.
        let marker = path.with_extension("url");
        let current = std::fs::read_to_string(&marker).is_ok_and(|kept| kept == small);
        ((current && path.is_file()).then_some(path), small)
    }

    /// Fetches friends' small pictures, many at once, in the background;
    /// the window hears the list changed once they're kept.
    fn fetch_steam_pictures(&self, missing: Vec<(u64, String)>) {
        if missing.is_empty() {
            return;
        }
        {
            let mut people = self.steam_people();
            if people.fetching_pictures {
                return;
            }
            people.fetching_pictures = true;
        }
        let Some(service) = self.this().upgrade() else {
            self.steam_people().fetching_pictures = false;
            return;
        };
        std::thread::spawn(move || {
            let kept = crate::util::in_parallel(missing, |(steamid, url)| {
                let Some(data) = service.cache() else {
                    return false;
                };
                let path = data
                    .join("art")
                    .join("steam-people")
                    .join(format!("{steamid}-small.jpg"));
                let Ok(bytes) = cubby_steam::library::picture(&url) else {
                    return false;
                };
                crate::disk::write_atomically(&path, &bytes).is_ok()
                    && crate::disk::write_atomically(&path.with_extension("url"), url.as_bytes())
                        .is_ok()
            });
            service.steam_people().fetching_pictures = false;
            if kept.into_iter().any(|kept| kept) {
                service.publish(Event::FriendsChanged(Source::Steam));
            }
        });
    }

    fn steam_friend(&self, steamid: u64, known: &Known) -> Friend {
        Friend {
            source: Source::Steam,
            id: steamid.to_string(),
            // The name the user gave them, else theirs.
            name: known
                .nickname
                .clone()
                .or_else(|| known.name.clone())
                .unwrap_or_else(|| steamid.to_string()),
            since: None,
            last_online: known.last_logoff.map(|at| UnixTime(u64::from(at))),
            mutual: 0,
            presence: self.steam_presence(known),
            picture: None,
        }
    }

    /// What a friend shows: their status and game; `None` if offline.
    fn steam_presence(&self, known: &Known) -> Option<Presence> {
        let status = match known.state {
            PersonaState::Offline | PersonaState::Invisible => return None,
            PersonaState::Online => Status::Online,
            PersonaState::Away => Status::Away,
            PersonaState::Busy => Status::DoNotDisturb,
        };
        let activity = match known.game_appid {
            0 => known.game_name.clone(),
            appid => Some(
                steam_id(appid)
                    .and_then(|id| {
                        self.library()
                            .get(&id)
                            .map(|entry| entry.game.title.clone())
                    })
                    .or_else(|| known.game_name.clone())
                    .unwrap_or_else(|| "In a game".to_owned()),
            ),
        };
        let words = self.steam_people().words.get(&known.game_appid).cloned();
        let detail = (known.game_appid != 0)
            .then(|| steam_friends::rich_presence_text(&known.rich, &words.unwrap_or_default()))
            .flatten();
        let join = known
            .rich
            .iter()
            .any(|(key, value)| key.eq_ignore_ascii_case("connect") && !value.trim().is_empty());
        Some(Presence {
            status,
            activity,
            detail,
            join,
        })
    }

    pub(crate) fn steam_profile(&self, account: &str) -> Result<Response, Error> {
        let steamid: u64 = account
            .parse()
            .map_err(|_| Error::new(ErrorKind::Invalid, format!("no Steam account {account}")))?;
        let own = self
            .steam_account()
            .is_some_and(|account| account.id == steamid.to_string());
        let url = {
            let people = self.steam_people();
            if own {
                people.own_avatar.clone()
            } else {
                people
                    .known
                    .get(&steamid)
                    .and_then(|known| known.avatar_url.clone())
            }
        };
        let picture = match (url, self.cache()) {
            (Some(url), Some(data)) => {
                let path = data
                    .join("art")
                    .join("steam-people")
                    .join(format!("{steamid}.jpg"));
                // The avatar's address names its picture: a new one is a
                // new address.
                let marker = path.with_extension("url");
                let fresh = std::fs::read_to_string(&marker).is_ok_and(|kept| kept == url);
                if fresh && path.is_file() {
                    Some(path)
                } else {
                    cubby_steam::library::picture(&url).ok().and_then(|bytes| {
                        crate::disk::write_atomically(&path, &bytes).ok()?;
                        let _ = crate::disk::write_atomically(&marker, url.as_bytes());
                        Some(path)
                    })
                }
            }
            // Its address not known yet (the session hasn't said, just
            // after starting): the one kept from before, if any.
            (None, Some(data)) => Some(
                data.join("art")
                    .join("steam-people")
                    .join(format!("{steamid}.jpg")),
            )
            .filter(|path| path.is_file()),
            _ => None,
        };
        // Their games with achievements: a friend's, or the user's own,
        // which Steam shows the signed-in account whatever its privacy.
        let games = self.steam_friend_games(steamid);
        Ok(Response::Profile(FriendProfile { picture, games }))
    }

    /// The account shows as `state` now: while the hidden client runs, a
    /// state other than the one chosen is the client's (it signs in as
    /// Online, knowing nothing of Cubby's choice), so the chosen one is sent
    /// again, at most every [`KEEP_STATUS_EVERY`]. With the client not
    /// running, a change is the player's, from Steam elsewhere, and stands.
    fn steam_keep_status(&self, session: &cubby_steam::Session, state: PersonaState) {
        let chosen = persona(self.steam_chosen_status());
        let same = shows_as(state, chosen);
        if same || !super::client::running() || !self.steam_friends_wanted() {
            return;
        }
        {
            let mut people = self.steam_people();
            if people
                .status_kept_at
                .is_some_and(|at| at.elapsed() < KEEP_STATUS_EVERY)
            {
                return;
            }
            people.status_kept_at = Some(std::time::Instant::now());
        }
        let _ = steam_friends::set_status(session, chosen);
    }

    pub(crate) fn steam_set_status(&self, status: Status) -> Result<Response, Error> {
        {
            let mut steam = self.steam();
            steam.saved.status = Some(status);
            steam.save().map_err(|err| {
                Error::new(ErrorKind::Io, format!("couldn't keep the status: {err}"))
            })?;
        }
        let session = self
            .services
            .steam
            .session
            .lock()
            .ok()
            .and_then(|slot| slot.clone());
        if let Some(session) = session.filter(|session| session.connection.is_open())
            && self.steam_friends_wanted()
        {
            steam_friends::set_status(&session, persona(status)).map_err(steam_error)?;
        }
        self.publish(Event::OwnStatusChanged(
            Source::Steam,
            self.steam_own_status(),
        ));
        Ok(Response::Done)
    }

    /// Sends a request, or accepts one.
    pub(crate) fn steam_befriend(&self, account: &str) -> Result<Response, Error> {
        let steamid = steam_friends::account_from(account).map_err(steam_error)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        steam_friends::add_friend(&session, steamid).map_err(steam_error)?;
        Ok(Response::Done)
    }

    /// Removes a friend, or declines or cancels a request.
    pub(crate) fn steam_unfriend(&self, account: &str) -> Result<Response, Error> {
        let steamid = steam_friends::account_from(account).map_err(steam_error)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        steam_friends::remove_friend(&session, steamid).map_err(steam_error)?;
        Ok(Response::Done)
    }

    /// Someone's name: a friend's, or a group member's Steam said.
    fn steam_name(&self, steamid: u64) -> Option<String> {
        let people = self.steam_people();
        people
            .known
            .get(&steamid)
            .and_then(|known| known.name.clone())
            .or_else(|| people.others.get(&steamid).cloned())
    }

    /// A group message as the window shows it: who sent it by name, asking
    /// Steam for a name it hasn't said yet.
    fn steam_group_message(
        &self,
        session: &cubby_steam::Session,
        message: cubby_steam::chat::GroupMessage,
    ) -> cubby_proto::ChatMessage {
        let mine = message.sender == session.steamid;
        let from = if mine {
            None
        } else {
            let name = self.steam_name(message.sender);
            if name.is_none() {
                let _ = steam_friends::request_personas(session, &[message.sender]);
            }
            Some(name.unwrap_or_else(|| "Someone".to_owned()))
        };
        cubby_proto::ChatMessage {
            mine,
            from,
            text: message.text,
            at: UnixTime(u64::from(message.at)),
        }
    }

    /// The recent conversations (`Request::Conversations`): friends talked
    /// with lately, each with its last message, and the group chats.
    pub(crate) fn steam_conversations(&self) -> Result<Response, Error> {
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let lately: Vec<cubby_steam::chat::Conversation> =
            cubby_steam::chat::conversations(&session)
                .map_err(steam_error)?
                .into_iter()
                .take(30)
                .collect();
        let previews = crate::util::in_parallel(lately, |conversation| {
            let last = cubby_steam::chat::recent(&session, conversation.friend, 1)
                .ok()
                .and_then(|messages| messages.into_iter().last());
            (conversation, last)
        });
        let mut found: Vec<cubby_proto::Conversation> = previews
            .into_iter()
            .map(|(conversation, last)| cubby_proto::Conversation {
                chat: Chat::Friend(Person {
                    source: Source::Steam,
                    id: conversation.friend.to_string(),
                }),
                name: self
                    .steam_name(conversation.friend)
                    .unwrap_or_else(|| conversation.friend.to_string()),
                last: last.map(chat_message),
                at: UnixTime(u64::from(conversation.last)),
                unread: conversation.unread,
                members_on: None,
                members: Vec::new(),
            })
            .collect();
        let groups = cubby_steam::chat::groups(&session).map_err(steam_error)?;
        let unnamed: Vec<u64> = groups
            .iter()
            .filter_map(|group| group.last.as_ref().map(|(sender, _, _)| *sender))
            .filter(|sender| self.steam_name(*sender).is_none())
            .collect();
        if !unnamed.is_empty() {
            let _ = steam_friends::request_personas(&session, &unnamed);
        }
        let own = session.steamid;
        let unnamed_members: Vec<u64> = groups
            .iter()
            .flat_map(|group| group.members.iter().copied())
            .filter(|member| *member != own && self.steam_name(*member).is_none())
            .collect();
        if !unnamed_members.is_empty() {
            let _ = steam_friends::request_personas(&session, &unnamed_members);
        }
        found.extend(groups.into_iter().map(|group| {
            let at = group.last.as_ref().map_or(0, |(_, _, at)| *at);
            let members: Vec<String> = group
                .members
                .iter()
                .filter(|member| **member != own)
                .filter_map(|member| self.steam_name(*member))
                .collect();
            // A group started from a few friends has no name of its own:
            // it's called by who's in it.
            let name = if group.name.trim().is_empty() {
                match members.as_slice() {
                    [] => "Group chat".to_owned(),
                    [one] => format!("{one} and you"),
                    [first, second] => format!("{first} and {second}"),
                    [first, second, rest @ ..] => {
                        format!("{first}, {second} and {} more", rest.len())
                    }
                }
            } else {
                group.name
            };
            cubby_proto::Conversation {
                chat: Chat::Group {
                    source: Source::Steam,
                    id: format!("{}/{}", group.group, group.room),
                },
                name,
                last: group.last.map(|(sender, text, at)| {
                    self.steam_group_message(
                        &session,
                        cubby_steam::chat::GroupMessage {
                            group: group.group,
                            room: group.room,
                            sender,
                            text,
                            at,
                        },
                    )
                }),
                at: UnixTime(u64::from(at)),
                unread: u32::from(group.unread),
                members_on: Some(group.members_on),
                members,
            }
        }));
        found.sort_by_key(|conversation| std::cmp::Reverse(conversation.at));
        Ok(Response::Conversations(found))
    }

    /// The newest messages in a conversation (`Request::Messages`), oldest
    /// first; it's marked read.
    pub(crate) fn steam_messages(&self, chat: &Chat) -> Result<Response, Error> {
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        match chat {
            Chat::Friend(person) => {
                let steamid = steam_friends::account_from(&person.id).map_err(steam_error)?;
                let messages =
                    cubby_steam::chat::recent(&session, steamid, 50).map_err(steam_error)?;
                if let Some(last) = messages.last() {
                    let _ = cubby_steam::chat::mark_read(&session, steamid, last.at);
                }
                Ok(Response::Messages(
                    messages.into_iter().map(chat_message).collect(),
                ))
            }
            Chat::Group { id, .. } => {
                let (group, room) = group_ids(id)?;
                let messages = cubby_steam::chat::group_history(&session, group, room, 50)
                    .map_err(steam_error)?;
                if let Some(last) = messages.last() {
                    let _ = cubby_steam::chat::mark_group_read(&session, group, room, last.at);
                }
                Ok(Response::Messages(
                    messages
                        .into_iter()
                        .map(|message| self.steam_group_message(&session, message))
                        .collect(),
                ))
            }
        }
    }

    /// Gives someone a nickname (`Request::SetNickname`); Steam sends the
    /// changed list after.
    pub(crate) fn steam_set_nickname(
        &self,
        account: &str,
        nickname: &str,
    ) -> Result<Response, Error> {
        let steamid = steam_friends::account_from(account).map_err(steam_error)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        steam_friends::set_nickname(&session, steamid, nickname.trim()).map_err(steam_error)?;
        // Kept here at once too: the list says it before Steam's answer.
        if let Some(known) = self.steam_people().known.get_mut(&steamid) {
            known.nickname = (!nickname.trim().is_empty()).then(|| nickname.trim().to_owned());
        }
        self.publish(Event::FriendsChanged(Source::Steam));
        Ok(Response::Done)
    }

    /// Blocks or unblocks someone (`Request::SetBlocked`), on Cubby's own
    /// connection; Steam sends the changed list after.
    pub(crate) fn steam_set_blocked(&self, account: &str, block: bool) -> Result<Response, Error> {
        let steamid = steam_friends::account_from(account).map_err(steam_error)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        steam_friends::set_blocked(&session, steamid, block).map_err(steam_error)?;
        Ok(Response::Done)
    }

    /// Joins a friend in their game (`Request::JoinGame`): it starts with
    /// the address their game gives, where Cubby installed it.
    pub(crate) fn steam_join(&self, account: &str) -> Result<Response, Error> {
        let steamid = steam_friends::account_from(account).map_err(steam_error)?;
        let (appid, connect) = {
            let people = self.steam_people();
            let known = people
                .known
                .get(&steamid)
                .ok_or_else(|| Error::new(ErrorKind::UnknownGame, "no such friend"))?;
            let connect = known
                .rich
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("connect"))
                .map(|(_, value)| value.clone())
                .filter(|value| !value.trim().is_empty());
            (known.game_appid, connect)
        };
        let (Some(game), Some(connect)) = (steam_id(appid).filter(|_| appid != 0), connect) else {
            return Err(Error::new(
                ErrorKind::WrongState,
                "their game doesn't say it can be joined",
            ));
        };
        let title = self
            .library()
            .get(&game)
            .map(|entry| entry.game.title.clone());
        let installed = self
            .library()
            .get(&game)
            .is_some_and(|entry| entry.game.install.installation().is_some());
        match (installed, self.steam_installed_here(&game)) {
            (true, true) => self.launch_with(
                &game,
                crate::launch::Launching {
                    extra: super::service::words(&connect),
                    ..Default::default()
                },
            ),
            (true, false) => Err(Error::new(
                ErrorKind::Unsupported,
                "Joining works for games Cubby installed",
            )),
            (false, _) => Err(Error::new(
                ErrorKind::WrongState,
                format!(
                    "Install {} to join them",
                    title.unwrap_or_else(|| "their game".to_owned())
                ),
            )),
        }
    }

    /// Leaves a group chat (`Request::LeaveChat`).
    pub(crate) fn steam_leave_chat(&self, chat: &Chat) -> Result<Response, Error> {
        let Chat::Group { id, .. } = chat else {
            return Err(Error::new(
                ErrorKind::Invalid,
                "only a group chat can be left",
            ));
        };
        let (group, _) = group_ids(id)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        cubby_steam::chat::leave_group(&session, group).map_err(steam_error)?;
        Ok(Response::Done)
    }

    /// Sends a message to a conversation (`Request::SendMessage`); every
    /// window hears it.
    pub(crate) fn steam_send_message(&self, chat: &Chat, text: &str) -> Result<Response, Error> {
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let message = match chat {
            Chat::Friend(person) => {
                let steamid = steam_friends::account_from(&person.id).map_err(steam_error)?;
                chat_message(cubby_steam::chat::send(&session, steamid, text).map_err(steam_error)?)
            }
            Chat::Group { id, .. } => {
                let (group, room) = group_ids(id)?;
                let sent = cubby_steam::chat::send_group(&session, group, room, text)
                    .map_err(steam_error)?;
                self.steam_group_message(&session, sent)
            }
        };
        self.publish(Event::Message {
            chat: chat.clone(),
            message,
        });
        Ok(Response::Done)
    }

    /// One message about friends, kept; clients hear what changed.
    fn steam_friends_event(&self, session: &cubby_steam::Session, event: steam_friends::Event) {
        match event {
            steam_friends::Event::List {
                incremental,
                entries,
            } => {
                let asked: Vec<u64> = {
                    let mut people = self.steam_people();
                    if !incremental {
                        people.known.retain(|steamid, _| {
                            entries.iter().any(|(listed, _)| listed == steamid)
                        });
                    }
                    for (steamid, relationship) in &entries {
                        if *relationship == Relationship::None {
                            people.known.remove(steamid);
                        } else {
                            people.known.entry(*steamid).or_default().relationship = *relationship;
                        }
                    }
                    // The account's own too, for its picture.
                    entries
                        .iter()
                        .filter(|(_, relationship)| *relationship != Relationship::None)
                        .map(|(steamid, _)| *steamid)
                        .chain([session.steamid])
                        .collect()
                };
                let _ = steam_friends::request_personas(session, &asked);
                self.publish(Event::FriendsChanged(Source::Steam));
            }
            steam_friends::Event::Nicknames { incremental, names } => {
                {
                    let mut people = self.steam_people();
                    if !incremental {
                        for known in people.known.values_mut() {
                            known.nickname = None;
                        }
                    }
                    for (steamid, nickname) in names {
                        if let Some(known) = people.known.get_mut(&steamid) {
                            known.nickname = (!nickname.trim().is_empty()).then_some(nickname);
                        }
                    }
                }
                self.publish(Event::FriendsChanged(Source::Steam));
            }
            steam_friends::Event::Personas(personas) => {
                let me = session.steamid;
                let mut own_state = None;
                let mut named = false;
                let mut changed = Vec::new();
                let mut wanted_words: Vec<u32> = Vec::new();
                {
                    let mut people = self.steam_people();
                    for persona in personas {
                        if persona.steamid == me {
                            if let Some(url) = persona.avatar_url {
                                people.own_avatar = url;
                            }
                            own_state = persona.state;
                            continue;
                        }
                        let Some(known) = people.known.get_mut(&persona.steamid) else {
                            if let Some(name) = persona.name {
                                people.others.insert(persona.steamid, name);
                            }
                            continue;
                        };
                        let before = (
                            known.state,
                            known.game_appid,
                            known.game_name.clone(),
                            known.rich.clone(),
                        );
                        if let Some(name) = persona.name {
                            named |= known.name.as_ref() != Some(&name);
                            known.name = Some(name);
                        }
                        if let Some(url) = persona.avatar_url {
                            known.avatar_url = url;
                        }
                        if let Some(state) = persona.state {
                            known.state = state;
                        }
                        if let Some(appid) = persona.game_appid {
                            known.game_appid = appid;
                            known.game_name = persona.game_name;
                        }
                        if let Some(at) = persona.last_logoff {
                            known.last_logoff = Some(at);
                        }
                        if let Some(rich) = persona.rich {
                            known.rich = rich;
                        }
                        if !known.rich.is_empty() && known.game_appid != 0 {
                            wanted_words.push(known.game_appid);
                        }
                        if before
                            != (
                                known.state,
                                known.game_appid,
                                known.game_name.clone(),
                                known.rich.clone(),
                            )
                        {
                            changed.push((persona.steamid, known.clone()));
                        }
                    }
                }
                if let Some(state) = own_state {
                    self.steam_keep_status(session, state);
                }
                // Each game's words for what its players do, once.
                wanted_words.sort_unstable();
                wanted_words.dedup();
                for appid in wanted_words {
                    if self.steam_people().words.contains_key(&appid) {
                        continue;
                    }
                    let words = steam_friends::rich_presence_words(session, appid, "english")
                        .unwrap_or_default();
                    self.steam_people().words.insert(appid, words);
                }
                for (steamid, known) in changed {
                    self.publish(Event::PresenceChanged {
                        person: Person {
                            source: Source::Steam,
                            id: steamid.to_string(),
                        },
                        presence: self.steam_presence(&known),
                    });
                }
                if named {
                    self.publish(Event::FriendsChanged(Source::Steam));
                }
            }
        }
    }
}

/// Reads the session's messages until it closes.
fn listen(service: &std::sync::Weak<Service>, session: &cubby_steam::Session) {
    while session.connection.is_open() {
        let Some(packet) = session.connection.next_event(Duration::from_secs(1)) else {
            continue;
        };
        let Some(service) = service.upgrade() else {
            return;
        };
        if let Some(event) = steam_friends::read_event(&packet) {
            service.steam_friends_event(session, event);
        } else if let Some(incoming) = cubby_steam::chat::read_event(&packet) {
            let (chat, message) = match incoming {
                cubby_steam::chat::Incoming::Friend(message) => (
                    Chat::Friend(Person {
                        source: Source::Steam,
                        id: message.friend.to_string(),
                    }),
                    chat_message(message),
                ),
                cubby_steam::chat::Incoming::Group(message) => (
                    Chat::Group {
                        source: Source::Steam,
                        id: format!("{}/{}", message.group, message.room),
                    },
                    service.steam_group_message(session, message),
                ),
            };
            service.publish(Event::Message { chat, message });
        } else if packet.emsg == cubby_steam::cm::LOGGED_OFF {
            // Signed off by Steam (another session took over): this one's
            // done; the next check signs on again.
            session.connection.close();
        }
    }
    if let Some(service) = service.upgrade() {
        service.publish(Event::OwnStatusChanged(
            Source::Steam,
            service.steam_own_status(),
        ));
    }
}

/// A Steam message as the window shows it.
fn chat_message(message: cubby_steam::chat::Message) -> cubby_proto::ChatMessage {
    cubby_proto::ChatMessage {
        mine: message.mine,
        from: None,
        text: message.text,
        at: UnixTime(u64::from(message.at)),
    }
}

/// A group chat's ids from Cubby's id for it ("GROUP/ROOM").
fn group_ids(id: &str) -> Result<(u64, u64), Error> {
    id.split_once('/')
        .and_then(|(group, room)| Some((group.parse().ok()?, room.parse().ok()?)))
        .ok_or_else(|| Error::new(ErrorKind::UnknownGame, format!("no group chat {id}")))
}

/// Whether the account showing as `state` is it showing as `chosen`:
/// invisible shows to the account itself as either Invisible or Offline.
fn shows_as(state: PersonaState, chosen: PersonaState) -> bool {
    state == chosen || (state == PersonaState::Offline && chosen == PersonaState::Invisible)
}

/// How often the chosen status may be sent again over the hidden client's
/// (`steam_keep_status`): enough to win once, never a tug of war.
const KEEP_STATUS_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

fn persona(status: Status) -> PersonaState {
    match status {
        Status::Online => PersonaState::Online,
        Status::Away => PersonaState::Away,
        Status::DoNotDisturb => PersonaState::Busy,
        Status::Offline => PersonaState::Invisible,
    }
}

#[cfg(test)]
mod kept_status {
    use super::*;

    #[test]
    fn only_another_status_is_sent_again() {
        assert!(shows_as(PersonaState::Away, PersonaState::Away));
        // Invisible, as the account sees itself.
        assert!(shows_as(PersonaState::Offline, PersonaState::Invisible));
        assert!(shows_as(PersonaState::Invisible, PersonaState::Invisible));
        // The hidden client signing in as Online over Away or invisible.
        assert!(!shows_as(PersonaState::Online, PersonaState::Away));
        assert!(!shows_as(PersonaState::Online, PersonaState::Invisible));
    }
}

#[cfg(test)]
mod online_friend {
    use super::*;
    #[test]
    fn list_an_online_friend() {
        let service = Service::new(
            crate::Library::in_memory(),
            crate::Jobs::in_memory(),
            crate::StoredPreferences::in_memory(),
        );
        service.steam_people().known.insert(
            123,
            Known {
                state: PersonaState::Online,
                relationship: Relationship::Friend,
                name: Some("Test Friend".into()),
                game_appid: 1462040,
                ..Default::default()
            },
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(service.steam_friends()).unwrap());
        let Response::Friends(Some(snapshot)) = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("Friends handler deadlocked")
        else {
            panic!("missing snapshot")
        };
        assert_eq!(snapshot.friends.len(), 1);
        assert_eq!(snapshot.friends[0].name, "Test Friend");
        assert!(snapshot.friends[0].presence.is_some());
    }
}
