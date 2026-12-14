//! An app's product info (PICS): what the Steam client knows of it beyond
//! the store, as text KeyValues. The parts Skiff reads:
//!
//! - **`common`:** its name, kind and systems.
//! - **`config`:** its install folder's name (`installdir`), and how it
//!   starts (`launch`: each option's program, arguments, folder and
//!   system).
//! - **`depots`:** its content, each depot with the systems and language
//!   it's for and its manifest per branch, and the branches' build ids.
//!
//! Each app needs an access token first, which Steam gives for apps the
//! account may see. A large answer comes from Steam's HTTP server instead of
//! the message.

use crate::kv::{self, Value};
use crate::proto::{self, emsg};
use crate::session::Session;
use crate::{Error, Result};
use std::collections::HashMap;
use std::io::Read;

/// An app's product info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    /// Its app id.
    pub appid: u32,
    /// The whole of it (the `appinfo` block).
    pub info: Value,
}

/// The access tokens Steam gives for `appids`.
fn access_tokens(session: &Session, appids: &[u32]) -> Result<HashMap<u32, u64>> {
    let tokens: Vec<proto::PicsAccessTokenResponse> = session.connection.request(
        emsg::CLIENT_PICS_ACCESS_TOKEN_REQUEST,
        &proto::PicsAccessTokenRequest {
            appids: appids.to_vec(),
        },
        |_| false,
    )?;
    Ok(tokens
        .into_iter()
        .flat_map(|answer| answer.app_access_tokens)
        .filter_map(|token| Some((token.appid?, token.access_token.unwrap_or(0))))
        .collect())
}

/// The branches a beta code unlocks for `appid`, each with its key (for
/// [`private_branch`]); none if the code isn't one.
pub fn unlock_branches(
    session: &Session,
    appid: u32,
    code: &str,
) -> Result<Vec<(String, Vec<u8>)>> {
    let answers: Vec<proto::CheckAppBetaPasswordResponse> = session.connection.request(
        emsg::CLIENT_CHECK_APP_BETA_PASSWORD,
        &proto::CheckAppBetaPassword {
            app_id: Some(appid),
            betapassword: Some(code.to_owned()),
        },
        |_| false,
    )?;
    Ok(answers
        .into_iter()
        .filter(|answer| answer.eresult.unwrap_or(2) == 1)
        .flat_map(|answer| answer.betapasswords)
        .filter_map(|beta| Some((beta.betaname?, from_hex(&beta.betapassword?)?)))
        .collect())
}

/// The depots of `branch`, a branch behind a code, given its `key`: the
/// `depots` block to read it with ([`crate::content::Content::of_branch`]).
pub fn private_branch(session: &Session, appid: u32, branch: &str, key: &[u8]) -> Result<Value> {
    let token = access_tokens(session, &[appid])?
        .get(&appid)
        .copied()
        .unwrap_or(0);
    let answers: Vec<proto::PicsPrivateBetaResponse> = session.connection.request(
        emsg::CLIENT_PICS_PRIVATE_BETA_REQUEST,
        &proto::PicsPrivateBetaRequest {
            appid: Some(appid),
            access_token: Some(token),
            beta_name: Some(branch.to_owned()),
            password_hash: Some(key.to_vec()),
        },
        |_| false,
    )?;
    let answer = answers
        .into_iter()
        .next()
        .ok_or_else(|| Error::Protocol("no answer for the branch".into()))?;
    match answer.eresult.unwrap_or(2) {
        1 => {}
        result => {
            return Err(Error::Refused {
                result,
                message: format!("Steam wouldn't give branch {branch}"),
            });
        }
    }
    let bytes = answer.depot_section.unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let section = kv::parse(text.trim_end_matches('\0'))
        .ok_or_else(|| Error::Protocol("the branch's depots couldn't be read".into()))?;
    Ok(section.block("depots").cloned().unwrap_or(section))
}

/// Bytes from hexadecimal text.
fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The product info of `appids`, those Steam has.
pub fn app_info(session: &Session, appids: &[u32]) -> Result<Vec<AppInfo>> {
    let tokens = access_tokens(session, appids)?;
    let answers: Vec<proto::PicsProductInfoResponse> = session.connection.request(
        emsg::CLIENT_PICS_PRODUCT_INFO_REQUEST,
        &proto::PicsProductInfoRequest {
            packages: Vec::new(),
            apps: appids
                .iter()
                .map(|appid| proto::PicsAppRequest {
                    appid: Some(*appid),
                    access_token: Some(tokens.get(appid).copied().unwrap_or(0)),
                })
                .collect(),
            meta_data_only: Some(false),
        },
        |answer: &proto::PicsProductInfoResponse| answer.response_pending.unwrap_or(false),
    )?;
    let mut found = Vec::new();
    for answer in answers {
        for app in answer.apps {
            let Some(appid) = app.appid else {
                continue;
            };
            let bytes = match app.buffer.filter(|buffer| !buffer.is_empty()) {
                Some(buffer) => buffer,
                None => match (&answer.http_host, &app.sha) {
                    (Some(host), Some(sha)) => fetch(host, appid, sha)?,
                    _ => continue,
                },
            };
            if let Some(info) = read(&bytes) {
                found.push(AppInfo { appid, info });
            }
        }
    }
    Ok(found)
}

