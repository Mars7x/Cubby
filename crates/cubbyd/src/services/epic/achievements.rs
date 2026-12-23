//! A game's achievements for its page: Epic's list (kept a day, so a page
//! opens without waiting on it), the account's progress (asked each
//! time), and each one's picture, fetched once.

use crate::kept::Pictures;
use crate::service::Service;
use cubby_core::{GameId, Source, UnixTime};
use cubby_epic::AchievementInfo;
use cubby_proto::{
    Achievement, Achievements, Compared, ComparedAchievement, Error, ErrorKind, Response,
};
use std::path::{Path, PathBuf};

/// How long Epic's list is kept before it's asked for again.
const LIST_KEPT: u64 = 24 * 60 * 60;
impl Service {
    /// `game`'s achievements and the account's progress
    /// (`Request::Achievements`).
    pub(crate) fn achievements(
        &self,
        game: &GameId,
        pictures: Pictures,
    ) -> Result<Response, Error> {
        if game.source() != Source::Epic {
            return Ok(Response::Achievements(None));
        }
        let namespace = self
            .library()
            .get(game)
            .ok_or_else(|| crate::service::unknown(game))?
            .services
            .epic
            .as_ref()
            .map(|epic| epic.namespace.clone())
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::Store,
                    "Cubby hasn't found this game in Epic's catalogue yet",
                )
            })?;
        let client = self.epic_client();
        let cache = self.cache().map(|cache| {
            cache
                .join("achievements")
                .join(format!("{}.json", crate::util::file_safe(&namespace)))
        });
        let list = list(&client, &namespace, cache.as_deref())?;
        if list.is_empty() {
            return Ok(Response::Achievements(None));
        }
        let progress = match self.fresh_session() {
            Ok(Some(session)) => client.unlocked_achievements(&session, &namespace).ok(),
            _ => None,
        };
        let progress_known = progress.is_some();
        let progress = progress.unwrap_or_default();
        let folder = self.epic().art.clone().map(|art| {
            art.join("achievements")
                .join(crate::util::file_safe(&namespace))
        });
        let mut shown: Vec<Achievement> = list
            .into_iter()
            .map(|info| {
                let unlocked = progress.iter().find(|done| done.name == info.name);
                shown(info, unlocked.map(|done| done.when))
            })
            .collect();
        if let Some(folder) = folder {
            kept_pictures(&client, &folder, &mut shown, pictures);
        }
        Ok(Response::Achievements(Some(Achievements {
            list: shown,
            progress_known,
        })))
    }
}

impl Service {
    /// A game's achievements, `account`'s unlocks beside the user's
    /// (`Request::CompareAchievements`): Epic's list (kept as for a game's
    /// page), the account's from its profile by the game's store product,
    /// the user's own as a game's page has them.
    pub(crate) fn compare_achievements(
        &self,
        account: &str,
        namespace: &str,
        pictures: Pictures,
    ) -> Result<Response, Error> {
        let session = self
            .fresh_session()?
            .ok_or_else(|| Error::new(ErrorKind::NotSignedIn, "sign in to Epic first"))?;
        let client = self.epic_client();
        let cache = self.cache().map(|cache| {
            cache
                .join("achievements")
                .join(format!("{}.json", crate::util::file_safe(namespace)))
        });
        let list = list(&client, namespace, cache.as_deref())?;
        let theirs = client
            .product_id(namespace)
            .ok()
            .flatten()
            .and_then(|product| {
                client
                    .profile_achievements(&session, account, &product)
                    .ok()
                    .flatten()
            });
        let yours = client.unlocked_achievements(&session, namespace).ok();
        let when = |unlocked: &Option<Vec<cubby_epic::Unlocked>>, name: &str| {
            unlocked.as_ref().and_then(|unlocked| {
                unlocked
                    .iter()
                    .find(|done| done.name == name)
                    .map(|done| UnixTime(done.when.unwrap_or(0)))
            })
        };
        let pairs: Vec<(Option<UnixTime>, Option<UnixTime>)> = list
            .iter()
            .map(|info| (when(&theirs, &info.name), when(&yours, &info.name)))
            .collect();
        let mut shown_list: Vec<Achievement> = list
            .into_iter()
            .zip(&pairs)
            .map(|(info, (them, you))| {
                // Named as unlocked if either has it.
                let either = them.or(*you).map(|at| Some(at.0));
                let mut achievement = shown(info, either);
                achievement.unlocked = None;
                achievement
            })
            .collect();
        if let Some(folder) = self.epic().art.clone().map(|art| {
            art.join("achievements")
                .join(crate::util::file_safe(namespace))
        }) {
            kept_pictures(&client, &folder, &mut shown_list, pictures);
        }
        Ok(Response::Compared(Compared {
            list: shown_list
                .into_iter()
                .zip(pairs)
                .map(|(achievement, (theirs, yours))| ComparedAchievement {
                    achievement,
                    theirs,
                    yours,
                })
                .collect(),
            theirs_known: theirs.is_some(),
            yours_known: yours.is_some(),
        }))
    }
}

