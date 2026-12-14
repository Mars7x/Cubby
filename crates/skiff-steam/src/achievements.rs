//! A game's achievements, and an account's progress in them.
//!
//! - **What there is:** `Player.GetGameAchievements`, with each one's name,
//!   description, icons (locked and unlocked), whether it's hidden, and how
//!   many players have it.
//! - **Who has what:** `ClientGetUserStats`, for the account or a friend.
//!   Steam keeps achievements as bits of stats: its schema (binary
//!   KeyValues) names each stat's bits, and each stat's block holds one
//!   unlock time per bit (0: locked).

use crate::kv::{self, Value};
use crate::proto::{self, emsg};
use crate::session::Session;
use crate::{Error, Result};
use std::collections::HashMap;

/// Where achievements' icons are, before the app and the icon's name.
const ICONS: &str = "https://cdn.akamai.steamstatic.com/steamcommunity/public/images/apps";

/// One achievement of a game.
#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    /// Its name in the game (`ACH_WIN_ONE_GAME`).
    pub id: String,
    /// What it's called.
    pub title: String,
    /// What it asks.
    pub description: String,
    /// Hidden until unlocked.
    pub hidden: bool,
    /// How many players have it, as a percentage.
    pub rarity: Option<f32>,
    /// Its icon once unlocked.
    pub icon_url: Option<String>,
    /// Its icon while locked.
    pub locked_icon_url: Option<String>,
}

/// A game's achievements, in Steam's order; empty if it has none.
pub fn game_achievements(session: &Session, appid: u32) -> Result<Vec<Achievement>> {
    let answer: proto::GetGameAchievementsResponse = session.connection.call(
        "Player.GetGameAchievements#1",
        &proto::GetGameAchievementsRequest {
            appid: Some(appid),
            language: Some("english".into()),
        },
        true,
    )?;
    let icon = |name: Option<String>| {
        name.filter(|name| !name.is_empty())
            .map(|name| format!("{ICONS}/{appid}/{name}"))
    };
    Ok(answer
        .achievements
        .into_iter()
        .filter_map(|achievement| {
            Some(Achievement {
                id: achievement.internal_name?,
                title: achievement.localized_name.unwrap_or_default(),
                description: achievement.localized_desc.unwrap_or_default(),
                hidden: achievement.hidden.unwrap_or(false),
                rarity: achievement
                    .player_percent_unlocked
                    .and_then(|percent| percent.parse().ok()),
                icon_url: icon(achievement.icon),
                locked_icon_url: icon(achievement.icon_gray),
            })
        })
        .collect())
}

/// How far `steamid` is through each of `appids`' achievements: unlocked
/// and in all, by app. Apps with none are left out.
pub fn progress(
    session: &Session,
    steamid: u64,
    appids: &[u32],
) -> Result<HashMap<u32, (u32, u32)>> {
    if appids.is_empty() {
        return Ok(HashMap::new());
    }
    let answer: proto::GetAchievementsProgressResponse = session.connection.call(
        "Player.GetAchievementsProgress#1",
        &proto::GetAchievementsProgressRequest {
            steamid: Some(steamid),
            language: Some("english".into()),
            appids: appids.to_vec(),
        },
        true,
    )?;
    Ok(answer
        .achievement_progress
        .into_iter()
        .filter_map(|progress| {
            let total = progress.total.unwrap_or(0);
            (total > 0).then_some((progress.appid?, (progress.unlocked.unwrap_or(0), total)))
        })
        .collect())
}

/// When `steamid` unlocked each of a game's achievements, by its name in
/// the game; those not unlocked are left out.
pub fn unlocked(session: &Session, appid: u32, steamid: u64) -> Result<HashMap<String, u32>> {
    let answers: Vec<proto::GetUserStatsResponse> = session.connection.request(
        emsg::CLIENT_GET_USER_STATS,
        &proto::GetUserStats {
            game_id: Some(u64::from(appid)),
            crc_stats: Some(0),
            schema_local_version: Some(-1),
            steam_id_for_user: Some(steamid),
        },
        |_| false,
    )?;
    let answer = answers
        .into_iter()
        .next()
        .ok_or_else(|| Error::Protocol("no answer for the stats".into()))?;
    match answer.eresult.unwrap_or(2) {
        1 => {}
        result => {
            return Err(Error::Refused {
                result,
                message: "Steam has no stats for that game and account".into(),
            });
        }
    }
    let schema = answer
        .schema
        .as_deref()
        .and_then(kv::parse_binary)
        .ok_or_else(|| Error::Protocol("the stats' schema can't be read".into()))?;
    Ok(unlocked_from(&schema, &answer.achievement_blocks))
}

/// Each achievement's unlock time, from the schema's bits and the blocks'
/// times.
fn unlocked_from(schema: &Value, blocks: &[proto::AchievementBlock]) -> HashMap<String, u32> {
    // The schema's one top-level block is the app's.
    let Some(stats) = schema
        .entries()
        .next()
        .and_then(|(_, app)| app.block("stats"))
    else {
        return HashMap::new();
    };
    let mut found = HashMap::new();
    for block in blocks {
        let Some(stat) = block
            .achievement_id
            .and_then(|id| stats.block(&id.to_string()))
        else {
            continue;
        };
        let Some(bits) = stat.block("bits") else {
            continue;
        };
        for (bit, at) in block.unlock_time.iter().enumerate() {
            if *at == 0 {
                continue;
            }
            if let Some(name) = bits
                .block(&bit.to_string())
                .and_then(|bit| bit.text("name"))
            {
                found.insert(name.to_owned(), *at);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_times_are_matched_to_names_by_their_bits() {
        let schema = kv::parse(
            r#""620" { "stats" {
                "1" { "type" "4" "bits" {
                    "0" { "name" "ACH_FIRST" }
                    "1" { "name" "ACH_SECOND" }
                    "2" { "name" "ACH_THIRD" }
                } }
            } }"#,
        )
        .unwrap();
        let blocks = [proto::AchievementBlock {
            achievement_id: Some(1),
            unlock_time: vec![1_700_000_000, 0, 1_800_000_000],
        }];
        let found = unlocked_from(&schema, &blocks);
        assert_eq!(found.len(), 2);
        assert_eq!(found["ACH_FIRST"], 1_700_000_000);
        assert_eq!(found["ACH_THIRD"], 1_800_000_000);
    }
}
