//! The account's games, with their store details and pictures.
//!
//! - **What's owned:** `Player.GetOwnedGames`, with the free games the
//!   account has played and those shared with it by its family, and each
//!   game's playtime.
//! - **Store details:** `StoreBrowse.GetItems`, in batches: the kind of app
//!   (a game, or a tool or soundtrack), its systems, short description and
//!   pictures. New apps' pictures have hashed names, which only this gives.

use crate::proto;
use crate::session::Session;
use crate::{Error, Result};

/// Where store pictures are, before an asset's path.
const ASSETS: &str = "https://shared.akamai.steamstatic.com/store_item_assets/";

/// Asked for in batches of this many.
const BATCH: usize = 50;

/// A game the account can play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedGame {
    /// Its app id.
    pub appid: u32,
    /// Its name.
    pub name: String,
    /// Minutes played, on every system.
    pub minutes_played: u32,
    /// When last played, in Unix seconds (0: never).
    pub last_played: u32,
    /// Its small square icon.
    pub icon_url: Option<String>,
    /// Shared by someone in the account's family, rather than owned.
    pub family_shared: bool,
    /// It has stats (and so achievements) others may see.
    pub has_stats: bool,
}

/// What the store says of an app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreDetails {
    /// Whether Steam shows this item in the account's storefront.
    pub visible: bool,
    /// Its app id.
    pub appid: u32,
    /// Its name in the store.
    pub name: String,
    /// It's a game (or a demo or mod), rather than a tool, video or
    /// soundtrack.
    pub is_game: bool,
    /// Its short description.
    pub description: Option<String>,
    /// It has a Windows build.
    pub windows: bool,
    /// It has a Linux build.
    pub linux: bool,
    /// Its store page.
    pub store_page: Option<String>,
    /// Portrait box art, 600 by 900.
    pub cover_url: Option<String>,
    /// Wide key art for the game page.
    pub hero_url: Option<String>,
    /// The store's wide header, when there's no key art.
    pub header_url: Option<String>,
}

/// The account's games.
pub fn owned_games(session: &Session) -> Result<Vec<OwnedGame>> {
    owned_games_of(session, session.steamid)
}

/// The games the account's licenses hold that `owned` doesn't, as their
/// product info names them, never played; and the other apps those
/// licenses hold that aren't games (DLC, tools, soundtracks), to not ask
/// about again. Apps in `known` aren't asked about.
///
/// `Player.GetOwnedGames` leaves out a free game added to the account
/// and never played (Doki Doki Literature Club), whatever it's asked; the
/// licenses, as the Steam client reads them, don't.
pub fn licensed_games(
    session: &Session,
    owned: &[OwnedGame],
    known: &std::collections::HashSet<u32>,
) -> Result<(Vec<OwnedGame>, Vec<u32>)> {
    let listed: std::collections::HashSet<u32> = owned.iter().map(|game| game.appid).collect();
    let missing: Vec<u32> = crate::pics::licensed_apps(session, &session.licenses)?
        .into_iter()
        .filter(|appid| !listed.contains(appid) && !known.contains(appid))
        .collect();
    let mut games = Vec::new();
    let mut not_games = Vec::new();
    for batch in missing.chunks(BATCH * 4) {
        for app in crate::pics::app_info(session, batch)? {
            let common = app.info.block("common");
            let kind = common
                .and_then(|common| common.text("type"))
                .unwrap_or_default();
            if !kind.eq_ignore_ascii_case("game") {
                not_games.push(app.appid);
                continue;
            }
            games.push(OwnedGame {
                appid: app.appid,
                name: common
                    .and_then(|common| common.text("name"))
                    .unwrap_or_default()
                    .to_owned(),
                minutes_played: 0,
                last_played: 0,
                icon_url: common
                    .and_then(|common| common.text("icon"))
                    .filter(|hash| !hash.is_empty())
                    .map(|hash| icon_url(app.appid, hash)),
                family_shared: false,
                has_stats: false,
            });
        }
    }
    Ok((games, not_games))
}

