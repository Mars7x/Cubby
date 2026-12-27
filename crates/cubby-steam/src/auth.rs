//! Signing in to a Steam account, as Steam's client does since 2023: the
//! `Authentication` service, over a CM connection before signing on.
//!
//! 1. Begin, with the account's name and password (encrypted with the
//!    RSA key Steam gives for the account) or with a QR code for the Steam
//!    app to scan.
//! 2. Steam says what it needs to confirm it's the user
//!    ([`Confirmation`]): a code from the Steam app or an email, or approval
//!    in the app. A code is sent with [`submit_code`].
//! 3. Poll at the interval Steam gave until it hands over the tokens. A QR
//!    code's address changes while polling; it's redrawn from
//!    [`Pending::challenge_url`].
//!
//! The refresh token (a JWT, good for about 200 days) is what signs on
//! later. `guard_data` lets this computer skip the email code next time.

use crate::cm::Connection;
use crate::proto;
use crate::{Error, Result};
use std::time::Duration;

/// `EAuthTokenPlatformType::SteamClient`: tokens that sign on to a CM.
const STEAM_CLIENT: i32 = 1;
/// `EOSType::LinuxUnknown`.
const LINUX: i32 = -203;
/// `ESessionPersistence::Persistent`: a token that outlives this run.
const PERSISTENT: i32 = 1;

/// One way Steam will take to confirm the sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// A code sent by email, to the address it hints at ("m•••@gmail.com").
    EmailCode(String),
    /// A code from the Steam app's Steam Guard.
    DeviceCode,
    /// Approval of the sign-in in the Steam app.
    DeviceApproval,
    /// A link in an email.
    EmailApproval,
}

/// A sign-in under way.
#[derive(Debug, Clone)]
pub struct Pending {
    client_id: u64,
    request_id: Vec<u8>,
    /// The account's id, once Steam knows it (with a password, at once).
    pub steamid: u64,
    /// How often to poll.
    pub interval: Duration,
    /// What Steam will take to confirm it; empty if nothing.
    pub confirmations: Vec<Confirmation>,
    /// For a QR sign-in: the address its code holds. It changes while
    /// polling.
    pub challenge_url: Option<String>,
}

/// What a finished sign-in gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tokens {
    /// Signs on to Steam (a JWT, about 200 days).
    pub refresh_token: String,
    /// The account's sign-in name.
    pub account_name: String,
    /// The account's id (SteamID64).
    pub steamid: u64,
    /// Remembers this computer, so the email code isn't asked again.
    pub guard_data: Option<String>,
}

/// How this computer names itself in the account's list of devices, as
/// `app` ("Cubby on desk").
fn device_name(app: &str) -> String {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|name| name.trim().to_owned())
        .unwrap_or_default();
    if host.is_empty() {
        app.to_owned()
    } else {
        format!("{app} on {host}")
    }
}

fn device(app: &str) -> proto::DeviceDetails {
    proto::DeviceDetails {
        device_friendly_name: Some(device_name(app)),
        platform_type: Some(STEAM_CLIENT),
        os_type: Some(LINUX),
        // A desktop computer.
        gaming_device_type: Some(1),
    }
}

/// Begins signing in with the account's name and password. `guard_data`:
/// what a sign-in before left, if any.
pub fn begin_with_password(
    connection: &Connection,
    account_name: &str,
    password: &str,
    guard_data: Option<&str>,
) -> Result<Pending> {
    let key: proto::GetPasswordRsaPublicKeyResponse = connection.call(
        "Authentication.GetPasswordRSAPublicKey#1",
        &proto::GetPasswordRsaPublicKeyRequest {
            account_name: Some(account_name.to_owned()),
        },
        false,
    )?;
    let encrypted = encrypt_password(
        password,
        key.publickey_mod.as_deref().unwrap_or_default(),
        key.publickey_exp.as_deref().unwrap_or_default(),
    )?;
    let begun: proto::BeginViaCredentialsResponse = connection.call(
        "Authentication.BeginAuthSessionViaCredentials#1",
        &proto::BeginViaCredentialsRequest {
            device_friendly_name: Some(device_name("Cubby")),
            account_name: Some(account_name.to_owned()),
            encrypted_password: Some(encrypted),
            encryption_timestamp: key.timestamp,
            remember_login: Some(true),
            platform_type: Some(STEAM_CLIENT),
            persistence: Some(PERSISTENT),
            website_id: Some("Unknown".to_owned()),
            device_details: Some(device("Cubby")),
            guard_data: guard_data.map(str::to_owned),
        },
        false,
    )?;
    Ok(Pending {
        client_id: begun.client_id.unwrap_or_default(),
        request_id: begun.request_id.unwrap_or_default(),
        steamid: begun.steamid.unwrap_or_default(),
        interval: interval(begun.interval),
        confirmations: confirmations(&begun.allowed_confirmations),
        challenge_url: None,
    })
}

