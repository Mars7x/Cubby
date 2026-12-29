//! A game's branches (option DH): its public version and its betas, the
//! one Cubby installs it from, and beta codes. A branch behind a code shows
//! once its code is given; the key Steam gives for it is kept, to ask for
//! the branch's depots each time. Choosing a branch updates the game to it.
//!
//! Only games Cubby installed have a branch to choose: the Steam client
//! keeps its own installs' branches.

use super::{appid, steam_error};
use crate::Service;
use cubby_core::{GameId, InstallState, JobKind};
use cubby_proto::{Branch, Branches, Error, ErrorKind, Event, Response};
use cubby_steam::content::{Content, PUBLIC};
use cubby_steam::pics::AppInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A game's branch, where it isn't the public one, and its beta keys.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Choice {
    /// The branch it installs from; `None`: the public one.
    #[serde(default)]
    chosen: Option<String>,
    /// The keys beta codes gave, by branch, in hexadecimal.
    #[serde(default)]
    keys: BTreeMap<String, String>,
    /// The language it installs; `None`: English.
    #[serde(default)]
    language: Option<String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The branches of `content` to offer: those open to all, and those whose
/// code was given; and whether some are still behind a code.
fn offered(content: &Content, choice: &Choice) -> (Vec<Branch>, bool) {
    let mut locked = false;
    let list = content
        .branches
        .iter()
        .filter(|branch| {
            let open = !branch.needs_code || choice.keys.contains_key(&branch.name);
            locked |= !open;
            open
        })
        .map(|branch| Branch {
            name: branch.name.clone(),
            description: branch.description.clone(),
        })
        .collect();
    (list, locked)
}

impl Service {
    /// `appid`'s branch choice.
    fn steam_choice(&self, appid: u32) -> Choice {
        self.steam()
            .saved
            .branches
            .get(&appid)
            .cloned()
            .unwrap_or_default()
    }

    /// What `info`'s game installs from its chosen branch: a branch behind
    /// a code asks Steam for its depots with the code's key.
    pub(crate) fn steam_content(
        &self,
        session: &cubby_steam::Session,
        info: &AppInfo,
    ) -> Result<Content, Error> {
        let choice = self.steam_choice(info.appid);
        let branch = choice.chosen.as_deref().unwrap_or(PUBLIC);
        let private = match choice.keys.get(branch).and_then(|key| unhex(key)) {
            Some(key) => Some(
                cubby_steam::pics::private_branch(session, info.appid, branch, &key)
                    .map_err(steam_error)?,
            ),
            None => None,
        };
        Ok(Content::of_branch(info, branch, private.as_ref()))
    }

    pub(crate) fn steam_info(
        &self,
        game: &GameId,
    ) -> Result<(cubby_steam::Session, AppInfo), Error> {
        let appid = appid(game)?;
        let session = self.steam_session()?.ok_or_else(super::signed_out)?;
        let info = cubby_steam::pics::app_info(&session, &[appid])
            .map_err(steam_error)?
            .into_iter()
            .next()
            .ok_or_else(|| Error::new(ErrorKind::Store, "Steam has no details of that game"))?;
        Ok((session, info))
    }

    /// The language `appid` installs: the one chosen, else English.
    pub(crate) fn steam_language(&self, appid: u32) -> String {
        self.steam_choice(appid)
            .language
            .unwrap_or_else(|| "english".to_owned())
    }

    /// `game`'s branches and languages (`Request::Branches`), for a game
    /// Cubby installed.
    pub(crate) fn steam_branches(&self, game: &GameId) -> Result<Response, Error> {
        if !self.steam_installed_here(game) {
            return Ok(Response::Branches(None));
        }
        let (_, info) = self.steam_info(game)?;
        let choice = self.steam_choice(info.appid);
        let content = Content::of(&info);
        let (list, locked) = offered(&content, &choice);
        let system = match self.steam_record(game) {
            Some(record) if !record.windows => "linux",
            _ => "windows",
        };
        Ok(Response::Branches(Some(Branches {
            list,
            chosen: choice.chosen.unwrap_or_else(|| PUBLIC.to_owned()),
            locked,
            languages: content.languages(system),
            language: choice.language.unwrap_or_else(|| "english".to_owned()),
        })))
    }

    /// Installs `game`'s files in `language` from now on
    /// (`Request::ChooseLanguage`): an update moves it there.
    pub(crate) fn steam_choose_language(
        &self,
        game: &GameId,
        language: &str,
    ) -> Result<Response, Error> {
        if !self.steam_installed_here(game) {
            return Err(Error::new(
                ErrorKind::WrongState,
                "only a game Cubby installed has a language to choose",
            ));
        }
        let appid = appid(game)?;
        let mut choice = self.steam_choice(appid);
        let was = choice
            .language
            .clone()
            .unwrap_or_else(|| "english".to_owned());
        if was == language {
            return Ok(Response::Done);
        }
        choice.language = (language != "english").then(|| language.to_owned());
        {
            let mut steam = self.steam();
            steam.saved.branches.insert(appid, choice);
            steam
                .save()
                .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        }
        crate::util::lock(&self.services.steam.sizes).retain(|(known, _), _| known != game);
        self.queue(JobKind::Update { game: game.clone() })
    }

    /// Installs `game` from `branch` from now on (`Request::ChooseBranch`):
    /// an update moves it there.
    pub(crate) fn steam_choose_branch(
        &self,
        game: &GameId,
        branch: &str,
    ) -> Result<Response, Error> {
        if !self.steam_installed_here(game) {
            return Err(Error::new(
                ErrorKind::WrongState,
                "only a game Cubby installed has a branch to choose",
            ));
        }
        let (_, info) = self.steam_info(game)?;
        let mut choice = self.steam_choice(info.appid);
        let (list, _) = offered(&Content::of(&info), &choice);
        if !list.iter().any(|offered| offered.name == branch) {
            return Err(Error::new(
                ErrorKind::Store,
                format!("{branch} isn’t one of its branches"),
            ));
        }
        let was = choice.chosen.clone().unwrap_or_else(|| PUBLIC.to_owned());
        if was == branch {
            return Ok(Response::Done);
        }
        choice.chosen = (branch != PUBLIC).then(|| branch.to_owned());
        {
            let mut steam = self.steam();
            steam.saved.branches.insert(info.appid, choice);
            steam
                .save()
                .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        }
        // Its sizes were the old branch's.
        crate::util::lock(&self.services.steam.sizes).retain(|(known, _), _| known != game);
        self.queue(JobKind::Update { game: game.clone() })
    }

    /// A beta code for `game` (`Request::UnlockBranches`): the keys of the
    /// branches it opens are kept.
    pub(crate) fn steam_unlock_branches(
        &self,
        game: &GameId,
        code: &str,
    ) -> Result<Response, Error> {
        let (session, info) = self.steam_info(game)?;
        let unlocked = cubby_steam::pics::unlock_branches(&session, info.appid, code.trim())
            .map_err(steam_error)?;
        if unlocked.is_empty() {
            return Err(Error::new(
                ErrorKind::Store,
                "That code doesn’t open any of its branches",
            ));
        }
        {
            let mut steam = self.steam();
            let choice = steam.saved.branches.entry(info.appid).or_default();
            for (branch, key) in unlocked {
                choice.keys.insert(branch, hex(&key));
            }
            steam
                .save()
                .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        }
        self.steam_branches(game)
    }

    /// Why `game` can't start yet, if it isn't out: a pre-load, its files
    /// here before release ("It's out on March 12, 2027").
    pub(crate) fn steam_not_out_yet(&self, game: &GameId) -> Option<String> {
        let (_, info) = self.steam_info(game).ok()?;
        let common = info.info.block("common")?;
        let state = common.text("releasestate").unwrap_or("released");
        if !matches!(state, "preloadonly" | "prerelease") {
            return None;
        }
        let day = common
            .text("steam_release_date")
            .and_then(|at| at.parse::<i64>().ok())
            .filter(|at| *at > 0)
            .map(day_of);
        Some(match day {
            Some(day) => format!("It’s out on {day}: it can be played from then"),
            None => "It isn’t out yet: it can be played once it is".to_owned(),
        })
    }

    /// Marks the games Cubby installed whose branch has a newer build than
    /// theirs as having an update, as Epic's are.
    pub(crate) fn check_steam_updates(&self, session: &cubby_steam::Session) -> Result<(), Error> {
        let here: Vec<u32> = self
            .steam_installed_by_cubby()
            .iter()
            .filter_map(|game| appid(game).ok())
            .collect();
        if here.is_empty() {
            return Ok(());
        }
        let infos = cubby_steam::pics::app_info(session, &here).map_err(steam_error)?;
        self.repair_steam_launches(&infos);
        self.split_steam_dlc(&infos);
        let builds: BTreeMap<u32, String> = infos
            .iter()
            .map(|info| {
                let choice = self.steam_choice(info.appid);
                let branch = choice.chosen.as_deref().unwrap_or(PUBLIC);
                (info.appid, Content::of_branch(info, branch, None).build)
            })
            .filter(|(_, build)| !build.is_empty())
            .collect();
        let changed = self.edit_library(|entries| {
            entries
                .values_mut()
                .filter_map(|entry| {
                    let latest = builds.get(&appid(&entry.game.id).ok()?)?;
                    let InstallState::Installed(installation) = &mut entry.game.install else {
                        return None;
                    };
                    let update = (*latest != installation.version).then(|| latest.clone());
                    if installation.update == update {
                        return None;
                    }
                    installation.update = update;
                    Some(entry.game.clone())
                })
                .collect::<Vec<_>>()
        })?;
        for game in changed {
            self.publish(Event::GameChanged(Box::new(game)));
        }
        self.queue_updates();
        Ok(())
    }
}

/// A day as words ("March 12, 2027"), from Unix seconds, in UTC.
fn day_of(at: i64) -> String {
    // Days to a civil date (Howard Hinnant's algorithm).
    let days = at.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_release_day_reads_as_words() {
        // 12 March 2027, 00:00 UTC.
        assert_eq!(super::day_of(1_804_809_600), "March 12, 2027");
        assert_eq!(super::day_of(0), "January 1, 1970");
    }

    use super::*;

    #[test]
    fn branches_behind_a_code_show_once_it_is_given() {
        let branch = |name: &str, needs_code| cubby_steam::content::Branch {
            name: name.into(),
            needs_code,
            ..Default::default()
        };
        let content = Content {
            branches: vec![
                branch("public", false),
                branch("beta", false),
                branch("qa", true),
            ],
            ..Default::default()
        };
        let names = |list: &[Branch]| list.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        let (list, locked) = offered(&content, &Choice::default());
        assert_eq!(names(&list), ["public", "beta"]);
        assert!(locked);
        let mut choice = Choice::default();
        choice.keys.insert("qa".into(), hex(&[1, 2, 255]));
        let (list, locked) = offered(&content, &choice);
        assert_eq!(names(&list), ["public", "beta", "qa"]);
        assert!(!locked);
        assert_eq!(unhex(&choice.keys["qa"]), Some(vec![1, 2, 255]));
    }
}
