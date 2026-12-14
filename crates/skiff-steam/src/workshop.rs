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
    #[prost(uint32, optional, tag = "5")]
    consumer_appid: Option<u32>,
    #[prost(string, optional, tag = "7")]
    filename: Option<String>,
    #[prost(uint64, optional, tag = "8")]
    file_size: Option<u64>,
    #[prost(string, optional, tag = "10")]
    file_url: Option<String>,
    #[prost(fixed64, optional, tag = "14")]
    hcontent_file: Option<u64>,
    #[prost(string, optional, tag = "16")]
    title: Option<String>,
    #[prost(uint32, optional, tag = "20")]
    time_updated: Option<u32>,
    #[prost(bool, optional, tag = "28")]
    banned: Option<bool>,
    #[prost(uint32, optional, tag = "34")]
    file_type: Option<u32>,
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
}
