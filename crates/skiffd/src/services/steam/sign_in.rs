//! Signing in to Steam in the window: begun by a request, then polled on a
//! thread of its own until Steam hands over the tokens, the user gives up,
//! or it takes too long. How it goes reaches the window as
//! `Event::SignIn`.

use super::{Secret, steam_error};
use crate::Service;
use skiff_core::Source;
use skiff_proto::{Account, Error, ErrorKind, Event, Response, SignInStep, SignInWith};
use skiff_steam::{Confirmation, Connection, Pending};
use std::time::{Duration, Instant};

/// How long a sign-in waits for the user before giving up.
const GIVE_UP_AFTER: Duration = Duration::from_secs(5 * 60);

/// The sign-in under way, if one is: a new one replaces it.
#[derive(Debug, Default)]
pub(crate) struct Flow {
    /// Counts sign-ins, so a replaced one's thread knows to stop.
    generation: u64,
    current: Option<(Connection, Pending)>,
}

impl Service {
    fn steam_flow(&self) -> std::sync::MutexGuard<'_, Flow> {
        crate::util::lock(&self.services.steam.sign_in)
    }

    /// Begins signing in. A wrong password is refused at once; from there,
    /// what Steam asks for comes as events.
    pub(crate) fn begin_steam_sign_in(&self, with: SignInWith) -> Result<Response, Error> {
        self.cancel_steam_sign_in();
        let connection = Connection::open().map_err(steam_error)?;
        let guard_data = self
            .steam()
            .secret
            .as_ref()
            .and_then(|secret| secret.guard_data.clone());
        let pending = match &with {
            SignInWith::Password { name, password } => skiff_steam::auth::begin_with_password(
                &connection,
                name.trim(),
                password,
                guard_data.as_deref(),
            ),
            SignInWith::Qr => skiff_steam::auth::begin_with_qr(&connection),
        }
        .map_err(|err| {
            connection.close();
            steam_error(err)
        })?;
        let first = match &pending.challenge_url {
            Some(url) => Some(SignInStep::Qr(url.clone())),
            None => asked_for(&pending.confirmations),
        };
        let generation = {
            let mut flow = self.steam_flow();
            flow.generation += 1;
            flow.current = Some((connection.clone(), pending.clone()));
            flow.generation
        };
        if let Some(step) = first {
            self.publish(Event::SignIn(Source::Steam, step));
        }
        let service = self.this();
        std::thread::Builder::new()
            .name("steam-sign-in".into())
            .spawn(move || poll_until_done(&service, generation, connection, pending))
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        Ok(Response::Done)
    }

    /// Sends the Steam Guard code the sign-in asked for.
    pub(crate) fn steam_sign_in_code(&self, code: &str) -> Result<Response, Error> {
        let Some((connection, pending)) = self.steam_flow().current.clone() else {
            return Err(Error::new(
                ErrorKind::WrongState,
                "there's no sign-in under way",
            ));
        };
        let by_email = pending
            .confirmations
            .iter()
            .any(|confirmation| matches!(confirmation, Confirmation::EmailCode(_)));
        match skiff_steam::auth::submit_code(&connection, &pending, code, by_email) {
            Ok(()) => Ok(Response::Done),
            Err(skiff_steam::Error::Refused {
                result: 65 | 88, ..
            }) => {
                self.publish(Event::SignIn(Source::Steam, SignInStep::WrongCode));
                Err(Error::new(
                    ErrorKind::Invalid,
                    "That code is wrong, or has expired",
                ))
            }
            Err(err) => Err(steam_error(err)),
        }
    }

    /// Gives up the sign-in under way, if any.
    pub(crate) fn cancel_steam_sign_in(&self) {
        let mut flow = self.steam_flow();
        flow.generation += 1;
        if let Some((connection, _)) = flow.current.take() {
            connection.close();
        }
    }

    /// Steam handed over the tokens: keep them, and sync.
    fn finish_steam_sign_in(&self, tokens: skiff_steam::Tokens) -> Result<(), String> {
        let account = Account {
            id: tokens.steamid.to_string(),
            name: tokens.account_name.clone(),
        };
        self.steam().set_secret(
            Some(Secret {
                refresh_token: tokens.refresh_token,
                account_name: tokens.account_name,
                guard_data: tokens.guard_data,
            }),
            Some(account),
        )?;
        // A session from an earlier account is over.
        if let Some(session) = self
            .services
            .steam
            .session
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
        {
            session.sign_off();
        }
        self.steam().signed_out = None;
        Ok(())
    }
}

/// What Steam asks of the user first, from what it will take: approval in
/// the app if it can, else a code.
fn asked_for(confirmations: &[Confirmation]) -> Option<SignInStep> {
    let approval = confirmations
        .iter()
        .any(|confirmation| matches!(confirmation, Confirmation::DeviceApproval));
    let device_code = confirmations
        .iter()
        .any(|confirmation| matches!(confirmation, Confirmation::DeviceCode));
    let email = confirmations
        .iter()
        .find_map(|confirmation| match confirmation {
            Confirmation::EmailCode(hint) => Some(hint.clone()),
            _ => None,
        });
    if approval {
        Some(SignInStep::NeedsApproval {
            or_code: device_code,
        })
    } else if device_code {
        Some(SignInStep::NeedsCode { email: None })
    } else {
        email.map(|hint| SignInStep::NeedsCode { email: Some(hint) })
    }
}

fn poll_until_done(
    service: &std::sync::Weak<Service>,
    generation: u64,
    connection: Connection,
    mut pending: Pending,
) {
    let began = Instant::now();
    let mut shown_url = pending.challenge_url.clone();
    loop {
        std::thread::sleep(pending.interval);
        let Some(service) = service.upgrade() else {
            return;
        };
        if service.steam_flow().generation != generation {
            return;
        }
        let fail = |why: String| {
            connection.close();
            service.steam_flow().current = None;
            service.publish(Event::SignIn(Source::Steam, SignInStep::Failed(why)));
        };
        if began.elapsed() > GIVE_UP_AFTER {
            fail("That took too long. Start again".into());
            return;
        }
        match skiff_steam::auth::poll(&connection, &mut pending) {
            Ok(None) => {
                if pending.challenge_url != shown_url {
                    shown_url = pending.challenge_url.clone();
                    if let Some(url) = &shown_url {
                        service.publish(Event::SignIn(Source::Steam, SignInStep::Qr(url.clone())));
                    }
                }
                // A QR code scanned asks the app to approve; the same
                // pending sign-in goes on.
                if let Some((_, held)) = service.steam_flow().current.as_mut() {
                    *held = pending.clone();
                }
            }
            Ok(Some(tokens)) => {
                connection.close();
                service.steam_flow().current = None;
                match service.finish_steam_sign_in(tokens) {
                    Ok(()) => {
                        service.publish(Event::SignIn(Source::Steam, SignInStep::Done));
                        service.account_changed(Source::Steam);
                        service.request_steam_sync();
                    }
                    Err(err) => fail(format!("couldn't keep the sign-in: {err}")),
                }
                return;
            }
            Err(err) => {
                fail(err.to_string());
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_in_the_app_is_asked_for_before_a_code() {
        assert_eq!(
            asked_for(&[Confirmation::DeviceCode, Confirmation::DeviceApproval]),
            Some(SignInStep::NeedsApproval { or_code: true })
        );
        assert_eq!(
            asked_for(&[Confirmation::EmailCode("m•••@gmail.com".into())]),
            Some(SignInStep::NeedsCode {
                email: Some("m•••@gmail.com".into())
            })
        );
        assert_eq!(asked_for(&[]), None);
    }
}