/// Someone's games, as far as their profile shows them (a friend's may be
/// private: none).
pub fn owned_games_of(session: &Session, steamid: u64) -> Result<Vec<OwnedGame>> {
    let owned: proto::GetOwnedGamesResponse = session.connection.call(
        "Player.GetOwnedGames#1",
        &proto::GetOwnedGamesRequest {
            steamid: Some(steamid),
            include_appinfo: Some(true),
            include_played_free_games: Some(true),
            include_free_sub: Some(true),
            skip_unvetted_apps: Some(false),
            language: Some("english".into()),
            include_family_licenses: Some(true),
        },
        true,
    )?;
    Ok(owned
        .games
        .into_iter()
        .filter_map(|game| {
            let appid = u32::try_from(game.appid?).ok()?;
            Some(OwnedGame {
                appid,
                name: game.name.unwrap_or_default(),
                minutes_played: game.playtime_forever.unwrap_or(0).max(0) as u32,
                last_played: game.rtime_last_played.unwrap_or(0),
                icon_url: game
                    .img_icon_url
                    .filter(|hash| !hash.is_empty())
                    .map(|hash| icon_url(appid, &hash)),
                family_shared: game.family_shared.unwrap_or(false),
                has_stats: game.has_community_visible_stats.unwrap_or(false),
            })
        })
        .collect())
}

fn icon_url(appid: u32, hash: &str) -> String {
    format!("https://media.steampowered.com/steamcommunity/public/images/apps/{appid}/{hash}.jpg")
}

/// What the store says of `appids`, in the account's `country`. An app the
/// store doesn't list is left out.
pub fn store_details(
    session: &Session,
    appids: &[u32],
    country: Option<&str>,
) -> Result<Vec<StoreDetails>> {
    let mut details = Vec::new();
    for batch in appids.chunks(BATCH) {
        let items: proto::GetItemsResponse = session.connection.call(
            "StoreBrowse.GetItems#1",
            &proto::GetItemsRequest {
                ids: batch
                    .iter()
                    .map(|appid| proto::StoreItemId {
                        appid: Some(*appid),
                    })
                    .collect(),
                context: Some(proto::StoreBrowseContext {
                    language: Some("english".into()),
                    country_code: Some(country.unwrap_or("US").to_owned()),
                }),
                data_request: Some(proto::StoreBrowseItemDataRequest {
                    include_assets: Some(true),
                    include_platforms: Some(true),
                    include_basic_info: Some(true),
                }),
            },
            true,
        )?;
        details.extend(items.store_items.into_iter().filter_map(read_item));
    }
    Ok(details)
}

