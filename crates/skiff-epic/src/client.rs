//! The HTTPS side: requests to Epic's services, and what their failures
//! mean.

use crate::achievements::{
    GRAPHQL, LIST_QUERY, PRODUCT_QUERY, PROFILE_PROGRESS_QUERY, PROGRESS_QUERY, STORE_PAGE_QUERY,
    parse_achievements, parse_progress, store_page_from,
};
use crate::auth::{CLIENT_AUTH, session_from};
use crate::catalog::{builds, details, library_page, offer_description};
use crate::friends::{FRIENDS, PRESENCE, PROFILE_QUERY};
use crate::{AchievementInfo, Unlocked};
use crate::{Chunk, CloudFiles, CloudSave, Details, LibraryItem, Manifest, Session};
use crate::{FriendsSummary, ProfileReply};
use serde::Deserialize;
use skiff_core::SaveFile;
use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The launcher Skiff signs in as, as Epic's services expect to see it.
const USER_AGENT: &str =
    "UELauncher/11.0.1-14907503+++Portal+Release-Live Windows/10.0.19041.1.256.64bit";
const ACCOUNTS: &str = "https://account-public-service-prod03.ol.epicgames.com";
const LIBRARY: &str = "https://library-service.live.use1a.on.epicgames.com";
const LAUNCHER: &str = "https://launcher-public-service-prod06.ol.epicgames.com";
const CATALOG: &str = "https://catalog-public-service-prod06.ol.epicgames.com";
const ECOMMERCE: &str = "https://ecommerceintegration-public-service-ecomprod02.ol.epicgames.com";
const SAVES: &str = "https://datastorage-public-service-liveegs.live.use1a.on.epicgames.com";
/// The most a reply may be: Epic's largest (a big library page, a catalogue
/// entry) are well under this.
const REPLY_LIMIT: u64 = 32 * 1024 * 1024;
/// The most a picture may be.
const PICTURE_LIMIT: u64 = 24 * 1024 * 1024;
/// The most a manifest may be; the largest games' are tens of megabytes.
const MANIFEST_LIMIT: u64 = 256 * 1024 * 1024;
/// The most a chunk file may be.
const CHUNK_LIMIT: u64 = 64 * 1024 * 1024;
/// The most a save may hold, all its files together.
const SAVE_LIMIT: u64 = 1024 * 1024 * 1024;

/// Where a build is: its manifest's addresses, and the CDN folders its
/// chunks are under, each tried in turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The build's version.
    pub version: String,
    /// The manifest's addresses, signed where the CDN wants it.
    pub manifests: Vec<String>,
    /// The folders the build's chunks are under.
    pub chunk_bases: Vec<String>,
    /// Where its selective download file is (its optional parts), if it
    /// has one ([`crate::parse_selective`]).
    pub selective: Option<String>,
}

#[derive(Deserialize)]
struct BuildReply {
    #[serde(default)]
    elements: Vec<BuildElement>,
}

#[derive(Deserialize)]
struct BuildElement {
    #[serde(rename = "buildVersion", default)]
    build_version: String,
    #[serde(default)]
    manifests: Vec<ManifestLink>,
    #[serde(rename = "selectiveDownload", default)]
    selective: Option<Vec<ManifestLink>>,
}

#[derive(Deserialize)]
struct ManifestLink {
    uri: String,
    #[serde(rename = "queryParams", default)]
    query: Vec<QueryParam>,
}

#[derive(Deserialize)]
struct QueryParam {
    name: String,
    value: String,
}

