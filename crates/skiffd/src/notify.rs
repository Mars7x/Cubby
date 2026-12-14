//! Desktop notifications for downloads that end while nobody may be looking:
//! a game installed or updated, or one that couldn't be. They go through
//! the Notification portal, so the desktop shows them as Skiff's and its
//! own settings turn them off. The service sends them, as it carries on
//! with the window closed.

use crate::Service;
use ashpd::desktop::notification::{Notification, NotificationProxy, Priority};
use ashpd::zvariant::OwnedValue;
use futures_lite::StreamExt;
use skiff_core::{GameId, JobKind};
use skiff_proto::Shown;
use std::collections::HashMap;
use std::sync::{OnceLock, Weak};

/// How a job ended, as far as a notification cares.
pub(crate) enum Outcome<'a> {
    Finished,
    Failed(&'a str),
}

/// A notification's title and body for a job of `kind` on `title` that
/// ended as `outcome`, if it's one worth telling: installs and updates.
/// Checking, moving and uninstalling are watched as they happen.
pub(crate) fn message(
    kind: &JobKind,
    title: &str,
    outcome: &Outcome<'_>,
) -> Option<(String, String)> {
    let installing = match kind {
        JobKind::Install { .. } => true,
        JobKind::Update { .. } | JobKind::ChangeAddOns { .. } => false,
        _ => return None,
    };
    Some(match (outcome, installing) {
        (Outcome::Finished, true) => (format!("{title} is installed"), "Ready to play".into()),
        (Outcome::Finished, false) => (format!("{title} is updated"), "Ready to play".into()),
        (Outcome::Failed(why), true) => (format!("Couldn't install {title}"), sentence(why)),
        (Outcome::Failed(why), false) => (format!("Couldn't update {title}"), sentence(why)),
    })
}

