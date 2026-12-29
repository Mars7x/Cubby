//! Steam Cloud: an app's files in the account's cloud, through the
//! `Cloud` service.
//!
//! - **What's there:** `Cloud.EnumerateUserFiles`, each file by name (an
//!   Auto-Cloud file's name starts with its root, `%WinAppDataLocalLow%`),
//!   size, time and SHA-1.
//! - **Down:** `Cloud.ClientFileDownload` gives an HTTP address (and
//!   headers) for each file; a file stored compressed comes as a ZIP.
//! - **Up:** in a batch (`BeginAppUploadBatch`), each file announced
//!   (`ClientBeginFileUpload`, which answers with where to send its
//!   blocks), sent, and committed; then the batch completed.
//! - **Where it stands:** `Cloud.GetAppFileChangelist`, whose change number
//!   moves each time the app's files change.

use crate::proto;
use crate::session::Session;
use crate::{Error, Result};
use sha1::Digest as _;

/// One file in the cloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFile {
    /// Its name in the cloud.
    pub name: String,
    /// When it was written, in Unix seconds.
    pub written: u64,
    /// Its size.
    pub size: u64,
    /// Its contents' SHA-1, in hex, if Steam says.
    pub sha1: Option<String>,
}

impl CloudFile {
    /// Whether it holds just `data`; not if Steam doesn't say.
    pub fn holds(&self, data: &[u8]) -> bool {
        let sum: String = sha1::Sha1::digest(data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.sha1
            .as_deref()
            .is_some_and(|sha| sha.eq_ignore_ascii_case(&sum))
    }
}

/// The app's change number in the account's cloud: it moves each time its
/// files change, here or elsewhere. `since`, a change number known
/// already, keeps the answer short (only the files changed after it).
pub fn change_number(session: &Session, appid: u32, since: Option<u64>) -> Result<u64> {
    let answer: proto::AppFileChangelistResponse = session.connection.call(
        "Cloud.GetAppFileChangelist#1",
        &proto::AppFileChangelistRequest {
            appid: Some(appid),
            synced_change_number: since,
        },
        true,
    )?;
    answer
        .current_change_number
        .ok_or_else(|| Error::Protocol("Steam Cloud gave no change number".into()))
}

/// The app's files in the account's cloud.
pub fn files(session: &Session, appid: u32) -> Result<Vec<CloudFile>> {
    let mut found = Vec::new();
    loop {
        let page: proto::EnumerateUserFilesResponse = session.connection.call(
            "Cloud.EnumerateUserFiles#1",
            &proto::EnumerateUserFilesRequest {
                appid: Some(appid),
                extended_details: Some(true),
                count: Some(500),
                start_index: Some(found.len() as u32),
            },
            true,
        )?;
        let got = page.files.len();
        found.extend(page.files.into_iter().filter_map(|file| {
            Some(CloudFile {
                name: file.filename?,
                written: file.timestamp.unwrap_or(0),
                size: u64::from(file.file_size.unwrap_or(0)),
                sha1: file.file_sha,
            })
        }));
        if got == 0 || found.len() >= page.total_files.unwrap_or(0) as usize {
            return Ok(found);
        }
    }
}

/// One file's contents.
pub fn download(session: &Session, appid: u32, name: &str) -> Result<Vec<u8>> {
    let answer: proto::FileDownloadResponse = session.connection.call(
        "Cloud.ClientFileDownload#1",
        &proto::FileDownloadRequest {
            appid: Some(appid),
            filename: Some(name.to_owned()),
        },
        true,
    )?;
    if answer.encrypted.unwrap_or(false) {
        return Err(Error::Protocol(format!("{name} is stored encrypted")));
    }
    let host = answer
        .url_host
        .ok_or_else(|| Error::Protocol(format!("no address for {name}")))?;
    let scheme = if answer.use_https.unwrap_or(true) {
        "https"
    } else {
        "http"
    };
    let url = format!("{scheme}://{host}{}", answer.url_path.unwrap_or_default());
    let mut request = crate::http::agent().get(&url);
    for header in &answer.request_headers {
        if let (Some(name), Some(value)) = (&header.name, &header.value) {
            request = request.header(name.as_str(), value.as_str());
        }
    }
    let bytes = request
        .call()
        .map_err(crate::http::error)?
        .body_mut()
        .with_config()
        .limit(512 * 1024 * 1024)
        .read_to_vec()
        .map_err(|err| Error::Network(err.to_string()))?;
    // Stored compressed: a ZIP of the one file.
    decode_download(bytes, answer.file_size, answer.raw_file_size)
}

fn decode_download(bytes: Vec<u8>, stored: Option<u32>, raw: Option<u32>) -> Result<Vec<u8>> {
    let data = if raw.is_some_and(|size| size != 0 && size != stored.unwrap_or(size))
        && bytes.starts_with(b"PK\x03\x04")
    {
        crate::depot::unzip_one(&bytes)?
    } else {
        bytes
    };
    // Even a file listed without a checksum has a size in the download reply.
    if raw
        .filter(|size| *size != 0)
        .or(stored)
        .is_some_and(|size| size as usize != data.len())
    {
        return Err(Error::Protocol(
            "Steam sent a save of the wrong size".into(),
        ));
    }
    Ok(data)
}

/// Sends `files` (each its name in the cloud and its contents) up as one
/// batch, written at `written` (Unix seconds).
pub fn upload(
    session: &Session,
    appid: u32,
    files: &[(String, Vec<u8>)],
    written: u64,
    machine: &str,
) -> Result<()> {
    let batch: proto::BeginUploadBatchResponse = session.connection.call(
        "Cloud.BeginAppUploadBatch#1",
        &proto::BeginUploadBatchRequest {
            appid: Some(appid),
            machine_name: Some(machine.to_owned()),
            files_to_upload: files.iter().map(|(name, _)| name.clone()).collect(),
        },
        true,
    )?;
    let batch_id = batch.batch_id.unwrap_or(0);
    let sent = (|| {
        for (name, data) in files {
            upload_file(session, appid, batch_id, name, data, written)?;
        }
        Ok(())
    })();
    let _: proto::Empty = session.connection.call(
        "Cloud.CompleteAppUploadBatchBlocking#1",
        &proto::CompleteUploadBatchRequest {
            appid: Some(appid),
            batch_id: Some(batch_id),
            // EResult: OK, or Fail if a file didn't go.
            batch_eresult: Some(if sent.is_ok() { 1 } else { 2 }),
        },
        true,
    )?;
    sent
}

/// Steam's answer for a file it already has, the same bytes
/// (`EResult::DuplicateRequest`).
const DUPLICATE: i32 = 29;

fn upload_file(
    session: &Session,
    appid: u32,
    batch_id: u64,
    name: &str,
    data: &[u8],
    written: u64,
) -> Result<()> {
    let sha: Vec<u8> = sha1::Sha1::digest(data).to_vec();
    let begun: Result<proto::BeginFileUploadResponse> = session.connection.call(
        "Cloud.ClientBeginFileUpload#1",
        &proto::BeginFileUploadRequest {
            appid: Some(appid),
            file_size: Some(data.len() as u32),
            raw_file_size: Some(data.len() as u32),
            file_sha: Some(sha.clone()),
            time_stamp: Some(written),
            filename: Some(name.to_owned()),
            platforms_to_sync: Some(u32::MAX),
            can_encrypt: Some(false),
            upload_batch_id: Some(batch_id),
        },
        true,
    );
    let begun = match begun {
        Ok(begun) => begun,
        // Steam has this file already, the same bytes (DuplicateRequest):
        // nothing to send.
        Err(Error::Refused {
            result: DUPLICATE, ..
        }) => return Ok(()),
        Err(err) => return Err(err),
    };
    let mut sent = Ok(());
    for block in &begun.block_requests {
        if let Err(err) = send_block(block, data) {
            sent = Err(err);
            break;
        }
    }
    let committed: proto::CommitFileUploadResponse = session.connection.call(
        "Cloud.ClientCommitFileUpload#1",
        &proto::CommitFileUploadRequest {
            transfer_succeeded: Some(sent.is_ok()),
            appid: Some(appid),
            file_sha: Some(sha),
            filename: Some(name.to_owned()),
        },
        true,
    )?;
    sent?;
    if committed.file_committed.unwrap_or(false) {
        Ok(())
    } else {
        Err(Error::Refused {
            result: 2,
            message: format!("Steam didn’t keep {name}"),
        })
    }
}

/// Sends one block of a file where Steam asked.
fn send_block(block: &proto::UploadBlock, data: &[u8]) -> Result<()> {
    let host = block
        .url_host
        .as_deref()
        .ok_or_else(|| Error::Protocol("an upload block has no address".into()))?;
    let scheme = if block.use_https.unwrap_or(true) {
        "https"
    } else {
        "http"
    };
    let url = format!(
        "{scheme}://{host}{}",
        block.url_path.as_deref().unwrap_or_default()
    );
    let body: Vec<u8> = match &block.explicit_body_data {
        Some(explicit) if !explicit.is_empty() => explicit.clone(),
        _ => {
            let start = block.block_offset.unwrap_or(0) as usize;
            let length = block.block_length.unwrap_or(data.len() as u32) as usize;
            data.get(start..(start + length).min(data.len()))
                .ok_or_else(|| Error::Protocol("an upload block lies outside the file".into()))?
                .to_vec()
        }
    };
    let headers: Vec<(&str, &str)> = block
        .request_headers
        .iter()
        .filter_map(|header| Some((header.name.as_deref()?, header.value.as_deref()?)))
        .collect();
    // EHTTPMethod: 3 POST, 4 PUT.
    let agent = crate::http::agent();
    let reply = if block.http_method == Some(3) {
        let mut request = agent.post(&url);
        for (name, value) in &headers {
            request = request.header(*name, *value);
        }
        request.send(&body[..])
    } else {
        let mut request = agent.put(&url);
        for (name, value) in &headers {
            request = request.header(*name, *value);
        }
        request.send(&body[..])
    };
    reply.map(|_| ()).map_err(crate::http::error)
}

/// Where an app keeps the saves its Auto-Cloud syncs, as its product info
/// (`ufs`) says, for one system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The root on this computer (`WinAppDataLocalLow`, `LinuxXdgConfigHome`,
    /// `gameinstall`).
    pub root: String,
    /// The folder under it, `/` between folders; may hold `{64BitSteamID}`
    /// or `{Steam3AccountID}`.
    pub path: String,
    /// Which files: `*` for all.
    pub pattern: String,
    /// What starts the files' names in the cloud: `%Root%path/`, the
    /// original root's, as every system names them.
    pub cloud_prefix: String,
}

