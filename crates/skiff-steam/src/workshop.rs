//! The Workshop: the items (mods, maps) an account subscribes to for a
//! game, from Steam's servers. An item's files are either a depot build
//! like a game's (its manifest is `content`, in the game's Workshop depot)
//! or, for older items, a single file at a URL.

use crate::session::Session;
use crate::{Error, Result};
use prost::Message;

/// One subscribed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its id.
    pub id: u64,
    /// Its title.
    pub title: String,
    /// Its files' size, as Steam states it.
    pub size: u64,
    /// When it was last updated, in Unix seconds.
    pub updated: u64,
    /// Where its files are.
    pub files: Files,
}

/// Where a Workshop item's files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Files {
    /// A build in the game's Workshop depot, by its manifest.
    Manifest(u64),
    /// A single file (an older item's), named, at a URL.
    Url {
        /// Its file name.
        name: String,
        /// Where it is.
        url: String,
    },
    /// Steam gives none (a collection, or an item taken down).
    None,
}

#[derive(Clone, PartialEq, Message)]
struct GetUserFilesRequest {
    #[prost(fixed64, optional, tag = "1")]
    steamid: Option<u64>,
    #[prost(uint32, optional, tag = "2")]
    appid: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    page: Option<u32>,
    #[prost(uint32, optional, tag = "5")]
    numperpage: Option<u32>,
    #[prost(string, optional, tag = "6")]
    r#type: Option<String>,
    #[prost(string, optional, tag = "7")]
    sortmethod: Option<String>,
    #[prost(bool, optional, tag = "19")]
    return_vote_data: Option<bool>,
    #[prost(bool, optional, tag = "21")]
    return_kv_tags: Option<bool>,
    #[prost(bool, optional, tag = "24")]
    return_short_description: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct GetUserFilesResponse {
    #[prost(uint32, optional, tag = "1")]
    total: Option<u32>,
    #[prost(message, repeated, tag = "3")]
    publishedfiledetails: Vec<Details>,
}

#[derive(Clone, PartialEq, Message)]
struct Details {
    #[prost(uint32, optional, tag = "1")]
    result: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    publishedfileid: Option<u64>,
    #[prost(fixed64, optional, tag = "3")]
    creator: Option<u64>,
    #[prost(uint32, optional, tag = "5")]
    consumer_appid: Option<u32>,
    #[prost(string, optional, tag = "7")]
    filename: Option<String>,
    #[prost(uint64, optional, tag = "8")]
    file_size: Option<u64>,
    #[prost(string, optional, tag = "10")]
    file_url: Option<String>,
    #[prost(string, optional, tag = "11")]
    preview_url: Option<String>,
    #[prost(fixed64, optional, tag = "14")]
    hcontent_file: Option<u64>,
    #[prost(string, optional, tag = "16")]
    title: Option<String>,
    #[prost(string, optional, tag = "18")]
    short_description: Option<String>,
    #[prost(uint32, optional, tag = "20")]
    time_updated: Option<u32>,
    #[prost(bool, optional, tag = "28")]
    banned: Option<bool>,
    #[prost(uint32, optional, tag = "34")]
    file_type: Option<u32>,
    #[prost(uint32, optional, tag = "36")]
    subscriptions: Option<u32>,
    #[prost(message, repeated, tag = "52")]
    tags: Vec<Tag>,
}

#[derive(Clone, PartialEq, Message)]
struct Tag {
    #[prost(string, optional, tag = "1")]
    tag: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
struct QueryFilesRequest {
    #[prost(uint32, optional, tag = "1")]
    query_type: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    page: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    numperpage: Option<u32>,
    #[prost(uint32, optional, tag = "5")]
    appid: Option<u32>,
    #[prost(string, repeated, tag = "7")]
    excludedtags: Vec<String>,
    #[prost(string, optional, tag = "11")]
    search_text: Option<String>,
    #[prost(uint32, optional, tag = "12")]
    filetype: Option<u32>,
    #[prost(uint32, optional, tag = "14")]
    days: Option<u32>,
    #[prost(bool, optional, tag = "18")]
    return_tags: Option<bool>,
    #[prost(bool, optional, tag = "22")]
    return_short_description: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct QueryFilesResponse {
    #[prost(uint32, optional, tag = "1")]
    total: Option<u32>,
    #[prost(message, repeated, tag = "2")]
    publishedfiledetails: Vec<Details>,
}

/// One item a search found: where its files are ([`Item`]), and what a
/// listing of it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// Its id, title, size and files.
    pub item: Item,
    /// Its preview picture, on Steam's servers.
    pub preview_url: Option<String>,
    /// Who made it (SteamID64), 0 if Steam didn't say.
    pub creator: u64,
    /// Its short description.
    pub description: Option<String>,
    /// Its tags, as the game's Workshop names them ("Scene", "Nature").
    pub tags: Vec<String>,
    /// How many accounts subscribe to it.
    pub subscriptions: u32,
}

/// The order a search lists items in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// The most popular of the last week, as the Workshop's front page.
    Trending,
    /// The newest first.
    Newest,
    /// The most subscribed to, of all time.
    MostSubscribed,
}

/// A page of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The items on this page.
    pub listings: Vec<Listing>,
    /// How many the search found in all.
    pub total: u32,
}

