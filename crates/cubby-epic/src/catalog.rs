//! What an account owns, and what Epic's catalogue says about each item.

use crate::Error;
use cubby_core::SaveRules;
use serde::Deserialize;
use std::collections::HashMap;

/// One thing an account owns: a game, or something that might be one
/// (a DLC, an add-on), until its [`Details`] say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    /// The launcher's name for it, unique per account: Cubby's game key.
    pub app_name: String,
    /// The catalogue namespace it belongs to.
    pub namespace: String,
    /// Its catalogue entry.
    pub catalog_item_id: String,
}

#[derive(Deserialize)]
struct LibraryPage {
    #[serde(default)]
    records: Vec<Record>,
    #[serde(rename = "responseMetadata")]
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Record {
    namespace: String,
    #[serde(rename = "catalogItemId")]
    catalog_item_id: String,
    #[serde(rename = "appName")]
    app_name: Option<String>,
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
}

/// One page of the library: its items, and the cursor for the next page.
/// Items with no app name (nothing to install), and Unreal Engine
/// marketplace assets (namespace `ue`), are left out.
pub(crate) fn library_page(json: &str) -> Result<(Vec<LibraryItem>, Option<String>), Error> {
    let page: LibraryPage = serde_json::from_str(json)
        .map_err(|err| Error::Unexpected(format!("Epic's library: {err}")))?;
    let items = page
        .records
        .into_iter()
        .filter(|record| record.namespace != "ue")
        .filter_map(|record| {
            let app_name = record.app_name.filter(|name| !name.is_empty())?;
            Some(LibraryItem {
                app_name,
                namespace: record.namespace,
                catalog_item_id: record.catalog_item_id,
            })
        })
        .collect();
    let next = page
        .metadata
        .and_then(|metadata| metadata.next_cursor)
        .filter(|cursor| !cursor.is_empty());
    Ok((items, next))
}

#[derive(Deserialize)]
struct Asset {
    #[serde(rename = "appName")]
    app_name: String,
    #[serde(rename = "buildVersion", default)]
    build_version: String,
}

/// The builds on offer for one platform: each app name's build version.
pub(crate) fn builds(json: &str) -> Result<HashMap<String, String>, Error> {
    let assets: Vec<Asset> = serde_json::from_str(json)
        .map_err(|err| Error::Unexpected(format!("Epic's builds: {err}")))?;
    Ok(assets
        .into_iter()
        .map(|asset| (asset.app_name, asset.build_version))
        .collect())
}

/// What the catalogue says about a library item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    /// The title to show.
    pub title: String,
    /// Whether it's a game, rather than a DLC or an add-on to one.
    pub is_game: bool,
    /// Where its pictures are.
    pub images: Images,
    /// Where it keeps its saves, if Epic syncs them.
    pub cloud_saves: Option<SaveRules>,
    /// Whether it needs an ownership token to start (its DRM checks it:
    /// usually Denuvo), passed as `-epicovt`.
    pub ownership_token: bool,
    /// For a DLC or add-on, the catalogue item of the game it belongs to.
    pub main_game: Option<String>,
    /// The item's own description, with runs of spaces closed up; empty
    /// if it only repeats the title. Offers describe games better
    /// ([`crate::Client::description`]); some games have only this.
    pub description: String,
}

/// Where an item's pictures are, as URLs on Epic's image server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Images {
    /// Portrait box art, 3:4.
    pub cover: Option<String>,
    /// Wide key art, 16:9.
    pub hero: Option<String>,
}

#[derive(Deserialize)]
struct CatalogItem {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(rename = "keyImages", default)]
    key_images: Vec<KeyImage>,
    #[serde(default)]
    categories: Vec<Category>,
    #[serde(rename = "mainGameItem")]
    main_game_item: Option<serde_json::Value>,
    #[serde(rename = "customAttributes", default)]
    custom_attributes: HashMap<String, Attribute>,
}

#[derive(Deserialize)]
struct Attribute {
    #[serde(default)]
    value: String,
}

#[derive(Deserialize)]
struct KeyImage {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Deserialize)]
struct Category {
    path: String,
}