/// Where the app's saves are when it runs on Linux (`linux`) or through
/// Proton: each save rule for that system, in Steam's order, moved by a
/// root override for this system if the app has one. None if it has no
/// Auto-Cloud.
pub fn locations(info: &crate::pics::AppInfo, linux: bool) -> Vec<Location> {
    let Some(ufs) = info.info.block("ufs") else {
        return Vec::new();
    };
    let Some(rules) = ufs.block("savefiles") else {
        return Vec::new();
    };
    let system = if linux { "linux" } else { "windows" };
    let fits = |rule: &crate::kv::Value| {
        rule.block("platforms").is_none_or(|platforms| {
            platforms.entries().any(|(_, value)| match value {
                crate::kv::Value::Text(name) => {
                    let name = name.to_lowercase();
                    name == system || name == "all"
                }
                crate::kv::Value::Block(_) => false,
            })
        })
    };
    let mut ordered: Vec<(u32, &crate::kv::Value)> = rules
        .entries()
        .filter_map(|(key, rule)| Some((key.parse().ok()?, rule)))
        .collect();
    ordered.sort_by_key(|(key, _)| *key);
    // Native rules first; failing those, a rule an override moves here.
    let overrides: Vec<&crate::kv::Value> = ufs
        .block("rootoverrides")
        .map(|overrides| overrides.entries().map(|(_, value)| value).collect())
        .unwrap_or_default();
    let moved = |root: &str| {
        overrides.iter().find(|over| {
            over.text("root")
                .is_some_and(|r| r.eq_ignore_ascii_case(root))
                && over
                    .text("os")
                    .is_some_and(|os| os.eq_ignore_ascii_case(system))
                && over.text("oscompare").is_none_or(|compare| compare == "=")
        })
    };
    let mut found = Vec::new();
    for (_, rule) in &ordered {
        let root = rule.text("root").unwrap_or_default().to_owned();
        let path = rule
            .text("path")
            .unwrap_or_default()
            .replace('\\', "/")
            .trim_matches('/')
            .to_owned();
        let pattern = rule.text("pattern").unwrap_or("*").to_owned();
        let cloud_prefix = if path.is_empty() {
            format!("%{root}%")
        } else {
            format!("%{root}%{path}/")
        };
        if let Some(over) = moved(&root) {
            let mut local = path.clone();
            if let Some(transforms) = over.block("pathtransforms") {
                for (_, transform) in transforms.entries() {
                    if let (Some(find), Some(replace)) =
                        (transform.text("find"), transform.text("replace"))
                    {
                        local = local.replace(find, replace);
                    }
                }
            }
            if let Some(add) = over.text("addpath").filter(|add| !add.is_empty()) {
                local = format!("{}/{local}", add.trim_matches('/'));
            }
            found.push(Location {
                root: over.text("useinstead").unwrap_or(&root).to_owned(),
                path: local.trim_matches('/').to_owned(),
                pattern,
                cloud_prefix,
            });
            continue;
        }
        if fits(rule) {
            found.push(Location {
                root,
                path,
                pattern,
                cloud_prefix,
            });
        }
    }
    found
}