fn read_item(item: proto::StoreItem) -> Option<StoreDetails> {
    // EResult OK; an app the store can't show answers otherwise.
    if item.success.is_some_and(|success| success != 1) {
        return None;
    }
    let appid = item.appid?;
    let assets = item.assets.unwrap_or_default();
    let format = assets.asset_url_format.clone().unwrap_or_default();
    let asset = |two_x: &Option<String>, one_x: &Option<String>| {
        let name = two_x.as_ref().or(one_x.as_ref())?;
        (!format.is_empty()).then(|| format!("{ASSETS}{}", format.replace("${FILENAME}", name)))
    };
    let platforms = item.platforms.unwrap_or_default();
    Some(StoreDetails {
        visible: item.visible.unwrap_or(false),
        appid,
        name: item.name.unwrap_or_default(),
        // EStoreAppType: Game 0, Demo 1, Mod 2.
        is_game: matches!(item.r#type.unwrap_or(0), 0..=2),
        description: item
            .basic_info
            .and_then(|info| info.short_description)
            .map(|text| unescape(&text))
            .filter(|text| !text.is_empty()),
        windows: platforms.windows.unwrap_or(false),
        linux: platforms.steamos_linux.unwrap_or(false),
        store_page: item
            .store_url_path
            .filter(|path| !path.is_empty())
            .map(|path| {
                format!(
                    "https://store.steampowered.com/{}",
                    path.trim_start_matches('/')
                )
            }),
        cover_url: asset(&assets.library_capsule_2x, &assets.library_capsule),
        hero_url: asset(&assets.library_hero_2x, &assets.library_hero),
        header_url: asset(&None, &assets.header),
    })
}

/// The store's text with its HTML entities read.
fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Where an app's pictures were before names were hashed: still there for
/// most older apps, including some the store no longer lists. Covers, best
/// first, then key art.
pub fn unhashed_pictures(appid: u32) -> (Vec<String>, Vec<String>) {
    let at = |name: &str| format!("{ASSETS}steam/apps/{appid}/{name}");
    (
        vec![at("library_600x900_2x.jpg"), at("library_600x900.jpg")],
        vec![at("library_hero.jpg")],
    )
}

/// A picture's bytes.
pub fn picture(url: &str) -> Result<Vec<u8>> {
    let mut reply = crate::http::agent()
        .get(url)
        .call()
        .map_err(crate::http::error)?;
    reply
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|err| Error::Network(err.to_string()))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_title_matches_only_the_app_of_that_name() {
        let found: serde_json::Value = serde_json::json!({"items": [
            {"type": "app", "name": "Stellar Blade™ Deluxe Pack", "id": 3596170},
            {"type": "app", "name": "Stellar Blade™", "id": 3489700},
        ]});
        assert_eq!(matching_app(&found, "stellar blade"), Some(3489700));
        assert_eq!(matching_app(&found, "Stellar"), None);
        assert_eq!(matching_app(&found, "™"), None);
    }

    use super::*;

    #[test]
    fn hashed_pictures_are_found_from_the_format() {
        let item = proto::StoreItem {
            success: Some(1),
            appid: Some(620),
            name: Some("Portal 2".into()),
            r#type: Some(0),
            store_url_path: Some("app/620/Portal_2/".into()),
            basic_info: Some(proto::StoreBasicInfo {
                short_description: Some("Puzzles &amp; portals".into()),
            }),
            assets: Some(proto::StoreAssets {
                asset_url_format: Some("steam/apps/620/${FILENAME}?t=1".into()),
                library_capsule: Some("abc/library_600x900.jpg".into()),
                library_capsule_2x: Some("abc/library_600x900_2x.jpg".into()),
                library_hero: Some("def/library_hero.jpg".into()),
                ..Default::default()
            }),
            platforms: Some(proto::StorePlatforms {
                windows: Some(true),
                mac: Some(false),
                steamos_linux: Some(true),
            }),
            ..Default::default()
        };
        let details = read_item(item).unwrap();
        assert_eq!(
            details.cover_url.as_deref(),
            Some(
                "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/620/abc/library_600x900_2x.jpg?t=1"
            )
        );
        assert!(
            details
                .hero_url
                .unwrap()
                .ends_with("def/library_hero.jpg?t=1")
        );
        assert_eq!(details.description.as_deref(), Some("Puzzles & portals"));
        assert_eq!(
            details.store_page.as_deref(),
            Some("https://store.steampowered.com/app/620/Portal_2/")
        );
        assert!(details.is_game && details.windows && details.linux);
    }

    #[test]
    fn tools_and_soundtracks_arent_games() {
        let item = |kind| proto::StoreItem {
            appid: Some(1),
            r#type: Some(kind),
            ..Default::default()
        };
        assert!(read_item(item(1)).unwrap().is_game);
        assert!(!read_item(item(13)).unwrap().is_game);
        assert!(!read_item(item(11)).unwrap().is_game);
    }
}

/// Whether Valve's Steam Deck testing found `appid`'s anti-cheat keeps it
/// off Linux: `None` where it hasn't been tested.
pub fn deck_anticheat_blocked(appid: u32) -> Result<Option<bool>> {
    let text = crate::http::agent()
        .get(&format!(
            "https://store.steampowered.com/saleaction/ajaxgetdeckappcompatibilityreport?nAppID={appid}&l=english"
        ))
        .call()
        .map_err(crate::http::error)?
        .body_mut()
        .read_to_string()
        .map_err(|err| Error::Network(err.to_string()))?;
    let report: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| Error::Protocol(err.to_string()))?;
    let results = &report["results"];
    // 0: not tested.
    if results["resolved_category"].as_u64().unwrap_or(0) == 0 {
        return Ok(None);
    }
    Ok(Some(results["resolved_items"].as_array().is_some_and(
        |items| {
            items.iter().any(|item| {
                item["loc_token"]
                    .as_str()
                    .is_some_and(|token| token.contains("AntiCheat"))
            })
        },
    )))
}