/// The apps in the packages `licenses` (each a package and its token), as
/// their product info lists them. Package 0, Steam's own, is left out.
pub fn licensed_apps(session: &Session, licenses: &[(u32, u64)]) -> Result<Vec<u32>> {
    let mut apps = Vec::new();
    for batch in licenses
        .iter()
        .filter(|(package, _)| *package != 0)
        .collect::<Vec<_>>()
        .chunks(PACKAGES_AT_ONCE)
    {
        let answers: Vec<proto::PicsProductInfoResponse> = session.connection.request(
            emsg::CLIENT_PICS_PRODUCT_INFO_REQUEST,
            &proto::PicsProductInfoRequest {
                packages: batch
                    .iter()
                    .map(|(package, token)| proto::PicsPackageRequest {
                        packageid: Some(*package),
                        access_token: Some(*token),
                    })
                    .collect(),
                apps: Vec::new(),
                meta_data_only: Some(false),
            },
            |answer: &proto::PicsProductInfoResponse| answer.response_pending.unwrap_or(false),
        )?;
        for package in answers.into_iter().flat_map(|answer| answer.packages) {
            if let Some(buffer) = package.buffer {
                apps.extend(package_apps(&buffer));
            }
        }
    }
    apps.sort_unstable();
    apps.dedup();
    Ok(apps)
}

/// How many packages are asked about at once.
const PACKAGES_AT_ONCE: usize = 200;

/// The app ids a package's product info lists: binary key-values after
/// the package's own id (four bytes), its `appids` block.
fn package_apps(buffer: &[u8]) -> Vec<u32> {
    let Some(info) = buffer.get(4..).and_then(kv::parse_binary) else {
        return Vec::new();
    };
    // Its fields sit in a block named by the package's id.
    let block = info.block("appids").or_else(|| {
        info.entries()
            .next()
            .and_then(|(_, package)| package.block("appids"))
    });
    block
        .map(|appids| {
            appids
                .entries()
                .filter_map(|(_, appid)| match appid {
                    Value::Text(text) => text.parse().ok(),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A large app's info from Steam's HTTP server, by its hash.
fn fetch(host: &str, appid: u32, sha: &[u8]) -> Result<Vec<u8>> {
    let sha: String = sha.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut reply = crate::http::agent()
        .get(&format!("https://{host}/appinfo/{appid}/sha/{sha}.txt.gz"))
        .call()
        .map_err(crate::http::error)?;
    let gzipped = reply
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|err| Error::Network(err.to_string()))?;
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(gzipped.as_slice())
        .read_to_end(&mut text)
        .map_err(|err| Error::Protocol(err.to_string()))?;
    Ok(text)
}

/// The `appinfo` block from an answer's text (which ends in a zero byte).
fn read(bytes: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(bytes);
    let file = kv::parse(text.trim_end_matches('\0'))?;
    file.block("appinfo").cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_lists_its_apps() {
        // Binary key-values: a block named by the package, its `appids`
        // block of numbers (type 2, little-endian), each block ended by 8.
        let mut buffer = 698_780_u32.to_le_bytes().to_vec();
        buffer.extend([0]);
        buffer.extend(b"171028\0");
        buffer.extend([0]);
        buffer.extend(b"appids\0");
        for (key, appid) in [("0", 698_780_i32), ("1", 1_000_i32)] {
            buffer.push(2);
            buffer.extend(key.as_bytes());
            buffer.push(0);
            buffer.extend(appid.to_le_bytes());
        }
        buffer.extend([8, 8, 8]);
        assert_eq!(package_apps(&buffer), [698_780, 1_000]);
        assert!(package_apps(&[1, 2]).is_empty());
    }

    #[test]
    fn a_branch_key_is_read_from_hex() {
        assert_eq!(from_hex("00ff1a"), Some(vec![0, 255, 26]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("zz"), None);
    }

    #[test]
    fn an_answers_text_is_read() {
        let info =
            read(b"\"appinfo\" { \"appid\" \"620\" \"common\" { \"name\" \"Portal 2\" } }\0")
                .unwrap();
        assert_eq!(info.block("common").unwrap().text("name"), Some("Portal 2"));
    }
}