/// The first of [`locations`]: where the app's main saves are.
pub fn location(info: &crate::pics::AppInfo, linux: bool) -> Option<Location> {
    locations(info, linux).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(text: &str) -> crate::pics::AppInfo {
        crate::pics::AppInfo {
            appid: 1,
            info: crate::kv::parse(text)
                .unwrap()
                .block("appinfo")
                .unwrap()
                .clone(),
        }
    }

    #[test]
    fn a_windows_rule_is_moved_for_linux_by_its_override() {
        let app = info(
            r#""appinfo" { "ufs" {
                "savefiles" { "0" { "root" "WinAppDataLocalLow" "path" "Team Cherry/Game" "pattern" "*.dat"
                    "platforms" { "1" "Windows" } } }
                "rootoverrides" { "0" { "root" "WinAppDataLocalLow" "os" "Linux" "oscompare" "="
                    "useinstead" "LinuxXdgConfigHome" "addpath" "unity3d" } }
            } }"#,
        );
        let windows = location(&app, false).unwrap();
        assert_eq!(windows.root, "WinAppDataLocalLow");
        assert_eq!(windows.path, "Team Cherry/Game");
        assert_eq!(
            windows.cloud_prefix,
            "%WinAppDataLocalLow%Team Cherry/Game/"
        );
        let linux = location(&app, true).unwrap();
        assert_eq!(linux.root, "LinuxXdgConfigHome");
        assert_eq!(linux.path, "unity3d/Team Cherry/Game");
        // The cloud names them as on every system.
        assert_eq!(linux.cloud_prefix, windows.cloud_prefix);
        assert_eq!(linux.pattern, "*.dat");
    }

    #[test]
    fn incomplete_downloads_are_rejected_even_without_a_checksum() {
        assert!(decode_download(vec![1], Some(2), None).is_err());
        assert!(decode_download(vec![1], Some(1), Some(2)).is_err());
        assert!(decode_download(vec![1], Some(1), Some(1)).is_ok());
    }

    #[test]
    fn windows_overrides_also_map_foreign_save_locations() {
        let app = info(
            r#""appinfo" { "ufs" {
            "savefiles" { "0" { "root" "MacHome" "path" "Game" "platforms" { "1" "macos" } } }
            "rootoverrides" { "0" { "root" "MacHome" "os" "Windows" "useinstead" "WinMyDocuments" } }
        } }"#,
        );
        let rule = location(&app, false).unwrap();
        assert_eq!(rule.root, "WinMyDocuments");
        assert_eq!(rule.cloud_prefix, "%MacHome%Game/");
        assert!(location(&app, true).is_none());
    }

    #[test]
    fn a_game_without_auto_cloud_has_no_location() {
        assert_eq!(
            location(&info(r#""appinfo" { "common" { "name" "X" } }"#), false),
            None
        );
    }
}
