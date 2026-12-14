//! A Steam game's achievements and the user's progress in them
//! (`Request::Achievements`): the list, names, icons and rarity from
//! Steam's service, the unlocks from the account's stats. Icons are kept
//! under the art folder (`art/steam/APPID/achievements`), fetched once.

use super::{appid, steam_error};
use crate::Service;
use crate::kept::Pictures;
use crate::util::in_parallel;
use skiff_core::{GameId, UnixTime};
use skiff_proto::{Achievement, Achievements, Error, ErrorKind, Response};
use std::path::{Path, PathBuf};

impl Service {
    /// A game's achievements as shown, with when `unlocked` says each was
    /// unlocked, and its icon (locked or unlocked) as it stands.
    fn steam_shown_achievements(
        &self,
        appid: u32,
        list: Vec<skiff_steam::achievements::Achievement>,
        unlocked: &std::collections::HashMap<String, u32>,
        pictures: Pictures,
    ) -> Vec<Achievement> {
        let folder = self
            .steam()
            .art
            .clone()
            .map(|art| art.join(appid.to_string()).join("achievements"));
        in_parallel(list, |achievement| {
            let at = unlocked.get(&achievement.id).copied();
            let url = if at.is_some() {
                achievement.icon_url.clone()
            } else {
                achievement
                    .locked_icon_url
                    .clone()
                    .or(achievement.icon_url.clone())
            };
            let icon = match (&folder, url) {
                (Some(folder), Some(url)) => icon(folder, &url, pictures),
                _ => None,
            };
            Achievement {
                id: achievement.id,
                title: achievement.title,
                description: achievement.description,
                hidden: achievement.hidden,
                xp: 0,
                rarity: achievement.rarity,
                unlocked: at.map(|at| UnixTime(u64::from(at))),
                icon,
            }
        })
    }

    /// A game's achievements, a friend's beside the user's
    /// (`Request::CompareAchievements`; the set is the app id).
    pub(crate) fn steam_compare_achievements(
        &self,
        account: &str,
        set: &str,
        pictures: Pictures,
    ) -> Result<Response, Error> {
        let friend: u64 = account
            .parse()
            .map_err(|_| Error::new(ErrorKind::Invalid, format!("no Steam account {account}")))?;
        let appid: u32 = set
            .parse()
            .map_err(|_| Error::new(ErrorKind::Invalid, format!("no Steam game {set}")))?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let list =
            skiff_steam::achievements::game_achievements(&session, appid).map_err(steam_error)?;
        let theirs = skiff_steam::achievements::unlocked(&session, appid, friend);
        let yours = skiff_steam::achievements::unlocked(&session, appid, session.steamid);
        let (theirs_known, yours_known) = (theirs.is_ok(), yours.is_ok());
        let (theirs, yours) = (theirs.unwrap_or_default(), yours.unwrap_or_default());
        // Named and pictured as unlocked if either has it.
        let either: std::collections::HashMap<String, u32> = theirs
            .iter()
            .chain(yours.iter())
            .map(|(name, at)| (name.clone(), *at))
            .collect();
        let shown = self.steam_shown_achievements(appid, list, &either, pictures);
        Ok(Response::Compared(skiff_proto::Compared {
            list: shown
                .into_iter()
                .map(|achievement| skiff_proto::ComparedAchievement {
                    theirs: theirs
                        .get(&achievement.id)
                        .map(|at| UnixTime(u64::from(*at))),
                    yours: yours
                        .get(&achievement.id)
                        .map(|at| UnixTime(u64::from(*at))),
                    achievement,
                })
                .collect(),
            theirs_known,
            yours_known,
        }))
    }

    /// A friend's games with achievements, most played first, with their
    /// progress and the user's in each.
    pub(crate) fn steam_friend_games(&self, friend: u64) -> Option<Vec<skiff_proto::FriendGame>> {
        /// How many of their games are shown.
        const SHOWN: usize = 30;
        let session = self.steam_session().ok()??;
        let mut owned = skiff_steam::library::owned_games_of(&session, friend).ok()?;
        owned.retain(|game| game.has_stats);
        owned.sort_by_key(|game| std::cmp::Reverse(game.minutes_played));
        owned.truncate(SHOWN);
        let appids: Vec<u32> = owned.iter().map(|game| game.appid).collect();
        let theirs = skiff_steam::achievements::progress(&session, friend, &appids).ok()?;
        let yours = skiff_steam::achievements::progress(&session, session.steamid, &appids)
            .unwrap_or_default();
        let library = self.library();
        Some(
            owned
                .into_iter()
                .filter_map(|game| {
                    let (unlocked, total) = *theirs.get(&game.appid)?;
                    let id = super::steam_id(game.appid).filter(|id| library.contains(id));
                    Some(skiff_proto::FriendGame {
                        title: game.name,
                        achievement_set: game.appid.to_string(),
                        yours: id
                            .as_ref()
                            .and_then(|_| yours.get(&game.appid).map(|(unlocked, _)| *unlocked)),
                        game: id,
                        unlocked,
                        total,
                    })
                })
                .collect(),
        )
    }

    pub(crate) fn steam_achievements(
        &self,
        game: &GameId,
        pictures: Pictures,
    ) -> Result<Response, Error> {
        let appid = appid(game)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let list =
            skiff_steam::achievements::game_achievements(&session, appid).map_err(steam_error)?;
        if list.is_empty() {
            return Ok(Response::Achievements(None));
        }
        // Without the account's stats, the list still shows, none unlocked.
        let unlocked = skiff_steam::achievements::unlocked(&session, appid, session.steamid);
        let progress_known = unlocked.is_ok();
        let unlocked = unlocked.unwrap_or_default();
        let shown = self.steam_shown_achievements(appid, list, &unlocked, pictures);
        Ok(Response::Achievements(Some(Achievements {
            list: shown,
            progress_known,
        })))
    }
}

/// An icon kept in `folder` by its file name, fetched if it isn't yet and
/// `pictures` allows.
fn icon(folder: &Path, url: &str, pictures: Pictures) -> Option<PathBuf> {
    let name = url.rsplit('/').next().filter(|name| !name.is_empty())?;
    let path = folder.join(crate::util::file_safe(name));
    if path.is_file() {
        return Some(path);
    }
    if pictures == Pictures::OnDisk {
        return None;
    }
    let bytes = skiff_steam::library::picture(url).ok()?;
    crate::disk::write_atomically(&path, &bytes).ok()?;
    Some(path)
}