/// Begins signing in by a QR code the Steam app scans.
pub fn begin_with_qr(connection: &Connection) -> Result<Pending> {
    begin_with_qr_as(connection, "Cubby")
}

/// Begins signing in by a QR code, the sign-in named for `app` in the
/// account's list of devices ("Luma on desk"), for another program than
/// Cubby using this crate.
pub fn begin_with_qr_as(connection: &Connection, app: &str) -> Result<Pending> {
    let begun: proto::BeginViaQrResponse = connection.call(
        "Authentication.BeginAuthSessionViaQR#1",
        &proto::BeginViaQrRequest {
            device_friendly_name: Some(device_name(app)),
            platform_type: Some(STEAM_CLIENT),
            device_details: Some(device(app)),
            website_id: Some("Unknown".to_owned()),
        },
        false,
    )?;
    Ok(Pending {
        client_id: begun.client_id.unwrap_or_default(),
        request_id: begun.request_id.unwrap_or_default(),
        steamid: 0,
        interval: interval(begun.interval),
        confirmations: confirmations(&begun.allowed_confirmations),
        challenge_url: begun.challenge_url,
    })
}

/// Sends a Steam Guard code: from the Steam app (`from_email` false) or an
/// email.
pub fn submit_code(
    connection: &Connection,
    pending: &Pending,
    code: &str,
    from_email: bool,
) -> Result<()> {
    let _: proto::Empty = connection.call(
        "Authentication.UpdateAuthSessionWithSteamGuardCode#1",
        &proto::UpdateWithGuardCodeRequest {
            client_id: Some(pending.client_id),
            steamid: Some(pending.steamid),
            code: Some(code.trim().to_uppercase()),
            // EAuthSessionGuardType: EmailCode 2, DeviceCode 3.
            code_type: Some(if from_email { 2 } else { 3 }),
        },
        false,
    )?;
    Ok(())
}

/// Asks whether the sign-in is done: its tokens if so, else `None` (and a
/// QR code's new address, in `pending`).
pub fn poll(connection: &Connection, pending: &mut Pending) -> Result<Option<Tokens>> {
    let status: proto::PollStatusResponse = connection.call(
        "Authentication.PollAuthSessionStatus#1",
        &proto::PollStatusRequest {
            client_id: Some(pending.client_id),
            request_id: Some(pending.request_id.clone()),
        },
        false,
    )?;
    if let Some(client_id) = status.new_client_id.filter(|id| *id != 0) {
        pending.client_id = client_id;
    }
    if let Some(url) = status.new_challenge_url.filter(|url| !url.is_empty()) {
        pending.challenge_url = Some(url);
    }
    let Some(refresh_token) = status.refresh_token.filter(|token| !token.is_empty()) else {
        return Ok(None);
    };
    let steamid = match pending.steamid {
        0 => steamid_of(&refresh_token)
            .ok_or_else(|| Error::Protocol("the token names no account".into()))?,
        steamid => steamid,
    };
    Ok(Some(Tokens {
        refresh_token,
        account_name: status.account_name.unwrap_or_default(),
        steamid,
        guard_data: status.new_guard_data.filter(|data| !data.is_empty()),
    }))
}

fn interval(seconds: Option<f32>) -> Duration {
    Duration::from_secs_f32(seconds.unwrap_or(5.).clamp(1., 30.))
}