/// An error's message as a sentence: capitalised, ending in a full stop.
fn sentence(message: &str) -> String {
    let mut chars = message.trim().chars();
    let mut out: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return "Open Downloads to see why.".into(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// The action a notification's press sends back, and the page it opens.
const SHOW: &str = "show";

/// Shows `title` and `body` as a notification for `game`, replacing the
/// last one for it; pressing it shows `what`. On a thread of its own, so a
/// slow portal holds nothing up; one that can't be reached is only logged.
pub(crate) fn send(service: &Service, game: &GameId, what: Shown, title: String, body: String) {
    // Tests run no desktop to show them to.
    if cfg!(test) {
        return;
    }
    listen(service.this());
    let id = format!("game-{game}");
    let target = match what {
        Shown::Game(game) => game.to_string(),
        Shown::Downloads => DOWNLOADS.to_owned(),
    };
    let sent = std::thread::Builder::new()
        .name("notify".into())
        .spawn(move || {
            let shown = futures_lite::future::block_on(async {
                let proxy = NotificationProxy::new().await?;
                proxy
                    .add_notification(
                        &id,
                        Notification::new(&title)
                            .body(body.as_str())
                            .priority(Priority::Normal)
                            .default_action(SHOW)
                            .default_action_target(target.as_str()),
                    )
                    .await
            });
            if let Err(err) = shown {
                eprintln!("skiffd: couldn't show a notification: {err}");
            }
        });
    if let Err(err) = sent {
        eprintln!("skiffd: couldn't show a notification: {err}");
    }
}

/// A press's target naming the Downloads page rather than a game.
const DOWNLOADS: &str = "downloads";

/// Listens, once, for presses on the service's notifications: the portal
/// sends them back to the program that sent them, which is the service.
/// Its listening connection is the one notifications go out on (`ashpd`
/// keeps one session connection), so presses come back to it.
fn listen(service: Weak<Service>) {
    static LISTENING: OnceLock<()> = OnceLock::new();
    if LISTENING.set(()).is_err() {
        return;
    }
    let started = std::thread::Builder::new()
        .name("notification presses".into())
        .spawn(move || {
            let listened = futures_lite::future::block_on(async {
                let proxy = NotificationProxy::new().await?;
                let mut presses = proxy.receive_action_invoked().await?;
                while let Some(press) = presses.next().await {
                    let Some(service) = service.upgrade() else {
                        break;
                    };
                    if press.name() == SHOW
                        && let Some((what, token)) = pressed(press.parameter())
                    {
                        service.show(what, token);
                    }
                }
                Ok::<(), ashpd::Error>(())
            });
            if let Err(err) = listened {
                eprintln!("skiffd: couldn't listen for notification presses: {err}");
            }
        });
    if let Err(err) = started {
        eprintln!("skiffd: couldn't listen for notification presses: {err}");
    }
}

/// What a press asks to show, and the desktop's activation token: the
/// action's target, then the portal's platform data (version 2 on).
fn pressed(parameters: &[OwnedValue]) -> Option<(Shown, Option<String>)> {
    let target = <&str>::try_from(&**parameters.first()?).ok()?;
    let what = match target {
        DOWNLOADS => Shown::Downloads,
        game => Shown::Game(game.parse().ok()?),
    };
    let token = parameters.get(1).and_then(|data| {
        let data: HashMap<String, OwnedValue> = data.try_clone().ok()?.try_into().ok()?;
        let token = <&str>::try_from(&**data.get("activation-token")?).ok()?;
        Some(token.to_owned())
    });
    Some((what, token))
}

impl Service {
    /// Shows `what` in a window, brought forward with `token`: the open
    /// one, told to; else a new one, started on it.
    pub(crate) fn show(&self, what: Shown, token: Option<String>) {
        if self.watched() {
            self.publish(skiff_proto::Event::Show { what, token });
            return;
        }
        let page = match &what {
            Shown::Game(game) => game.to_string(),
            Shown::Downloads => DOWNLOADS.to_owned(),
        };
        let Ok(program) = std::env::current_exe() else {
            return;
        };
        let mut window = std::process::Command::new(program.with_file_name("skiff"));
        window.arg(page);
        if let Some(token) = token {
            window.env("XDG_ACTIVATION_TOKEN", token);
        }
        match window.spawn() {
            // Waited for, so it leaves nothing behind when it closes.
            Ok(mut child) => {
                let _ = std::thread::Builder::new()
                    .name("window".into())
                    .spawn(move || child.wait());
            }
            Err(err) => eprintln!("skiffd: couldn't open a window: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update() -> JobKind {
        JobKind::Update {
            game: GameId::new(skiff_core::Source::Epic, "Game").unwrap(),
        }
    }

    #[test]
    fn installs_and_updates_are_told_in_words() {
        assert_eq!(
            message(&update(), "Among Us", &Outcome::Finished),
            Some(("Among Us is updated".into(), "Ready to play".into()))
        );
        assert_eq!(
            message(&update(), "Among Us", &Outcome::Failed("the drive is full")),
            Some((
                "Couldn't update Among Us".into(),
                "The drive is full.".into()
            ))
        );
        let verify = JobKind::Verify {
            game: GameId::new(skiff_core::Source::Epic, "Game").unwrap(),
        };
        assert_eq!(message(&verify, "Among Us", &Outcome::Finished), None);
    }

    /// A press names its page in the target, and the desktop's token in
    /// the portal's platform data; an older portal sends no token.
    #[test]
    fn a_press_says_what_to_show_and_brings_its_token() {
        use ashpd::zvariant::Value;
        let value = |value: Value<'_>| OwnedValue::try_from(value).unwrap();
        let data = HashMap::from([("activation-token", Value::from("token-1"))]);
        assert_eq!(
            pressed(&[value(Value::from("epic:Game")), value(Value::from(data))]),
            Some((
                Shown::Game(GameId::new(skiff_core::Source::Epic, "Game").unwrap()),
                Some("token-1".into())
            ))
        );
        assert_eq!(
            pressed(&[value(Value::from(DOWNLOADS))]),
            Some((Shown::Downloads, None))
        );
        assert_eq!(pressed(&[value(Value::from("not a game"))]), None);
        assert_eq!(pressed(&[]), None);
    }
}