/// Where a build is, from Epic's reply.
fn build_from(json: &str) -> Result<Build, Error> {
    let reply: BuildReply = serde_json::from_str(json)
        .map_err(|err| Error::Unexpected(format!("Epic's build: {err}")))?;
    let element = reply
        .elements
        .into_iter()
        .next()
        .ok_or_else(|| Error::Unexpected("Epic offers no build of this game".into()))?;
    let link = |link: &ManifestLink| {
        let mut url = link.uri.clone();
        for (i, param) in link.query.iter().enumerate() {
            url.push(if i == 0 { '?' } else { '&' });
            url.push_str(&percent_encode(&param.name));
            url.push('=');
            url.push_str(&percent_encode(&param.value));
        }
        url
    };
    let selective = element
        .selective
        .as_ref()
        .and_then(|links| links.first())
        .map(link);
    let mut manifests = Vec::new();
    let mut chunk_bases = Vec::new();
    // CDNs that don't sign their links first: their chunks need no token.
    let mut links = element.manifests;
    links.sort_by_key(|link| !link.query.is_empty());
    for link in links {
        let mut url = link.uri.clone();
        for (i, param) in link.query.iter().enumerate() {
            url.push(if i == 0 { '?' } else { '&' });
            url.push_str(&percent_encode(&param.name));
            url.push('=');
            url.push_str(&percent_encode(&param.value));
        }
        manifests.push(url);
        if let Some((base, _)) = link.uri.rsplit_once('/') {
            let base = base.to_owned();
            if !chunk_bases.contains(&base) {
                chunk_bases.push(base);
            }
        }
    }
    if manifests.is_empty() {
        return Err(Error::Unexpected(
            "Epic gave no manifest for this build".into(),
        ));
    }
    Ok(Build {
        version: element.build_version,
        manifests,
        chunk_bases,
        selective,
    })
}

