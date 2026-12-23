//! Epic's store-site GraphQL service: achievements (a game's list, public,
//! and an account's progress in it), and a game's store page. None of it
//! is documented; the queries are the store site's own (woctezuma/epic-games-achievements
//! records them).

use serde::Deserialize;

/// The GraphQL service.
pub(crate) const GRAPHQL: &str = "https://website.graphql.epicgames.com/graphql";

/// A game's achievement list, by its namespace (Epic's "sandbox").
pub(crate) const LIST_QUERY: &str = "query Achievement($sandboxId: String!, $locale: String!) { \
     Achievement { productAchievementsRecordBySandbox(sandboxId: $sandboxId, locale: $locale) { \
     achievements { achievement { name hidden unlockedDisplayName lockedDisplayName \
     unlockedDescription lockedDescription unlockedIconLink lockedIconLink XP \
     rarity { percent } } } } } }";

/// An account's progress in one game.
pub(crate) const PROGRESS_QUERY: &str = "query PlayerAchievement($epicAccountId: String!, \
     $sandboxId: String!) { PlayerAchievement { playerAchievementGameRecordsBySandbox(\
     epicAccountId: $epicAccountId, sandboxId: $sandboxId) { records { playerAchievements { \
     playerAchievement { achievementName unlocked unlockDate } } } } } }";

/// The store page of the game in a namespace.
pub(crate) const STORE_PAGE_QUERY: &str = "query StorePage($namespace: String!) { Catalog { \
     catalogNs(namespace: $namespace) { mappings(pageType: \"productHome\") { pageSlug } } } }";

/// The store's product for the game in a namespace, which profiles name
/// games by.
pub(crate) const PRODUCT_QUERY: &str = "query Product($namespace: String!) { Catalog { \
     catalogNs(namespace: $namespace) { mappings(pageType: \"productHome\") { productId } } } }";

/// An account's unlocked achievements in one product, as its profile shows
/// them: readable for friends who don't keep their profile private.
pub(crate) const PROFILE_PROGRESS_QUERY: &str = "query ProfileProgress($epicAccountId: String!, \
     $productId: String!) { PlayerProfile { playerProfile(epicAccountId: $epicAccountId) { \
     productAchievements(productId: $productId) { ... on PlayerProductAchievementsResponseSuccess { \
     data { playerAchievements { playerAchievement { achievementName unlocked unlockDate } } } } } } } }";

/// The product from [`PRODUCT_QUERY`]'s reply.
pub fn product_id_from(json: &str) -> Option<String> {
    let reply: serde_json::Value = serde_json::from_str(json).ok()?;
    reply
        .pointer("/data/Catalog/catalogNs/mappings")?
        .as_array()?
        .iter()
        .find_map(|mapping| mapping.get("productId")?.as_str())
        .map(str::to_owned)
}

/// The unlocked achievements in [`PROFILE_PROGRESS_QUERY`]'s reply; `None`
/// when the profile can't be read (private).
pub fn parse_profile_progress(json: &str) -> Option<Vec<Unlocked>> {
    let reply: serde_json::Value = serde_json::from_str(json).ok()?;
    let list = reply
        .pointer("/data/PlayerProfile/playerProfile/productAchievements/data/playerAchievements")?
        .as_array()?;
    Some(
        list.iter()
            .filter_map(|item| {
                let item = item.get("playerAchievement")?;
                item.get("unlocked")?.as_bool()?.then(|| Unlocked {
                    name: item
                        .get("achievementName")
                        .and_then(|name| name.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    when: item
                        .get("unlockDate")
                        .and_then(|when| when.as_str())
                        .and_then(iso_seconds),
                })
            })
            .collect(),
    )
}

/// The store page's address from [`STORE_PAGE_QUERY`]'s reply; `None` if
/// there's no page (or Epic doesn't know the namespace).
pub(crate) fn store_page_from(json: &str) -> Option<String> {
    let reply: serde_json::Value = serde_json::from_str(json).ok()?;
    let slug = reply
        .pointer("/data/Catalog/catalogNs/mappings")?
        .as_array()?
        .iter()
        .find_map(|mapping| mapping.get("pageSlug")?.as_str())
        .filter(|slug| !slug.is_empty())?;
    Some(format!("https://store.epicgames.com/p/{slug}"))
}

/// One of a game's achievements, as the store lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct AchievementInfo {
    /// Its name, which progress refers to.
    pub name: String,
    /// Hidden until unlocked.
    pub hidden: bool,
    /// What it's called once unlocked.
    pub unlocked_title: String,
    /// What it's called until then.
    pub locked_title: String,
    /// What was done, once unlocked.
    pub unlocked_description: String,
    /// What it asks, until then.
    pub locked_description: String,
    /// Its picture once unlocked.
    pub unlocked_icon: Option<String>,
    /// Its picture until then.
    pub locked_icon: Option<String>,
    /// The experience it's worth.
    pub xp: u32,
    /// How many players have it, as a percentage.
    pub rarity: Option<f32>,
}