/// What `appid`'s store page says of its anti-cheat: the systems it names,
/// and whether it says one runs in the kernel (Valve asks developers to
/// say so). Nothing where the page says nothing.
pub fn store_anticheat(appid: u32) -> Result<StorePage> {
    let page = crate::http::agent()
        .get(&format!(
            "https://store.steampowered.com/app/{appid}/?l=english"
        ))
        // Past the age check, which would show in place of the page.
        .header(
            "Cookie",
            "birthtime=0; lastagecheckage=1-0-1990; mature_content=1; wants_mature_content=1",
        )
        .call()
        .map_err(crate::http::error)?
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|err| Error::Network(err.to_string()))?;
    let (anticheat, kernel) = anticheat_on_page(&page);
    Ok(StorePage { anticheat, kernel })
}

/// What a game's store page says of its anti-cheat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePage {
    /// The anti-cheat it names.
    pub anticheat: Vec<String>,
    /// It says one runs in the kernel.
    pub kernel: bool,
}

/// The anti-cheat a store page's HTML names, and whether it says kernel.
fn anticheat_on_page(page: &str) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    let mut kernel = false;
    for section in page.split("class=\"anticheat_section").skip(1) {
        let section = section
            .split("class=\"DRM_notice\"")
            .next()
            .unwrap_or(section);
        kernel |= section.contains("Kernel Level");
        for named in section.split("class=\"anticheat_name\">").skip(1) {
            let name = named.split('<').next().unwrap_or_default().trim();
            if !name.is_empty() && !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        }
    }
    (names, kernel)
}

/// ProtonDB's summary rating of `appid` ("platinum", "gold"…), from its
/// public reports; `None` where it has none.
pub fn protondb_tier(appid: u32) -> Result<Option<String>> {
    let reply = crate::http::agent()
        .get(&format!(
            "https://www.protondb.com/api/v1/reports/summaries/{appid}.json"
        ))
        .call();
    let mut reply = match reply {
        Ok(reply) => reply,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(err) => return Err(crate::http::error(err)),
    };
    let text = reply
        .body_mut()
        .read_to_string()
        .map_err(|err| Error::Network(err.to_string()))?;
    let summary: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| Error::Protocol(err.to_string()))?;
    Ok(summary
        .get("tier")
        .and_then(|tier| tier.as_str())
        .filter(|tier| !tier.is_empty() && *tier != "pending")
        .map(str::to_owned))
}

/// The app the store calls `title`, ignoring case, spacing, punctuation
/// and marks such as ™: its id. The store's public search, needing no
/// account; only a name that matches is taken, so a game of the user's own
/// gets no stranger's pictures.
pub fn find_app(title: &str) -> Result<Option<u32>> {
    let text = crate::http::agent()
        .get("https://store.steampowered.com/api/storesearch/")
        .query("term", title)
        .query("l", "english")
        .query("cc", "US")
        .call()
        .map_err(crate::http::error)?
        .body_mut()
        .read_to_string()
        .map_err(|err| Error::Network(err.to_string()))?;
    let found: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| Error::Protocol(err.to_string()))?;
    Ok(matching_app(&found, title))
}

/// The first app in a store search's answer named `title`.
fn matching_app(found: &serde_json::Value, title: &str) -> Option<u32> {
    let wanted = plain_name(title);
    if wanted.is_empty() {
        return None;
    }
    found
        .get("items")?
        .as_array()?
        .iter()
        .filter(|item| item.get("type").and_then(|kind| kind.as_str()) == Some("app"))
        .find(|item| {
            item.get("name")
                .and_then(|name| name.as_str())
                .is_some_and(|name| plain_name(name) == wanted)
        })
        .and_then(|item| item.get("id")?.as_u64())
        .and_then(|id| u32::try_from(id).ok())
}