/// Searches `appid`'s Workshop for `text` (every item when it's empty),
/// page `page` (from 1) of `per_page`, leaving out items with any of
/// `excluded_tags`. Text is ranked by how well it matches; `order` lists
/// the rest.
pub fn query(
    session: &Session,
    appid: u32,
    text: &str,
    order: Order,
    page: u32,
    per_page: u32,
    excluded_tags: &[&str],
) -> Result<Found> {
    // EPublishedFileQueryType.
    let (query_type, days) = match (text.trim().is_empty(), order) {
        (false, _) => (12, None),
        (true, Order::Trending) => (3, Some(7)),
        (true, Order::Newest) => (1, None),
        (true, Order::MostSubscribed) => (9, None),
    };
    let answer: QueryFilesResponse = session.connection.call(
        "PublishedFile.QueryFiles#1",
        &QueryFilesRequest {
            query_type: Some(query_type),
            page: Some(page.max(1)),
            numperpage: Some(per_page.clamp(1, 100)),
            appid: Some(appid),
            excludedtags: excluded_tags.iter().map(|tag| (*tag).to_owned()).collect(),
            search_text: Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
            // EPublishedFileInfoMatchingFileType: items, not collections.
            filetype: Some(0),
            days,
            return_tags: Some(true),
            return_short_description: Some(true),
        },
        true,
    )?;
    Ok(Found {
        listings: answer
            .publishedfiledetails
            .into_iter()
            .filter_map(listing)
            .collect(),
        total: answer.total.unwrap_or(0),
    })
}

/// A listing from an item's details, unless Steam says it's gone.
fn listing(details: Details) -> Option<Listing> {
    let preview_url = details.preview_url.clone().filter(|url| !url.is_empty());
    let creator = details.creator.unwrap_or(0);
    let description = details
        .short_description
        .clone()
        .filter(|text| !text.trim().is_empty());
    let tags = details
        .tags
        .iter()
        .filter_map(|tag| tag.tag.clone())
        .filter(|tag| !tag.is_empty())
        .collect();
    let subscriptions = details.subscriptions.unwrap_or(0);
    Some(Listing {
        item: item(details)?,
        preview_url,
        creator,
        description,
        tags,
        subscriptions,
    })
}

/// How many items a page of the list holds.
const PER_PAGE: u32 = 100;
/// A collection (`EWorkshopFileType` 2): items of its own, no files.
const COLLECTION: u32 = 2;

/// The items the account subscribes to for `appid`.
pub fn subscribed(session: &Session, appid: u32) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for page in 1.. {
        let answer: GetUserFilesResponse = session.connection.call(
            "PublishedFile.GetUserFiles#1",
            &GetUserFilesRequest {
                steamid: Some(session.steamid),
                appid: Some(appid),
                page: Some(page),
                numperpage: Some(PER_PAGE),
                r#type: Some("mysubscriptions".into()),
                sortmethod: Some("lastupdated".into()),
                return_vote_data: Some(false),
                return_kv_tags: Some(false),
                return_short_description: Some(false),
            },
            true,
        )?;
        let got = answer.publishedfiledetails.len();
        items.extend(answer.publishedfiledetails.into_iter().filter_map(item));
        if got < PER_PAGE as usize || items.len() >= answer.total.unwrap_or(0) as usize {
            break;
        }
    }
    Ok(items)
}

