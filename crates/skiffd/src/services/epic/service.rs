//! Epic as one of the daemon's game services: what the window shows of it,
//! its shop's rules, and its account, people and shop behind the services'
//! traits.

use crate::Service;
use crate::services::{GameService, ShopSite, Social};
use skiff_core::{GameId, Source};
use skiff_proto::{Error, Features, Response, ServiceInfo, Shop, ShopAction, Status};

/// The Epic Games Store.
pub(crate) struct Epic;

/// The scheme Epic's site asks its launcher by.
const LAUNCHER_SCHEME: &str = "com.epicgames.launcher:";

/// Run after a launcher link is taken: Epic's page waits to lose focus
/// (the launcher coming forward) before deciding the hand-off worked, and
/// otherwise says "Didn't work?". Skiff took it, so the page is told it
/// lost focus.
const HANDED_OFF: &str = r#"(function () {
  try {
    window.dispatchEvent(new Event('blur'));
    Object.defineProperty(document, 'hidden', { configurable: true, get: function () { return true; } });
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: function () { return 'hidden'; } });
    document.dispatchEvent(new Event('visibilitychange'));
    setTimeout(function () {
      delete document.hidden; delete document.visibilityState;
      document.dispatchEvent(new Event('visibilitychange'));
      window.dispatchEvent(new Event('focus'));
    }, 1500);
  } catch (e) {}
})();"#;

impl GameService for Epic {
    fn source(&self) -> Source {
        Source::Epic
    }

    fn start(&self, service: std::sync::Arc<Service>) {
        super::start_sync(service.clone());
        super::presence::start_presence(service);
    }

    fn refresh(&self, service: &Service) {
        service.request_sync();
    }

    // Epic tells of new builds only with the library, so its check is a
    // whole sync.
    fn check_updates(&self, service: &Service) -> Result<(), Error> {
        service.sync_epic()
    }

    fn info(&self) -> ServiceInfo {
        ServiceInfo {
            source: Source::Epic,
            name: "Epic Games".into(),
            badge: "EPIC".into(),
            icon: "epic".into(),
            features: Features {
                install: true,
                verify: true,
                uninstall: true,
                add_ons: true,
                cloud_saves: true,
                achievements: true,
                friends: true,
                chat: true,
            },
            sign_in: skiff_proto::SignInWay::BrowserCode,
            add_friend_by: "Name".into(),
            shop: Some(Shop {
                name: "Epic Games Store".into(),
                home: "https://store.epicgames.com/".into(),
                hosts: vec![
                    "epicgames.com".into(),
                    "epicgames.dev".into(),
                    "unrealengine.com".into(),
                ],
                launcher_scheme: Some(LAUNCHER_SCHEME.into()),
                // Epic's own header and footer: Skiff's are there.
                hidden: vec![
                    "egs-navigation".into(),
                    "egs-footer".into(),
                    "div:has(> egs-navigation)".into(),
                    "div:has(> egs-footer)".into(),
                ],
                handed_off: Some(HANDED_OFF.into()),
                product_path: Some("/p/".into()),
                // Epic's store's own background.
                page_colour: 0x101014,
                sidebar_colour: None,
                // A sign-in from an exchange code never sets Epic's
                // "remember me": the browser keeps only a session, which
                // Epic ends within a day. Epic's launcher signs its store
                // in afresh each time it opens it; Skiff does after 8 hours.
                sign_in_hours: Some(8),
                sign_in_answer: Some(skiff_epic::SIGN_IN_ANSWER.into()),
                sign_in_hosts: skiff_epic::SIGN_IN_HOSTS.map(str::to_owned).to_vec(),
            }),
        }
    }

    fn account(&self, service: &Service) -> skiff_proto::AccountState {
        let epic = service.epic();
        skiff_proto::AccountState {
            account: epic.account(),
            signed_out: epic.signed_out.clone(),
            client: None,
        }
    }

    fn sign_in_url(&self, service: &Service) -> Result<Response, Error> {
        service.sign_in_url(Source::Epic)
    }

    fn sign_in(&self, service: &Service, code: &str) -> Result<Response, Error> {
        service.sign_in(Source::Epic, code)
    }

    fn sign_out(&self, service: &Service) -> Result<Response, Error> {
        service.sign_out(Source::Epic)
    }