/// The details of `id` in a bulk catalogue reply, which maps item
/// identifiers to items.
pub(crate) fn details(json: &str, id: &str) -> Result<Details, Error> {
    let mut items: HashMap<String, CatalogItem> = serde_json::from_str(json)
        .map_err(|err| Error::Unexpected(format!("Epic's catalogue: {err}")))?;
    let item = items
        .remove(id)
        .ok_or_else(|| Error::Unexpected(format!("Epic's catalogue has no item {id}")))?;
    // A DLC names the game it belongs to; add-ons are filed as such; apps
    // (Spotify) are filed as software, not games. An item filed nowhere is
    // given the benefit of the doubt.
    let filed = |path: &str| item.categories.iter().any(|category| category.path == path);
    let is_game = item.main_game_item.is_none()
        && !item
            .categories
            .iter()
            .any(|category| category.path.starts_with("addons"))
        && (item.categories.is_empty() || filed("games"));
    let image = |kinds: &[&str]| {
        kinds.iter().find_map(|kind| {
            item.key_images
                .iter()
                .find(|image| image.kind == *kind && !image.url.is_empty())
                .map(|image| image.url.clone())
        })
    };
    let images = Images {
        cover: image(&["DieselGameBoxTall", "OfferImageTall", "Thumbnail"]),
        hero: image(&["DieselGameBox", "OfferImageWide", "DieselStoreFrontWide"]),
    };
    let attribute = |name: &str| {
        item.custom_attributes
            .get(name)
            .map(|attribute| attribute.value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let list = |name: &str| -> Vec<String> {
        attribute(name)
            .map(|value| {
                value
                    .split(',')
                    .map(|part| part.trim().to_owned())
                    .filter(|part| !part.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    let cloud_saves = attribute("CloudSaveFolder").map(|folder| SaveRules {
        folder,
        include: list("CloudIncludeList"),
        exclude: list("CloudExcludeList"),
    });
    let ownership_token =
        attribute("OwnershipToken").is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let main_game = item
        .main_game_item
        .as_ref()
        .and_then(|main| main.get("id"))
        .and_then(|id| id.as_str())
        .map(str::to_owned);
    let description = item
        .description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let description = if description.eq_ignore_ascii_case(item.title.trim()) {
        String::new()
    } else {
        description
    };
    Ok(Details {
        description,
        title: item.title,
        is_game,
        images,
        cloud_saves,
        ownership_token,
        main_game,
    })
}

#[derive(Deserialize)]
struct OffersReply {
    #[serde(default)]
    elements: Vec<Offer>,
}

#[derive(Deserialize)]
struct Offer {
    #[serde(default)]
    title: String,
    #[serde(rename = "offerType", default)]
    offer_type: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    items: Vec<OfferItem>,
}

#[derive(Deserialize)]
struct OfferItem {
    #[serde(default)]
    id: String,
}

/// A game's short store description, from its namespace's offers: the
/// base game's offer (the one holding `catalog_item_id`, or titled
/// `title`, or the first), its description with runs of spaces closed up.
/// Empty if none says more than the title.
pub(crate) fn offer_description(
    json: &str,
    catalog_item_id: &str,
    title: &str,
) -> Result<String, Error> {
    let reply: OffersReply = serde_json::from_str(json)
        .map_err(|err| Error::Unexpected(format!("Epic's offers: {err}")))?;
    let base: Vec<&Offer> = reply
        .elements
        .iter()
        .filter(|offer| offer.offer_type == "BASE_GAME")
        .collect();
    let holds = |offer: &&&Offer| offer.items.iter().any(|item| item.id == catalog_item_id);
    let named = |offer: &&&Offer| offer.title.eq_ignore_ascii_case(title);
    let offer = base
        .iter()
        .find(holds)
        .or_else(|| base.iter().find(named))
        .or_else(|| base.first());
    let text = offer
        .map(|offer| {
            offer
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    // Some offers only repeat the title.
    if text.eq_ignore_ascii_case(title.trim()) {
        return Ok(String::new());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_page_lists_installable_items_and_the_next_cursor() {
        let json = r#"{"responseMetadata":{"nextCursor":"abc==","stateToken":"s"},"records":[
            {"namespace":"fn","catalogItemId":"c1","appName":"Fortnite","productId":"p","sandboxName":"Live","sandboxType":"PUBLIC","recordType":"APPLICATION","acquisitionDate":"2020-01-01T00:00:00.000Z"},
            {"namespace":"ue","catalogItemId":"c2","appName":"SomeMarketplaceAsset"},
            {"namespace":"n3","catalogItemId":"c3","appName":""},
            {"namespace":"n4","catalogItemId":"c4"}
        ]}"#;
        let (items, next) = library_page(json).unwrap();
        assert_eq!(
            items,
            [LibraryItem {
                app_name: "Fortnite".into(),
                namespace: "fn".into(),
                catalog_item_id: "c1".into(),
            }]
        );
        assert_eq!(next.as_deref(), Some("abc=="));
        let (_, last) = library_page(r#"{"responseMetadata":{},"records":[]}"#).unwrap();
        assert_eq!(last, None);
    }

    #[test]
    fn builds_map_app_names_to_versions() {
        let json = r#"[{"appName":"Fortnite","labelName":"Live-Windows","buildVersion":"++Fortnite+Release-33.00","catalogItemId":"c1","namespace":"fn","assetId":"Fortnite"}]"#;
        let builds = builds(json).unwrap();
        assert_eq!(builds["Fortnite"], "++Fortnite+Release-33.00");
    }

    #[test]
    fn details_pick_the_title_pictures_and_whether_its_a_game() {
        let json = r#"{"c1":{"id":"c1","title":"Hollow Meridian","namespace":"n",
            "keyImages":[
                {"type":"Thumbnail","url":"https://cdn1.epicgames.com/thumb.jpg"},
                {"type":"DieselGameBoxTall","url":"https://cdn1.epicgames.com/tall.jpg"},
                {"type":"DieselGameBox","url":"https://cdn1.epicgames.com/wide.jpg"},
                {"type":"DieselGameBoxLogo","url":"https://cdn1.epicgames.com/logo.png"}],
            "categories":[{"path":"games"},{"path":"applications"}]}}"#;
        let details = details(json, "c1").unwrap();
        assert_eq!(details.title, "Hollow Meridian");
        assert!(details.is_game);
        assert_eq!(
            details.images.cover.as_deref(),
            Some("https://cdn1.epicgames.com/tall.jpg")
        );
        assert_eq!(
            details.images.hero.as_deref(),
            Some("https://cdn1.epicgames.com/wide.jpg")
        );
    }

    #[test]
    fn the_save_folder_and_its_filters_come_from_custom_attributes() {
        let json = r#"{"g":{"title":"Game","customAttributes":{
            "CloudSaveFolder":{"type":"STRING","value":"{AppData}/../LocalLow/Studio/Game"},
            "CloudIncludeList":{"type":"STRING","value":"*.sav, Profiles/"},
            "FolderName":{"type":"STRING","value":"Game"}}}}"#;
        let saves = details(json, "g").unwrap().cloud_saves.unwrap();
        assert_eq!(saves.folder, "{AppData}/../LocalLow/Studio/Game");
        assert_eq!(saves.include, ["*.sav", "Profiles/"]);
        assert!(saves.exclude.is_empty());
        let none = r#"{"g":{"title":"Game","customAttributes":{"CloudSaveFolder":{"value":" "}}}}"#;
        assert_eq!(details(none, "g").unwrap().cloud_saves, None);
        assert!(!details(none, "g").unwrap().ownership_token);
        let drm = r#"{"g":{"title":"Game","customAttributes":{"OwnershipToken":{"type":"STRING","value":"True"}}}}"#;
        assert!(details(drm, "g").unwrap().ownership_token);
    }

    #[test]
    fn the_description_is_the_base_games_offers() {
        let json = r#"{"elements":[
            {"title":"Coins","offerType":"VIRTUAL_CURRENCY","description":"Coins","items":[]},
            {"title":"Fall Guys","offerType":"BASE_GAME","description":"A  party\n royale game.","items":[{"id":"other"}]},
            {"title":"Fall Guys - Pack","offerType":"DLC","description":"A pack","items":[]}
        ]}"#;
        assert_eq!(
            offer_description(json, "c1", "Fall Guys").unwrap(),
            "A party royale game."
        );
        let mine = r#"{"elements":[
            {"title":"Demo","offerType":"BASE_GAME","description":"Not this one","items":[{"id":"x"}]},
            {"title":"Game","offerType":"BASE_GAME","description":"This one","items":[{"id":"c1"}]}
        ]}"#;
        assert_eq!(offer_description(mine, "c1", "Game").unwrap(), "This one");
        let bare = r#"{"elements":[{"title":"VALORANT","offerType":"BASE_GAME","description":"VALORANT","items":[]}]}"#;
        assert_eq!(offer_description(bare, "c1", "VALORANT").unwrap(), "");
        assert_eq!(
            offer_description(r#"{"elements":[]}"#, "c1", "X").unwrap(),
            ""
        );
    }

    #[test]
    fn dlc_and_add_ons_arent_games() {
        let dlc = r#"{"d":{"title":"Season Pass","mainGameItem":{"id":"c1"},"categories":[{"path":"dlc"}]}}"#;
        assert!(!details(dlc, "d").unwrap().is_game);
        assert_eq!(details(dlc, "d").unwrap().main_game.as_deref(), Some("c1"));
        let addon = r#"{"a":{"title":"Skin","categories":[{"path":"addons/durable"}]}}"#;
        assert!(!details(addon, "a").unwrap().is_game);
        // An app is filed as software, not a game.
        let app = r#"{"s":{"title":"Spotify Music and Podcasts","categories":[{"path":"public"},{"path":"software"},{"path":"applications"}]}}"#;
        assert!(!details(app, "s").unwrap().is_game);
        // A cover falls back to the thumbnail when there's no box art.
        let bare = r#"{"g":{"title":"Bare","keyImages":[{"type":"Thumbnail","url":"t"}]}}"#;
        let bare = details(bare, "g").unwrap();
        assert!(bare.is_game);
        assert_eq!(bare.images.cover.as_deref(), Some("t"));
        assert!(details(bare_missing(), "g").is_err());
    }

    fn bare_missing() -> &'static str {
        r#"{"other":{"title":"Other"}}"#
    }
}
