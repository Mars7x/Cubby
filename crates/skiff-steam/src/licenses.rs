//! Free licenses: apps anyone may have for the asking, as the Steam client
//! asks for them when a game needs one (Valve's anti-cheat runtimes for
//! Proton, Easy Anti-Cheat's and BattlEye's).

use crate::session::Session;
use crate::{Error, Result};
use prost::Message;

/// `EMsg::ClientRequestFreeLicense`.
const REQUEST_FREE_LICENSE: u32 = 5572;

#[derive(Clone, PartialEq, Message)]
struct FreeLicenseRequest {
    #[prost(uint32, repeated, tag = "2")]
    appids: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
struct FreeLicenseResponse {
    #[prost(uint32, optional, tag = "1")]
    eresult: Option<u32>,
    #[prost(uint32, repeated, tag = "3")]
    granted_appids: Vec<u32>,
}

/// Asks Steam to give the account `appid`, a free app. Fine if the account
/// already has it.
pub fn request_free(session: &Session, appid: u32) -> Result<()> {
    let answers: Vec<FreeLicenseResponse> = session.connection.request(
        REQUEST_FREE_LICENSE,
        &FreeLicenseRequest {
            appids: vec![appid],
        },
        |_| false,
    )?;
    match answers.first().and_then(|answer| answer.eresult) {
        // OK, whether or not it was granted just now (already owned).
        Some(1) => Ok(()),
        Some(result) => Err(Error::Refused {
            result: result as i32,
            message: format!("Steam wouldn't give the free app {appid}"),
        }),
        None => Err(Error::Protocol(
            "Steam didn't answer for the free app".into(),
        )),
    }
}