/// An achievement the account unlocked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unlocked {
    /// The achievement's name ([`AchievementInfo::name`]).
    pub name: String,
    /// When, in Unix seconds, if Epic says.
    pub when: Option<u64>,
}

#[derive(Deserialize)]
struct Reply<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<GraphError>,
}

#[derive(Deserialize)]
struct GraphError {
    #[serde(default)]
    message: String,
}

fn data<T: for<'a> Deserialize<'a>>(json: &str) -> Result<T, String> {
    let reply: Reply<T> =
        serde_json::from_str(json).map_err(|err| format!("the achievements reply: {err}"))?;
    match (reply.data, reply.errors.first()) {
        (Some(data), None) => Ok(data),
        (_, Some(error)) => Err(format!("the achievements reply: {}", error.message)),
        (None, None) => Err("the achievements reply was empty".into()),
    }
}

#[derive(Deserialize)]
struct ListData {
    #[serde(rename = "Achievement")]
    achievement: ListOuter,
}
#[derive(Deserialize)]
struct ListOuter {
    #[serde(rename = "productAchievementsRecordBySandbox")]
    record: Option<ListRecord>,
}
#[derive(Deserialize)]
struct ListRecord {
    achievements: Option<Vec<ListItem>>,
}
#[derive(Deserialize)]
struct ListItem {
    achievement: RawAchievement,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAchievement {
    name: String,
    #[serde(default)]
    hidden: bool,
    unlocked_display_name: Option<String>,
    locked_display_name: Option<String>,
    unlocked_description: Option<String>,
    locked_description: Option<String>,
    unlocked_icon_link: Option<String>,
    locked_icon_link: Option<String>,
    #[serde(rename = "XP")]
    xp: Option<u32>,
    rarity: Option<Rarity>,
}
#[derive(Deserialize)]
struct Rarity {
    percent: Option<f32>,
}

/// Reads a game's achievement list; empty if it has none.
pub(crate) fn parse_achievements(json: &str) -> Result<Vec<AchievementInfo>, String> {
    let data: ListData = data(json)?;
    let text = |text: Option<String>| text.unwrap_or_default().trim().to_owned();
    let link = |link: Option<String>| link.filter(|link| !link.is_empty());
    Ok(data
        .achievement
        .record
        .and_then(|record| record.achievements)
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            let raw = item.achievement;
            let unlocked_title = text(raw.unlocked_display_name);
            let mut locked_title = text(raw.locked_display_name);
            if locked_title.is_empty() {
                locked_title.clone_from(&unlocked_title);
            }
            AchievementInfo {
                name: raw.name,
                hidden: raw.hidden,
                unlocked_title,
                locked_title,
                unlocked_description: text(raw.unlocked_description),
                locked_description: text(raw.locked_description),
                unlocked_icon: link(raw.unlocked_icon_link),
                locked_icon: link(raw.locked_icon_link),
                xp: raw.xp.unwrap_or(0),
                rarity: raw.rarity.and_then(|rarity| rarity.percent),
            }
        })
        .collect())
}