/// Epic's list for `namespace`: the kept copy while it's fresh, else asked
/// again (and the kept copy if Epic can't be reached).
fn list(
    client: &cubby_epic::Client,
    namespace: &str,
    cache: Option<&Path>,
) -> Result<Vec<AchievementInfo>, Error> {
    let kept = cache.and_then(|cache| {
        let age = std::fs::metadata(cache)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())?
            .as_secs();
        let json = std::fs::read_to_string(cache).ok()?;
        Some((age, json))
    });
    if let Some((age, json)) = &kept
        && *age < LIST_KEPT
        && let Ok(list) = serde_json::from_str::<Vec<Kept>>(json)
    {
        return Ok(list.into_iter().map(AchievementInfo::from).collect());
    }
    match client.achievements(namespace, "en-US") {
        Ok(list) => {
            if let Some(cache) = cache {
                let kept: Vec<Kept> = list.iter().map(Kept::from).collect();
                if let Ok(json) = serde_json::to_vec(&kept) {
                    let _ = crate::disk::write_atomically(cache, &json);
                }
            }
            Ok(list)
        }
        Err(err) => kept
            .and_then(|(_, json)| serde_json::from_str::<Vec<Kept>>(&json).ok())
            .map(|list| list.into_iter().map(AchievementInfo::from).collect())
            .ok_or_else(|| Error::new(ErrorKind::Store, err.to_string())),
    }
}

/// How the window sees one, with `unlocked` the unlock (and its time, if
/// Epic gave one) when the account has it.
fn shown(info: AchievementInfo, unlocked: Option<Option<u64>>) -> Achievement {
    let done = unlocked.is_some();
    let (title, description) = if done {
        (info.unlocked_title, info.unlocked_description)
    } else {
        (info.locked_title, info.locked_description)
    };
    Achievement {
        id: info.name,
        title,
        description,
        hidden: info.hidden,
        xp: info.xp,
        rarity: info.rarity,
        // An unlock Epic gave no time for shows as unlocked, undated.
        unlocked: unlocked.map(|when| UnixTime(when.unwrap_or(0))),
        // The link, until the picture is fetched.
        icon: if done {
            info.unlocked_icon.or(info.locked_icon)
        } else {
            info.locked_icon.or(info.unlocked_icon)
        }
        .map(PathBuf::from),
    }
}

/// Points each of `list`'s pictures (a link, as Epic gives it) at its file
/// in `folder`, fetching those missing first if `pictures` allows; one with
/// no file has none.
fn kept_pictures(
    client: &cubby_epic::Client,
    folder: &Path,
    list: &mut [Achievement],
    pictures: Pictures,
) {
    let file = |link: &str| {
        let name = link.rsplit('/').next().unwrap_or(link);
        folder.join(crate::util::file_safe(name))
    };
    let missing: Vec<String> = {
        let mut missing: Vec<String> = list
            .iter()
            .filter_map(|item| item.icon.as_ref()?.to_str().map(str::to_owned))
            .filter(|link| !file(link).exists())
            .collect();
        missing.sort();
        missing.dedup();
        missing
    };
    if pictures == Pictures::Fetch {
        crate::util::in_parallel(missing, |link| {
            super::kept_picture(folder, link.rsplit('/').next().unwrap_or(&link), || {
                client.picture(&link).ok()
            })
        });
    }
    for item in list {
        item.icon = item
            .icon
            .take()
            .and_then(|link| link.to_str().map(file))
            .filter(|path| path.exists());
    }
}

/// Epic's list as kept on disk.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    name: String,
    hidden: bool,
    unlocked_title: String,
    locked_title: String,
    unlocked_description: String,
    locked_description: String,
    unlocked_icon: Option<String>,
    locked_icon: Option<String>,
    xp: u32,
    rarity: Option<f32>,
}

impl From<&AchievementInfo> for Kept {
    fn from(info: &AchievementInfo) -> Kept {
        Kept {
            name: info.name.clone(),
            hidden: info.hidden,
            unlocked_title: info.unlocked_title.clone(),
            locked_title: info.locked_title.clone(),
            unlocked_description: info.unlocked_description.clone(),
            locked_description: info.locked_description.clone(),
            unlocked_icon: info.unlocked_icon.clone(),
            locked_icon: info.locked_icon.clone(),
            xp: info.xp,
            rarity: info.rarity,
        }
    }
}

impl From<Kept> for AchievementInfo {
    fn from(kept: Kept) -> AchievementInfo {
        AchievementInfo {
            name: kept.name,
            hidden: kept.hidden,
            unlocked_title: kept.unlocked_title,
            locked_title: kept.locked_title,
            unlocked_description: kept.unlocked_description,
            locked_description: kept.locked_description,
            unlocked_icon: kept.unlocked_icon,
            locked_icon: kept.locked_icon,
            xp: kept.xp,
            rarity: kept.rarity,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> AchievementInfo {
        AchievementInfo {
            name: name.into(),
            hidden: false,
            unlocked_title: "Done it".into(),
            locked_title: "Do it".into(),
            unlocked_description: "You did it.".into(),
            locked_description: "Do the thing.".into(),
            unlocked_icon: Some("https://x/u".into()),
            locked_icon: Some("https://x/l".into()),
            xp: 10,
            rarity: Some(4.0),
        }
    }

    #[test]
    fn unlocked_ones_show_their_unlocked_side() {
        let done = shown(info("a"), Some(Some(100)));
        assert_eq!(done.title, "Done it");
        assert_eq!(done.unlocked, Some(UnixTime(100)));
        assert_eq!(done.icon, Some(PathBuf::from("https://x/u")));
        let not = shown(info("a"), None);
        assert_eq!((not.title.as_str(), not.unlocked), ("Do it", None));
        assert_eq!(not.icon, Some(PathBuf::from("https://x/l")));
    }

    #[test]
    fn a_fresh_kept_list_is_used_without_asking() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("ns.json");
        let kept = vec![Kept::from(&info("kept"))];
        std::fs::write(&cache, serde_json::to_vec(&kept).unwrap()).unwrap();
        // A client that can't reach anything: the kept copy answers.
        let list = list(&cubby_epic::Client::new(), "ns", Some(&cache)).unwrap();
        assert_eq!(list[0].name, "kept");
    }
}