fn confirmations(allowed: &[proto::AllowedConfirmation]) -> Vec<Confirmation> {
    allowed
        .iter()
        .filter_map(|allowed| {
            Some(match allowed.confirmation_type? {
                2 => {
                    Confirmation::EmailCode(allowed.associated_message.clone().unwrap_or_default())
                }
                3 => Confirmation::DeviceCode,
                4 => Confirmation::DeviceApproval,
                5 => Confirmation::EmailApproval,
                _ => return None,
            })
        })
        .collect()
}

/// The password, encrypted with Steam's key for the account (PKCS#1 v1.5),
/// in base64.
fn encrypt_password(password: &str, modulus: &str, exponent: &str) -> Result<String> {
    use base64::Engine;
    let number = |hex: &str| {
        let bytes = decode_hex(hex).ok_or_else(|| Error::Protocol("odd RSA key".into()))?;
        Ok::<_, Error>(rsa::BoxedUint::from_be_slice_vartime(&bytes))
    };
    let key = rsa::PublicKey::new(number(modulus)?, number(exponent)?)
        .map_err(|err| Error::Protocol(err.to_string()))?;
    let encrypted = key
        .encrypt(
            &mut rsa::rand_core::UnwrapErr(getrandom::SysRng),
            rsa::Pkcs1v15Encrypt,
            password.as_bytes(),
        )
        .map_err(|err| Error::Protocol(err.to_string()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(encrypted))
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
        .collect()
}

/// A fresh access token for `steamid`, from its refresh token: what Steam's
/// web pages take as the account's session (`steamLoginSecure`).
pub fn access_token(connection: &Connection, refresh_token: &str, steamid: u64) -> Result<String> {
    let answer: proto::GenerateAccessTokenResponse = connection.call(
        "Authentication.GenerateAccessTokenForApp#1",
        &proto::GenerateAccessTokenRequest {
            refresh_token: Some(refresh_token.to_owned()),
            steamid: Some(steamid),
            // Keep the refresh token as it is: a new one would sign out
            // the saved sign-in.
            renewal_type: Some(0),
        },
        true,
    )?;
    answer
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Error::Protocol("Steam gave no access token".into()))
}

/// A JWT's claims.
fn claims(token: &str) -> Option<serde_json::Value> {
    use base64::Engine;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The account a token is for (its `sub`).
pub fn steamid_of(token: &str) -> Option<u64> {
    claims(token)?.get("sub")?.as_str()?.parse().ok()
}

/// When a token expires, in Unix seconds (its `exp`).
pub fn expires(token: &str) -> Option<u64> {
    claims(token)?.get("exp")?.as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn a_tokens_account_and_expiry_are_read() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"iss":"steam","sub":"76561197960287930","exp":1800000000}"#);
        let token = format!("eyJhbGciOiJFZERTQSJ9.{payload}.c2ln");
        assert_eq!(steamid_of(&token), Some(76561197960287930));
        assert_eq!(expires(&token), Some(1800000000));
        assert_eq!(steamid_of("not a token"), None);
    }

    #[test]
    fn a_password_can_be_read_with_the_key_alone() {
        use rsa::traits::PublicKeyParts;
        // As large as Steam's.
        let mut rng = rsa::rand_core::UnwrapErr(getrandom::SysRng);
        let key = rsa::PrivateKey::new(&mut rng, 2048).unwrap();
        let hex = |number: &rsa::BoxedUint| -> String {
            let bytes = number.to_be_bytes();
            bytes.iter().map(|byte| format!("{byte:02x}")).collect()
        };
        let encrypted = encrypt_password("hunter2", &hex(key.n()), "010001").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encrypted)
            .unwrap();
        assert_eq!(bytes.len(), 256);
        let password = key.decrypt(rsa::Pkcs1v15Encrypt, &bytes).unwrap();
        assert_eq!(password, b"hunter2");
    }

    #[test]
    fn steam_guards_choices_are_read() {
        let allowed = [
            proto::AllowedConfirmation {
                confirmation_type: Some(3),
                associated_message: None,
            },
            proto::AllowedConfirmation {
                confirmation_type: Some(2),
                associated_message: Some("m•••@gmail.com".into()),
            },
            proto::AllowedConfirmation {
                confirmation_type: Some(1),
                associated_message: None,
            },
        ];
        assert_eq!(
            confirmations(&allowed),
            [
                Confirmation::DeviceCode,
                Confirmation::EmailCode("m•••@gmail.com".into())
            ]
        );
    }
}