/// An item from its details, unless Steam says it's gone.
fn item(details: Details) -> Option<Item> {
    // 1 is OK; anything else is an item Steam no longer has.
    if details.result.unwrap_or(1) != 1 {
        return None;
    }
    let url = details.file_url.filter(|url| !url.is_empty());
    let files = if details.banned.unwrap_or(false) || details.file_type == Some(COLLECTION) {
        Files::None
    } else if let Some(url) = url {
        let name = details
            .filename
            .as_deref()
            .and_then(|name| name.rsplit(['/', '\\']).next())
            .filter(|name| !name.is_empty())
            .unwrap_or("file")
            .to_owned();
        Files::Url { name, url }
    } else {
        match details.hcontent_file {
            Some(manifest) if manifest != 0 => Files::Manifest(manifest),
            _ => Files::None,
        }
    };
    Some(Item {
        id: details.publishedfileid?,
        title: details.title.unwrap_or_default(),
        size: details.file_size.unwrap_or(0),
        updated: u64::from(details.time_updated.unwrap_or(0)),
        files,
    })
}

/// An older item's single file. Big ones take a while: only connecting,
/// and the answer starting, are timed.
pub fn download(url: &str) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let mut answer = agent.get(url).call().map_err(crate::http::error)?;
    answer
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024 * 1024)
        .read_to_vec()
        .map_err(|err| Error::Protocol(err.to_string()))
}

/// The depot a game's Workshop items are in: its product info names it,
/// and it's the game's own id when it doesn't.
pub fn depot(info: &crate::pics::AppInfo) -> u32 {
    info.info
        .block("depots")
        .and_then(|depots| depots.text("workshopdepot"))
        .and_then(|depot| depot.parse().ok())
        .filter(|&depot| depot != 0)
        .unwrap_or(info.appid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_say_where_their_files_are() {
        let new = Details {
            result: Some(1),
            publishedfileid: Some(7),
            title: Some("Map".into()),
            hcontent_file: Some(99),
            file_url: Some(String::new()),
            ..Details::default()
        };
        assert_eq!(item(new).unwrap().files, Files::Manifest(99));
        let old = Details {
            result: Some(1),
            publishedfileid: Some(8),
            filename: Some("mods/thing.vpk".into()),
            file_url: Some("https://x/y".into()),
            hcontent_file: Some(5),
            ..Details::default()
        };
        assert_eq!(
            item(old).unwrap().files,
            Files::Url {
                name: "thing.vpk".into(),
                url: "https://x/y".into()
            }
        );
        let gone = Details {
            result: Some(9),
            publishedfileid: Some(9),
            ..Details::default()
        };
        assert!(item(gone).is_none());
    }

    #[test]
    fn a_listing_keeps_what_a_search_shows() {
        let found = Details {
            result: Some(1),
            publishedfileid: Some(7),
            title: Some("Rain".into()),
            hcontent_file: Some(99),
            preview_url: Some("https://images.steamusercontent.com/x".into()),
            creator: Some(76561198000000000),
            short_description: Some("   ".into()),
            subscriptions: Some(12),
            tags: vec![
                Tag {
                    tag: Some("Scene".into()),
                },
                Tag { tag: None },
            ],
            ..Details::default()
        };
        let shown = listing(found).unwrap();
        assert_eq!(shown.item.files, Files::Manifest(99));
        assert_eq!(shown.tags, ["Scene"]);
        assert_eq!(shown.description, None);
        assert_eq!(shown.subscriptions, 12);
        assert!(
            listing(Details {
                result: Some(9),
                ..Details::default()
            })
            .is_none()
        );
    }

    #[test]
    fn a_search_asks_by_text_or_by_order() {
        // Encoded as Steam reads it: the text search's query type when
        // there's text, and a week's trend for the front page.
        let encoded = QueryFilesRequest {
            query_type: Some(3),
            days: Some(7),
            appid: Some(431960),
            ..QueryFilesRequest::default()
        }
        .encode_to_vec();
        let back = QueryFilesRequest::decode(encoded.as_slice()).unwrap();
        assert_eq!(
            (back.query_type, back.days, back.appid),
            (Some(3), Some(7), Some(431960))
        );
    }
}