    fn umu_store(&self) -> &'static str {
        "egs"
    }

    fn launch_arguments(
        &self,
        service: &Service,
        game: &GameId,
        windows: bool,
    ) -> (Vec<String>, Vec<String>) {
        let launch_command = service.installed_launch_command(game).unwrap_or_default();
        service.epic_launch_arguments(game, &launch_command, windows)
    }

    fn game_exited(&self, service: &Service, game: &GameId) {
        service.forget_ownership_token(game);
    }

    fn achievements(
        &self,
        service: &Service,
        game: &GameId,
        pictures: crate::kept::Pictures,
    ) -> Result<Response, Error> {
        service.achievements(game, pictures)
    }

    fn preferences_changed(&self, service: &Service) {
        service.reconsider_chat();
    }

    fn installs(&self) -> Option<&dyn crate::services::Installs> {
        Some(self)
    }

    fn cloud_saves(&self) -> Option<&dyn crate::services::CloudSaves> {
        Some(self)
    }

    fn social(&self) -> Option<&dyn Social> {
        Some(self)
    }

    fn shop(&self) -> Option<&dyn ShopSite> {
        Some(self)
    }
}

impl Social for Epic {
    fn friends(&self, service: &Service) -> Result<Response, Error> {
        service.friends()
    }

    fn profile(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.profile(account)
    }

    fn own_status(&self, service: &Service) -> Response {
        service.own_status()
    }

    fn set_status(&self, service: &Service, status: Status) -> Result<Response, Error> {
        service.set_status(status)
    }

    fn compare_achievements(
        &self,
        service: &Service,
        account: &str,
        achievement_set: &str,
        pictures: crate::kept::Pictures,
    ) -> Result<Response, Error> {
        service.compare_achievements(account, achievement_set, pictures)
    }

    fn befriend(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.befriend(account)
    }

    fn unfriend(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.unfriend(account)
    }

    fn add_friend(&self, service: &Service, name: &str) -> Result<Response, Error> {
        service.add_friend(name)
    }

    fn conversations(&self, service: &Service) -> Result<Response, Error> {
        Ok(service.epic_conversations())
    }

    fn messages(&self, service: &Service, chat: &skiff_proto::Chat) -> Result<Response, Error> {
        match chat {
            skiff_proto::Chat::Friend(person) => Ok(service.epic_messages(&person.id)),
            skiff_proto::Chat::Group { .. } => Ok(Response::Messages(Vec::new())),
        }
    }

    fn send_message(
        &self,
        service: &Service,
        chat: &skiff_proto::Chat,
        text: &str,
    ) -> Result<Response, Error> {
        match chat {
            skiff_proto::Chat::Friend(person) => service.epic_send_message(&person.id, text),
            skiff_proto::Chat::Group { .. } => Err(Error::new(
                skiff_proto::ErrorKind::Unsupported,
                "Epic has no group chats Skiff can reach",
            )),
        }
    }
}

impl ShopSite for Epic {
    fn web_sign_in(&self, service: &Service) -> Result<Response, Error> {
        service.web_sign_in()
    }

    fn shop_link(&self, url: &str) -> Option<ShopAction> {
        let (app, play) = launcher_request(url)?;
        Some(ShopAction {
            game: GameId::new(Source::Epic, app).ok()?,
            play,
        })
    }
}

/// What a launcher link asks: the game's app name, and whether to play it
/// (else install it). `com.epicgames.launcher://apps/NS%3AITEM%3AAPP?action=…`.
fn launcher_request(url: &str) -> Option<(String, bool)> {
    let rest = url.strip_prefix(LAUNCHER_SCHEME)?.trim_start_matches('/');
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let apps = path.strip_prefix("apps/")?;
    let decoded = apps.replace("%3A", ":").replace("%3a", ":");
    let app = decoded.rsplit(':').next()?.trim_end_matches('/');
    if app.is_empty() {
        return None;
    }
    let play = query.split('&').any(|pair| pair == "action=launch");
    Some((app.to_owned(), play))
}

#[cfg(test)]
mod tests {
    #[test]
    fn launcher_links_name_the_game_and_what_to_do() {
        assert_eq!(
            super::launcher_request(
                "com.epicgames.launcher://apps/ns%3Aitem%3ASugar?action=launch&silent=true"
            ),
            Some(("Sugar".to_owned(), true))
        );
        assert_eq!(
            super::launcher_request("com.epicgames.launcher://apps/a%3Ab%3AFall?action=install"),
            Some(("Fall".to_owned(), false))
        );
        assert_eq!(
            super::launcher_request("com.epicgames.launcher://store"),
            None
        );
        assert_eq!(
            super::launcher_request("https://store.epicgames.com/"),
            None
        );
    }
}