/// A name with only its letters and digits, in lower case.
fn plain_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A game on the account's wishlist, with what it costs now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wished {
    /// Its app id.
    pub appid: u32,
    /// Its name.
    pub name: String,
    /// When it was added, in Unix seconds.
    pub added: u32,
    /// Its price now, as the store writes it ("£7.99"); `None` where it
    /// has none (not out yet, or free).
    pub price: Option<String>,
    /// Its price before the discount, where it's discounted.
    pub was: Option<String>,
    /// The discount, in percent; 0 when there's none.
    pub discount: u32,
    /// When the discount ends, in Unix seconds, if the store says.
    pub sale_ends: Option<u32>,
    /// Its small capsule picture (184×69).
    pub picture: Option<String>,
}

/// The account's wishlist, the store's prices for the account's
/// `country`, in the store's order of the user's priorities.
pub fn wishlist(session: &Session) -> Result<Vec<Wished>> {
    let answer: proto::GetWishlistResponse = session.connection.call(
        "Wishlist.GetWishlist#1",
        &proto::GetWishlistRequest {
            steamid: Some(session.steamid),
        },
        true,
    )?;
    let mut entries: Vec<(u32, u32, u32)> = answer
        .items
        .into_iter()
        .filter_map(|item| {
            Some((
                item.appid?,
                item.priority.unwrap_or(u32::MAX),
                item.date_added.unwrap_or(0),
            ))
        })
        .collect();
    entries.sort_by_key(|(_, priority, _)| *priority);
    let mut found = Vec::new();
    for batch in entries.chunks(BATCH) {
        let items: proto::GetItemsResponse = session.connection.call(
            "StoreBrowse.GetItems#1",
            &proto::GetItemsRequest {
                ids: batch
                    .iter()
                    .map(|(appid, _, _)| proto::StoreItemId {
                        appid: Some(*appid),
                    })
                    .collect(),
                context: Some(proto::StoreBrowseContext {
                    language: Some("english".into()),
                    country_code: Some(session.country.clone().unwrap_or_else(|| "US".into())),
                }),
                data_request: Some(proto::StoreBrowseItemDataRequest {
                    include_assets: Some(true),
                    include_platforms: Some(false),
                    include_basic_info: Some(false),
                }),
            },
            true,
        )?;
        for (appid, _, added) in batch {
            let Some(item) = items
                .store_items
                .iter()
                .find(|item| item.appid == Some(*appid))
            else {
                continue;
            };
            let assets = item.assets.clone().unwrap_or_default();
            let format = assets.asset_url_format.clone().unwrap_or_default();
            let picture = assets
                .small_capsule
                .filter(|_| !format.is_empty())
                .map(|name| format!("{ASSETS}{}", format.replace("${FILENAME}", &name)));
            let option = item.best_purchase_option.clone();
            let discount = option
                .as_ref()
                .and_then(|option| option.discount_pct)
                .unwrap_or(0)
                .max(0) as u32;
            found.push(Wished {
                appid: *appid,
                name: item.name.clone().unwrap_or_default(),
                added: *added,
                price: option
                    .as_ref()
                    .and_then(|option| option.formatted_final_price.clone())
                    .filter(|price| !price.is_empty()),
                was: option
                    .as_ref()
                    .filter(|_| discount > 0)
                    .and_then(|option| option.formatted_original_price.clone())
                    .filter(|price| !price.is_empty()),
                discount,
                sale_ends: option
                    .as_ref()
                    .and_then(|option| {
                        option
                            .active_discounts
                            .iter()
                            .filter_map(|discount| discount.discount_end_date)
                            .min()
                    })
                    .filter(|at| *at > 0),
                picture,
            });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod anticheat_tests {
    #[test]
    fn a_store_pages_anti_cheat_is_read() {
        let page = r#"<div class="DRM_notice">Requires 3rd-Party Account</div>
            <div class="anticheat_section DRM_notice" >
                <div>Uses Kernel Level Anti-Cheat</div>
                <div class="anticheat_name">BattlEye<span class="anticheat_uninstalls"> - Requires manual removal</span></div>
            </div>
            <div class="DRM_notice">Requires agreement to a 3rd-party EULA</div>"#;
        assert_eq!(
            super::anticheat_on_page(page),
            (vec!["BattlEye".to_owned()], true)
        );
        assert_eq!(
            super::anticheat_on_page("<div>No anti-cheat here</div>"),
            (Vec::new(), false)
        );
    }
}
