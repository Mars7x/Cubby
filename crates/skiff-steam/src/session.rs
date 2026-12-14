//! Signing on: a CM connection becomes the account's, with a refresh token
//! from [`crate::auth`]. Steam then expects a heartbeat at the interval it
//! gave, which a thread of the session's sends until the connection
//! closes.
//!
//! The logon id tells Steam which of the account's sessions this is. The
//! Steam client uses its own, so a different one lets Skiff stay signed on
//! beside it; the same one would replace it (`LogonSessionReplaced`).

use crate::cm::{Connection, PROTOCOL_VERSION, wait};
use crate::proto::{self, emsg};
use crate::{Error, Result};
use std::time::Duration;

/// Steam's client package version, as node-steam-user and SteamKit send.
const CLIENT_PACKAGE_VERSION: u32 = 1771;
/// `EOSType::LinuxUnknown`, as an unsigned field holds it.
const LINUX: u32 = -203_i32 as u32;
/// Chat as the new client does (`chat_mode` 2).
const NEW_CHAT: u32 = 2;
/// Steam obfuscates the logon id with this.
const OBFUSCATION: u32 = 0xBAAD_F00D;

/// A signed-on session.
#[derive(Debug, Clone)]
pub struct Session {
    /// The connection, now the account's.
    pub connection: Connection,
    /// The account's id (SteamID64).
    pub steamid: u64,
    /// The account's public name, if Steam said it.
    pub persona_name: Option<String>,
    /// The country Steam places the account in ("GB"), for the store.
    pub country: Option<String>,
    /// The content region Steam placed this computer in (its cell): content
    /// servers near it are asked for by it.
    pub cell: u32,
    /// The account's licenses, as Steam sent them on signing on: each a
    /// package, with the token that unlocks its product info.
    pub licenses: Vec<(u32, u64)>,
}

/// Signs on to Steam as the account `refresh_token` is for. `logon_id`:
/// this computer's own, kept between runs.
pub fn sign_on(refresh_token: &str, account_name: &str, logon_id: u32) -> Result<Session> {
    let steamid = crate::auth::steamid_of(refresh_token)
        .ok_or_else(|| Error::SignedOut("the saved sign-in can't be read".into()))?;
    if crate::auth::expires(refresh_token).is_some_and(|exp| exp <= unix_now()) {
        return Err(Error::SignedOut("the saved sign-in has expired".into()));
    }
    let connection = Connection::open()?;
    connection.set_session(steamid, 0);
    let answered = connection.expect(emsg::CLIENT_LOG_ON_RESPONSE);
    let account_info = connection.expect(emsg::CLIENT_ACCOUNT_INFO);
    let license_list = connection.expect(emsg::CLIENT_LICENSE_LIST);
    connection.send(
        emsg::CLIENT_LOGON,
        &proto::Logon {
            protocol_version: Some(PROTOCOL_VERSION),
            cell_id: Some(0),
            client_package_version: Some(CLIENT_PACKAGE_VERSION),
            client_language: Some("english".into()),
            client_os_type: Some(LINUX),
            should_remember_password: Some(true),
            obfuscated_private_ip: Some(proto::IpAddress {
                v4: Some(logon_id ^ OBFUSCATION),
            }),
            chat_mode: Some(NEW_CHAT),
            account_name: Some(account_name.to_owned()),
            machine_name: Some(String::new()),
            supports_rate_limit_response: Some(true),
            access_token: Some(refresh_token.to_owned()),
        },
    )?;
    let packet = wait(&answered, Duration::from_secs(30))?;
    let response: proto::LogonResponse = packet.read()?;
    match response.eresult.unwrap_or(2) {
        1 => {}
        // AccessDenied, InvalidPassword, Expired, Revoked: the token's done.
        result @ (5 | 6 | 15 | 26 | 27) => {
            connection.close();
            return Err(Error::SignedOut(format!(
                "Steam no longer takes the saved sign-in (result {result})"
            )));
        }
        result => {
            connection.close();
            return Err(Error::Refused {
                result,
                message: String::new(),
            });
        }
    }
    let session_id = packet.header.client_sessionid.unwrap_or(0);
    let steamid = packet
        .header
        .steamid
        .filter(|id| *id != 0)
        .unwrap_or(steamid);
    connection.set_session(steamid, session_id);
    start_heartbeat(
        connection.clone(),
        Duration::from_secs(response.heartbeat_seconds.unwrap_or(9).clamp(5, 60) as u64),
    );
    let persona_name = wait(&account_info, Duration::from_secs(5))
        .ok()
        .and_then(|packet| packet.read::<proto::AccountInfo>().ok())
        .and_then(|info| info.persona_name);
    // Sent just after signing on; an account without it still signs on.
    let licenses = wait(&license_list, Duration::from_secs(10))
        .ok()
        .and_then(|packet| packet.read::<proto::ClientLicenseList>().ok())
        .map(|list| {
            list.licenses
                .into_iter()
                .filter_map(|license| {
                    Some((license.package_id?, license.access_token.unwrap_or(0)))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Session {
        connection,
        steamid,
        persona_name,
        country: response.user_country,
        cell: response.cell_id.unwrap_or(0),
        licenses,
    })
}

impl Session {
    /// Signs off and closes the connection.
    pub fn sign_off(&self) {
        let _ = self.connection.send(emsg::CLIENT_LOG_OFF, &proto::Empty {});
        std::thread::sleep(Duration::from_millis(200));
        self.connection.close();
    }
}

fn start_heartbeat(connection: Connection, every: Duration) {
    let _ = std::thread::Builder::new()
        .name("steam-heartbeat".into())
        .spawn(move || {
            while connection.is_open() {
                std::thread::sleep(every);
                // Nothing else holds the session: it's over.
                if !connection.held_beyond(1) {
                    connection.close();
                    return;
                }
                if connection
                    .send(
                        emsg::CLIENT_HEART_BEAT,
                        &proto::HeartBeat {
                            send_reply: Some(false),
                        },
                    )
                    .is_err()
                {
                    return;
                }
            }
        });
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}