#[derive(Deserialize)]
struct ProgressData {
    #[serde(rename = "PlayerAchievement")]
    player: ProgressOuter,
}
#[derive(Deserialize)]
struct ProgressOuter {
    #[serde(rename = "playerAchievementGameRecordsBySandbox")]
    records: Option<ProgressRecords>,
}
#[derive(Deserialize)]
struct ProgressRecords {
    records: Option<Vec<ProgressRecord>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressRecord {
    #[serde(default)]
    player_achievements: Vec<ProgressItem>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressItem {
    player_achievement: RawProgress,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProgress {
    achievement_name: String,
    #[serde(default)]
    unlocked: bool,
    unlock_date: Option<String>,
}

/// Reads an account's progress: the achievements it unlocked. A game never
/// played has no record, which reads as none unlocked.
pub(crate) fn parse_progress(json: &str) -> Result<Vec<Unlocked>, String> {
    let data: ProgressData = data(json)?;
    Ok(data
        .player
        .records
        .and_then(|records| records.records)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|record| record.player_achievements)
        .map(|item| item.player_achievement)
        .filter(|progress| progress.unlocked)
        .map(|progress| Unlocked {
            when: progress.unlock_date.as_deref().and_then(iso_seconds),
            name: progress.achievement_name,
        })
        .collect())
}

/// Unix seconds from an ISO 8601 UTC time ("2024-11-01T19:52:00.863Z").
pub(crate) fn iso_seconds(text: &str) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let time = time.trim_end_matches('Z');
    let time = time.split(['+']).next()?;
    let mut time = time.split(':');
    let hour: u64 = time.next()?.parse().ok()?;
    let minute: u64 = time.next()?.parse().ok()?;
    let second: f64 = time.next().unwrap_or("0").parse().ok()?;
    // Days from the civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_cycle - 719_468;
    u64::try_from(days)
        .ok()
        .map(|days| days * 86_400 + hour * 3600 + minute * 60 + second as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_reads_its_unlocked_achievements_in_a_product() {
        assert_eq!(
            product_id_from(
                r#"{"data":{"Catalog":{"catalogNs":{"mappings":[{"productId":"e6bc"}]}}}}"#
            )
            .as_deref(),
            Some("e6bc")
        );
        let json = r#"{"data":{"PlayerProfile":{"playerProfile":{"productAchievements":{"data":{"playerAchievements":[
            {"playerAchievement":{"achievementName":"a","unlocked":true,"unlockDate":"2024-11-01T19:52:00.863Z"}},
            {"playerAchievement":{"achievementName":"b","unlocked":false,"unlockDate":null}}]}}}}}}"#;
        let unlocked = parse_profile_progress(json).unwrap();
        assert_eq!(unlocked.len(), 1);
        assert_eq!(unlocked[0].name, "a");
        assert!(unlocked[0].when.is_some());
        let private =
            r#"{"errors":[{"message":"403"}],"data":{"PlayerProfile":{"playerProfile":null}}}"#;
        assert_eq!(parse_profile_progress(private), None);
    }

    #[test]
    fn a_store_page_reads_from_its_slug() {
        let json =
            r#"{"data":{"Catalog":{"catalogNs":{"mappings":[{"pageSlug":"hand-of-fate-2"}]}}}}"#;
        assert_eq!(
            store_page_from(json).as_deref(),
            Some("https://store.epicgames.com/p/hand-of-fate-2")
        );
        let none = r#"{"data":{"Catalog":{"catalogNs":{"mappings":[]}}}}"#;
        assert_eq!(store_page_from(none), None);
        assert_eq!(store_page_from(r#"{"errors":[{"message":"404"}]}"#), None);
    }

    #[test]
    fn a_list_reads_with_titles_icons_and_rarity() {
        let json = r#"{"data":{"Achievement":{"productAchievementsRecordBySandbox":{"achievements":[
            {"achievement":{"name":"A1","hidden":false,"unlockedDisplayName":"The Fool",
             "lockedDisplayName":"","unlockedDescription":"Completed it.","lockedDescription":"Complete it.",
             "unlockedIconLink":"https://x/u","lockedIconLink":"https://x/l","XP":15,"rarity":{"percent":12.5}}},
            {"achievement":{"name":"A2","hidden":true,"unlockedDisplayName":"Secret","lockedDisplayName":"Secret",
             "unlockedDescription":"","lockedDescription":"","unlockedIconLink":null,"lockedIconLink":"",
             "XP":null,"rarity":null}}]}}}}"#;
        let list = parse_achievements(json).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0].locked_title, "The Fool",
            "a blank locked name uses the unlocked one"
        );
        assert_eq!(list[0].rarity, Some(12.5));
        assert_eq!(list[0].xp, 15);
        assert!(list[1].hidden && list[1].unlocked_icon.is_none() && list[1].locked_icon.is_none());
    }

    #[test]
    fn a_game_without_achievements_reads_as_none() {
        let json = r#"{"data":{"Achievement":{"productAchievementsRecordBySandbox":{"productId":null,"achievements":null}}}}"#;
        assert!(parse_achievements(json).unwrap().is_empty());
        let errors = r#"{"data":null,"errors":[{"message":"nope"}]}"#;
        assert!(parse_achievements(errors).unwrap_err().contains("nope"));
    }

    #[test]
    fn progress_reads_only_what_was_unlocked() {
        let json = r#"{"data":{"PlayerAchievement":{"playerAchievementGameRecordsBySandbox":{"records":[
            {"playerAchievements":[
              {"playerAchievement":{"achievementName":"10","unlocked":true,"unlockDate":"2024-11-01T19:52:00.863Z"}},
              {"playerAchievement":{"achievementName":"11","unlocked":false,"unlockDate":null}}]}]}}}}"#;
        let unlocked = parse_progress(json).unwrap();
        assert_eq!(
            unlocked,
            vec![Unlocked {
                name: "10".into(),
                when: Some(1_730_490_720)
            }]
        );
        let never = r#"{"data":{"PlayerAchievement":{"playerAchievementGameRecordsBySandbox":{"records":null}}}}"#;
        assert!(parse_progress(never).unwrap().is_empty());
    }
}