/// Why a request to Epic failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Epic couldn't be reached: no network, a timeout, a TLS failure.
    Network(String),
    /// The session is no longer good, or the code was wrong or used: the
    /// user signs in again.
    SignedOut(String),
    /// Epic refused the request.
    Refused {
        /// The HTTP status.
        status: u16,
        /// Epic's explanation.
        message: String,
    },
    /// Epic's reply wasn't what Skiff understands.
    Unexpected(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(message) => write!(f, "couldn't reach Epic: {message}"),
            Error::SignedOut(message) => write!(f, "Epic needs you to sign in again: {message}"),
            Error::Refused { status, message } => {
                write!(f, "Epic refused the request ({status}): {message}")
            }
            Error::Unexpected(message) => write!(f, "Epic's reply wasn't understood: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ureq::Error> for Error {
    fn from(err: ureq::Error) -> Error {
        Error::Network(err.to_string())
    }
}

/// Epic's error replies.
#[derive(Deserialize)]
struct Refusal {
    #[serde(rename = "errorCode", default)]
    code: String,
    #[serde(rename = "errorMessage", default)]
    message: String,
}

/// Talks to Epic. Blocking: run it off async threads. Cheap to clone; clones
/// share connections.
#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

impl Default for Client {
    fn default() -> Self {
        Client::new()
    }
}

impl Client {
    /// A client with a 30-second timeout on each request.
    pub fn new() -> Client {
        // Enough connections kept open for a download's parallel fetches to
        // each reuse one, rather than connecting again per chunk.
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .max_idle_connections(64)
            .max_idle_connections_per_host(16)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build();
        Client {
            agent: config.into(),
        }
    }

    /// Exchanges an authorisation code ([`crate::authorization_code`]) for a
    /// session.
    pub fn sign_in(&self, code: &str) -> Result<Session, Error> {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("token_type", "eg1"),
        ])
    }

    /// A fresh session from `session`'s refresh token.
    pub fn refresh(&self, session: &Session) -> Result<Session, Error> {
        self.token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &session.refresh_token),
            ("token_type", "eg1"),
        ])
    }

    fn token(&self, form: &[(&str, &str)]) -> Result<Session, Error> {
        let reply = self
            .agent
            .post(format!("{ACCOUNTS}/account/api/oauth/token"))
            .header("Authorization", CLIENT_AUTH)
            .send_form(form.iter().copied())?;
        session_from(&read(reply)?, now())
    }

    /// A one-time code a game exchanges for its own sign-in when it starts
    /// (`-AUTH_PASSWORD`, with `-AUTH_TYPE=exchangecode`), as Epic's
    /// launcher passes.
    pub fn exchange_code(&self, session: &Session) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Exchange {
            code: String,
        }
        let reply = self
            .agent
            .get(format!("{ACCOUNTS}/account/api/oauth/exchange"))
            .header("Authorization", bearer(session))
            .call()?;
        let exchange: Exchange = serde_json::from_str(&read(reply)?)
            .map_err(|err| Error::Unexpected(format!("Epic's exchange code: {err}")))?;
        Ok(exchange.code)
    }

    /// Ends `session` at Epic, so its tokens stop working.
    pub fn sign_out(&self, session: &Session) -> Result<(), Error> {
        let reply = self
            .agent
            .delete(format!(
                "{ACCOUNTS}/account/api/oauth/sessions/kill/{}",
                session.access_token
            ))
            .header("Authorization", bearer(session))
            .call()?;
        read(reply).map(drop)
    }

    /// Everything the account owns that can be installed, every page of
    /// it.
    pub fn library(&self, session: &Session) -> Result<Vec<LibraryItem>, Error> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut url = format!("{LIBRARY}/library/api/public/items?includeMetadata=true");
            if let Some(cursor) = &cursor {
                url.push_str("&cursor=");
                url.push_str(&percent_encode(cursor));
            }
            let reply = self
                .agent
                .get(url)
                .header("Authorization", bearer(session))
                .call()?;
            let (page, next) = library_page(&read(reply)?)?;
            items.extend(page);
            match next {
                // A cursor that doesn't move would loop forever.
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => break,
            }
        }
        Ok(items)
    }

    /// The Windows builds on offer to the account: each app name's build
    /// version. An owned item missing here has no Windows build.
    pub fn windows_builds(&self, session: &Session) -> Result<HashMap<String, String>, Error> {
        let reply = self
            .agent
            .get(format!(
                "{LAUNCHER}/launcher/api/public/assets/Windows?label=Live"
            ))
            .header("Authorization", bearer(session))
            .call()?;
        builds(&read(reply)?)
    }

    /// What the catalogue says about `item`.
    pub fn details(&self, session: &Session, item: &LibraryItem) -> Result<Details, Error> {
        let reply = self
            .agent
            .get(format!(
                "{CATALOG}/catalog/api/shared/namespace/{}/bulk/items?id={}\
                 &includeDLCDetails=true&includeMainGameDetails=true&country=US&locale=en",
                percent_encode(&item.namespace),
                percent_encode(&item.catalog_item_id),
            ))
            .header("Authorization", bearer(session))
            .call()?;
        details(&read(reply)?, &item.catalog_item_id)
    }

    /// `item`'s short store description (`title` is the game's, to tell
    /// its offer apart); empty if the store has none.
    pub fn description(
        &self,
        session: &Session,
        item: &LibraryItem,
        title: &str,
    ) -> Result<String, Error> {
        let reply = self
            .agent
            .get(format!(
                "{CATALOG}/catalog/api/shared/namespace/{}/offers\
                 ?status=SUNSET%7CACTIVE&country=US&locale=en&start=0&count=100",
                percent_encode(&item.namespace),
            ))
            .header("Authorization", bearer(session))
            .call()?;
        offer_description(&read(reply)?, &item.catalog_item_id, title)
    }

    /// An ownership token for `item`, for games whose DRM checks it
    /// ([`Details::ownership_token`]): bytes the game reads from a file
    /// named by `-epicovt`.
    pub fn ownership_token(&self, session: &Session, item: &LibraryItem) -> Result<Vec<u8>, Error> {
        let mut reply = self
            .agent
            .post(format!(
                "{ECOMMERCE}/ecommerceintegration/api/public/platforms/EPIC/identities/{}/ownershipToken",
                percent_encode(&session.account_id),
            ))
            .header("Authorization", bearer(session))
            .send_form([(
                "nsCatalogItemId",
                format!("{}:{}", item.namespace, item.catalog_item_id).as_str(),
            )])?;
        let status = reply.status().as_u16();
        if !(200..300).contains(&status) {
            let body = reply.body_mut().read_to_string().unwrap_or_default();
            return Err(refusal(status, &body));
        }
        reply
            .body_mut()
            .with_config()
            .limit(REPLY_LIMIT)
            .read_to_vec()
            .map_err(Error::from)
    }

    /// The optional parts of `build`, with titles in `language`; `None`
    /// if it has none (it installs whole).
    pub fn optional_parts(
        &self,
        build: &Build,
        language: &str,
    ) -> Result<Option<Vec<crate::OptionalPart>>, Error> {
        let Some(url) = &build.selective else {
            return Ok(None);
        };
        let bytes = self.download(url, REPLY_LIMIT)?;
        let text = String::from_utf8_lossy(&bytes);
        crate::parse_selective(&text, language)
            .map(Some)
            .map_err(Error::Unexpected)
    }

    /// Where the current Windows build of `item` is.
    pub fn build(&self, session: &Session, item: &LibraryItem) -> Result<Build, Error> {
        let reply = self
            .agent
            .get(format!(
                "{LAUNCHER}/launcher/api/public/assets/v2/platform/Windows/namespace/{}\
                 /catalogItem/{}/app/{}/label/Live",
                percent_encode(&item.namespace),
                percent_encode(&item.catalog_item_id),
                percent_encode(&item.app_name),
            ))
            .header("Authorization", bearer(session))
            .call()?;
        build_from(&read(reply)?)
    }

    /// The manifest of `build`, its raw bytes and as read: from the first
    /// address that answers.
    pub fn manifest(&self, build: &Build) -> Result<(Vec<u8>, Manifest), Error> {
        let mut last = Error::Unexpected("no manifest address".into());
        for url in &build.manifests {
            match self.download(url, MANIFEST_LIMIT) {
                Ok(bytes) => {
                    let manifest = Manifest::parse(&bytes)
                        .map_err(|err| Error::Unexpected(format!("the manifest: {err}")))?;
                    return Ok((bytes, manifest));
                }
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    /// One chunk's data, checked against its hash: from the first CDN
    /// folder that has it.
    pub fn chunk(&self, build: &Build, version: u32, chunk: &Chunk) -> Result<Vec<u8>, Error> {
        self.chunk_from(build, version, chunk, 0)
    }

    /// [`Client::chunk`], trying the CDN folders from the `first` on (and
    /// round to those before it): to ask again, while one is slow, from
    /// another.
    pub fn chunk_from(
        &self,
        build: &Build,
        version: u32,
        chunk: &Chunk,
        first: usize,
    ) -> Result<Vec<u8>, Error> {
        let path = chunk.path(version);
        let mut last = Error::Unexpected("no CDN to fetch from".into());
        let bases = &build.chunk_bases;
        let first = first % bases.len().max(1);
        for base in bases[first..].iter().chain(&bases[..first]) {
            match self.download(&format!("{base}/{path}"), CHUNK_LIMIT) {
                Ok(bytes) => {
                    return crate::decode_chunk(&bytes, chunk)
                        .map_err(|err| Error::Unexpected(format!("a chunk: {err}")));
                }
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    /// What Epic holds of the account's saves for `app_name`.
    pub fn cloud_files(&self, session: &Session, app_name: &str) -> Result<CloudFiles, Error> {
        let reply = self
            .agent
            .get(format!(
                "{SAVES}/api/v1/access/egstore/savesync/{}/{}/",
                percent_encode(&session.account_id),
                percent_encode(app_name),
            ))
            .header("Authorization", bearer(session))
            .call()?;
        CloudFiles::from_json(&read(reply)?).map_err(Error::Unexpected)
    }

    /// The files of `save`, each checked against its hash.
    pub fn download_save(
        &self,
        files: &CloudFiles,
        save: &CloudSave,
    ) -> Result<Vec<SaveFile>, Error> {
        let link = files.manifest_link(save).ok_or_else(|| {
            Error::Unexpected(format!("Epic gave no link to the save {}", save.name))
        })?;
        let bytes = self.download(link, MANIFEST_LIMIT)?;
        let manifest = Manifest::parse(&bytes)
            .map_err(|err| Error::Unexpected(format!("the save's manifest: {err}")))?;
        let total: u64 = manifest.files.iter().map(|file| file.size).sum();
        if total > SAVE_LIMIT {
            return Err(Error::Unexpected(
                "the save is larger than Skiff accepts".into(),
            ));
        }
        let mut failure = None;
        let unpacked = crate::saves::unpack(&manifest, |chunk| {
            let path = chunk.path(manifest.version);
            let link = files
                .chunk_link(save, &path)
                .ok_or_else(|| format!("the save is missing a chunk ({path})"))?;
            let bytes = self.download(link, CHUNK_LIMIT).map_err(|err| {
                let text = err.to_string();
                failure = Some(err);
                text
            })?;
            crate::decode_chunk(&bytes, chunk).map_err(|err| format!("a save chunk: {err}"))
        });
        match unpacked {
            Ok(files) => Ok(files),
            Err(message) => Err(failure.unwrap_or(Error::Unexpected(message))),
        }
    }

    /// Uploads a save packed by [`crate::pack`]: asks Epic where each file
    /// goes, then sends them in order, so the manifest (last) goes only
    /// once its chunks are there.
    pub fn upload_save(
        &self,
        session: &Session,
        app_name: &str,
        uploads: &[(String, Vec<u8>)],
    ) -> Result<(), Error> {
        let names: Vec<&str> = uploads.iter().map(|(name, _)| name.as_str()).collect();
        let reply = self
            .agent
            .post(format!(
                "{SAVES}/api/v1/access/egstore/savesync/{}/{}/",
                percent_encode(&session.account_id),
                percent_encode(app_name),
            ))
            .header("Authorization", bearer(session))
            .header("Content-Type", "application/json")
            .send(serde_json::json!({ "files": names }).to_string())?;
        let links = CloudFiles::write_links(&read(reply)?).map_err(Error::Unexpected)?;
        for (name, bytes) in uploads {
            let link = links
                .get(name)
                .ok_or_else(|| Error::Unexpected(format!("Epic gave nowhere to put {name}")))?;
            let reply = self.agent.put(link).send(&bytes[..])?;
            let status = reply.status().as_u16();
            if !(200..300).contains(&status) {
                return Err(Error::Refused {
                    status,
                    message: format!("Epic's save storage answered {status}"),
                });
            }
        }
        Ok(())
    }

    /// The body at `url`, up to `limit` bytes, or why not.
    fn download(&self, url: &str, limit: u64) -> Result<Vec<u8>, Error> {
        let mut reply = self.agent.get(url).call()?;
        let status = reply.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Error::Refused {
                status,
                message: format!("the CDN answered {status}"),
            });
        }
        reply
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(Error::from)
    }

    /// A game's achievements, by its namespace, with names and
    /// descriptions in `locale` (`"en-US"`); empty if it has none. Public:
    /// no session needed.
    pub fn achievements(
        &self,
        namespace: &str,
        locale: &str,
    ) -> Result<Vec<AchievementInfo>, Error> {
        let body = serde_json::json!({
            "query": LIST_QUERY,
            "variables": { "sandboxId": namespace, "locale": locale },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .send(body.to_string())?;
        parse_achievements(&read(reply)?).map_err(Error::Unexpected)
    }

    /// The achievements the signed-in account unlocked in the game with
    /// `namespace`.
    pub fn unlocked_achievements(
        &self,
        session: &Session,
        namespace: &str,
    ) -> Result<Vec<Unlocked>, Error> {
        let body = serde_json::json!({
            "query": PROGRESS_QUERY,
            "variables": { "epicAccountId": session.account_id, "sandboxId": namespace },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .header("Authorization", bearer(session))
            .send(body.to_string())?;
        parse_progress(&read(reply)?).map_err(Error::Unexpected)
    }

    /// The store's product for the game in `namespace`, if it has one.
    pub fn product_id(&self, namespace: &str) -> Result<Option<String>, Error> {
        let body = serde_json::json!({
            "query": PRODUCT_QUERY,
            "variables": { "namespace": namespace },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .send(body.to_string())?;
        Ok(crate::product_id_from(&read(reply)?))
    }

    /// `account`'s unlocked achievements in `product`, from their profile;
    /// `None` if it's private.
    pub fn profile_achievements(
        &self,
        session: &Session,
        account: &str,
        product: &str,
    ) -> Result<Option<Vec<Unlocked>>, Error> {
        let body = serde_json::json!({
            "query": PROFILE_PROGRESS_QUERY,
            "variables": { "epicAccountId": account, "productId": product },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .header("Authorization", bearer(session))
            .send(body.to_string())?;
        Ok(crate::parse_profile_progress(&read(reply)?))
    }

    /// The address of the store page for the game in `namespace`, if it
    /// has one (a game no longer sold has none).
    pub fn store_page(&self, namespace: &str) -> Result<Option<String>, Error> {
        let body = serde_json::json!({
            "query": STORE_PAGE_QUERY,
            "variables": { "namespace": namespace },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .send(body.to_string())?;
        Ok(store_page_from(&read(reply)?))
    }

    /// The account's friends and requests.
    pub fn friends(&self, session: &Session) -> Result<FriendsSummary, Error> {
        let reply = self
            .agent
            .get(format!(
                "{FRIENDS}/friends/api/v1/{}/summary",
                session.account_id
            ))
            .header("Authorization", bearer(session))
            .call()?;
        crate::parse_summary(&read(reply)?).map_err(Error::Unexpected)
    }

    /// The display names of `accounts`, asked a hundred at a time. An
    /// account without one is left out.
    pub fn display_names(
        &self,
        session: &Session,
        accounts: &[String],
    ) -> Result<HashMap<String, String>, Error> {
        let mut names = HashMap::new();
        for batch in accounts.chunks(100) {
            let query: Vec<String> = batch
                .iter()
                .map(|account| format!("accountId={}", percent_encode(account)))
                .collect();
            let reply = self
                .agent
                .get(format!(
                    "{ACCOUNTS}/account/api/public/account?{}",
                    query.join("&")
                ))
                .header("Authorization", bearer(session))
                .call()?;
            names.extend(crate::parse_names(&read(reply)?).map_err(Error::Unexpected)?);
        }
        Ok(names)
    }

    /// When each of the account's friends was last online, Unix seconds.
    pub fn last_online(&self, session: &Session) -> Result<HashMap<String, u64>, Error> {
        let reply = self
            .agent
            .get(format!(
                "{PRESENCE}/presence/api/v1/_/{}/last-online",
                session.account_id
            ))
            .header("Authorization", bearer(session))
            .call()?;
        crate::parse_last_online(&read(reply)?).map_err(Error::Unexpected)
    }

    /// `account`'s profile, as far as they let others see it.
    pub fn profile(
        &self,
        session: &Session,
        account: &str,
        locale: &str,
    ) -> Result<ProfileReply, Error> {
        let body = serde_json::json!({
            "query": PROFILE_QUERY,
            "variables": { "epicAccountId": account, "locale": locale },
        });
        let reply = self
            .agent
            .post(GRAPHQL)
            .header("Content-Type", "application/json")
            .header("Authorization", bearer(session))
            .send(body.to_string())?;
        crate::parse_profile(&read(reply)?).map_err(Error::Unexpected)
    }

    /// Accepts `account`'s request, or sends them one.
    pub fn befriend(&self, session: &Session, account: &str) -> Result<(), Error> {
        let reply = self
            .agent
            .post(self.friend_url(session, account))
            .header("Authorization", bearer(session))
            .send_empty()?;
        read(reply).map(drop)
    }

    /// Removes `account` as a friend, or declines or cancels a request.
    pub fn unfriend(&self, session: &Session, account: &str) -> Result<(), Error> {
        let reply = self
            .agent
            .delete(self.friend_url(session, account))
            .header("Authorization", bearer(session))
            .call()?;
        read(reply).map(drop)
    }

    fn friend_url(&self, session: &Session, account: &str) -> String {
        format!(
            "{FRIENDS}/friends/api/v1/{}/friends/{}",
            session.account_id,
            percent_encode(account)
        )
    }

    /// The account with display name `name`; `None` if there's none.
    pub fn account_named(&self, session: &Session, name: &str) -> Result<Option<String>, Error> {
        let reply = self
            .agent
            .get(format!(
                "{ACCOUNTS}/account/api/public/account/displayName/{}",
                percent_encode(name)
            ))
            .header("Authorization", bearer(session))
            .call()?;
        if reply.status().as_u16() == 404 {
            return Ok(None);
        }
        crate::parse_account_id(&read(reply)?)
            .map(Some)
            .map_err(Error::Unexpected)
    }

    /// A picture from Epic's image server, as bytes. Epic's picture links
    /// can hold spaces (`…/Hero Art_….jpg`), which a URL can't: they're
    /// encoded here.
    pub fn picture(&self, url: &str) -> Result<Vec<u8>, Error> {
        let mut reply = self.agent.get(encode_url(url)).call()?;
        let status = reply.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Error::Refused {
                status,
                message: format!("no picture at {url}"),
            });
        }
        reply
            .body_mut()
            .with_config()
            .limit(PICTURE_LIMIT)
            .read_to_vec()
            .map_err(Error::from)
    }
}

fn bearer(session: &Session) -> String {
    format!("bearer {}", session.access_token)
}

/// A reply's body, or what its failure means.
fn read(mut reply: ureq::http::Response<ureq::Body>) -> Result<String, Error> {
    let status = reply.status().as_u16();
    let body = reply
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT)
        .read_to_string()?;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    Err(refusal(status, &body))
}

/// What a failed reply means.
fn refusal(status: u16, body: &str) -> Error {
    let refusal: Option<Refusal> = serde_json::from_str(body).ok();
    let (code, message) = refusal
        .map(|refusal| (refusal.code, refusal.message))
        .unwrap_or_default();
    let message = if message.is_empty() {
        format!("HTTP {status}")
    } else {
        message
    };
    let signed_out = status == 401
        || code.contains("invalid_grant")
        || code.contains("invalid_token")
        || code.contains("token_verification_failed")
        || code.contains("authorization_code_not_found");
    if signed_out {
        Error::SignedOut(message)
    } else {
        Error::Refused { status, message }
    }
}

/// `url` with every byte a URL can't hold as it is (a space, a quote,
/// anything outside ASCII) percent-encoded; what's already valid, `%`
/// escapes included, is left alone.
fn encode_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        let allowed = byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte);
        if allowed {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Unix seconds now.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// `text` safe in a URL's query or path: everything but unreserved
/// characters percent-encoded.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_say_whether_to_sign_in_again() {
        let used = r#"{"errorCode":"errors.com.epicgames.account.oauth.authorization_code_not_found","errorMessage":"Sorry the authorization code you supplied was not found.","numericErrorCode":18059}"#;
        assert_eq!(
            refusal(400, used),
            Error::SignedOut("Sorry the authorization code you supplied was not found.".into())
        );
        assert!(matches!(refusal(401, ""), Error::SignedOut(_)));
        assert_eq!(
            refusal(503, "<html>"),
            Error::Refused {
                status: 503,
                message: "HTTP 503".into()
            }
        );
    }

    #[test]
    fn picture_links_with_spaces_are_encoded() {
        assert_eq!(
            encode_url(
                "https://cdn1.epicgames.com/ns/item/Hero Art_TotNS-1920x1080-ab.jpg?w=1&h=2"
            ),
            "https://cdn1.epicgames.com/ns/item/Hero%20Art_TotNS-1920x1080-ab.jpg?w=1&h=2"
        );
        assert_eq!(encode_url("https://x/a%20b é"), "https://x/a%20b%20%C3%A9");
    }

    #[test]
    fn a_build_lists_its_manifests_and_chunk_folders() {
        let json = r#"{"elements":[{"appName":"Sample","labelName":"Live-Windows","buildVersion":"1.2.3","hash":"h","manifests":[
            {"uri":"https://signed.example/Builds/Org/abc/default/x.manifest","queryParams":[{"name":"f_token","value":"a b"}]},
            {"uri":"https://open.example/Builds/Org/abc/default/x.manifest"}]}]}"#;
        let build = build_from(json).unwrap();
        assert_eq!(build.version, "1.2.3");
        assert_eq!(
            build.manifests,
            [
                "https://open.example/Builds/Org/abc/default/x.manifest",
                "https://signed.example/Builds/Org/abc/default/x.manifest?f_token=a%20b",
            ]
        );
        assert_eq!(
            build.chunk_bases,
            [
                "https://open.example/Builds/Org/abc/default",
                "https://signed.example/Builds/Org/abc/default",
            ]
        );
        assert!(build_from(r#"{"elements":[]}"#).is_err());
        assert_eq!(build.selective, None);
        let with = r#"{"elements":[{"buildVersion":"1","manifests":[{"uri":"https://x/y/z.manifest"}],
            "selectiveDownload":[{"uri":"https://sd.example/a.sdmeta","queryParams":[{"name":"cf_token","value":"t"}]}]}]}"#;
        assert_eq!(
            build_from(with).unwrap().selective.as_deref(),
            Some("https://sd.example/a.sdmeta?cf_token=t")
        );
    }

    #[test]
    fn cursors_are_encoded() {
        assert_eq!(percent_encode("ab+/=c"), "ab%2B%2F%3Dc");
        assert_eq!(percent_encode("A-z_0.~"), "A-z_0.~");
    }
}
