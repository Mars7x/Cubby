//! The Epic account's friends: the list and requests (with names and when
//! each was last online), a friend's profile, and changing who's a friend.
//! Each is asked of Epic when the window asks; nothing is kept but the
//! profile pictures.

use crate::service::Service;
use cubby_core::UnixTime;
use cubby_epic::{Friendship, ProfileReply, Session};
use cubby_proto::{Error, ErrorKind, Event, Friend, FriendGame, FriendProfile, Friends, Response};
use std::collections::HashMap;
use std::path::PathBuf;

impl Service {
    /// The friends and requests (`Request::Friends`); `None` signed out.
    pub(crate) fn friends(&self) -> Result<Response, Error> {
        let Some(session) = self.fresh_session()? else {
            return Ok(Response::Friends(None));
        };
        let client = self.epic_client();
        let summary = client
            .friends(&session)
            .map_err(crate::services::epic::store_error)?;
        let ids: Vec<String> = summary
            .friends
            .iter()
            .chain(&summary.incoming)
            .chain(&summary.outgoing)
            .map(|friend| friend.account_id.clone())
            .collect();
        // Names and times make the list readable, but it stands without.
        let names = client.display_names(&session, &ids).unwrap_or_default();
        let online = client.last_online(&session).unwrap_or_default();
        let list = |entries: Vec<Friendship>| -> Vec<Friend> {
            entries
                .into_iter()
                .map(|entry| {
                    let mut friend = friend(entry, &names, &online);
                    friend.presence = self.presence_of(&friend.id);
                    friend
                })
                .collect()
        };
        let mut friends = list(summary.friends);
        // On now first (playing before the rest), then by when last on.
        friends.sort_by(|a, b| {
            let on = |friend: &Friend| {
                friend
                    .presence
                    .as_ref()
                    .map(|presence| (true, presence.activity.is_some()))
            };
            on(b)
                .cmp(&on(a))
                .then_with(|| b.last_online.cmp(&a.last_online))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let newest_first = |mut requests: Vec<Friend>| {
            requests.sort_by_key(|request| std::cmp::Reverse(request.since));
            requests
        };
        Ok(Response::Friends(Some(Friends {
            friends,
            incoming: newest_first(list(summary.incoming)),
            outgoing: newest_first(list(summary.outgoing)),
            blocked: Vec::new(),
        })))
    }

    /// `account`'s profile (`Request::Profile`), its games matched to the
    /// library and to the user's own progress.
    pub(crate) fn profile(&self, account: &str) -> Result<Response, Error> {
        let session = self.signed_in()?;
        let client = self.epic_client();
        let reply = client
            .profile(&session, account, "en-US")
            .map_err(crate::services::epic::store_error)?;
        let ProfileReply::Readable(profile) = reply else {
            return Ok(Response::Profile(FriendProfile {
                picture: None,
                games: None,
            }));
        };
        // The user's own progress, to set beside theirs.
        let mine: HashMap<String, u32> =
            match client.profile(&session, &session.account_id, "en-US") {
                Ok(ProfileReply::Readable(mine)) => mine
                    .games
                    .into_iter()
                    .map(|game| (game.namespace, game.unlocked))
                    .collect(),
                _ => HashMap::new(),
            };
        let library: HashMap<String, cubby_core::GameId> = self
            .library()
            .entries()
            .filter_map(|entry| {
                Some((
                    entry.services.epic.as_ref()?.namespace.clone(),
                    entry.game.id.clone(),
                ))
            })
            .collect();
        let games = profile
            .games
            .into_iter()
            .map(|game| FriendGame {
                game: library.get(&game.namespace).cloned(),
                yours: library
                    .contains_key(&game.namespace)
                    .then(|| mine.get(&game.namespace).copied().unwrap_or(0)),
                title: game.title,
                achievement_set: game.namespace,
                unlocked: game.unlocked,
                total: game.total,
            })
            .collect();
        // Epic's generated pictures (a letter on a colour of its own) are
        // left out: the window draws its own, the same colour wherever the
        // account appears. A picture the person chose is kept.
        let picture = profile
            .picture
            .filter(|url| !url.contains("/epic-profile-icon/"))
            .and_then(|url| self.profile_picture(&client, &url));
        Ok(Response::Profile(FriendProfile {
            picture,
            games: Some(games),
        }))
    }

    /// A profile picture, fetched once into the art folder.
    fn profile_picture(&self, client: &cubby_epic::Client, url: &str) -> Option<PathBuf> {
        let folder = self.epic().art.clone()?.join("profiles");
        // Epic draws a picture per colour and letter; the address names both.
        let name = url
            .split('?')
            .next()
            .unwrap_or(url)
            .trim_start_matches("https://");
        super::kept_picture(&folder, name, || client.picture(url).ok())
    }

    /// Accepts a request from `account`, or sends one (`Request::Befriend`).
    pub(crate) fn befriend(&self, account: &str) -> Result<Response, Error> {
        let session = self.signed_in()?;
        self.epic_client()
            .befriend(&session, account)
            .map_err(crate::services::epic::store_error)?;
        self.publish(Event::FriendsChanged(cubby_core::Source::Epic));
        Ok(Response::Done)
    }

    /// Removes a friend, or declines or cancels a request
    /// (`Request::Unfriend`).
    pub(crate) fn unfriend(&self, account: &str) -> Result<Response, Error> {
        let session = self.signed_in()?;
        self.epic_client()
            .unfriend(&session, account)
            .map_err(crate::services::epic::store_error)?;
        self.publish(Event::FriendsChanged(cubby_core::Source::Epic));
        Ok(Response::Done)
    }

    /// Sends a request to the account named `name` (`Request::AddFriend`).
    pub(crate) fn add_friend(&self, name: &str) -> Result<Response, Error> {
        let session = self.signed_in()?;
        let name = name.trim();
        let account = self
            .epic_client()
            .account_named(&session, name)
            .map_err(crate::services::epic::store_error)?
            .ok_or_else(|| {
                Error::new(ErrorKind::Store, format!("Epic has no one called {name}"))
            })?;
        self.befriend(&account)
    }

    /// An address that signs Epic's store in, from a one-time exchange code
    /// (`Request::WebSignIn`), as Epic's launcher signs in its store pages.
    pub(crate) fn web_sign_in(&self) -> Result<Response, Error> {
        let Some(session) = self.fresh_session()? else {
            return Ok(Response::WebSignIn(None));
        };
        let code = self
            .epic_client()
            .exchange_code(&session)
            .map_err(crate::services::epic::store_error)?;
        Ok(Response::WebSignIn(Some(cubby_proto::ShopSignIn {
            url: format!(
                "https://www.epicgames.com/id/exchange?exchangeCode={code}&redirectUrl=https%3A%2F%2Fstore.epicgames.com%2F"
            ),
            cookies: Vec::new(),
        })))
    }

    fn signed_in(&self) -> Result<Session, Error> {
        self.fresh_session()?
            .ok_or_else(|| Error::new(ErrorKind::NotSignedIn, "sign in to Epic first"))
    }
}

/// A friendship as the window shows it: the user's name for them, else
/// theirs, else a placeholder.
fn friend(
    entry: Friendship,
    names: &HashMap<String, String>,
    online: &HashMap<String, u64>,
) -> Friend {
    let name = if !entry.alias.trim().is_empty() {
        entry.alias.trim().to_owned()
    } else {
        names
            .get(&entry.account_id)
            .cloned()
            .unwrap_or_else(|| "Epic player".to_owned())
    };
    Friend {
        source: cubby_core::Source::Epic,
        last_online: online.get(&entry.account_id).copied().map(UnixTime),
        since: entry.since.map(UnixTime),
        mutual: entry.mutual,
        presence: None,
        picture: None,
        name,
        id: entry.account_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_friend_is_called_by_their_alias_then_their_name() {
        let entry = |alias: &str| Friendship {
            account_id: "a".into(),
            since: Some(10),
            mutual: 2,
            alias: alias.into(),
        };
        let names = HashMap::from([("a".to_owned(), "Wren".to_owned())]);
        let online = HashMap::from([("a".to_owned(), 99)]);
        let shown = friend(entry(""), &names, &online);
        assert_eq!(shown.name, "Wren");
        assert_eq!(shown.last_online, Some(UnixTime(99)));
        assert_eq!(shown.since, Some(UnixTime(10)));
        assert_eq!(friend(entry(" Bird "), &names, &online).name, "Bird");
        assert_eq!(
            friend(entry(""), &HashMap::new(), &HashMap::new()).name,
            "Epic player"
        );
    }
}
